//! dbfs2-adapter：DBFS2 数据库文件系统 -> Alien（os-module/rvfs 0.2.0）薄适配层。
//!
//! 设计目标：Alien 尽量零修改；全部兼容逻辑在 adapter（及 DBFS2 侧微小改动）解决。
//! 详见同目录 `适配分析.md`（含 ① 新版 trait 签名 / ② dbfs_common_* 签名 / ③ 函数级适配表 / ④ 7 风险结论 / ⑤ 构建级阻塞 / ⑥ 改动清单）。
//!
//! 构建：随 Alien workspace 用 nightly 编译（dbfs2 依赖 const_mut_refs / const_weak_new / error_in_core）。
#![no_std]
extern crate alloc;

pub mod blockdev;
pub mod convert;
pub mod dentry;
pub mod error;
pub mod fstype;
pub mod inode;
pub mod recover;
pub mod superblock;

use dbfs2::DbfsTimeSpec as DbfsTs;

/// 创建/改名等缺少 uid/gid 的 VFS 方法，这里暂以 root(0) 合成；
/// 接 Alien 时应改为取 current_task 的 uid/gid。
pub const DEFAULT_UID: u32 = 0;
pub const DEFAULT_GID: u32 = 0;

/// 时间合成：接 Alien 时应改为取内核时钟（CommonFsProviderImpl::current_time 风格）。
pub(crate) fn now() -> DbfsTs {
    DbfsTs { sec: 0, nsec: 0 }
}

pub use fstype::DbfsFs;
/// 事务语义自检：DBFS2 每个文件操作底层都是 JammDB 事务，这里把演示入口透出给
/// Alien 的 vfs 自检模块（no_std 下 dbfs2 无法 println，结论由回调打印）。
pub use dbfs2::{
    dbfs_tx_matrix_commit_new, dbfs_tx_matrix_seed_old, dbfs_tx_matrix_state,
    dbfs_tx_matrix_uncommitted, dbfs_tx_selftest,
};
/// 写放大统计：透出给 Alien vfs 自检 / 性能测试，量化 COW 写放大（逻辑写 vs 物理写）。
pub use blockdev::{take_write_amplify_stats, WriteAmplifyStats};
/// 测试支撑（M3-2b / M32-15）：转出 `core2`，使 kernel 侧 selector 87 能对
/// `BlockDevFile` 调用**真实的** `core2::io::Write::write_all`，验证"短写若上抛为
/// `Ok(n<len)`，`write_all` 会续写尾段"这一约束。仅重导出，不改变任何运行时行为，
/// 也不改变 `Cargo.lock`（`core2` 早已在本 crate 的依赖图中）。
pub use core2;
/// 测试支撑（M3-2c P-A）：转出 `DbfsError`，使 kernel 侧 selector 88 能直接断言
/// `dbfs_err_to_vfs` 的错误映射（M32-21 的 `PermissionDenied→EACCES`）。仅重导出，
/// 不改变任何运行时行为，也不改变 `Cargo.lock`（`dbfs2` 早已在本 crate 的依赖图中）。
pub use dbfs2::DbfsError;
/// 测试支撑（M3-2c P-A）：转出 `jammdb`，使 kernel 侧 selector 88 能把 `OpenOption`
/// trait 带入作用域、直接调用 `BlockDevOpenOptions::open`（M32-17/18 的真实生产入口）。
/// 仅重导出，不改变运行时行为，也不改变 `Cargo.lock`（`jammdb` 早已在依赖图中）。
pub use jammdb;
/// 测试支撑（M32-26）：转出 dbfs2 内部的 `dbfs_m32c26_selftest`，使 kernel 侧
/// selector 90 能直接对 `dbfs_write_direct` 注入缺失元数据 / 分配失败 / 提交失败，
/// 验证"不 panic、错误传播、缓冲释放"。仅重导出测试函数，不改变任何运行时行为，
/// 也不改变 `Cargo.lock`（`dbfs2` 早已在本 crate 的依赖图中）。
pub use dbfs2::dbfs_m32c26_selftest;
/// 测试支撑（posix-fuse→Alien D1/D2/D3 同步回归，selector 94–96）：转出 DBFS2
/// 后端目录/类型/nlink 断言所需的只读/创建/改名/删除入口。仅重导出，不改变任何
/// 运行时行为，也不改变 `Cargo.lock`。
pub use dbfs2::{
    dbfs_common_attr, dbfs_common_chmod, dbfs_common_create, dbfs_common_lookup,
    dbfs_common_readdir, dbfs_common_rename, dbfs_common_rmdir, dbfs_common_unlink, DbfsAttr,
    DbfsDirEntry, DbfsFileType, DbfsPermission, DbfsTimeSpec,
};
pub use recover::{recover as dbfs_recover_unknown, recover_group as dbfs_recover_group, Verdict as RecoveryVerdict};
pub use recover::probe_slice_now as dbfs_probe_slice;

// ── M2 CE 桥接（供 kernel 实验选择器调用）──
// kernel 不直接依赖 dbfs2，只依赖本 crate；这里转出最小必要入口。
pub fn dbfs_ce_set_enabled(on: bool) {
    dbfs2::ce_set_enabled(on);
    dbfs2::ce::assert_geometry();
}

/// Experimental cross-inode commit handoff: all selected CE epochs and the
/// durable ticket are published by one JammDB transaction.
pub fn dbfs_ce_commit_group(ticket: u64, inos: &[u64]) -> Result<(), dbfs2::DbfsError> {
    dbfs2::ce_commit_group(ticket, inos)
}

pub fn dbfs_ce_reserve_group(ticket: u64, inos: &[u64]) -> Result<(), dbfs2::DbfsError> {
    dbfs2::ce_reserve_group(ticket, inos)
}

pub fn dbfs_ce_cancel_group(ticket: u64) -> bool { dbfs2::ce_cancel_group(ticket) }

pub fn dbfs_ce_cancel_group_result(ticket: u64) -> Result<(), dbfs2::DbfsError> {
    dbfs2::ce::ce_cancel_group_result(ticket)
}

pub fn dbfs_ce_group_ticket_present(ticket: u64) -> Result<bool, dbfs2::DbfsError> {
    dbfs2::ce_group_ticket_present(ticket)
}

/// Validate ticket version, length, inode membership and epoch numbers.
pub fn dbfs_ce_group_ticket_validate(ticket: u64, inos: &[u64]) -> Result<bool, dbfs2::DbfsError> {
    dbfs2::ce_group_ticket_validate(ticket, inos)
}
/// M2.2.4：武装提交路径故障注入点。
pub fn dbfs_ce_arm_failure(site: u8, model: u8) -> bool {
    dbfs2::ce::arm_failure(site, model)
}

/// M2.2.4：解除注入。
pub fn dbfs_ce_disarm_failure() {
    dbfs2::ce::disarm_failure()
}

/// M2.2.4：各注入点触发次数 `[pre, meta, commit]`。
pub fn dbfs_ce_fail_counts() -> [u32; 3] {
    dbfs2::ce::fail_counts()
}

/// M2.2.4：inode 的 CE 状态（0 无 / 1 Open / 2 Committing / 3 Retryable / 4 Unknown）。
pub fn dbfs_ce_ino_state(ino: u64) -> u8 {
    dbfs2::ce::ino_state(ino)
}

pub fn dbfs_ce_stats_dump(tag: &str) {
    dbfs2::ce_stats_dump(tag);
}
pub fn dbfs_ce_overlay_calls() -> u64 {
    dbfs2::ce::stats().overlay_calls
}
pub fn dbfs_ce_is_dirty(ino: usize) -> bool {
    dbfs2::ce::is_dirty(ino as u64)
}

/// 安装 F9 的确定性交错钩子（`None` = 卸载）。
pub fn dbfs_ce_set_hook(f: Option<fn(u8, u64, u64)>) {
    dbfs2::ce::set_hook(f)
}

/// 该 inode 某切片的脏子块掩码（最新一代；0 = 不脏）。
pub fn dbfs_ce_slice_mask(ino: usize, si: u32) -> u8 {
    dbfs2::ce::slice_mask(ino as u64, si)
}

/// F11 观测：该切片是否仍被"截断删除"标记覆盖（写回同一片后必须变 false）。
pub fn dbfs_ce_slice_deleted(ino: usize, si: u32) -> bool {
    dbfs2::ce::slice_deleted(ino as u64, si)
}

/// F11 观测：最新一代待删除切片数。
pub fn dbfs_ce_deleted_count(ino: usize) -> usize {
    dbfs2::ce::deleted_count(ino as u64)
}

/// F1：`HOOK_COMMIT_HANDLE` 的钩子点编号（= 句柄已捕获、提交锁未取）。
pub const DBFS_HOOK_COMMIT_HANDLE: u8 = dbfs2::ce::HOOK_COMMIT_HANDLE;
/// F2：恢复开始前（已持提交锁、未探测）。
pub const DBFS_HOOK_RECOVERY_BEFORE: u8 = dbfs2::ce::HOOK_RECOVERY_BEFORE;
/// F2：探测已直接读过设备页（仍持提交锁）。
pub const DBFS_HOOK_RECOVERY_PROBE: u8 = dbfs2::ce::HOOK_RECOVERY_PROBE;
/// F2：句柄已替换、代际已递增（仍持提交锁）。
pub const DBFS_HOOK_RECOVERY_AFTER_REPLACE: u8 = dbfs2::ce::HOOK_RECOVERY_AFTER_REPLACE;

/// F2：当前是否有执行流持有提交锁。
pub fn dbfs_commit_lock_held() -> bool {
    dbfs2::ce::commit_lock_held()
}

/// F2：**非阻塞**的 fsync（只在测试里用）。
/// 与 `ce_fsync` 同一条提交路径，拿不到 `COMMIT_LOCK` 就明确失败返回、不建事务。
pub fn dbfs_ce_fsync_try(ino: usize) -> Result<(), dbfs2::DbfsError> {
    dbfs2::ce::ce_fsync_try(ino as u64)
}

/// F2：恢复持锁期间被拒的其他 inode 提交次数。
pub fn dbfs_ce_recovery_blocked() -> u64 {
    use core::sync::atomic::Ordering::SeqCst;
    dbfs2::ce::CE_RECOVERY_BLOCKED.load(SeqCst)
}

/// F1：当前全局 DB 句柄代际（观测用）。
pub fn dbfs_db_generation() -> u64 {
    dbfs2::db_generation()
}

/// F1：走与恢复相同的"重开数据库 + 替换全局句柄 + 代际递增"路径（不含探测）。
/// 返回 `true` 表示替换成功。测试用它制造"旧句柄仍在别处"的窗口。
pub fn dbfs_reopen() -> bool {
    crate::recover::reopen_db()
}

/// 当前 `deferred_target`（F9-C 观测用；0 = 无）。
pub fn dbfs_ce_deferred(ino: usize) -> u64 {
    dbfs2::ce::ino_deferred(ino as u64)
}

/// `(durable_seq, inflight_seq, committing_seq, open_seq)`：槽位快照，仅观测用。
pub fn dbfs_ce_epochs(ino: usize) -> (u64, u64, u64, u64) {
    dbfs2::ce::ino_epochs(ino as u64)
}

/// CE 计数器快照（只读；monotonic，符合 M1.6 的"快照求差"口径）。
pub struct DbfsCeStats {
    pub commits: u64,
    pub merged_slices: u64,
    pub load_base_calls: u64,
    pub load_base_hits: u64,
    pub load_base_bytes: u64,
    pub truncate_calls: u64,
    pub deleted_slices: u64,
    pub bypass: u64,
    pub pressure: u64,
    pub high_watermark: usize,
    /// 当前仍被缓冲的切片字节（预算口径，M2.2.5）
    pub dirty_bytes: usize,
    /// 仍有 CE 记录的 inode 数（泄漏观测）
    pub live_inodes: usize,
    /// F9：撞上"提交在飞"闸门的 fsync 次数（明确失败）
    pub fsync_busy: u64,
    /// F9：同一 (ino, seq) 被提交两次的次数（必须恒为 0）
    pub double_commit: u64,
    /// F9-B：继承前代脏数据的切片数 / 子块数
    pub inherit_slices: u64,
    pub inherit_subblocks: u64,
    /// F9-C：提交尝试次数
    pub commit_attempts: u64,
    /// F1：句柄代际过期被拒的提交次数（未开始事务、未写设备）
    pub commit_stale: u64,
    /// F9-A 的克隆开销观测
    pub commit_clones: u64,
    pub commit_clone_bytes: u64,
    pub max_epochs_per_inode: usize,
    pub phase_samples: u64,
    pub phase_lock_ticks: u64,
    pub phase_lock_max: u64,
    pub phase_build_ticks: u64,
    pub phase_build_max: u64,
    pub phase_commit_ticks: u64,
    pub phase_commit_max: u64,
}

/// 全局剩余字节（`super_blk.disk_size`，口径 = 已分配切片之外的可用字节）。
pub fn dbfs_free_bytes() -> u64 {
    dbfs2::free_bytes_now().unwrap_or(u64::MAX)
}

/// 某个 inode 的已计费字节（= 已分配切片数 × 32 KiB）。
pub fn dbfs_inode_alloc(ino: usize) -> u64 {
    dbfs2::inode_alloc_now(ino).unwrap_or(u64::MAX)
}

/// 最近一次压力提交的受害者：`(ino, 该代切片数, 提交前 dirty_bytes)`。
pub fn dbfs_ce_last_pressure() -> (u64, usize, usize) {
    use core::sync::atomic::Ordering::SeqCst;
    (
        dbfs2::ce::CE_LAST_PRESSURE_INO.load(SeqCst),
        dbfs2::ce::CE_LAST_PRESSURE_SLICES.load(SeqCst),
        dbfs2::ce::CE_LAST_PRESSURE_DIRTY.load(SeqCst),
    )
}

pub fn dbfs_ce_stats() -> DbfsCeStats {
    use core::sync::atomic::Ordering::SeqCst;
    DbfsCeStats {
        commits: dbfs2::ce::CE_COMMITS.load(SeqCst),
        merged_slices: dbfs2::ce::CE_MERGED_SLICES.load(SeqCst),
        load_base_calls: dbfs2::ce::CE_LOAD_BASE_CALLS.load(SeqCst),
        load_base_hits: dbfs2::ce::CE_LOAD_BASE_HITS.load(SeqCst),
        load_base_bytes: dbfs2::ce::CE_LOAD_BASE_BYTES.load(SeqCst),
        truncate_calls: dbfs2::ce::CE_TRUNCATE_CALLS.load(SeqCst),
        deleted_slices: dbfs2::ce::CE_DELETED_SLICES.load(SeqCst),
        bypass: dbfs2::ce::CE_BYPASS.load(SeqCst),
        pressure: dbfs2::ce::CE_PRESSURE_FLUSHES.load(SeqCst),
        high_watermark: dbfs2::ce::CE_HIGH_WATERMARK.load(SeqCst),
        dirty_bytes: dbfs2::ce::CE_DIRTY_BYTES.load(SeqCst),
        live_inodes: dbfs2::ce::stats().live_inodes,
        fsync_busy: dbfs2::ce::CE_FSYNC_BUSY.load(SeqCst),
        double_commit: dbfs2::ce::CE_EPOCH_DOUBLE_COMMIT.load(SeqCst),
        inherit_slices: dbfs2::ce::CE_INHERIT_SLICES.load(SeqCst),
        inherit_subblocks: dbfs2::ce::CE_INHERIT_SUBBLOCKS.load(SeqCst),
        commit_attempts: dbfs2::ce::CE_COMMIT_ATTEMPTS.load(SeqCst),
        commit_stale: dbfs2::ce::CE_COMMIT_STALE.load(SeqCst),
        commit_clones: dbfs2::ce::CE_COMMIT_CLONES.load(SeqCst),
        commit_clone_bytes: dbfs2::ce::CE_COMMIT_CLONE_BYTES.load(SeqCst),
        max_epochs_per_inode: dbfs2::ce::CE_MAX_EPOCHS_PER_INODE.load(SeqCst),
        phase_samples: dbfs2::ce::CE_PHASE_SAMPLES.load(SeqCst),
        phase_lock_ticks: dbfs2::ce::CE_PHASE_LOCK_TICKS.load(SeqCst),
        phase_lock_max: dbfs2::ce::CE_PHASE_LOCK_MAX.load(SeqCst),
        phase_build_ticks: dbfs2::ce::CE_PHASE_BUILD_TICKS.load(SeqCst),
        phase_build_max: dbfs2::ce::CE_PHASE_BUILD_MAX.load(SeqCst),
        phase_commit_ticks: dbfs2::ce::CE_PHASE_COMMIT_TICKS.load(SeqCst),
        phase_commit_max: dbfs2::ce::CE_PHASE_COMMIT_MAX.load(SeqCst),
    }
}

// Task-owned syscall interface. The kernel supplies the task ID.
pub fn dbfs_ce_reserve_owned(ticket: u64, inos: &[u64], owner: u64) -> Result<(), dbfs2::DbfsError> {
    dbfs2::ce::ce_reserve_group_owned(ticket, inos, owner)
}
pub fn dbfs_ce_commit_owned(ticket: u64, inos: &[u64], owner: u64) -> Result<(), dbfs2::DbfsError> {
    dbfs2::ce::ce_commit_group_owned(ticket, inos, owner)
}
pub fn dbfs_ce_cancel_owned(ticket: u64, owner: u64) -> Result<(), dbfs2::DbfsError> {
    dbfs2::ce::ce_cancel_group_owned(ticket, owner)
}
pub fn dbfs_ce_release_task(owner: u64) { dbfs2::ce::release_task_reservations(owner); }

// Production fd-based ABI bridge.
pub fn dbfs_ce_enabled() -> bool { dbfs2::ce::enabled() }
pub fn dbfs_ce_commit_v2(inos: &[u64]) -> Result<u64, dbfs2::DbfsError> {
    dbfs2::ce::ce_commit_group_v2(inos)
}
pub fn dbfs_ce_reserve_v2(owner: u64, inos: &[u64]) -> Result<u64, dbfs2::DbfsError> {
    dbfs2::ce::ce_reserve_v2(owner, inos)
}
pub fn dbfs_ce_cancel_v2(owner: u64, handle: u64) -> Result<(), dbfs2::DbfsError> {
    dbfs2::ce::ce_cancel_v2(owner, handle)
}
pub fn dbfs_ce_status_v2(ticket: u64, inos: Option<&[u64]>) -> Result<bool, dbfs2::DbfsError> {
    dbfs2::ce::ce_status_v2(ticket, inos)
}
pub fn dbfs_ce_provision_uuid(uuid: [u8; 16]) -> Result<(), dbfs2::DbfsError> {
    dbfs2::ce::ce_provision_uuid(uuid)
}
pub fn dbfs_ce_release_process(owner: u64) { dbfs2::ce::ce_release_process(owner); }


/// WP2 experiment snapshots. Counters are monotonic unless another diagnostic resets them.
pub fn wp2_device_counter(selector: usize) -> usize {
    let s = blockdev::WRITE_AMPLIFY_STATS.lock();
    match selector {
        0 => s.physical_write_calls,
        1 => s.physical_write_bytes,
        2 => s.sync_all_calls,
        3 => jammdb::tx_count(),
        _ => 0,
    }
}

#[cfg(feature = "wp2_experiments")]
pub fn dbfs_ce_test_no_ticket(inos: &[u64]) -> dbfs2::DbfsResult<()> {
    dbfs2::ce::ce_commit_group_no_ticket(inos)
}