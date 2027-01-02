//! M2.2.4 提交路径故障注入（M2.2.4 — Commit Failure Semantics and Recovery）。
//!
//! 三个注入点与 M1.3 引入的屏障一一对应：
//!
//! ```text
//! 数据页/Freelist 页 write_all
//!        │
//!   Site::Pre      ← PRE-COMMIT BARRIER
//!        │
//!   Site::Meta     ← 写 meta 页
//!        │
//!   Site::Commit   ← COMMIT BARRIER
//! ```
//!
//! 每个点有两种模型（用户 2026-12-12 明确要求区分）：
//!
//! * `Before`：操作**执行前**失败 —— 副作用没有发生；
//! * `LostAck`：操作**执行完**但完成通知丢失 —— 副作用可能已经发生。
//!
//! 这两者的区别是整个 M2.2.4 的核心：同样是"返回错误"，
//! `Before` 可以安全重试，`LostAck` 必须走恢复判定。

use core::sync::atomic::{AtomicU32, AtomicU8, Ordering};

/// 提交路径上的注入点。
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Site {
    /// 写 meta 之前的设备屏障。
    Pre = 0,
    /// meta 页写入。
    Meta = 1,
    /// 提交屏障（flush + sync_all）。
    Commit = 2,
}

/// 故障模型。
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Model {
    /// 操作执行前失败：没有副作用。
    Before = 0,
    /// 操作执行后丢失完成通知：副作用可能已发生。
    LostAck = 1,
    /// 写请求发出但**设备把这笔写丢了**（真实设备的写丢失模型）。
    /// 上层拿到的仍是错误，磁盘上却没有这笔写 ⇒ 恢复探测应当判 OLD。
    WriteLost = 2,
}

const NONE: u8 = 255;

static SITE: AtomicU8 = AtomicU8::new(NONE);
static MODEL: AtomicU8 = AtomicU8::new(0);
static FIRED: AtomicU8 = AtomicU8::new(0);
static FIRE_COUNT: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];
static BARRIER_DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// 武装一个注入点（一次性：触发一次后自动解除）。
pub fn arm(site: Site, model: Model) {
    SITE.store(site as u8, Ordering::SeqCst);
    MODEL.store(model as u8, Ordering::SeqCst);
}

/// 解除注入。
pub fn disarm() {
    SITE.store(NONE, Ordering::SeqCst);
    MODEL.store(0, Ordering::SeqCst);
}

/// 当前是否武装（返回点与模型）。
pub fn armed() -> Option<(Site, Model)> {
    match SITE.load(Ordering::SeqCst) {
        0 => Some((Site::Pre, model_of(MODEL.load(Ordering::SeqCst)))),
        1 => Some((Site::Meta, model_of(MODEL.load(Ordering::SeqCst)))),
        2 => Some((Site::Commit, model_of(MODEL.load(Ordering::SeqCst)))),
        _ => None,
    }
}

fn model_of(v: u8) -> Model {
    match v {
        1 => Model::LostAck,
        2 => Model::WriteLost,
        _ => Model::Before,
    }
}

/// 到达一个注入点：若命中则解除攻装并返回模型（只触发一次）。
pub fn hit(site: Site) -> Option<Model> {
    if SITE.load(Ordering::SeqCst) != site as u8 {
        return None;
    }
    // 一次性：CAS 掉，避免同一提交里重复命中。
    if SITE
        .compare_exchange(site as u8, NONE, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return None;
    }
    let m = model_of(MODEL.load(Ordering::SeqCst));
    FIRE_COUNT[site as usize].fetch_add(1, Ordering::SeqCst);
    FIRED.store(1, Ordering::SeqCst);
    Some(m)
}

/// 各注入点累计触发次数：`[pre, meta, commit]`。
pub fn counts() -> [u32; 3] {
    [
        FIRE_COUNT[0].load(Ordering::SeqCst),
        FIRE_COUNT[1].load(Ordering::SeqCst),
        FIRE_COUNT[2].load(Ordering::SeqCst),
    ]
}

/// 是否曾经触发过任何注入，以及最后一次命中点的模型。
pub fn ever_fired() -> bool {
    FIRED.load(Ordering::SeqCst) != 0
}


/// COMMIT 站点 `LostAck` 专用：屏障**实际执行成功**，只是完成通知被丢弃。
/// 恢复判定据此区分"已持久化"与"仅设备可见"（M2.2.4 §3）。
pub fn mark_barrier_done() {
    BARRIER_DONE.store(true, Ordering::SeqCst);
}

/// 本次启动内是否观察过"屏障确实完成但通知丢失"。
pub fn barrier_done() -> bool {
    BARRIER_DONE.load(Ordering::SeqCst)
}

/// Discard evidence from a previous write transaction.
pub(crate) fn begin_write_transaction() {
    BARRIER_DONE.store(false, Ordering::SeqCst);
}
