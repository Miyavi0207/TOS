//! M1.6 事务来源审计：给每一次 `Tx::commit()` 打一条结构化记录。
//!
//! 设计约束：jammdb 是 no_std 库，**不依赖** `platform`，所以这里只做"记录 + 交出去"：
//! 上层（adapter）用 `set_hook` 注册一个打印函数，jammdb 侧不直接 `println!`。
//!
//! 两条信息必须分开：
//! - `phase`：这次提交发生在启动/挂载的哪个阶段（由 adapter 在调用点前 `set_phase`）；
//! - 事务自身：`tx_id`、数据页数、数据页字节数、页 ID 范围。
//!
//! 不用 meta generation 反推事务：M1.5 已经证明**挂载自己会改 meta**，代际不能当事务编号。

use core::sync::atomic::{AtomicUsize, Ordering};

/// 一次提交的观测记录。
#[derive(Clone, Copy)]
pub struct TxRec {
    /// 事务发起位置的源码文件名（`#[track_caller]` 取到）。
    pub file: &'static str,
    /// 事务发起位置的源码行号。
    pub line: u32,
    /// 事务序号（本 boot 内第几次提交，从 1 开始）。
    pub seq: usize,
    pub tx_id: u64,
    pub phase: usize,
    /// 本次提交写出的数据页 + freelist 页数量。
    pub pages: usize,
    /// 这些页的字节总数。
    pub bytes: usize,
    /// 页 ID 的最小/最大值（用来判断是不是反复重写同一片区域）。
    pub first_page: u64,
    pub last_page: u64,
    /// 本次是否写了 meta 页（当前实现里恒为 1）。
    pub meta: usize,
}

static PHASE: AtomicUsize = AtomicUsize::new(0);
static SEQ: AtomicUsize = AtomicUsize::new(0);
static HOOK: AtomicUsize = AtomicUsize::new(0);

/// 注册打印函数（由 adapter 在首次 mount 前调用）。
pub fn set_hook(f: fn(&TxRec)) {
    HOOK.store(f as usize, Ordering::SeqCst);
}

/// 设置当前阶段（调用点在 adapter 里）。
pub fn set_phase(p: usize) {
    PHASE.store(p, Ordering::SeqCst);
}

pub fn phase() -> usize {
    PHASE.load(Ordering::SeqCst)
}

/// 阶段名表。数字一旦定下就不要改，否则历史日志没法对照。
pub fn phase_name(p: usize) -> &'static str {
    match p {
        0 => "boot",
        1 => "jammdb_open",
        2 => "dbfs2_init",
        3 => "root_inode",
        4 => "mount_done",
        5 => "probe",
        6 => "teardown",
        _ => "unknown",
    }
}

/// 由 `Tx::commit` 调用。
#[allow(clippy::too_many_arguments)]
pub fn emit(
    file: &'static str,
    line: u32,
    tx_id: u64,
    pages: usize,
    bytes: usize,
    first_page: u64,
    last_page: u64,
) {
    let addr = HOOK.load(Ordering::SeqCst);
    if addr == 0 {
        return;
    }
    let seq = SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let rec = TxRec {
        file,
        line,
        seq,
        tx_id,
        phase: PHASE.load(Ordering::SeqCst),
        pages,
        bytes,
        first_page,
        last_page,
        meta: 1,
    };
    // SAFETY：只可能由 `set_hook` 存入同一签名的函数指针。
    let f: fn(&TxRec) = unsafe { core::mem::transmute(addr) };
    f(&rec);
}

/// 本 boot 已提交的事务数。
pub fn count() -> usize {
    SEQ.load(Ordering::SeqCst)
}
