//! # M2 Commit Epoch（CE）—— 设计冻结见 `research/decisions/m2-ce-design-freeze.md`
//!
//! 目标：把**同一 32 KiB 数据切片内**的多次小写合并成**一个** JammDB 写事务，
//! 以 `fsync` / `fdatasync` 为唯一提交边界。
//!
//! ## 尺寸事实（冻结文档 §2）
//! * `SLICE_SIZE`（`sli32k`）= 32,768 B，是 DBFS 的逻辑数据切片（inode 的 block_size）；
//! * JammDB 页大小 = 4,096 B（`vendor/jammdb-patched/src/db.rs:15`，硬编码，无 cfg）；
//! * 所以**一个切片 = 8 个 DB 页**，`dirty_mask` 是 8 位 / 8 个 4 KiB 子块。
//!   断言只能写整除关系，不能写 `SLICE_SIZE == PAGE_SIZE`。
//!
//! ## 状态机（冻结文档 §1 C2）
//! ```text
//! Clean ──write──▶ Open ──fsync──▶ Committing ──ok──▶ Durable ──▶ Clean(epoch=seq)
//!                    ▲                 │
//!                    │                 └──err──▶ FailedRetryable
//!                    └────────── retry ──────────┘
//! ```
//! * 提交失败：不置 `durable`、不释放缓冲、后续 epoch 不得越序提交、错误必须回传用户；
//! * 读路径：`Open > Committing > DB` 逐 4 KiB 子块取最新一代（C1）；
//! * `size`：`PendingSize` 区分扩展/截断，`max()` 只用于扩展（C3，M2.1 只实现扩展）。

use alloc::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    vec,
    vec::Vec,
};
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use spin::Mutex;

use crate::{
    clone_db, clone_db_gen, common::generate_data_key_with_number, db_generation, DbfsError,
    DbfsResult, SLICE_SIZE,
};

// ───────────────────────── 步骤 1：编译期尺寸约束 ─────────────────────────

/// JammDB 物理页大小。与 `vendor/jammdb-patched/src/db.rs:15` 的 `get_page_size()` 一致。
/// 运行期还会用 `db.pagesize()` 复核（见 `assert_geometry`），防止 vendor 被换掉。
pub const DB_PAGE_SIZE: usize = 4096;

/// 一个数据切片覆盖多少个 DB 页。
pub const SLICE_PAGES: usize = SLICE_SIZE / DB_PAGE_SIZE;

/// 一个切片里 4 KiB 子块个数 == `u8` 掩码的位数。
pub const SLICE_SUBBLOCKS: usize = SLICE_PAGES;

const _: () = assert!(SLICE_SIZE % 512 == 0, "slice must be sector-aligned");
const _: () = assert!(
    SLICE_SIZE % DB_PAGE_SIZE == 0,
    "slice must be a multiple of the JammDB page size"
);
const _: () = assert!(
    SLICE_SIZE == DB_PAGE_SIZE * SLICE_PAGES,
    "SLICE_PAGES must equal SLICE_SIZE / DB_PAGE_SIZE"
);
const _: () = assert!(SLICE_SIZE <= 65536, "32 KiB slice expected in this study");
const _: () = assert!(SLICE_PAGES <= 8, "dirty_mask is a u8");

/// 运行期复核：`db.pagesize()` 必须整除切片。返回实际页大小。
pub fn assert_geometry() -> u64 {
    let db = clone_db();
    let ps = db.pagesize() as usize;
    if ps == 0 || SLICE_SIZE % ps != 0 {
        log::error!(
            "[ce] GEOMETRY MISMATCH: slice={} db_page={} — CE disabled",
            SLICE_SIZE,
            ps
        );
        CE_ENABLED.store(false, Ordering::SeqCst);
        return ps as u64;
    }
    log::warn!(
        "[ce] geometry ok: slice={} db_page={} slice_pages={} subblocks={}",
        SLICE_SIZE,
        ps,
        SLICE_SIZE / ps,
        SLICE_PAGES
    );
    ps as u64
}

// ───────────────────────── 预算与计数器 ─────────────────────────

/// 全局硬上限：8 MiB。
pub const CE_BUDGET_BYTES: usize = 8 * 1024 * 1024;
/// 8 MiB / 32 KiB = 256 个整切片。
pub const CE_MAX_SLICES: usize = CE_BUDGET_BYTES / SLICE_SIZE;

/// 一次 `fsync` 最多允许提交几代（正常最多 2 代：失败重试代 + open 代）。
/// 超限返回 `FsyncIncomplete`，绝不伪装成功。
pub const MAX_FSYNC_ROUNDS: usize = 8;

static CE_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn ce_set_enabled(on: bool) {
    CE_ENABLED.store(on, Ordering::SeqCst);
}
pub fn enabled() -> bool {
    CE_ENABLED.load(Ordering::SeqCst)
}

/// 观察计数器（全部单调递增，符合 M1.6 的"快照求差"口径，不使用清零）。
pub static CE_WRITE_CALLS: AtomicU64 = AtomicU64::new(0);
pub static CE_BUFFERED_WRITES: AtomicU64 = AtomicU64::new(0);
pub static CE_COMMITS: AtomicU64 = AtomicU64::new(0);
pub static CE_MERGED_SLICES: AtomicU64 = AtomicU64::new(0);
pub static CE_COMMIT_FAILURES: AtomicU64 = AtomicU64::new(0);
pub static CE_RETRIES: AtomicU64 = AtomicU64::new(0);
/// 进入 `CommitOutcomeUnknown` 的次数（M2.2.4）。
pub static CE_COMMIT_UNKNOWN: AtomicU64 = AtomicU64::new(0);
/// 因 `CommitOutcomeUnknown` 被拒绝的后续操作次数（越序保护）。
pub static CE_UNKNOWN_BLOCKS: AtomicU64 = AtomicU64::new(0);
/// `fsync` 在轮数上限内没排空目标序号（M2.2.5，返回 `FsyncIncomplete`）。
pub static CE_FSYNC_INCOMPLETE: AtomicU64 = AtomicU64::new(0);
/// M2.2.4 恢复结果计数：确认 NEW / 确认 OLD / 无法判定 / 恢复期屏障次数。
pub static CE_RECOVERED_NEW: AtomicU64 = AtomicU64::new(0);
pub static CE_RECOVERED_OLD: AtomicU64 = AtomicU64::new(0);
pub static CE_RECOVERY_UNKNOWN: AtomicU64 = AtomicU64::new(0);
pub static CE_RECOVERY_FLUSH: AtomicU64 = AtomicU64::new(0);
pub static CE_PRESSURE_FLUSHES: AtomicU64 = AtomicU64::new(0);
pub static CE_BYPASS: AtomicU64 = AtomicU64::new(0);
pub static CE_FLUSHES_SAVED: AtomicU64 = AtomicU64::new(0);
/// 最近一次压力提交的受害者与现场（M2.2.5 观测用，单调覆盖写，仅最后一次有效）。
pub static CE_LAST_PRESSURE_INO: AtomicU64 = AtomicU64::new(0);
pub static CE_LAST_PRESSURE_SLICES: AtomicUsize = AtomicUsize::new(0);
pub static CE_LAST_PRESSURE_DIRTY: AtomicUsize = AtomicUsize::new(0);
/// 叠加层被真正查询并命中的次数（用于证明"读可见性"不是被 VFS 缓存挡住的空测）。
pub static CE_OVERLAY_CALLS: AtomicU64 = AtomicU64::new(0);
/// M2.2 读取分类计数（用户要求：先分桶，不猜具体调用点）。
pub static CE_LOAD_BASE_CALLS: AtomicU64 = AtomicU64::new(0);
pub static CE_LOAD_BASE_HITS: AtomicU64 = AtomicU64::new(0);
pub static CE_LOAD_BASE_BYTES: AtomicU64 = AtomicU64::new(0);
pub static CE_TRUNCATE_CALLS: AtomicU64 = AtomicU64::new(0);
pub static CE_DELETED_SLICES: AtomicU64 = AtomicU64::new(0);
pub static CE_OVERLAY_SUBBLOCKS: AtomicU64 = AtomicU64::new(0);
pub static CE_DIRTY_BYTES: AtomicUsize = AtomicUsize::new(0);
pub static CE_HIGH_WATERMARK: AtomicUsize = AtomicUsize::new(0);
/// 分阶段提交计时，单位为 RISC-V `rdtime` tick。只做观测，不参与裁决。
pub static CE_PHASE_SAMPLES: AtomicU64 = AtomicU64::new(0);
pub static CE_PHASE_LOCK_TICKS: AtomicU64 = AtomicU64::new(0);
pub static CE_PHASE_LOCK_MAX: AtomicU64 = AtomicU64::new(0);
pub static CE_PHASE_BUILD_TICKS: AtomicU64 = AtomicU64::new(0);
pub static CE_PHASE_BUILD_MAX: AtomicU64 = AtomicU64::new(0);
pub static CE_PHASE_COMMIT_TICKS: AtomicU64 = AtomicU64::new(0);
pub static CE_PHASE_COMMIT_MAX: AtomicU64 = AtomicU64::new(0);
/// 单调 epoch 序号：全局递增，用于"最老 epoch 优先提交"（D1）。
static NEXT_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(not(feature = "wp2_no_phase"))]
#[inline]
fn ce_ticks() -> u64 {
    #[cfg(target_arch = "riscv64")]
    {
        let value: usize;
        unsafe {
            core::arch::asm!("rdtime {}", out(reg) value, options(nostack, nomem, preserves_flags));
        }
        value as u64
    }
    #[cfg(not(target_arch = "riscv64"))]
    {
        0
    }
}

#[cfg(not(feature = "wp2_no_phase"))]
#[inline]
fn record_phase(sum: &AtomicU64, max: &AtomicU64, delta: u64) {
    sum.fetch_add(delta, Ordering::SeqCst);
    let mut old = max.load(Ordering::Relaxed);
    while old < delta {
        match max.compare_exchange_weak(old, delta, Ordering::SeqCst, Ordering::Relaxed) {
            Ok(_) => break,
            Err(observed) => old = observed,
        }
    }
}

pub struct CeStats {
    pub enabled: bool,
    pub write_calls: u64,
    pub buffered_writes: u64,
    pub commits: u64,
    pub merged_slices: u64,
    pub commit_failures: u64,
    pub retries: u64,
    pub commit_unknown: u64,
    pub unknown_blocks: u64,
    pub pressure_flushes: u64,
    pub bypass: u64,
    pub flushes_saved: u64,
    pub dirty_bytes: usize,
    pub high_watermark: usize,
    pub live_inodes: usize,
    pub overlay_calls: u64,
    pub overlay_subblocks: u64,
    /// F9-A：撞上"提交在飞"闸门的 fsync 次数（明确失败，不是成功）
    pub fsync_busy: u64,
    /// 提交入口观察到同一 (ino, seq) 被提交两次的次数（必须恒为 0）
    pub double_commit: u64,
    /// F9-B：继承前代脏数据的切片数 / 子块数
    pub inherit_slices: u64,
    pub inherit_subblocks: u64,
    /// F9-C：提交尝试次数（与 commits 配对）
    pub commit_attempts: u64,
    /// F1：句柄代际过期被拒的提交次数
    pub commit_stale: u64,
    /// F9-A 的克隆开销观测：次数 / 累计字节 / 单 inode 槽位峰值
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

pub fn stats() -> CeStats {
    let live = SLICES.lock().len();
    CeStats {
        enabled: enabled(),
        write_calls: CE_WRITE_CALLS.load(Ordering::SeqCst),
        buffered_writes: CE_BUFFERED_WRITES.load(Ordering::SeqCst),
        commits: CE_COMMITS.load(Ordering::SeqCst),
        merged_slices: CE_MERGED_SLICES.load(Ordering::SeqCst),
        commit_failures: CE_COMMIT_FAILURES.load(Ordering::SeqCst),
        retries: CE_RETRIES.load(Ordering::SeqCst),
        commit_unknown: CE_COMMIT_UNKNOWN.load(Ordering::SeqCst),
        unknown_blocks: CE_UNKNOWN_BLOCKS.load(Ordering::SeqCst),
        pressure_flushes: CE_PRESSURE_FLUSHES.load(Ordering::SeqCst),
        bypass: CE_BYPASS.load(Ordering::SeqCst),
        flushes_saved: CE_FLUSHES_SAVED.load(Ordering::SeqCst),
        dirty_bytes: CE_DIRTY_BYTES.load(Ordering::SeqCst),
        high_watermark: CE_HIGH_WATERMARK.load(Ordering::SeqCst),
        live_inodes: live,
        overlay_calls: CE_OVERLAY_CALLS.load(Ordering::SeqCst),
        overlay_subblocks: CE_OVERLAY_SUBBLOCKS.load(Ordering::SeqCst),
        fsync_busy: CE_FSYNC_BUSY.load(Ordering::SeqCst),
        double_commit: CE_EPOCH_DOUBLE_COMMIT.load(Ordering::SeqCst),
        inherit_slices: CE_INHERIT_SLICES.load(Ordering::SeqCst),
        inherit_subblocks: CE_INHERIT_SUBBLOCKS.load(Ordering::SeqCst),
        commit_attempts: CE_COMMIT_ATTEMPTS.load(Ordering::SeqCst),
        commit_stale: CE_COMMIT_STALE.load(Ordering::SeqCst),
        commit_clones: CE_COMMIT_CLONES.load(Ordering::SeqCst),
        commit_clone_bytes: CE_COMMIT_CLONE_BYTES.load(Ordering::SeqCst),
        max_epochs_per_inode: CE_MAX_EPOCHS_PER_INODE.load(Ordering::SeqCst),
        phase_samples: CE_PHASE_SAMPLES.load(Ordering::SeqCst),
        phase_lock_ticks: CE_PHASE_LOCK_TICKS.load(Ordering::SeqCst),
        phase_lock_max: CE_PHASE_LOCK_MAX.load(Ordering::SeqCst),
        phase_build_ticks: CE_PHASE_BUILD_TICKS.load(Ordering::SeqCst),
        phase_build_max: CE_PHASE_BUILD_MAX.load(Ordering::SeqCst),
        phase_commit_ticks: CE_PHASE_COMMIT_TICKS.load(Ordering::SeqCst),
        phase_commit_max: CE_PHASE_COMMIT_MAX.load(Ordering::SeqCst),
    }
}

/// 供 kernel / adapter 打印（`research` 里的统计口径）。
pub fn ce_stats_dump(tag: &str) {
    dump_stats(tag)
}

pub fn dump_stats(tag: &str) {
    let s = stats();
    log::warn!(
        "[ce] {} enabled={} write_calls={} buffered={} commits={} merged_slices={} \
         commit_fail={} retries={} unknown={} blocked={} pressure={} bypass={} flushes_saved={} \
         dirty_bytes={} hwm={} live_inodes={} overlay_calls={} overlay_subblocks={}          fsync_busy={} double_commit={} inherit_slices={} inherit_subblocks={}          attempts={} stale={} commit_clones={} clone_bytes={} max_epochs={} budget={} max_slices={}",
        tag,
        s.enabled,
        s.write_calls,
        s.buffered_writes,
        s.commits,
        s.merged_slices,
        s.commit_failures,
        s.retries,
        s.commit_unknown,
        s.unknown_blocks,
        s.pressure_flushes,
        s.bypass,
        s.flushes_saved,
        s.dirty_bytes,
        s.high_watermark,
        s.live_inodes,
        s.overlay_calls,
        s.overlay_subblocks,
        s.fsync_busy,
        s.double_commit,
        s.inherit_slices,
        s.inherit_subblocks,
        s.commit_attempts,
        s.commit_stale,
        s.commit_clones,
        s.commit_clone_bytes,
        s.max_epochs_per_inode,
        CE_BUDGET_BYTES,
        CE_MAX_SLICES
    );
    log::warn!(
        "[ce-phase] {} samples={} lock_ticks={} lock_max={} build_ticks={} build_max={} commit_ticks={} commit_max={}",
        tag,
        s.phase_samples,
        s.phase_lock_ticks,
        s.phase_lock_max,
        s.phase_build_ticks,
        s.phase_build_max,
        s.phase_commit_ticks,
        s.phase_commit_max,
    );
}

// ───────────────────────── 数据结构 ─────────────────────────

/// `size` 的待提交状态（C3）。`max()` 只对 `Extended` 成立。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PendingSize {
    Unchanged,
    Extended(u64),
    /// M2.2 才实现；M2.1 遇到截断走"先提交再交给 truncate"的保守路径。
    Truncated(u64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EpochState {
    Open,
    Committing,
    /// 提交失败且**确定**磁盘还是旧状态（PRE / meta 未写出）→ 可原地重试。
    FailedRetryable,
    /// 提交失败但**无法判定**磁盘状态（meta 已写出但无 COMMIT 屏障，或 COMMIT 屏障失败）。
    /// 进入后该 inode 的后续写入/提交一律被拒，必须先做恢复判定（M2.2.4）。
    CommitOutcomeUnknown,
}

/// 一个 32 KiB 切片的脏缓冲。`mask` 的第 i 位 = 第 i 个 4 KiB 子块被写过。
#[derive(Clone)]
pub struct DirtySlice {
    pub buf: Vec<u8>,
    pub mask: u8,
}

impl DirtySlice {
    /// 用**磁盘上的现有内容**初始化（冷部分切片必须走这条，否则未覆盖的字节会被写成 0）。
    fn from_base(base: Vec<u8>) -> Self {
        Self { buf: base, mask: 0 }
    }
    fn fully_dirty(&self) -> bool {
        self.mask == subblock_all_mask()
    }

    /// 把**更老一代**的脏子块补进来（F9 的合并原语）。
    ///
    /// 调用者必须先证明顺序：`older` 在逻辑写入顺序上早于 `self`。
    /// 规则：只填"本代不脏、对方脏"的子块；两边都脏的保留本代（后写赢）；
    /// `mask` 只增不减，绝不清掉本代任何脏位。
    fn absorb_older(&mut self, older: &DirtySlice) {
        let missing = older.mask & !self.mask & subblock_all_mask();
        let mut bits = missing;
        while bits != 0 {
            let sb = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let start = sb * DB_PAGE_SIZE;
            self.buf[start..start + DB_PAGE_SIZE]
                .copy_from_slice(&older.buf[start..start + DB_PAGE_SIZE]);
        }
        self.mask |= missing;
    }
}

/// 8 个 4 KiB 子块，全脏 = 0xFF（若 SLICE_PAGES < 8，只取低 `SLICE_PAGES` 位）。
fn subblock_all_mask() -> u8 {
    if SLICE_PAGES >= 8 {
        0xFF
    } else {
        ((1u16 << SLICE_PAGES) - 1) as u8
    }
}

#[derive(Clone)]
pub struct Epoch {
    /// 提交前的一代 tx_id。恢复判定用它区分"新 meta 没落盘"（OLD）与"新 meta 落盘"（NEW）。
    pub base_tx: u64,
    pub seq: u64,
    pub ino: u64,
    pub state: EpochState,
    pub slices: BTreeMap<u32, DirtySlice>,
    /// 截断时需要**删除**的切片号（其内容在磁盘上已完全超出 EOF）。
    pub deleted: BTreeSet<u32>,
    pub pending: PendingSize,
}

impl Epoch {
    fn new(ino: u64, seq: u64) -> Self {
        Self {
            base_tx: 0,
            seq,
            ino,
            state: EpochState::Open,
            slices: BTreeMap::new(),
            deleted: BTreeSet::new(),
            pending: PendingSize::Unchanged,
        }
    }
    fn bytes(&self) -> usize {
        self.slices.len() * SLICE_SIZE
    }

    /// 把更老的一代并入本代（本代更新）。**调用前必须证明 `older.seq < self.seq`。**
    ///
    /// 返回被释放的字节数：只算"两边都有同一片、两份 buffer 合成一份"的那些；
    /// 本代没有、对方有的切片是**移动**，不新增也不释放。
    fn absorb_older(&mut self, older: Epoch) -> usize {
        debug_assert!(older.seq < self.seq, "absorb_older: older must be older");
        let mut released = 0usize;
        for (si, ods) in older.slices.into_iter() {
            match self.slices.get_mut(&si) {
                Some(ds) => {
                    ds.absorb_older(&ods);
                    released += SLICE_SIZE;
                }
                None => {
                    self.slices.insert(si, ods); // 移动，不 clone
                }
            }
        }
        // deleted 必须按顺序合并：更老代标记"已删除"的切片，若本代又写过，必须保留本代数据。
        for si in older.deleted.into_iter() {
            if !self.slices.contains_key(&si) {
                self.deleted.insert(si);
            }
        }
        let written: Vec<u32> = self.slices.keys().copied().collect();
        for si in written {
            self.deleted.remove(&si);
        }
        self.pending = merge_pending(self.pending, older.pending);
        // 只用于排序/追踪：合并后这一代仍包含"最老的未持久化写"。
        // **不是**新的提交序号，也不能代替 tx_id。
        self.seq = core::cmp::min(self.seq, older.seq);
        released
    }
}

fn pending_size(p: PendingSize) -> u64 {
    match p {
        PendingSize::Unchanged => 0,
        PendingSize::Extended(n) | PendingSize::Truncated(n) => n,
    }
}

/// 按"更老 + 更新"的顺序归并尺寸状态。
///
/// 截断是权威值（M2.2.3 的教训）：只要任一方发生过截断，结果仍是截断，
/// 长度取较新的大小；否则取两者较大值。
fn merge_pending(newer: PendingSize, older: PendingSize) -> PendingSize {
    let truncated = matches!(newer, PendingSize::Truncated(_))
        || matches!(older, PendingSize::Truncated(_));
    let size = core::cmp::max(pending_size(newer), pending_size(older));
    match (truncated, size) {
        (_, 0) => PendingSize::Unchanged,
        (true, n) => PendingSize::Truncated(n),
        (false, n) => PendingSize::Extended(n),
    }
}

/// 每个 inode 的世代栈。最多一个 `inflight`（Committing / FailedRetryable）+ 一个 `open`。
pub struct InodeState {
    pub durable_seq: u64,
    /// 已失败、等待处理的一代：`FailedRetryable` 或 `CommitOutcomeUnknown`。
    pub inflight: Option<Epoch>,
    /// M2.2.5 F9-A：正在提交的一代。**有槽位**，因此提交期间它仍然可见、可查询，
    /// 不再出现 `take()` 之后"整代从状态表里消失"的窗口。
    pub committing: Option<Epoch>,
    /// 当前接收写入的一代（最新）。
    pub open: Option<Epoch>,
    /// F9-C：提交在飞期间收到的、尚未被任何一次提交覆盖的 fsync 目标。
    /// `0` = 无。**只在状态锁内读写**，且不参与 durable 判定。
    pub deferred_target: u64,
}

impl InodeState {
    fn new() -> Self {
        Self {
            durable_seq: 0,
            inflight: None,
            committing: None,
            open: None,
            deferred_target: 0,
        }
    }
    fn bytes(&self) -> usize {
        self.inflight.as_ref().map(|e| e.bytes()).unwrap_or(0)
            + self.committing.as_ref().map(|e| e.bytes()).unwrap_or(0)
            + self.open.as_ref().map(|e| e.bytes()).unwrap_or(0)
    }
    /// 该 inode 是否被"提交结果不确定"冻结。**按 inode 判定，不按槽位判定**：
    /// Unknown 无论落在哪个槽位，都会关掉这个 inode 的所有提交入口。
    fn frozen(&self) -> bool {
        [self.inflight.as_ref(), self.committing.as_ref(), self.open.as_ref()]
            .into_iter()
            .flatten()
            .any(|e| e.state == EpochState::CommitOutcomeUnknown)
    }
}

static SLICES: Mutex<BTreeMap<u64, InodeState>> = Mutex::new(BTreeMap::new());
/// 串行化"提交"这一步。注意：这**不是**跨 inode 合并（D3 禁止），只是防止两个 inode
/// 同时进入 `db.tx(true)`。锁定区间内只有一次 `commit()`。
static COMMIT_LOCK: Mutex<()> = Mutex::new(());

// ── M2.2.5 F9-A：确定性交错钩子（L1） ──
//
// 两个点都**不持任何锁**（`SLICES` 已释放、`COMMIT_LOCK` 尚未取），所以在钩子里重入
// `ce_write` / `ce_fsync` 是安全的；否则测到的是人为死锁，不是状态机语义。
pub const HOOK_BEFORE_TX: u8 = 0;
pub const HOOK_AFTER_TX: u8 = 1;
/// F1：句柄已捕获（含代际）、`COMMIT_LOCK` **尚未**取得。
/// 在这里让恢复换句柄发生，就能确定性地制造"旧句柄继续提交"的窗口。
pub const HOOK_COMMIT_HANDLE: u8 = 2;
/// F2：恢复已取得 `COMMIT_LOCK`、**尚未**开始探测。
pub const HOOK_RECOVERY_BEFORE: u8 = 3;
/// F2：探测已经**直接读过设备**（page0/page1），仍持有 `COMMIT_LOCK`。
/// 这个点证明"锁覆盖的是实际设备直读"，不是只覆盖 `reopen_dbfs`。
pub const HOOK_RECOVERY_PROBE: u8 = 4;
/// F2：句柄已替换、代际已递增，仍持有 `COMMIT_LOCK`（裁决之前）。
pub const HOOK_RECOVERY_AFTER_REPLACE: u8 = 5;
pub const HOOK_GROUP_LOCKED: u8 = 6;
pub const HOOK_GROUP_DURABLE: u8 = 7;

/// 供 `reopen_dbfs` 在"替换句柄 + 递增代际"期间持有同一把提交锁。
/// 锁序固定为 `COMMIT_LOCK → DB`：提交路径先用 `clone_db_gen` 取完句柄就放掉 DB 锁，
/// 不会在持 DB 锁时等 `COMMIT_LOCK`。
pub fn lock_commit() -> spin::MutexGuard<'static, ()> {
    COMMIT_LOCK.lock()
}

/// 当前是否有执行流持有 `COMMIT_LOCK`（供恢复期钩子判定"提交闸门确实关着"）。
///
/// 用 `try_lock` 判定：拿到说明没人持有，立刻释放。单 hart 上这是唯一可行的探测方式
/// ——真去 `lock()` 会在同一 hart 上把自己锁死。
pub fn commit_lock_held() -> bool {
    match COMMIT_LOCK.try_lock() {
        Some(g) => {
            drop(g);
            false
        }
        None => true,
    }
}

/// 供 adapter 在恢复流程里触发 F2 的三个观察点。
pub fn fire_hook_ext(point: u8, ino: u64, seq: u64) {
    fire_hook(point, ino, seq)
}

static HOOK: Mutex<Option<fn(u8, u64, u64)>> = Mutex::new(None);

/// 安装/卸载交错钩子（`None` = 卸载）。参数：`(point, ino, seq)`。
pub fn set_hook(f: Option<fn(u8, u64, u64)>) {
    *HOOK.lock() = f;
}

fn fire_hook(point: u8, ino: u64, seq: u64) {
    let f = { *HOOK.lock() };
    if let Some(f) = f {
        f(point, ino, seq);
    }
}

/// 该 inode 是否有提交在飞（F9-C 的入口闸门用）。
fn in_commit_in_flight(ino: u64) -> bool {
    SLICES
        .lock()
        .get(&ino)
        .map(|st| st.committing.is_some())
        .unwrap_or(false)
}

pub static CE_FSYNC_BUSY: AtomicU64 = AtomicU64::new(0);
/// F9-C：提交尝试次数（与 `CE_COMMITS` 配对，用于区分"尝试 1 次成功"与"反复重试"）。
pub static CE_COMMIT_ATTEMPTS: AtomicU64 = AtomicU64::new(0);
/// F9-B：发生"前代继承"的切片数 / 被继承的子块数（正常无并发时应为 0）
pub static CE_COMMIT_CLONES: AtomicU64 = AtomicU64::new(0);
pub static CE_COMMIT_CLONE_BYTES: AtomicU64 = AtomicU64::new(0);
/// 单 inode 同时存在的非空槽位数峰值（1..=3）。
pub static CE_MAX_EPOCHS_PER_INODE: AtomicUsize = AtomicUsize::new(0);
pub static CE_INHERIT_SLICES: AtomicU64 = AtomicU64::new(0);
pub static CE_INHERIT_SUBBLOCKS: AtomicU64 = AtomicU64::new(0);
/// 同一 (ino, seq) 被提交两次的次数（F9-C 的红线，正常必须恒为 0）。
pub static CE_EPOCH_DOUBLE_COMMIT: AtomicU64 = AtomicU64::new(0);
/// F1：提交入口因句柄代际过期而被拒的次数（**未开始事务、未写设备**）。
pub static CE_COMMIT_STALE: AtomicU64 = AtomicU64::new(0);
/// F2：恢复持有 `COMMIT_LOCK` 期间，其他 inode 的非阻塞提交尝试被拒的次数。
pub static CE_RECOVERY_BLOCKED: AtomicU64 = AtomicU64::new(0);

/// 读取某 inode 当前的 `deferred_target`（观测用；0 = 无）。
pub fn ino_deferred(ino: u64) -> u64 {
    SLICES.lock().get(&ino).map(|st| st.deferred_target).unwrap_or(0)
}

/// 记录"单 inode 同时存在几个非空槽位"的峰值（观测 clone/缓冲开销用）。
fn note_epoch_slots(st: &InodeState) {
    let n = [
        st.inflight.is_some(),
        st.committing.is_some(),
        st.open.is_some(),
    ]
    .into_iter()
    .filter(|b| *b)
    .count();
    let prev = CE_MAX_EPOCHS_PER_INODE.load(Ordering::SeqCst);
    if n > prev {
        CE_MAX_EPOCHS_PER_INODE.store(n, Ordering::SeqCst);
    }
}

fn note_bytes(delta: isize) {
    let cur = if delta >= 0 {
        CE_DIRTY_BYTES.fetch_add(delta as usize, Ordering::SeqCst) + delta as usize
    } else {
        CE_DIRTY_BYTES.fetch_sub((-delta) as usize, Ordering::SeqCst) - (-delta) as usize
    };
    let hwm = CE_HIGH_WATERMARK.load(Ordering::SeqCst);
    if cur > hwm {
        CE_HIGH_WATERMARK.store(cur, Ordering::SeqCst);
    }
}

/// 读一个切片的**磁盘基线内容**（M2.2.2 `load_base`）。
///
/// 冷部分切片只能在这个基线上做覆盖写；直接拿零缓冲当整片写回，会把没覆盖的字节清零。
/// 这里只计数，不猜测上层调用来源（用户要求：先分桶，不做调用点归因）。
pub fn load_base(ino: u64, si: u32) -> Vec<u8> {
    CE_LOAD_BASE_CALLS.fetch_add(1, Ordering::SeqCst);
    let mut v = vec![0u8; SLICE_SIZE];
    let db = clone_db();
    if let Ok(tx) = db.tx(false) {
        if let Ok(bucket) = tx.get_bucket(ino.to_be_bytes()) {
            if let Some(kv) = bucket.get_kv(generate_data_key_with_number(si)) {
                let val = kv.value();
                let l = core::cmp::min(val.len(), SLICE_SIZE);
                v[..l].copy_from_slice(&val[..l]);
                CE_LOAD_BASE_HITS.fetch_add(1, Ordering::SeqCst);
                CE_LOAD_BASE_BYTES.fetch_add(l as u64, Ordering::SeqCst);
            }
        }
    }
    v
}

/// 从磁盘读 inode 的已持久化长度。
fn db_size(ino: u64) -> u64 {
    let db = clone_db();
    if let Ok(tx) = db.tx(false) {
        if let Ok(bucket) = tx.get_bucket(ino.to_be_bytes()) {
            if let Some(kv) = bucket.get_kv("size") {
                return usize::from_be_bytes(kv.value().try_into().unwrap()) as u64;
            }
        }
    }
    0
}

/// 对外可见的文件长度：`Truncated` 直接生效，`Extended` 取 max（C3）。
pub fn effective_size(ino: u64, db_size: u64) -> u64 {
    let table = SLICES.lock();
    let st = match table.get(&ino) {
        Some(s) => s,
        None => return db_size,
    };
    let mut size = db_size;
    for e in [st.inflight.as_ref(), st.committing.as_ref(), st.open.as_ref()]
        .into_iter()
        .flatten()
    {
        match e.pending {
            PendingSize::Truncated(n) => size = n,
            PendingSize::Extended(v) => size = core::cmp::max(size, v),
            PendingSize::Unchanged => {}
        }
    }
    size
}

// ───────────────────────── 写路径 ─────────────────────────

/// CE 写入口。**永不因缓存问题失败**：预算不足时先压力提交，仍不行则退化直写（`ce_bypass++`）。
pub fn ce_write(ino: u64, buf: &[u8], offset: u64) -> DbfsResult<usize> {
    let writer = crate::write_gate::enter()?;
    ce_write_admitted(ino, buf, offset, &writer)
}

pub(crate) fn ce_write_admitted(ino: u64, buf: &[u8], offset: u64, writer: &crate::write_gate::Writer) -> DbfsResult<usize> {
    CE_WRITE_CALLS.fetch_add(1, Ordering::SeqCst);
    if buf.is_empty() {
        return Ok(0);
    }
    // M2.2.4：上一代提交结果不确定时，新写入不得落到缓存里"越过"它。
    if frozen_by_unknown(ino) {
        CE_UNKNOWN_BLOCKS.fetch_add(1, Ordering::SeqCst);
        return Err(DbfsError::CommitOutcomeUnknown);
    }
    // 1) 尝试缓冲
    if try_buffer(ino, buf, offset)? {
        CE_BUFFERED_WRITES.fetch_add(1, Ordering::SeqCst);
        return Ok(buf.len());
    }
    // 2) 预算不足：提交全局最老可提交 epoch（D1），再试一次
    if flush_oldest_admitted(writer).is_ok() && try_buffer(ino, buf, offset)? {
        CE_BUFFERED_WRITES.fetch_add(1, Ordering::SeqCst);
        return Ok(buf.len());
    }
    // 3) 退化直写。硬约束：**只要该 inode 还有未提交的旧 epoch，就不允许直写**——
    //    否则旧 epoch 之后提交会用旧切片内容覆盖掉这条新写入（越序提交）。
    //    先把旧 epoch 提交掉；提交失败就返回错误，宁可 write 失败也不静默丢数据。
    if is_dirty(ino) {
        ce_fsync_admitted(ino, false, writer)?;
    }
    CE_BYPASS.fetch_add(1, Ordering::SeqCst);
    log::warn!("[ce] BYPASS ino={} off={} len={}", ino, offset, buf.len());
    crate::file::dbfs_write_direct_admitted(ino as usize, buf, offset, writer)
}

/// 返回 `Ok(false)` 表示预算不足（未写入），`Ok(true)` 表示已写入缓存。
fn try_buffer(ino: u64, buf: &[u8], offset: u64) -> DbfsResult<bool> {
    // 先算需要新增的切片数，避免拿到锁之后才发现超预算而回滚。
    let first = (offset / SLICE_SIZE as u64) as u32;
    let last = ((offset + buf.len() as u64 - 1) / SLICE_SIZE as u64) as u32;

    struct Inherit {
        mask: u8,
        buf: Vec<u8>,
    }

    // ── 阶段 1（持 SLICES 锁）：决定新建哪些切片，并**原子地**抓 committing 快照 ──
    //    F9-B 要求 mask 与 32 KiB 数据在**同一个临界区**里复制，不能分两次取。
    let mut inherited: BTreeMap<u32, Inherit> = BTreeMap::new();
    let mut need: Vec<u32> = Vec::new();
    let open_seq: u64;
    // F11：本次要新建的切片里，哪些正被"截断到 EOF 之外"标记为删除。
    // 这些切片在磁盘上的旧内容**逻辑上已经不存在**（文件被截短过），
    // 因此基线必须是零，而不是 `load_base` 读回来的旧字节。
    let mut snap_deleted: BTreeSet<u32> = BTreeSet::new();
    // 同一时刻的尺寸状态：回锁插入前用它判断"期间是否又发生了截断/扩展"。
    let mut snap_pending = PendingSize::Unchanged;
    {
        let mut table = SLICES.lock();
        let st = table.entry(ino).or_insert_with(InodeState::new);
        // 双保险：Unknown 是 inode 级冻结（`ce_write` 已查过一次）。
        if st.frozen() {
            return Err(DbfsError::CommitOutcomeUnknown);
        }
        let need_new_epoch = st.open.is_none();
        let new_slices = count_new_slices(st.open.as_ref(), first, last);
        if need_new_epoch && CE_DIRTY_BYTES.load(Ordering::SeqCst) + SLICE_SIZE > CE_BUDGET_BYTES {
            return Ok(false);
        }
        if new_slices > 0
            && CE_DIRTY_BYTES.load(Ordering::SeqCst) + new_slices * SLICE_SIZE > CE_BUDGET_BYTES
        {
            return Ok(false);
        }
        if st.open.is_none() {
            let seq = NEXT_SEQ.fetch_add(1, Ordering::SeqCst);
            let mut e = Epoch::new(ino, seq);
            // 继承前代的截断语义：deleted 按写序归并，发生过截断则长度成权威值。
            if let Some(c) = st.committing.as_ref() {
                e.deleted = c.deleted.clone();
                if let PendingSize::Truncated(t) = c.pending {
                    e.pending = PendingSize::Truncated(t);
                }
            }
            st.open = Some(e);
        }
        let epoch = st.open.as_ref().unwrap();
        open_seq = epoch.seq;
        snap_pending = epoch.pending;
        for si in first..=last {
            if !epoch.slices.contains_key(&si) {
                need.push(si);
                if epoch.deleted.contains(&si) {
                    snap_deleted.insert(si);
                }
            }
        }
        if let Some(c) = st.committing.as_ref() {
            for si in need.iter() {
                if let Some(ds) = c.slices.get(si) {
                    if ds.mask != 0 {
                        inherited.insert(
                            *si,
                            Inherit {
                                mask: ds.mask,
                                buf: ds.buf.clone(),
                            },
                        );
                    }
                }
            }
        }
        // 这里正是"提交中 + 后代"两个槽位并存的时刻，记一次峰值。
        note_epoch_slots(st);
    }

    // ── 阶段 2（不持锁）：读磁盘基线（F4：绝不在 SLICES 锁内做 DB 读），
    //    再按"磁盘 → committing 脏子块"叠加，得到本代自己的基线。
    let mut staged: BTreeMap<u32, DirtySlice> = BTreeMap::new();
    for si in need.iter() {
        // F11：被截断标记为删除的切片，逻辑内容就是零。**不能**读磁盘旧字节当基线，
        // 否则 EOF 之后会复活已丢弃的数据（截断后再写会看到旧尾巴）。
        let deleted_slice = snap_deleted.contains(si);
        let mut base = if deleted_slice {
            log::warn!(
                "[ce] ZERO-BASE ino={} si={} (slice deleted by truncate; disk bytes are logically gone)",
                ino,
                *si
            );
            vec![0u8; SLICE_SIZE]
        } else {
            load_base(ino, *si)
        };
        let mut mask = 0u8;
        // 前代脏子块只在"本切片没被截断删掉"时才有意义：截断发生在更晚的逻辑时刻。
        if let Some(inh) = inherited.get(si).filter(|_| !deleted_slice) {
            let mut bits = inh.mask & subblock_all_mask();
            while bits != 0 {
                let sb = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let s = sb * DB_PAGE_SIZE;
                base[s..s + DB_PAGE_SIZE].copy_from_slice(&inh.buf[s..s + DB_PAGE_SIZE]);
                mask |= 1u8 << sb;
            }
            CE_INHERIT_SLICES.fetch_add(1, Ordering::SeqCst);
            CE_INHERIT_SUBBLOCKS.fetch_add(mask.count_ones() as u64, Ordering::SeqCst);
        }
        staged.insert(
            *si,
            DirtySlice {
                buf: base,
                mask,
            },
        );
    }

    // ── 阶段 3（回锁）：**重新校验** inode / 冻结 / open 序号，再插入并写本次数据 ──
    //    锁外期间前代可能提交完成并把 `open` 换掉，绝不能拿旧假设硬插。
    let mut table = SLICES.lock();
    let st = match table.get_mut(&ino) {
        Some(s) => s,
        None => return Ok(false),
    };
    if st.frozen() {
        return Err(DbfsError::CommitOutcomeUnknown);
    }
    let open_matches = st.open.as_ref().map(|e| e.seq == open_seq).unwrap_or(false);
    if !open_matches {
        log::warn!(
            "[ce] BUFFER RETRY ino={} (open changed while loading base) -> bypass",
            ino
        );
        return Ok(false);
    }
    // F11：锁外读盘期间若又发生了截断/扩展，手里的基线（尤其是"该片已被截断删除、
    // 必须用零基线"这个判断）就过期了。此时宁可退回压力提交/直写，也不拿旧假设硬插。
    {
        let e = st.open.as_ref().unwrap();
        if e.pending != snap_pending {
            log::warn!(
                "[ce] BUFFER RETRY ino={} (pending changed while loading base) -> bypass",
                ino
            );
            return Ok(false);
        }
        for si in need.iter() {
            if e.deleted.contains(si) != snap_deleted.contains(si) {
                log::warn!(
                    "[ce] BUFFER RETRY ino={} si={} (deleted set changed while loading base) -> bypass",
                    ino,
                    *si
                );
                return Ok(false);
            }
        }
    }
    let fresh = staged
        .keys()
        .filter(|si| !st.open.as_ref().unwrap().slices.contains_key(si))
        .count();
    if fresh > 0 && CE_DIRTY_BYTES.load(Ordering::SeqCst) + fresh * SLICE_SIZE > CE_BUDGET_BYTES {
        return Ok(false);
    }
    let epoch = st.open.as_mut().unwrap();
    for (si, ds) in staged.into_iter() {
        match epoch.slices.get_mut(&si) {
            Some(existing) => {
                // 期间有并发写者建好了这一片：只补"它没写、前代写过"的子块，不覆盖它的字节。
                if ds.mask != 0 {
                    existing.absorb_older(&ds);
                }
            }
            None => {
                note_bytes(SLICE_SIZE as isize);
                epoch.slices.insert(si, ds);
            }
        }
    }

    // 逐切片、逐子块拷贝进缓存（C1 的写入端）
    let mut written = 0usize;
    while written < buf.len() {
        let cur = offset + written as u64;
        let si = (cur / SLICE_SIZE as u64) as u32;
        let slice_off = (cur % SLICE_SIZE as u64) as usize;
        let n = core::cmp::min(buf.len() - written, SLICE_SIZE - slice_off);

        let ds = epoch.slices.get_mut(&si).unwrap();
        ds.buf[slice_off..slice_off + n].copy_from_slice(&buf[written..written + n]);
        // 标记覆盖到的 4 KiB 子块
        let sb_first = slice_off / DB_PAGE_SIZE;
        let sb_last = (slice_off + n - 1) / DB_PAGE_SIZE;
        for sb in sb_first..=sb_last {
            ds.mask |= 1u8 << sb;
        }
        written += n;
    }

    // ── F11 修复点：撤销截断留下的删除标记 ──
    // 走到这里，这些切片已经是本代**真正拥有**的脏切片：缓冲在本代里，本次数据也拷贝完了。
    // 只有此时才能从 `deleted` 里移除；早于这一步（仅准备写入、预算未过、最终回退直写）
    // 撤销标记会让"删除标记没了、新数据也没进本代"，那才是真丢数据。
    for si in first..=last {
        if epoch.deleted.remove(&si) {
            let m = epoch.slices.get(&si).map(|d| d.mask).unwrap_or(0);
            log::warn!(
                "[ce] DELETED REVOKED ino={} si={} mask=0x{:02x} (rewritten in truncated slice)",
                ino,
                si,
                m
            );
        }
    }

    // F9-B 观测：只有真的继承了前代才打（正常路径不产生噪声）
    for (si, ds) in epoch.slices.iter() {
        if let Some(inh) = inherited.get(si) {
            let inh_mask = inh.mask & subblock_all_mask();
            let user_mask = ds.mask & !inh_mask;
            log::warn!(
                "[ce] INHERIT ino={} si={} base_source=disk+committing inherited_mask=0x{:02x} current_mask=0x{:02x} final_mask=0x{:02x}",
                ino,
                si,
                inh_mask,
                user_mask,
                ds.mask
            );
        }
    }

    // 更新 PendingSize：只在"扩展"时抬升（C3）
    let end = offset + buf.len() as u64;
    epoch.pending = match epoch.pending {
        PendingSize::Truncated(t) => PendingSize::Truncated(core::cmp::max(t, end)),
        PendingSize::Extended(e) => PendingSize::Extended(core::cmp::max(e, end)),
        PendingSize::Unchanged => PendingSize::Extended(end),
    };
    Ok(true)
}

fn count_new_slices(open: Option<&Epoch>, first: u32, last: u32) -> usize {
    match open {
        None => (last - first + 1) as usize,
        Some(e) => (first..=last).filter(|i| !e.slices.contains_key(i)).count(),
    }
}

// ───────────────────────── 提交 ─────────────────────────

/// 把一代脏数据写进一个 JammDB 事务并提交。**调用方必须已把该 epoch 从表里摘出。**
///
/// F1：句柄与代际**成对**取出，进 `COMMIT_LOCK` 后立刻校验。
/// 校验通过到 `tx.commit()` 之间恢复流程拿不到 `COMMIT_LOCK`，旧句柄不可能在这段里混进来。
fn commit_epoch(
    epoch: &Epoch,
    nonblocking: bool,
) -> core::result::Result<(), (DbfsError, u64)> {
    commit_epochs(core::slice::from_ref(epoch), nonblocking, None).map(|_| ())
}

/// Publish the supplied frozen inode epochs in one JammDB transaction.
fn commit_epochs(
    epochs: &[Epoch],
    nonblocking: bool,
    ticket: Option<u64>,
) -> core::result::Result<u64, (DbfsError, u64)> {
    let phase_start = ce_ticks();
    let (db, handle_gen) = clone_db_gen();
    // 锁外钩子：句柄已是"某个代际的句柄"，此时还没有 COMMIT_LOCK。
    // 在这里让恢复换句柄发生，就是"旧句柄被调用者持有并继续提交"的真实窗口。
    for epoch in epochs {
        fire_hook(HOOK_COMMIT_HANDLE, epoch.ino, epoch.seq);
    }
    // F2：恢复全程持有这把锁；非阻塞模式下拿不到就明确失败，**不建立事务、不写设备**。
    let _guard = if nonblocking {
        match COMMIT_LOCK.try_lock() {
            Some(g) => g,
            None => {
                CE_RECOVERY_BLOCKED.fetch_add(1, Ordering::SeqCst);
                log::error!(
                    "[ce] RECOVERY HOLDS COMMIT_LOCK ino={} seq={} -> reject before tx (no write)",
                    epochs[0].ino,
                    epochs[0].seq
                );
                return Err((DbfsError::FsyncBusy, db.tx_id()));
            }
        }
    } else {
        COMMIT_LOCK.lock()
    };
    // F1 代际校验：必须在真正开始事务之前，且必须在锁内。
    let cur_gen = db_generation();
    if handle_gen != cur_gen {
        CE_COMMIT_STALE.fetch_add(1, Ordering::SeqCst);
        log::error!(
            "[ce] STALE HANDLE ino={} seq={} handle_gen={} current_gen={} -> reject before tx",
            epochs[0].ino,
            epochs[0].seq,
            handle_gen,
            cur_gen
        );
        // 只读 `tx_id`（不建事务、不写设备），供失败分类记录基线。
        return Err((DbfsError::StaleDbHandle, db.tx_id()));
    }
    let phase_build_start = ce_ticks();
    record_phase(
        &CE_PHASE_LOCK_TICKS,
        &CE_PHASE_LOCK_MAX,
        phase_build_start.saturating_sub(phase_start),
    );
    // 本代提交前的持久化事务编号：失败恢复时用它与磁盘上被选中的 meta 比较。
    let base_tx = db.tx_id();
    if ticket.is_some() { fire_hook(HOOK_GROUP_LOCKED, epochs[0].ino, epochs[0].seq); }
    let tx = db.tx(true).map_err(|e| (DbfsError::from(e), base_tx))?;
    for epoch in epochs {
    let bucket = tx
        .get_bucket(epoch.ino.to_be_bytes())
        .map_err(|e| (DbfsError::from(e), base_tx))?;
    for (idx, ds) in epoch.slices.iter() {
        let key = generate_data_key_with_number(*idx);
        bucket
            .put(key, ds.buf.as_slice())
            .map_err(|e| (DbfsError::from(e), base_tx))?;
    }
    // 截断：整片位于 EOF 之外的切片直接**删键**（读路径对缺失键返回零，等价于零填充，
    // 而且真正释放了空间；写零会继续占用磁盘，账目会与 truncate 语义脱节）。
    // 不变量（F11）：一个切片不能同时是"本代脏数据"和"待删除"。
    // 同时成立时下面的顺序是"先 put 再 delete"——逻辑长度在、数据却没了，
    // 正是 F11 在设备上留下的形态。这里只报错不改行为：改行为会掩盖上层的缺陷。
    for si in epoch.deleted.iter() {
        if epoch.slices.contains_key(si) {
            log::error!(
                "[ce] BUG F11 ino={} si={}: slice both dirty and deleted (put-then-delete loses data)",
                epoch.ino,
                *si
            );
        }
    }
    for si in epoch.deleted.iter() {
        let key = generate_data_key_with_number(*si);
        if bucket.get_kv(key.as_slice()).is_some() {
            bucket
                .delete(key.as_slice())
                .map_err(|e| (DbfsError::from(e), base_tx))?;
            CE_DELETED_SLICES.fetch_add(1, Ordering::SeqCst);
        }
    }
    match epoch.pending {
        PendingSize::Extended(sz) => {
            let cur = bucket
                .get_kv("size")
                .map(|kv| usize::from_be_bytes(kv.value().try_into().unwrap()))
                .unwrap_or(0);
            if (sz as usize) > cur {
                bucket
                    .put("size", (sz as usize).to_be_bytes())
                    .map_err(|e| (DbfsError::from(e), base_tx))?;
            }
        }
        // 截断必须无条件落盘：即使 new_size 小于当前 size，也要覆盖。
        PendingSize::Truncated(sz) => {
            bucket
                .put("size", (sz as usize).to_be_bytes())
                .map_err(|e| (DbfsError::from(e), base_tx))?;
        }
        PendingSize::Unchanged => {}
    }
    // 空间记账：按"实际切片数 × 32 KiB"重算该 inode 的占用，并把差值记到全局剩余空间。
    crate::space::settle(&tx, epoch.ino as usize).map_err(|e| (e, base_tx))?;
    }

    // A ticket is published in the same root as the data and inode metadata.
    // It is a durable decision record, not a separate write or flush.
    let mut published = 0;
    if ticket == Some(0) {
        let pairs: Vec<(u64, u64)> = epochs.iter().map(|e| (e.ino, e.seq)).collect();
        published = crate::ticket_v2::write_record(&tx, &pairs).map_err(|e| (e, base_tx))?;
    } else if let Some(id) = ticket {
        published = id;
        let decisions = tx.get_or_create_bucket(&b"ce_group_commits_v1"[..])
            .map_err(|e| (DbfsError::from(e), base_tx))?;
        let key = id.to_be_bytes();
        if decisions.get_kv(key.as_slice()).is_some() {
            return Err((DbfsError::InvalidArgument, base_tx));
        }
        let mut record = Vec::new();
        record.push(1); // record version
        for epoch in epochs {
            record.extend_from_slice(&epoch.ino.to_be_bytes());
            record.extend_from_slice(&epoch.seq.to_be_bytes());
        }
        decisions.put(key, record).map_err(|e| (DbfsError::from(e), base_tx))?;
    }

    let phase_commit_start = ce_ticks();
    record_phase(
        &CE_PHASE_BUILD_TICKS,
        &CE_PHASE_BUILD_MAX,
        phase_commit_start.saturating_sub(phase_build_start),
    );
    // `Tx::commit()` 内部已经是 PRE 屏障 → meta → COMMIT 屏障（M1.1–M1.4）。
    // 因此这里**不再调用 SYNC_HOOK**：多一次 FLUSH 是无意义屏障（用户明确要求）。
    tx.commit().map_err(|e| (DbfsError::from(e), base_tx))?;
    if ticket.is_some() { fire_hook(HOOK_GROUP_DURABLE, epochs[0].ino, epochs[0].seq); }
    let phase_end = ce_ticks();
    record_phase(
        &CE_PHASE_COMMIT_TICKS,
        &CE_PHASE_COMMIT_MAX,
        phase_end.saturating_sub(phase_commit_start),
    );
    #[cfg(not(feature = "wp2_no_phase"))]
    CE_PHASE_SAMPLES.fetch_add(1, Ordering::SeqCst);
    Ok(published)
}

/// Experimental explicit durability handoff. The caller owns the ticket
/// namespace and must use a fresh nonzero ticket for each group. All listed
/// currently open inode epochs and the decision record share one DB commit.
/// This is a commit-time group, not transaction isolation: earlier writes may
/// have been flushed by other callers or pressure before this call.
pub fn ce_commit_group(ticket: u64, inos: &[u64]) -> DbfsResult<()> {
    ce_commit_group_owned(ticket, inos, 0)
}

pub fn ce_commit_group_owned(ticket: u64, inos: &[u64], owner: u64) -> DbfsResult<()> {
    if !enabled() || ticket == 0 || inos.is_empty() {
        return Err(DbfsError::InvalidArgument);
    }
    let mut unique = BTreeSet::new();
    if inos.iter().any(|ino| !unique.insert(*ino)) {
        return Err(DbfsError::InvalidArgument);
    }
    // Close admission and drain before selecting any member epochs. The
    // SLICES critical section below is the freeze point.
    let mut closure = crate::write_gate::close()?;
    let reservation = crate::reservation::begin(ticket, inos, owner)?;
    log::debug!("[ce-group] freeze={} ticket={}", closure.freeze_id(), ticket);
    let epochs: Vec<Epoch> = {
        let mut table = SLICES.lock();
        // Validate the entire group before changing any slot.
        for ino in inos {
            let st = table.get(ino).ok_or(DbfsError::InvalidArgument)?;
            if st.frozen() || st.inflight.is_some() || st.committing.is_some() {
                return Err(DbfsError::FsyncBusy);
            }
            if st.open.is_none() {
                return Err(DbfsError::InvalidArgument);
            }
        }
        let mut epochs = Vec::new();
        for ino in inos {
            let st = table.get_mut(ino).unwrap();
            let mut epoch = st.open.take().unwrap();
            epoch.state = EpochState::Committing;
            st.committing = Some(epoch.clone());
            note_epoch_slots(st);
            epochs.push(epoch);
        }
        epochs
    };
    // From this point the reservation lifecycle is decided explicitly by the
    // commit result. Keeping the guard alive would release an UNKNOWN result
    // through Drop, so transfer ownership to the explicit cleanup below.
    core::mem::forget(reservation);
    match commit_epochs(&epochs, false, Some(ticket)) {
        Ok(_) => {
            crate::reservation::finish_commit(ticket, inos, false)?;
            for epoch in &epochs {
                finish_ok(epoch.ino, epoch.seq);
            }
            log::warn!("[ce-group] ticket={} inodes={} durable", ticket, epochs.len());
            Ok(())
        }
        Err((err, base_tx)) => {
            let unknown = matches!(err, DbfsError::CommitOutcomeUnknown);
            if unknown {
                closure.mark_unknown(inos);
            }
            crate::reservation::finish_commit(ticket, inos, unknown)?;
            for epoch in epochs {
                put_back_failed(epoch.ino, epoch, &err, base_tx);
            }
            Err(err)
        }
    }
}

/// Production group commit. Ticket allocation and publication share the data transaction.
pub fn ce_commit_group_v2(inos: &[u64]) -> DbfsResult<u64> {
    if !enabled() { return Err(DbfsError::NotSupported); }
    if inos.is_empty() || inos.len() > 64 { return Err(DbfsError::InvalidArgument); }
    let unique: BTreeSet<u64> = inos.iter().copied().collect();
    if unique.len() != inos.len() { return Err(DbfsError::InvalidArgument); }
    let mut closure = crate::write_gate::close()?;
    let epochs: Vec<Epoch> = {
        let mut table = SLICES.lock();
        for ino in inos {
            let st = table.get(ino).ok_or(DbfsError::FsyncBusy)?;
            if st.frozen() || st.inflight.is_some() || st.committing.is_some() {
                return Err(DbfsError::FsyncBusy);
            }
            if st.open.is_none() { return Err(DbfsError::FsyncBusy); }
        }
        let mut epochs = Vec::new();
        for ino in inos {
            let st = table.get_mut(ino).unwrap();
            let mut epoch = st.open.take().unwrap();
            epoch.state = EpochState::Committing;
            st.committing = Some(epoch.clone());
            note_epoch_slots(st);
            epochs.push(epoch);
        }
        epochs
    };
    match commit_epochs(&epochs, false, Some(0)) {
        Ok(ticket) => {
            for epoch in &epochs { finish_ok(epoch.ino, epoch.seq); }
            Ok(ticket)
        }
        Err((err, base_tx)) => {
            if matches!(err, DbfsError::CommitOutcomeUnknown) { closure.mark_unknown(inos); }
            for epoch in epochs { put_back_failed(epoch.ino, epoch, &err, base_tx); }
            Err(err)
        }
    }
}

pub fn ce_reserve_v2(owner: u64, inos: &[u64]) -> DbfsResult<u64> {
    if !enabled() { return Err(DbfsError::NotSupported); }
    let _closure = crate::write_gate::close()?;
    crate::reservation_v2::reserve(owner, inos)
}

pub fn ce_cancel_v2(owner: u64, handle: u64) -> DbfsResult<()> {
    if !enabled() { return Err(DbfsError::NotSupported); }
    let _closure = crate::write_gate::recovery_close()?;
    crate::reservation_v2::cancel(owner, handle)
}

pub fn ce_release_process(owner: u64) { crate::reservation_v2::release_owner(owner); }

pub fn ce_provision_uuid(uuid: [u8; 16]) -> DbfsResult<()> { crate::ticket_v2::provision(uuid) }

pub fn ce_status_v2(ticket: u64, inos: Option<&[u64]>) -> DbfsResult<bool> {
    if !enabled() { return Err(DbfsError::NotSupported); }
    let _guard = COMMIT_LOCK.lock();
    let db = clone_db();
    let tx = db.tx(false).map_err(DbfsError::from)?;
    crate::ticket_v2::status(&tx, ticket, inos)
}

/// Reserve a member set before a group commit. The ticket is the owner token.
pub fn ce_reserve_group(ticket: u64, inos: &[u64]) -> DbfsResult<()> {
    ce_reserve_group_owned(ticket, inos, 0)
}

pub fn ce_reserve_group_owned(ticket: u64, inos: &[u64], owner: u64) -> DbfsResult<()> {
    let _closure = crate::write_gate::close()?;
    crate::reservation::reserve(ticket, inos, owner)
}

/// Release an unused reservation. A commit-created reservation is released automatically.
pub fn ce_cancel_group(ticket: u64) -> bool { ce_cancel_group_result(ticket).is_ok() }

/// Release an unused reservation while preserving the DBFS error category for
/// the syscall adapter. In particular, an unknown or already-consumed ticket
/// must become `EINVAL`, rather than a successful syscall returning `-1`.
pub fn ce_cancel_group_result(ticket: u64) -> DbfsResult<()> {
    ce_cancel_group_owned(ticket, 0)
}

pub fn ce_cancel_group_owned(ticket: u64, owner: u64) -> DbfsResult<()> {
    let _closure = crate::write_gate::close()?;
    crate::reservation::cancel_result(ticket, owner)
}

/// Read the durable decision after the DB handle has been recovered. A missing
/// bucket/key means no decision is present in the currently selected root.
pub fn ce_group_ticket_present(ticket: u64) -> DbfsResult<bool> {
    let _guard = COMMIT_LOCK.lock();
    let db = clone_db();
    let tx = db.tx(false).map_err(DbfsError::from)?;
    let result = match tx.get_bucket(&b"ce_group_commits_v1"[..]) {
        Ok(bucket) => Ok(bucket.get_kv(ticket.to_be_bytes().as_slice()).is_some()),
        Err(jammdb::Error::BucketMissing) => Ok(false),
        Err(e) => Err(DbfsError::from(e)),
    };
    result
}

/// Validate a durable group decision record after recovery.
///
/// Presence alone is insufficient for a recovery oracle.  The record must
/// have the current version, contain exactly the requested inode/epoch pairs,
/// and contain no duplicate members or zero epoch numbers.  This is still a
/// durability-decision check, not a transaction-isolation check.
pub fn ce_group_ticket_validate(ticket: u64, inos: &[u64]) -> DbfsResult<bool> {
    if ticket == 0 || inos.is_empty() {
        return Ok(false);
    }
    let mut expected = BTreeSet::new();
    if inos.iter().any(|ino| !expected.insert(*ino)) {
        return Ok(false);
    }
    let _guard = COMMIT_LOCK.lock();
    let db = clone_db();
    let tx = db.tx(false).map_err(DbfsError::from)?;
    let bucket = match tx.get_bucket(&b"ce_group_commits_v1"[..]) {
        Ok(bucket) => bucket,
        Err(jammdb::Error::BucketMissing) => return Ok(false),
        Err(e) => return Err(DbfsError::from(e)),
    };
    let kv = match bucket.get_kv(ticket.to_be_bytes().as_slice()) {
        Some(kv) => kv,
        None => return Ok(false),
    };
    let record = kv.value();
    if record.len() < 17 || record[0] != 1 || (record.len() - 1) % 16 != 0 {
        return Ok(false);
    }
    let count = (record.len() - 1) / 16;
    if count != expected.len() {
        return Ok(false);
    }
    let mut seen = BTreeSet::new();
    for pair in record[1..].chunks_exact(16) {
        let ino = u64::from_be_bytes(pair[0..8].try_into().unwrap());
        let seq = u64::from_be_bytes(pair[8..16].try_into().unwrap());
        if seq == 0 || !expected.contains(&ino) || !seen.insert(ino) {
            return Ok(false);
        }
    }
    Ok(seen == expected)
}

/// `fsync(fd)` 的 CE 实现：**唯一提交点**。
///
/// * `Clean`（无脏数据）→ 直接 `Ok(())`，**0 FLUSH**；
/// * 有 `FailedRetryable` → 先重试它，成功才继续，失败原样回传；
/// * 有 `Open` → 摘出、置 `Committing`、一个事务提交 → 成功置 `durable_seq = seq`。
pub fn ce_fsync(ino: u64) -> DbfsResult<()> {
    ce_fsync_inner(ino, false)
}

/// F2 测试入口：与 `ce_fsync` 完全同一条路径，只把 `COMMIT_LOCK` 的获取改成**非阻塞**。
///
/// 存在理由：QEMU 单 hart 上"另一个 inode 在恢复期间提交"无法用真并发表达，
/// 真去阻塞会把唯一 hart 锁死。非阻塞版本让这条提交路径**跑到提交锁为止**，
/// 拿不到就明确失败返回，因此"没有发生设备写"是可测的，而不是靠标记推断。
pub fn ce_fsync_try(ino: u64) -> DbfsResult<()> {
    ce_fsync_inner(ino, true)
}

fn ce_fsync_inner(ino: u64, nonblocking: bool) -> DbfsResult<()> {
    let writer = crate::write_gate::enter()?;
    ce_fsync_admitted(ino, nonblocking, &writer)
}

fn ce_fsync_admitted(ino: u64, nonblocking: bool, _writer: &crate::write_gate::Writer) -> DbfsResult<()> {
    if crate::reservation::contains_inode(ino) { return Err(DbfsError::FsyncBusy); }
    // 目标边界（POSIX 语义）：只对"调用开始时已经存在的写"负责。
    // 调用之后新产生的代不纳入本轮义务，否则持续并发的写会让 fsync 永远追不完。
    let mut target_seq = {
        let table = SLICES.lock();
        match table.get(&ino) {
            Some(st) => st
                .inflight
                .as_ref()
                .into_iter()
                .chain(st.committing.as_ref())
                .chain(st.open.as_ref())
                .map(|e| e.seq)
                .max()
                .unwrap_or(0),
            None => return Ok(()), // 从没写过：Nothing to do, 0 FLUSH
        }
    };
    if target_seq == 0 {
        return Ok(());
    }

    // F9-C 入口闸门：本 inode 已有提交在飞时**不摘取、不提交**别人的代。
    // 把本次目标记进 `deferred_target`（与 durable 判定同一个临界区，`max` 更新），
    // 然后返回**明确失败**。提交者完成当前代后会把目标抬到这里并继续排空。
    //
    // 注意：`Busy` 只在真的要返回 Busy 时计一次；目标已被 durable 覆盖的路径直接 Ok。
    let busy = {
        let mut table = SLICES.lock();
        match table.get_mut(&ino) {
            None => return Ok(()),
            Some(st) => {
                if st.committing.is_some() && st.durable_seq < target_seq {
                    if target_seq > st.deferred_target {
                        st.deferred_target = target_seq;
                    }
                    true
                } else {
                    false
                }
            }
        }
    };
    if busy {
        CE_FSYNC_BUSY.fetch_add(1, Ordering::SeqCst);
        log::warn!(
            "[ce] FSYNC BUSY ino={} target_seq={} deferred={} (commit in flight) -> error, not ok",
            ino,
            target_seq,
            ino_deferred(ino)
        );
        return Err(DbfsError::FsyncBusy);
    }

    enum Pick {
        Go(Epoch, bool),
        Done,
        Skip,
        Unknown,
    }

    let mut rounds = 0usize;
    loop {
        // 有限轮数：每次循环至少提交一代；超过上限还没排空就报错，**绝不**返回 Ok。
        if rounds >= MAX_FSYNC_ROUNDS {
            CE_FSYNC_INCOMPLETE.fetch_add(1, Ordering::SeqCst);
            log::error!(
                "[ce] FSYNC INCOMPLETE ino={} target_seq={} rounds={} -> error (not ok)",
                ino,
                target_seq,
                rounds
            );
            return Err(DbfsError::FsyncIncomplete);
        }

        let pick = {
            let mut table = SLICES.lock();
            let st = match table.get_mut(&ino) {
                Some(s) => s,
                None => return Ok(()),
            };
            // 未知结果仍然最优先拦截，而且是**按 inode** 判定：Unknown 落在任何槽位都关闸。
            if st.frozen() {
                Pick::Unknown
            } else {
                let mut picked: Option<(Epoch, bool)> = None;
                if let Some(failed) = st.inflight.as_ref() {
                    if failed.state == EpochState::FailedRetryable && failed.seq <= target_seq {
                        let mut e = st.inflight.take().unwrap();
                        e.state = EpochState::Committing;
                        CE_RETRIES.fetch_add(1, Ordering::SeqCst);
                        picked = Some((e, true));
                    }
                }
                if picked.is_none() {
                    if let Some(open) = st.open.as_ref() {
                        if open.seq <= target_seq {
                            let mut e = st.open.take().unwrap();
                            e.state = EpochState::Committing;
                            picked = Some((e, false));
                        }
                    }
                }
                match picked {
                    Some((e, was_retry)) => {
                        // F9-C 红线：同一个 (ino, seq) 不允许第二次提交。
                        // 只可能是状态机被破坏，不可能是 F3 的合法重试（那是同一代回填后重试，
                        // 重试时它还没 durable，seq > durable_seq 恒成立）。
                        if e.seq <= st.durable_seq {
                            CE_EPOCH_DOUBLE_COMMIT.fetch_add(1, Ordering::SeqCst);
                            log::error!(
                                "[ce] DOUBLE COMMIT PREVENTED ino={} seq={} durable_seq={} retry={} -> drop (already durable)",
                                ino,
                                e.seq,
                                st.durable_seq,
                                was_retry
                            );
                            note_bytes(-(e.bytes() as isize));
                            Pick::Skip
                        } else {
                            // F9-A：搬进 `committing` 槽位。提交期间这一代仍然可见
                            // （is_dirty / slice_mask / overlay / effective_size / target_seq）。
                            CE_COMMIT_CLONES.fetch_add(1, Ordering::SeqCst);
                            CE_COMMIT_CLONE_BYTES.fetch_add(e.bytes() as u64, Ordering::SeqCst);
                            st.committing = Some(e.clone());
                            note_epoch_slots(st);
                            CE_COMMIT_ATTEMPTS.fetch_add(1, Ordering::SeqCst);
                            log::warn!(
                                "[ce] COMMIT ATTEMPT ino={} seq={} slices={} retry={} round={}",
                                ino,
                                e.seq,
                                e.slices.len(),
                                was_retry,
                                rounds + 1
                            );
                            Pick::Go(e, was_retry)
                        }
                    }
                    None => Pick::Done,
                }
            }
        };

        match pick {
            Pick::Unknown => {
                CE_UNKNOWN_BLOCKS.fetch_add(1, Ordering::SeqCst);
                log::error!("[ce] BLOCKED by CommitOutcomeUnknown ino={}", ino);
                return Err(DbfsError::CommitOutcomeUnknown);
            }
            Pick::Done => return Ok(()),
            // 丢掉一个"已经 durable"的非法重复代后继续排空，不能就此返回 Ok 掩盖后面的代。
            Pick::Skip => continue,
            Pick::Go(next, was_retry) => {
                rounds += 1;
                // 锁外钩子：此刻 committing 槽位已就位、事务尚未开始。
                fire_hook(HOOK_BEFORE_TX, ino, next.seq);

                match commit_epoch(&next, nonblocking) {
                    Ok(()) => {
                        // 事务已提交、`finish_ok` 尚未执行（durable_seq 还没抬升）。
                        fire_hook(HOOK_AFTER_TX, ino, next.seq);
                        let deferred = finish_ok(ino, next.seq);
                        if deferred > target_seq {
                            // F9-C：内层 fsync 留下的目标比本轮更大 —— 外层负责排空它。
                            log::warn!(
                                "[ce] DRAIN deferred ino={} from={} to={}",
                                ino,
                                target_seq,
                                deferred
                            );
                            target_seq = deferred;
                        }
                        if !was_retry {
                            CE_FLUSHES_SAVED.fetch_add(1, Ordering::SeqCst);
                        }
                        log::warn!(
                            "[ce] COMMIT OK ino={} seq={} slices={} pending={:?} retry={} round={}",
                            ino,
                            next.seq,
                            next.slices.len(),
                            next.pending,
                            was_retry,
                            rounds
                        );
                        // 继续循环：若目标序号之前还有一代（失败重试 + open 并存），本轮一并购掉。
                    }
                    Err((e, base_tx)) => {
                        CE_COMMIT_FAILURES.fetch_add(1, Ordering::SeqCst);
                        put_back_failed(ino, next, &e, base_tx);
                        log::error!("[ce] COMMIT FAILED ino={} err={:?} retry={}", ino, e, was_retry);
                        return Err(e); // 失败立即返回，不允许越序继续
                    }
                }
            }
        }
    }
}

/// 提交成功的收尾。**全部在同一个状态锁临界区里完成**：
/// 校验在飞代身份 → 抬 `durable_seq` → 清 `committing` → 读并清理已被覆盖的 `deferred_target`。
/// 返回仍然需要排空的目标（`> durable_seq` 时非 0），交给外层继续提交。
fn finish_ok(ino: u64, seq: u64) -> u64 {
    CE_COMMITS.fetch_add(1, Ordering::SeqCst);
    CE_MERGED_SLICES.fetch_add(1, Ordering::SeqCst);
    let mut table = SLICES.lock();
    let st = match table.get_mut(&ino) {
        Some(s) => s,
        None => return 0,
    };
    // 身份校验：正在完成的必须就是槽位里那一代。
    match st.committing.as_ref() {
        Some(e) if e.seq == seq => {}
        _ => {
            CE_EPOCH_DOUBLE_COMMIT.fetch_add(1, Ordering::SeqCst);
            log::error!(
                "[ce] DOUBLE COMMIT ino={} seq={} (committing slot mismatch) result=finish_rejected",
                ino,
                seq
            );
            return 0;
        }
    }
    if let Some(e) = st.committing.take() {
        note_bytes(-(e.bytes() as isize));
    }
    st.durable_seq = core::cmp::max(st.durable_seq, seq);
    // 只有已经被 durable 覆盖的目标才能清；比当前序号更大的目标必须保留给外层。
    if st.deferred_target <= st.durable_seq {
        st.deferred_target = 0;
    }
    st.deferred_target
}

/// 提交失败后的回填。**是否可重试由失败发生的位置决定，不由错误码文本决定**：
/// `CommitOutcomeUnknown` ⇒ 冻结该 inode；其余 ⇒ `FailedRetryable`。
///
/// M2.2.5（F3）：可重试的失败代**回到 `open`**，让后续写继续并入同一代，
/// 下一次 fsync 用**一个**事务把前后写入一起提交。这样不再产生"重试旧代 + 留下后继代"的组合。
fn put_back_failed(ino: u64, staged: Epoch, err: &DbfsError, base_tx: u64) {
    // 失败的一代现在躺在 `committing` 槽位里（F9-A）。以槽位里的那份为准，
    // 先把槽位摘空，避免"槽位 + 局部变量"两份副本被后续路径看到两次。
    let mut epoch = {
        let mut table = SLICES.lock();
        match table.get_mut(&ino).and_then(|st| st.committing.take()) {
            Some(e) => e,
            None => staged,
        }
    };
    epoch.base_tx = base_tx;

    // ① 结果不确定：冻结。**绝不**回收成 open，也**绝不**参与任何合并。
    if matches!(err, DbfsError::CommitOutcomeUnknown) {
        epoch.state = EpochState::CommitOutcomeUnknown;
        CE_COMMIT_UNKNOWN.fetch_add(1, Ordering::SeqCst);
        log::error!(
            "[ce] OUTCOME UNKNOWN ino={} seq={} -> freeze (no reclaim, no merge)",
            ino,
            epoch.seq
        );
        let mut table = SLICES.lock();
        table.entry(ino).or_insert_with(InodeState::new).inflight = Some(epoch);
        return;
    }

    // ② 确定未提交（PRE / meta 未写出）：回到 open。
    epoch.state = EpochState::Open;
    let absorbed_seq = epoch.seq;
    let absorbed_slices = epoch.slices.len();

    let mut absorbed = false;
    let mut released = 0usize;
    let mut survivor_seq = 0u64;
    let mut keep_as_inflight: Option<Epoch> = None;

    {
        let mut table = SLICES.lock();
        let st = table.entry(ino).or_insert_with(InodeState::new);
        match st.open.take() {
            None => {
                // 正常路径：失败时还没有后继代，直接回收。
                log::warn!(
                    "[ce] RECLAIM ino={} seq={} slices={} -> open",
                    ino,
                    absorbed_seq,
                    absorbed_slices
                );
                st.open = Some(epoch);
            }
            Some(mut newer) => {
                // 防御分支（正常单线程不会到这里）：必须先证明"新代在写序上确实更晚"。
                let order_ok = newer.seq > absorbed_seq && newer.state == EpochState::Open;
                if order_ok {
                    survivor_seq = newer.seq;
                    released = newer.absorb_older(epoch);
                    st.open = Some(newer);
                    absorbed = true;
                } else {
                    // 证明不了顺序：不合并、不丢数据，把失败代保留为可重试代，等下一次 fsync 先处理它。
                    st.open = Some(newer);
                    keep_as_inflight = Some(epoch);
                }
            }
        }
    }

    if released > 0 {
        note_bytes(-(released as isize));
    }
    if absorbed {
        log::warn!(
            "[ce] MERGE absorbed_seq={} survivor_seq={} merged_seq={} released={}",
            absorbed_seq,
            survivor_seq,
            core::cmp::min(absorbed_seq, survivor_seq),
            released
        );
    }
    if let Some(e) = keep_as_inflight {
        // 状态/顺序不成立 ⇒ 明确报错并保留数据（绝不静默丢弃）。
        log::error!(
            "[ce] RECLAIM SKIPPED ino={} seq={} (order/state not provable) -> keep retryable, data preserved",
            ino,
            e.seq
        );
        let mut table = SLICES.lock();
        let st = table.entry(ino).or_insert_with(InodeState::new);
        st.inflight = Some(e);
        note_epoch_slots(st);
    }
}

/// 该 inode 是否被"提交结果不确定"冻结（新写入必须被拒绝，禁止越序）。
fn frozen_by_unknown(ino: u64) -> bool {
    let table = SLICES.lock();
    table.get(&ino).map(|st| st.frozen()).unwrap_or(false)
}

/// 压力处理：提交**全局最老**的可提交 epoch（D1）。返回 Err 表示没有任何可提交的。
pub fn flush_oldest() -> DbfsResult<()> {
    let writer = crate::write_gate::enter()?;
    flush_oldest_admitted(&writer)
}

fn flush_oldest_admitted(writer: &crate::write_gate::Writer) -> DbfsResult<()> {
    // Admission prevents reservation changes until this writer exits.
    let reserved = crate::reservation::reserved_members();
    let victim = {
        let table = SLICES.lock();
        pressure_victim(&table, &reserved)
    };
    match victim {
        Some(ino) => {
            CE_PRESSURE_FLUSHES.fetch_add(1, Ordering::SeqCst);
            let dirty_before = CE_DIRTY_BYTES.load(Ordering::SeqCst);
            // 现场快照：只读观测，不参与决策（决策已在上面按 seq 做完）。
            let (seq, slices, bytes) = {
                let table = SLICES.lock();
                match table.get(&ino) {
                    Some(st) => {
                        let e = st.inflight.as_ref().or(st.open.as_ref());
                        (
                            e.map(|e| e.seq).unwrap_or(0),
                            e.map(|e| e.slices.len()).unwrap_or(0),
                            st.bytes(),
                        )
                    }
                    None => (0, 0, 0),
                }
            };
            CE_LAST_PRESSURE_INO.store(ino, Ordering::SeqCst);
            CE_LAST_PRESSURE_SLICES.store(slices, Ordering::SeqCst);
            CE_LAST_PRESSURE_DIRTY.store(dirty_before, Ordering::SeqCst);
            log::warn!(
                "[ce] PRESSURE victim_ino={} seq={} slices={} bytes={} dirty_before={} hwm={}",
                ino,
                seq,
                slices,
                bytes,
                dirty_before,
                CE_HIGH_WATERMARK.load(Ordering::SeqCst)
            );
            ce_fsync_admitted(ino, false, writer)
        }
        None => Err(DbfsError::NoSpace),
    }
}

fn pressure_victim(table: &BTreeMap<u64, InodeState>, reserved: &BTreeSet<u64>) -> Option<u64> {
    let mut best: Option<(u64, u64)> = None;
    for (&ino, st) in table.iter() {
        if st.frozen() || st.committing.is_some() || reserved.contains(&ino) {
            continue;
        }
        let cand = st.inflight.as_ref().map(|e| e.seq)
            .or_else(|| st.open.as_ref().map(|e| e.seq));
        if let Some(seq) = cand {
            if best.map(|(b, _)| seq < b).unwrap_or(true) { best = Some((seq, ino)); }
        }
    }
    best.map(|(_, ino)| ino)
}

/// 最近一次压力提交的受害者 inode（0 = 还没发生过）。
pub fn last_pressure_victim() -> u64 {
    CE_LAST_PRESSURE_INO.load(Ordering::SeqCst)
}

/// `syncfs`：遍历所有脏 inode，**逐个**提交（D3，禁止跨 inode 合并）。
pub fn ce_syncfs() -> DbfsResult<()> {
    let inos: Vec<u64> = {
        let table = SLICES.lock();
        table
            .iter()
            .filter(|(_, st)| {
                st.open.as_ref().map(|e| !e.slices.is_empty()).unwrap_or(false)
                    || st.committing.is_some()
                    || st.inflight.is_some()
            })
            .map(|(ino, _)| *ino)
            .collect()
    };
    let mut first_err = None;
    for ino in inos {
        if let Err(e) = ce_fsync(ino) {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

// ───────────────────────── 读路径叠加层（C1） ─────────────────────────

/// 该 inode 是否有未持久化的脏数据。
pub fn is_dirty(ino: u64) -> bool {
    let table = SLICES.lock();
    table
        .get(&ino)
        .map(|st| st.open.is_some() || st.committing.is_some() || st.inflight.is_some())
        .unwrap_or(false)
}

/// 截断（M2.2.3）。**只改缓存状态，落盘仍由 fsync 完成**。
///
/// * 缩短：丢掉整片超出 EOF 的脏切片；把部分切片的尾部清零；磁盘上完全落在 EOF 之外的
///   切片登记到 `zeroed`，提交时写全零（否则重新扩展会看到旧数据）；
/// * 扩展：`PendingSize::Extended`，读路径按 `max(db, pending)` 返回长度；
/// * 两种情况都不在这里提交，也不碰 JammDB —— 与"fsync 是唯一提交边界"保持一致。
pub fn ce_truncate(ino: u64, new_size: u64) -> DbfsResult<()> {
    let writer = crate::write_gate::enter()?;
    ce_truncate_admitted(ino, new_size, &writer)
}

pub(crate) fn ce_truncate_admitted(ino: u64, new_size: u64, writer: &crate::write_gate::Writer) -> DbfsResult<()> {
    CE_TRUNCATE_CALLS.fetch_add(1, Ordering::SeqCst);
    if frozen_by_unknown(ino) {
        CE_UNKNOWN_BLOCKS.fetch_add(1, Ordering::SeqCst);
        return Err(DbfsError::CommitOutcomeUnknown);
    }

    // F9-A 入口闸门：有提交在飞时不允许改这一代（否则截断会越过在飞代）。
    if in_commit_in_flight(ino) {
        CE_FSYNC_BUSY.fetch_add(1, Ordering::SeqCst);
        log::warn!("[ce] TRUNCATE BUSY ino={} (commit in flight) -> error", ino);
        return Err(DbfsError::FsyncBusy);
    }

    // 有 FailedRetryable 就必须先解决（禁止越序，C2）。
    let need_retry = {
        let t = SLICES.lock();
        t.get(&ino)
            .and_then(|st| st.inflight.as_ref())
            .map(|e| e.state == EpochState::FailedRetryable)
            .unwrap_or(false)
    };
    if need_retry {
        ce_fsync_admitted(ino, false, writer)?;
    }

    let db_sz = db_size(ino);
    let cur = effective_size(ino, db_sz);

    let mut table = SLICES.lock();
    let st = table.entry(ino).or_insert_with(InodeState::new);
    if st.open.is_none() {
        let seq = NEXT_SEQ.fetch_add(1, Ordering::SeqCst);
        st.open = Some(Epoch::new(ino, seq));
    }
    let epoch = st.open.as_mut().unwrap();
    // 一旦发生过截断，长度就变成"权威值"：即使之后扩展，也不能再和磁盘上的旧 size 取 max
    // （否则 32 KiB → 10 KiB → 20 KiB 会报 32768）。
    let authoritative = matches!(epoch.pending, PendingSize::Truncated(_));

    if new_size < cur {
        // 1) 整片位于 EOF 之外的脏切片：直接丢弃（它们从未落盘）
        let victims: Vec<u32> = epoch
            .slices
            .keys()
            .copied()
            .filter(|i| (*i as u64) * SLICE_SIZE as u64 >= new_size)
            .collect();
        for v in victims {
            if epoch.slices.remove(&v).is_some() {
                note_bytes(-(SLICE_SIZE as isize));
            }
        }

        // 2) EOF 所在切片：尾部清零（保留 EOF 之前的内容）
        let rem = (new_size % SLICE_SIZE as u64) as usize;
        if rem != 0 {
            let si = (new_size / SLICE_SIZE as u64) as u32;
            if !epoch.slices.contains_key(&si) {
                let base = load_base(ino, si);
                epoch.slices.insert(si, DirtySlice::from_base(base));
                note_bytes(SLICE_SIZE as isize);
            }
            let ds = epoch.slices.get_mut(&si).unwrap();
            for b in ds.buf[rem..].iter_mut() {
                *b = 0;
            }
            let sb_first = rem / DB_PAGE_SIZE;
            for sb in sb_first..SLICE_PAGES {
                ds.mask |= 1u8 << sb;
            }
        }

        // 3) 磁盘上完全落在 EOF 之外的切片：提交时写零
        if db_sz > new_size {
            let first_beyond = ((new_size + SLICE_SIZE as u64 - 1) / SLICE_SIZE as u64) as u32;
            let last = ((db_sz - 1) / SLICE_SIZE as u64) as u32;
            if first_beyond <= last {
                for si in first_beyond..=last {
                    epoch.deleted.insert(si);
                }
            }
        }
        epoch.pending = PendingSize::Truncated(new_size);
        log::warn!(
            "[ce] TRUNCATE ino={} {} -> {} (zeroed={})",
            ino,
            cur,
            new_size,
            epoch.deleted.len()
        );
    } else if new_size > cur {
        epoch.pending = if authoritative {
            PendingSize::Truncated(new_size)
        } else {
            PendingSize::Extended(new_size)
        };
        log::warn!("[ce] EXTEND ino={} {} -> {} (authoritative={})", ino, cur, new_size, authoritative);
    }
    Ok(())
}

/// 某切片在**最新一代**里的脏掩码；`0` 表示该切片没有脏子块。
pub fn slice_mask(ino: u64, si: u32) -> u8 {
    let table = SLICES.lock();
    let st = match table.get(&ino) {
        Some(s) => s,
        None => return 0,
    };
    // 顺序：Open（最新）→ Committing → FailedRetryable（最老）→（DB 由调用方负责）
    for e in [st.open.as_ref(), st.committing.as_ref(), st.inflight.as_ref()]
        .into_iter()
        .flatten()
    {
        if let Some(ds) = e.slices.get(&si) {
            return ds.mask;
        }
    }
    0
}

/// 该切片是否仍被最新一代"截断删除"标记覆盖（F11 观测：重写后必须为 `false`）。
pub fn slice_deleted(ino: u64, si: u32) -> bool {
    let table = SLICES.lock();
    match table.get(&ino) {
        Some(st) => [st.open.as_ref(), st.committing.as_ref(), st.inflight.as_ref()]
            .into_iter()
            .flatten()
            .any(|e| e.deleted.contains(&si)),
        None => false,
    }
}

/// 最新一代里"待删除切片"的总数（F11 观测用；重写同一片后应减少）。
pub fn deleted_count(ino: u64) -> usize {
    let table = SLICES.lock();
    match table.get(&ino) {
        Some(st) => st
            .open
            .as_ref()
            .map(|e| e.deleted.len())
            .or_else(|| st.committing.as_ref().map(|e| e.deleted.len()))
            .or_else(|| st.inflight.as_ref().map(|e| e.deleted.len()))
            .unwrap_or(0),
        None => 0,
    }
}

/// 把最新一代的脏子块覆盖到 `out`（长度必须 == SLICE_SIZE）。
/// 调用方负责先用 DB 内容填充 `out`；本函数只覆盖脏子块，返回被覆盖的掩码。
pub fn overlay_slice(ino: u64, si: u32, out: &mut [u8]) -> u8 {
    debug_assert_eq!(out.len(), SLICE_SIZE);
    let table = SLICES.lock();
    let st = match table.get(&ino) {
        Some(s) => s,
        None => return 0,
    };
    // 先写更老的一代（inflight → committing），再被更新的一代（open）覆盖 —— 保证"取最新"
    let mut covered = 0u8;
    for e in [st.inflight.as_ref(), st.committing.as_ref(), st.open.as_ref()]
        .into_iter()
        .flatten()
    {
        if let Some(ds) = e.slices.get(&si) {
            for sb in 0..SLICE_PAGES {
                if ds.mask & (1u8 << sb) != 0 {
                    let start = sb * DB_PAGE_SIZE;
                    let end = start + DB_PAGE_SIZE;
                    out[start..end].copy_from_slice(&ds.buf[start..end]);
                }
            }
            covered |= ds.mask;
        }
    }
    if covered != 0 {
        CE_OVERLAY_CALLS.fetch_add(1, Ordering::SeqCst);
        CE_OVERLAY_SUBBLOCKS.fetch_add(covered.count_ones() as u64, Ordering::SeqCst);
    }
    covered
}

/// 元数据操作（truncate / unlink）前的保守处理：先把脏数据提交，再丢弃缓存。
/// M2.1 不测试 truncate，只保证不会读到过期的叠加层。
pub fn flush_and_drop(ino: u64) -> DbfsResult<()> {
    if in_commit_in_flight(ino) {
        // 在飞的数据不能被丢：明确失败，由调用方（unlink / rename）决定重试。
        return Err(DbfsError::FsyncBusy);
    }
    if !is_dirty(ino) {
        return Ok(());
    }
    ce_fsync(ino)?;
    let mut table = SLICES.lock();
    if let Some(st) = table.get_mut(&ino) {
        if let Some(e) = st.open.take() {
            note_bytes(-(e.bytes() as isize));
        }
        if let Some(e) = st.inflight.take() {
            note_bytes(-(e.bytes() as isize));
        }
    }
    Ok(())
}

/// 供 `Arc` 场景留的口子（当前未使用，保留以便 M2.2 做 inode 级守护对象）。
#[allow(dead_code)]
pub type SharedInodeState = Arc<Mutex<InodeState>>;


// ───────────────────────── M2.2.4 故障注入与状态观测 ─────────────────────────

/// 武装一个提交路径故障注入点（`site`: 0=PRE 1=Meta 2=Commit；`model`: 0=Before 1=LostAck）。
pub fn arm_failure(site: u8, model: u8) -> bool {
    use jammdb::failinj::{Model, Site};
    let s = match site {
        0 => Site::Pre,
        1 => Site::Meta,
        2 => Site::Commit,
        _ => return false,
    };
    let m = match model {
        1 => Model::LostAck,
        2 => Model::WriteLost,
        _ => Model::Before,
    };
    jammdb::failinj::arm(s, m);
    true
}

/// 解除注入。
pub fn disarm_failure() {
    jammdb::failinj::disarm();
}

/// 各注入点累计触发次数 `[pre, meta, commit]`。
pub fn fail_counts() -> [u32; 3] {
    jammdb::failinj::counts()
}

/// inode 的 CE 状态：0=无记录 1=Open 2=Committing 3=FailedRetryable 4=CommitOutcomeUnknown。
/// `(durable_seq, inflight_seq, committing_seq, open_seq)`；缺槽位记 0。
/// 只为观测/测试使用，不参与任何判定。
pub fn ino_epochs(ino: u64) -> (u64, u64, u64, u64) {
    let t = SLICES.lock();
    match t.get(&ino) {
        None => (0, 0, 0, 0),
        Some(st) => (
            st.durable_seq,
            st.inflight.as_ref().map(|e| e.seq).unwrap_or(0),
            st.committing.as_ref().map(|e| e.seq).unwrap_or(0),
            st.open.as_ref().map(|e| e.seq).unwrap_or(0),
        ),
    }
}

pub fn ino_state(ino: u64) -> u8 {
    let t = SLICES.lock();
    match t.get(&ino) {
        None => 0,
        Some(st) => {
            // 优先级：Unknown(4) > FailedRetryable(3) > Committing(2) > Open(1)
            let mut worst = 0u8;
            for e in [st.inflight.as_ref(), st.committing.as_ref(), st.open.as_ref()]
                .into_iter()
                .flatten()
            {
                let v = match e.state {
                    EpochState::Open => 1,
                    EpochState::Committing => 2,
                    EpochState::FailedRetryable => 3,
                    EpochState::CommitOutcomeUnknown => 4,
                };
                if v > worst {
                    worst = v;
                }
            }
            worst
        }
    }
}

// ───────────────────────── M2.2.4 恢复：预期值与状态裁决 ─────────────────────────

/// 冻结 epoch 的"期望新状态"：恢复探测拿它和磁盘内容逐字节比对。
pub struct FrozenExpect {
    pub seq: u64,
    /// 本代提交前的一代 tx_id（磁盘上被选中的 meta 若仍等于它 ⇒ 新事务未提交）。
    pub base_tx: u64,
    pub slices: Vec<(u32, Vec<u8>)>,
    pub pending: PendingSize,
}

/// 取出被冻结 epoch 的期望值（没有冻结的 epoch 则 `None`）。
pub fn frozen_expectation(ino: u64) -> Option<FrozenExpect> {
    let t = SLICES.lock();
    let st = t.get(&ino)?;
    let e = st.inflight.as_ref()?;
    if e.state != EpochState::CommitOutcomeUnknown {
        return None;
    }
    Some(FrozenExpect {
        seq: e.seq,
        base_tx: e.base_tx,
        slices: e.slices.iter().map(|(k, v)| (*k, v.buf.clone())).collect(),
        pending: e.pending,
    })
}

/// 该 inode 是否仍被"结果不确定"冻结。
pub fn is_frozen(ino: u64) -> bool {
    frozen_by_unknown(ino)
}

/// Call while holding writer admission. A freeze cannot be established until
/// admitted writers drain. The SLICES lock is released before returning.
pub(crate) fn deny_if_frozen(ino: usize) -> DbfsResult<()> {
    if frozen_by_unknown(ino as u64) {
        Err(DbfsError::FsyncBusy)
    } else {
        Ok(())
    }
}

/// Directory entries store decimal inode numbers. Reject corrupt entries
/// rather than allowing a mutation to bypass the frozen-member check.
pub(crate) fn deny_if_frozen_entry(value: &[u8]) -> DbfsResult<()> {
    let text = core::str::from_utf8(value).map_err(|_| DbfsError::Io)?;
    let ino = text.parse::<usize>().map_err(|_| DbfsError::Io)?;
    deny_if_frozen(ino)
}

/// 恢复裁决落地。
///
/// * `durable_new == true`：磁盘已被证明是新状态 ⇒ 丢掉缓存、推进 `durable_seq`、解冻；
/// * `durable_new == false`：磁盘已被证明是旧状态 ⇒ 降级为 `FailedRetryable`，缓冲保留、允许重试。
///
/// **调用前**必须先重建内存镜像（`reopen_dbfs`），否则 DB 视图仍停在失败前的状态。
pub fn resolve_unknown(ino: u64, durable_new: bool) -> DbfsResult<()> {
    let mut table = SLICES.lock();
    let st = table.get_mut(&ino).ok_or(DbfsError::NoData)?;
    let e = st.inflight.as_mut().ok_or(DbfsError::NoData)?;
    if e.state != EpochState::CommitOutcomeUnknown {
        return Err(DbfsError::InvalidArgument);
    }
    if durable_new {
        let seq = e.seq;
        let bytes = e.bytes();
        st.durable_seq = core::cmp::max(st.durable_seq, seq);
        st.inflight = None;
        note_bytes(-(bytes as isize));
        CE_RECOVERED_NEW.fetch_add(1, Ordering::SeqCst);
        log::warn!("[ce] RECOVERED NEW ino={} seq={}", ino, seq);
    } else {
        e.state = EpochState::FailedRetryable;
        CE_RECOVERED_OLD.fetch_add(1, Ordering::SeqCst);
        log::warn!("[ce] RECOVERED OLD ino={} seq={} -> retryable", ino, e.seq);
    }
    drop(table);
    if crate::write_gate::recovered_member(ino) {
        crate::reservation::release_unknown();
    }
    Ok(())
}

/// 记录"恢复期又跑了一次屏障"（它不是只读探测的一部分，必须单独计数）。
pub fn note_recovery_flush() {
    CE_RECOVERY_FLUSH.fetch_add(1, Ordering::SeqCst);
}

/// 记录一次"无法判定"。
pub fn note_recovery_unknown() {
    CE_RECOVERY_UNKNOWN.fetch_add(1, Ordering::SeqCst);
}

#[cfg(test)]
mod pressure_gate_tests {
    use super::*;
    #[test]
    fn pressure_skips_reserved_frozen_and_committing_members() {
        let mut states = BTreeMap::new();
        for ino in 1..=4 {
            let mut st = InodeState::new();
            st.open = Some(Epoch::new(ino, ino));
            states.insert(ino, st);
        }
        states.get_mut(&2).unwrap().open.as_mut().unwrap().state = EpochState::CommitOutcomeUnknown;
        states.get_mut(&3).unwrap().committing = Some(Epoch::new(3, 3));
        let mut reserved = BTreeSet::new();
        reserved.insert(1);
        assert_eq!(pressure_victim(&states, &reserved), Some(4));
        reserved.insert(4);
        assert_eq!(pressure_victim(&states, &reserved), None);
        reserved.remove(&1);
        assert_eq!(pressure_victim(&states, &reserved), Some(1));
    }
}

/// Task-exit cleanup. Unknown commits remain reserved for recovery.
pub fn release_task_reservations(owner: u64) { crate::reservation::release_owner(owner); }

#[cfg(test)]
mod metadata_guard_tests {
    use super::*;
    #[test]
    fn rejects_unknown_members_and_malformed_entries() {
        const INO: u64 = u64::MAX - 42;
        let mut state = InodeState::new();
        state.open = Some(Epoch::new(1, 1));
        state.open.as_mut().unwrap().state = EpochState::CommitOutcomeUnknown;
        assert!(SLICES.lock().insert(INO, state).is_none());
        assert!(matches!(deny_if_frozen(INO as usize), Err(DbfsError::FsyncBusy)));
        assert!(matches!(deny_if_frozen_entry(b"not-an-inode"), Err(DbfsError::Io)));
        SLICES.lock().remove(&INO);
        assert!(deny_if_frozen(INO as usize).is_ok());
    }
}

/// Whether unmount would discard a pending data epoch.
pub(crate) fn has_pending_epochs() -> bool {
    SLICES.lock().values().any(|s| s.open.is_some() || s.inflight.is_some() || s.committing.is_some())
}

/// Test-only group path for measuring the cost of the persistent ticket record.
#[cfg(feature = "wp2_experiments")]
pub fn ce_commit_group_no_ticket(inos: &[u64]) -> DbfsResult<()> {
    if !enabled() || inos.is_empty() || inos.len() > 64 {
        return Err(DbfsError::InvalidArgument);
    }
    let unique: BTreeSet<u64> = inos.iter().copied().collect();
    if unique.len() != inos.len() { return Err(DbfsError::InvalidArgument); }
    let mut closure = crate::write_gate::close()?;
    let epochs: Vec<Epoch> = {
        let mut table = SLICES.lock();
        for ino in inos {
            let st = table.get(ino).ok_or(DbfsError::FsyncBusy)?;
            if st.frozen() || st.inflight.is_some() || st.committing.is_some() || st.open.is_none() {
                return Err(DbfsError::FsyncBusy);
            }
        }
        let mut epochs = Vec::new();
        for ino in inos {
            let st = table.get_mut(ino).unwrap();
            let mut epoch = st.open.take().unwrap();
            epoch.state = EpochState::Committing;
            st.committing = Some(epoch.clone());
            note_epoch_slots(st);
            epochs.push(epoch);
        }
        epochs
    };
    match commit_epochs(&epochs, false, None) {
        Ok(_) => {
            for epoch in &epochs { finish_ok(epoch.ino, epoch.seq); }
            Ok(())
        }
        Err((err, base_tx)) => {
            if matches!(err, DbfsError::CommitOutcomeUnknown) { closure.mark_unknown(inos); }
            for epoch in epochs { put_back_failed(epoch.ino, epoch, &err, base_tx); }
            Err(err)
        }
    }
}
/// Check the complete frozen group while the recovery gate is held.
pub fn unknown_group_matches(inos: &[u64]) -> bool {
    crate::write_gate::unknown_matches(inos)
}

#[cfg(feature = "wp2_no_phase")]
#[inline(always)]
fn ce_ticks() -> u64 { 0 }

#[cfg(feature = "wp2_no_phase")]
#[inline(always)]
fn record_phase(_: &AtomicU64, _: &AtomicU64, _: u64) {}