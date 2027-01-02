//! M2.2.4 独立恢复探测（Commit Failure Semantics and Recovery）。
//!
//! ## 为什么不能"直接读镜像 + 直接读设备"就完事
//!
//! 1. `BlockDevFile.data` 是**内存镜像**：写是 write-through，但 JammDB 的读全走镜像。
//!    失败事务可能已经改过镜像、却没落盘 ⇒ 镜像不能作为判据。
//! 2. 直接读 virtio 设备能绕过镜像，但 **Device-visible ≠ Durable**：
//!    QEMU 写回缓存下，读到新 meta 不代表它能扛掉电（M1.5 已用六次实验证明过这一点）。
//!
//! 因此本模块把结论分成三档：
//!   * `OLD`  —— 被选中的 meta 仍是 base_tx，新事务确定未提交（旧状态在提交前就已持久）；
//!   * `NEW_DURABLE` —— 有新 meta、内容逐字节匹配，**且**有持久化证据（屏障已完成，
//!     或恢复期重新执行了一次成功屏障）；
//!   * `VISIBLE_NEW_NOT_DURABLE` / `UNKNOWN` —— 看见了新东西但没有持久化证据，或证据冲突。
//!
//! ## 复用 JammDB 自己的规则，不另写一套
//!
//! * meta 选择：两页各自 `valid()`，都有效取 `tx_id` 大的；只有一个有效取它；都无效 → 无解。
//!   （**不要求两页都有效**——P3 字节级撕裂已经证明"新页撕裂、旧页仍有效"是合法的 OLD。）
//! * 数据读取：把设备重新读成一份新镜像，用 `DB::open` 打开一个**只读**句柄，
//!   走 JammDB 自己的 B+tree 去取目标切片，再与冻结 epoch 的期望缓冲逐字节比对。

use alloc::sync::Arc;
use alloc::vec::Vec;

use dbfs2::ce;
use dbfs2::generate_data_key_with_number;
use jammdb::{probe_meta, MetaProbe, DB};
use log::{error, warn};
use vfscore::inode::VfsInode;

use crate::blockdev::{get_dbfs_block_device, BlockDevMap, ProbeOpenOptions};

/// 探测/重建专用的 `PathLike`：**永远返回 true**。
///
/// `DbfsPathLike::exists()` 只看 page 0 的 magic；在某些中间状态（page 0 恰是旧代
/// meta、page 1 才是选中代）它可能给出 false，进而让 `DB::open` 走
/// `init_file` **格式化** —— 那会把被测镜像直接写坏。
/// 探测路径在调用前已经自己验证过"至少有一个有效 meta"，因此这里必须禁止格式化分支。
pub struct ProbePath;

impl core::fmt::Display for ProbePath {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "dbfs.probe")
    }
}
impl core::fmt::Debug for ProbePath {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "dbfs.probe")
    }
}
impl jammdb::PathLike for ProbePath {
    fn exists(&self) -> core2::io::Result<bool> {
        // A2：签名同步为三态，但**语义不变** —— 这里仍然"永远视为存在"，
        // 用意是不让 `DB::open` 进入格式化分支（探测路径已自行验证过有效 meta）。
        Ok(true)
    }
}

const PAGE: usize = 4096;

/// 恢复裁决。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// 新事务确定未提交：磁盘是旧状态，允许重试。
    Old = 0,
    /// 新事务已提交且**已证明持久**。
    NewDurable = 1,
    /// 看得见新状态，但没有持久化证据，且恢复期屏障后仍无法确认。
    VisibleNewNotDurable = 2,
    /// 证据冲突 / 无有效 meta / 内容不匹配：禁止自动重试。
    Unknown = 3,
    /// 该 inode 没有被冻结的 epoch。
    NoFrozenEpoch = 4,
}

/// 一次探测的完整记录（字段名与用户 2026-06-12 的要求一一对应）。
pub struct ProbeReport {
    pub meta0_valid: bool,
    pub meta0_tx: u64,
    pub meta1_valid: bool,
    pub meta1_tx: u64,
    pub selected_slot: i32,
    pub selected_tx: u64,
    pub db_tx: u64,
    pub slice_total: usize,
    pub slice_match: usize,
    pub first_diff: i64,
    /// 被选中的 meta 结构上已不可用（freelist/root 页类型不对）——多半是
    /// "数据页已落盘、meta 写丢失"导致旧 meta 指向了被复用的页。
    pub struct_invalid: bool,
}

fn read_page(dev: &Arc<dyn VfsInode>, idx: u64) -> Option<Vec<u8>> {
    let mut buf = alloc::vec![0u8; PAGE];
    match dev.read_at(idx * PAGE as u64, &mut buf) {
        Ok(n) if n == PAGE => Some(buf),
        _ => None,
    }
}

/// 只读探测：**不 flush、不写、不挂载**。
fn probe(ino: u64, exp: &ce::FrozenExpect) -> ProbeReport {
    let mut rep = ProbeReport {
        meta0_valid: false,
        meta0_tx: 0,
        meta1_valid: false,
        meta1_tx: 0,
        selected_slot: -1,
        selected_tx: 0,
        db_tx: 0,
        slice_total: exp.slices.len(),
        slice_match: 0,
        first_diff: -1,
        struct_invalid: false,
    };
    let dev = match get_dbfs_block_device() {
        Some(d) => d,
        None => return rep,
    };

    let m0: Option<MetaProbe> = read_page(&dev, 0).and_then(|b| probe_meta(&b, 0));
    let m1: Option<MetaProbe> = read_page(&dev, 1).and_then(|b| probe_meta(&b, 1));
    if let Some(m) = m0 {
        rep.meta0_valid = m.valid;
        rep.meta0_tx = m.tx_id;
    }
    if let Some(m) = m1 {
        rep.meta1_valid = m.valid;
        rep.meta1_tx = m.tx_id;
    }
    // F2 观察点：设备 page0/page1 已经**直接读过**。若此刻提交闸门仍关着，
    // 说明锁覆盖的是实际设备直读，而不是只包住了后面的 reopen。
    dbfs2::ce::fire_hook_ext(dbfs2::ce::HOOK_RECOVERY_PROBE, ino, 0);

    // ── JammDB 的选择规则（db.rs:281）：都有效取 tx_id 大的；只有一个取它；都没有 → 无解 ──
    let selected = match (m0.filter(|m| m.valid), m1.filter(|m| m.valid)) {
        (Some(a), Some(b)) => {
            if a.tx_id > b.tx_id {
                Some(a)
            } else {
                Some(b)
            }
        }
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    let selected = match selected {
        Some(s) => s,
        None => return rep,
    };
    rep.selected_slot = selected.slot as i32;
    rep.selected_tx = selected.tx_id;

    // ── 打开 DB 之前先做结构校验：JammDB 的 `Page::meta()/freelist()` 是 assert 型，
    //    页类型不对会直接 panic。恢复探测绝不能把内核带崩，所以先自己读页判类型。
    //    freelist 页类型 = 4；root 页类型 = 1(branch) / 2(leaf)。
    let struct_ok = {
        let fl = read_page(&dev, selected.freelist_page);
        let root = read_page(&dev, selected.root_page);
        match (fl, root) {
            (Some(f), Some(r)) => {
                let fl_ok = f[8] == 0x04;
                let root_ok = r[8] == 0x01 || r[8] == 0x02;
                fl_ok && root_ok
            }
            _ => false,
        }
    };
    if !struct_ok {
        rep.struct_invalid = true;
        return rep;
    }

    warn!(
        "[rec] PRECHECK selected_slot={} tx={} freelist_page={} root_page={} struct_ok={}",
        selected.slot, selected.tx_id, selected.freelist_page, selected.root_page, struct_ok
    );
    // ── 用新镜像打开一个只读句柄，走 JammDB 自己的 B+tree 取切片 ──
    warn!("[rec] STEP open begin");
    let db = match DB::open::<ProbeOpenOptions, _>(Arc::new(BlockDevMap), ProbePath) {
        Ok(db) => { warn!("[rec] STEP open ok tx={}", db.tx_id()); db },
        Err(e) => {
            error!("[rec] probe db open failed: {:?}", e);
            return rep;
        }
    };
    rep.db_tx = db.tx_id();
    warn!("[rec] STEP tx begin");
    let tx = match db.tx(false) {
        Ok(t) => t,
        Err(e) => {
            error!("[rec] probe tx failed: {:?}", e);
            return rep;
        }
    };
    if let Ok(bucket) = tx.get_bucket(ino.to_be_bytes()) {
        for (si, expect) in exp.slices.iter() {
            let key = generate_data_key_with_number(*si);
            let got = bucket.get_kv(key.as_slice()).map(|kv| kv.value().to_vec());
            match got {
                Some(v) if v.as_slice() == expect.as_slice() => rep.slice_match += 1,
                Some(v) => {
                    if rep.first_diff < 0 {
                        let n = core::cmp::min(v.len(), expect.len());
                        let mut i = 0;
                        while i < n && v[i] == expect[i] {
                            i += 1;
                        }
                        rep.first_diff = i as i64;
                    }
                }
                None => {}
            }
        }
    }
    drop(tx);
    drop(db);
    rep
}

/// 恢复期用：**调用方已持有 `COMMIT_LOCK`**（`spin::Mutex` 不可重入）。
fn reopen_db_locked(ino: u64) -> bool {
    match DB::open::<ProbeOpenOptions, _>(Arc::new(BlockDevMap), ProbePath) {
        Ok(db) => match dbfs2::reopen_dbfs_locked(db) {
            Ok(()) => {
                // F2 观察点：句柄已替换、代际已递增，仍持锁、尚未裁决。
                dbfs2::ce::fire_hook_ext(dbfs2::ce::HOOK_RECOVERY_AFTER_REPLACE, ino, 0);
                true
            }
            Err(e) => {
                error!("[rec] reopen_dbfs failed: {:?}", e);
                false
            }
        },
        Err(e) => {
            error!("[rec] reopen open failed: {:?}", e);
            false
        }
    }
}

/// 独立调用用（F1 的 selector 56 走这条）：自己取锁，语义与恢复一致。
pub(crate) fn reopen_db() -> bool {
    match DB::open::<ProbeOpenOptions, _>(Arc::new(BlockDevMap), ProbePath) {
        Ok(db) => match dbfs2::reopen_dbfs(db) {
            Ok(()) => true,
            Err(e) => {
                error!("[rec] reopen_dbfs failed: {:?}", e);
                false
            }
        },
        Err(e) => {
            error!("[rec] reopen open failed: {:?}", e);
            false
        }
    }
}

fn log_report(tag: &str, r: &ProbeReport, exp: &ce::FrozenExpect) {
    warn!(
        "[rec] {} meta0_valid={} tx={} meta1_valid={} tx={} selected_slot={} selected_tx={} \
         db_tx={} base_tx={} slice={}/{} first_diff={}",
        tag,
        r.meta0_valid,
        r.meta0_tx,
        r.meta1_valid,
        r.meta1_tx,
        r.selected_slot,
        r.selected_tx,
        r.db_tx,
        exp.base_tx,
        r.slice_match,
        r.slice_total,
        r.first_diff
    );
}

/// 对一个被冻结的 inode 做完整恢复：探测 → 判定 → 重建镜像 → 裁决。
///
/// `allow_recovery_flush`：允许在"看得见但无持久证据"时补一次恢复期屏障。
/// 这一动作**不是只读探测**的一部分，会计入 `CE_RECOVERY_FLUSH`。
pub fn recover(ino: u64, allow_recovery_flush: bool) -> Verdict {
    // F2：从探测第一笔设备直读，到句柄替换完成，全程持有 `COMMIT_LOCK`。
    // 这样恢复读到的页不会被另一个 inode 的提交夹在中间改写。
    let _gate = match dbfs2::recovery_close() {
        Ok(gate) => gate,
        Err(_) => return Verdict::Unknown,
    };
    let _guard = dbfs2::ce::lock_commit();
    dbfs2::ce::fire_hook_ext(dbfs2::ce::HOOK_RECOVERY_BEFORE, ino, 0);
    recover_locked(ino, allow_recovery_flush)
}

fn recover_locked(ino: u64, allow_recovery_flush: bool) -> Verdict {
    let exp = match ce::frozen_expectation(ino) {
        Some(e) => e,
        None => return Verdict::NoFrozenEpoch,
    };
    let r1 = probe(ino, &exp);
    log_report("P1", &r1, &exp);

    if r1.struct_invalid {
        ce::note_recovery_unknown();
        error!(
            "[rec] selected meta structurally unusable (freelist/root page type mismatch) -> UNKNOWN"
        );
        return Verdict::Unknown;
    }

    if r1.selected_slot < 0 {
        // 两页都无效：没有任何可判据，禁止自动重试。
        ce::note_recovery_unknown();
        warn!("[rec] no valid meta -> UNKNOWN");
        return Verdict::Unknown;
    }

    if r1.selected_tx == exp.base_tx {
        // 被选中的仍是提交前那一代：新 meta 没有被选中（未提交或撕裂后回退）。
        let ok = r1.slice_total == 0 || r1.slice_match < r1.slice_total;
        if !ok {
            ce::note_recovery_unknown();
            error!("[rec] OLD by tx but slice already matches NEW -> conflict");
            return Verdict::Unknown;
        }
        if !reopen_db_locked(ino) {
            ce::note_recovery_unknown();
            return Verdict::Unknown;
        }
        if ce::resolve_unknown(ino, false).is_err() {
            return Verdict::Unknown;
        }
        warn!("[rec] VERDICT=OLD (selected_tx == base_tx)");
        return Verdict::Old;
    }

    // selected_tx > base_tx：新 meta 已生效。
    if r1.slice_total == 0 || r1.slice_match == r1.slice_total {
        // 内容完全匹配。还差持久化证据。
        if jammdb::failinj::barrier_done() {
            if !reopen_db_locked(ino) {
                ce::note_recovery_unknown();
                return Verdict::Unknown;
            }
            if ce::resolve_unknown(ino, true).is_err() {
                return Verdict::Unknown;
            }
            warn!("[rec] VERDICT=NEW_DURABLE (barrier completed before failure)");
            return Verdict::NewDurable;
        }
        if !allow_recovery_flush {
            warn!("[rec] VERDICT=VISIBLE_NEW_NOT_DURABLE (no barrier evidence, flush disabled)");
            return Verdict::VisibleNewNotDurable;
        }
        // 恢复期屏障：把"已可见"变成"已持久"，然后**再探一次**确认。
        let dev = match get_dbfs_block_device() {
            Some(d) => d,
            None => return Verdict::Unknown,
        };
        ce::note_recovery_flush();
        warn!("[rec] RECOVERY_FLUSH begin (not part of read-only probe)");
        if dev.fsync().is_err() {
            ce::note_recovery_unknown();
            error!("[rec] recovery flush failed -> UNKNOWN");
            return Verdict::Unknown;
        }
        let r2 = probe(ino, &exp);
        log_report("P2", &r2, &exp);
        if r2.selected_tx == r1.selected_tx
            && (r2.slice_total == 0 || r2.slice_match == r2.slice_total)
        {
            if !reopen_db_locked(ino) {
                ce::note_recovery_unknown();
                return Verdict::Unknown;
            }
            if ce::resolve_unknown(ino, true).is_err() {
                return Verdict::Unknown;
            }
            warn!("[rec] VERDICT=NEW_DURABLE (after recovery flush)");
            return Verdict::NewDurable;
        }
        ce::note_recovery_unknown();
        error!("[rec] post-flush probe mismatch -> UNKNOWN");
        return Verdict::Unknown;
    }

    // 新 meta 生效但内容不匹配：COW 页可能只写了一部分，绝不可宣布成功。
    ce::note_recovery_unknown();
    error!(
        "[rec] selected_tx > base_tx but slice mismatch ({}/{}) -> UNKNOWN",
        r1.slice_match, r1.slice_total
    );
    Verdict::Unknown
}

// ─────────────── M2.2.5：设备侧切片直读（判"是否真的持久"用） ───────────────

/// 从**设备**读一个切片的当前内容（绕过 `BlockDevFile.data` 内存镜像与 CE 叠加层）。
///
/// 用途：给"fsync 返回 Ok"提供可反驳的证据 —— 若设备上仍是旧内容，说明只是 overlay 可见。
/// 返回 `None` 表示切片键不存在（等价于全零）或打不开设备。
pub fn probe_slice_now(ino: u64, si: u32) -> Option<Vec<u8>> {
    let db = match DB::open::<ProbeOpenOptions, _>(Arc::new(BlockDevMap), ProbePath) {
        Ok(db) => db,
        Err(e) => {
            error!("[probe] open device db failed: {:?}", e);
            return None;
        }
    };
    let key = generate_data_key_with_number(si);
    let out = match db.tx(false) {
        Ok(tx) => match tx.get_bucket(ino.to_be_bytes()) {
            Ok(bucket) => bucket.get_kv(key.as_slice()).map(|kv| kv.value().to_vec()),
            Err(_) => None,
        },
        Err(_) => None,
    };
    drop(db);
    out
}

/// Resolve a complete frozen group under one gate and one commit lock.
/// This probe covers data epochs with nonempty slice evidence.
pub fn recover_group(inos: &[u64], allow_flush: bool) -> Verdict {
    let _gate = match dbfs2::recovery_close() {
        Ok(g) => g,
        Err(_) => return Verdict::Unknown,
    };
    let _lock = ce::lock_commit();
    if !ce::unknown_group_matches(inos) { return Verdict::Unknown; }
    let mut expectations = Vec::new();
    for &ino in inos {
        match ce::frozen_expectation(ino) {
            Some(e) if !e.slices.is_empty() => expectations.push(e),
            _ => return Verdict::Unknown,
        }
    }
    let base = expectations[0].base_tx;
    if expectations.iter().any(|e| e.base_tx != base) { return Verdict::Unknown; }
    let inspect = || -> Option<(u64, bool)> {
        let mut selected = None;
        let mut all_match = true;
        for (&ino, exp) in inos.iter().zip(expectations.iter()) {
            let r = probe(ino, exp);
            if r.struct_invalid || r.selected_slot < 0 || r.db_tx != r.selected_tx
                || r.slice_total == 0 || selected.map_or(false, |tx| tx != r.selected_tx) {
                return None;
            }
            selected = Some(r.selected_tx);
            all_match &= r.slice_match == r.slice_total;
        }
        Some((selected?, all_match))
    };
    let (selected, all_match) = match inspect() {
        Some(v) => v,
        None => return Verdict::Unknown,
    };
    let durable_new = if selected == base && !all_match {
        false
    } else if selected > base && all_match {
        if !jammdb::failinj::barrier_done() {
            if !allow_flush { return Verdict::VisibleNewNotDurable; }
            let dev = match get_dbfs_block_device() {
                Some(d) => d,
                None => return Verdict::Unknown,
            };
            ce::note_recovery_flush();
            if dev.fsync().is_err() { return Verdict::Unknown; }
            if inspect() != Some((selected, true)) { return Verdict::Unknown; }
        }
        true
    } else {
        return Verdict::Unknown;
    };
    if !reopen_db_locked(inos[0]) { return Verdict::Unknown; }
    for &ino in inos {
        if ce::resolve_unknown(ino, durable_new).is_err() { return Verdict::Unknown; }
    }
    if durable_new { Verdict::NewDurable } else { Verdict::Old }
}
