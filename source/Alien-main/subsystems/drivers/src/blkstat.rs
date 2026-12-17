//! 块设备 I/O 分层计数器（M0「第 1 条」验收用）。
//!
//! 目的：把「DBFS2 发出多少写」和「virtio 真的提交了多少请求」分成四层分别计数，
//! 避免再用同一个 `buf.len()` 同时充当逻辑写与物理写（那是恒等式，不是测量）。
//!
//! 分层：
//! - **A_VFS**：`BLKDevice::write_at/read_at`，即 DBFS2 → VFS 的调用（对应宿主侧 trace 的口径）
//! - **B_CACHE / B_SECTOR**：`GenericBlockDevice` 的页缓存命中、RMW 读、扇区循环
//! - **C_LOWBLK**：`LowBlockDevice::read_block/write_block` 被调用次数与扇区数
//! - **D_VIRTIO**：真正交给 `VirtIOBlk::{read_blocks,write_blocks}` 的请求数与扇区数
//!
//! 关键概念区分（最容易搞错的地方）：
//! **1 个 512 B 扇区 ≠ 1 个设备请求**。一个 virtio 请求可以携带 N 个连续扇区
//! （`write_blocks(block_id, buf)` 的 buf 是 512 的整数倍，且**一次调用只提交一个请求**，
//! 见 virtio-drivers 0.7.2 `blk.rs::request_write`）。
//! 所以 requests 与 sectors 必须分开记：requests 才是设备侧事务开销，sectors 是带宽。
//!
//! 约定：只在调用路径上加计数，不改任何数据流；聚合计数，测试结束后由 `dump()` 一次性输出。

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// 声明一组独立计数器（atomic，多核安全，读侧 relaxed 即可）。
macro_rules! declare {
    ($($name:ident),* $(,)?) => {
        $(
            pub static $name: AtomicU64 = AtomicU64::new(0);
        )*

    };
}

declare!(
    // ---- A：DBFS2 -> VFS（块设备 inode） ----
    VFS_WRITE_CALLS,
    VFS_WRITE_BYTES,
    VFS_READ_CALLS,
    VFS_READ_BYTES,
    // ---- B：GenericBlockDevice 页缓存与扇区循环 ----
    PC_HIT_R,
    PC_MISS_R,
    L2_READ_SECTORS,
    PC_HIT_W,
    PC_MISS_W,
    RMW_READ_SECTORS,
    L2_WRITE_SECTORS,
    // ---- C：LowBlockDevice 调用 ----
    L3_READ_REQ,
    L3_READ_SECTORS,
    L3_WRITE_REQ,
    L3_WRITE_SECTORS,
    // ---- D：virtio-blk 真实提交 ----
    L4_READ_REQ,
    L4_READ_SECTORS,
    L4_WRITE_REQ,
    L4_WRITE_SECTORS,
    L4_FLUSH_REQ,
    L4_FLUSH_OK,
    L4_FLUSH_ERR,
);

// ---- D（影子盘）：与主盘分开计数 ----
//
// 为什么必须分开：崩溃实验要挂第三块盘（durable 影子），影子盘的写也走
// `GenericBlockDevice` -> `VirtIOBlkWrapper`，如果和主盘共用一个计数器，
// 一次挂载会被记成 18 个写请求而不是 9 个（实测 2 倍），论文里的绝对字节就虚高一倍。
// 这里给影子盘单开一组，主盘仍然占用 L4_*，两者互不影响。
pub static S_L4_READ_REQ: AtomicU64 = AtomicU64::new(0);
pub static S_L4_READ_SECTORS: AtomicU64 = AtomicU64::new(0);
pub static S_L4_WRITE_REQ: AtomicU64 = AtomicU64::new(0);
pub static S_L4_WRITE_SECTORS: AtomicU64 = AtomicU64::new(0);
pub static S_L4_FLUSH_REQ: AtomicU64 = AtomicU64::new(0);
pub static S_L4_FLUSH_OK: AtomicU64 = AtomicU64::new(0);
pub static S_L4_FLUSH_ERR: AtomicU64 = AtomicU64::new(0);

/// 单块设备的 D 层（virtio）计数。
#[derive(Clone, Copy, Default)]
pub struct DevStats {
    pub rreq: u64,
    pub rsec: u64,
    pub wreq: u64,
    pub wsec: u64,
    pub flush_req: u64,
    pub flush_ok: u64,
    pub flush_err: u64,
}

impl DevStats {
    fn sub(&self, o: &DevStats) -> DevStats {
        DevStats {
            rreq: self.rreq - o.rreq,
            rsec: self.rsec - o.rsec,
            wreq: self.wreq - o.wreq,
            wsec: self.wsec - o.wsec,
            flush_req: self.flush_req - o.flush_req,
            flush_ok: self.flush_ok - o.flush_ok,
            flush_err: self.flush_err - o.flush_err,
        }
    }
    pub fn write_bytes(&self) -> u64 {
        self.wsec * 512
    }
}

/// `(主盘, 影子盘)` 的 D 层快照。
pub fn dev_totals() -> (DevStats, DevStats) {
    (
        DevStats {
            rreq: get(&L4_READ_REQ),
            rsec: get(&L4_READ_SECTORS),
            wreq: get(&L4_WRITE_REQ),
            wsec: get(&L4_WRITE_SECTORS),
            flush_req: get(&L4_FLUSH_REQ),
            flush_ok: get(&L4_FLUSH_OK),
            flush_err: get(&L4_FLUSH_ERR),
        },
        DevStats {
            rreq: get(&S_L4_READ_REQ),
            rsec: get(&S_L4_READ_SECTORS),
            wreq: get(&S_L4_WRITE_REQ),
            wsec: get(&S_L4_WRITE_SECTORS),
            flush_req: get(&S_L4_FLUSH_REQ),
            flush_ok: get(&S_L4_FLUSH_OK),
            flush_err: get(&S_L4_FLUSH_ERR),
        },
    )
}

/// 测量窗口：**不清零**，只记一个基准快照，结束时算差值。
///
/// 历史教训（M1.6）：自检在测量窗口开始时调 `reset()` 把全局计数器清零，
/// 结果「32 个逻辑屏障只对应 4 次设备 FLUSH」，几乎被当成"块层合并屏障"写进论文。
pub struct Window {
    pub all: Totals,
    pub primary: DevStats,
    pub shadow: DevStats,
}

/// 打开一个测量窗口（记录基准，计数器继续单调递增）。
pub fn begin_window() -> Window {
    let (primary, shadow) = dev_totals();
    Window { all: totals(), primary, shadow }
}

/// 计算「当前 - 窗口基准」。
pub fn window_delta(w: &Window) -> (Totals, DevStats, DevStats) {
    let (primary, shadow) = dev_totals();
    (delta(&w.all, &totals()), primary.sub(&w.primary), shadow.sub(&w.shadow))
}

#[inline]
fn add(c: &AtomicU64, n: u64) {
    c.fetch_add(n, Ordering::Relaxed);
}

// ---------------- A ----------------
#[inline]
pub fn a_write(n: usize) {
    add(&VFS_WRITE_CALLS, 1);
    add(&VFS_WRITE_BYTES, n as u64);
}
#[inline]
pub fn a_read(n: usize) {
    add(&VFS_READ_CALLS, 1);
    add(&VFS_READ_BYTES, n as u64);
}

// ---------------- B ----------------
#[inline]
pub fn b_hit_r() {
    add(&PC_HIT_R, 1);
}
#[inline]
pub fn b_miss_r() {
    add(&PC_MISS_R, 1);
}
#[inline]
pub fn b_hit_w() {
    add(&PC_HIT_W, 1);
}
#[inline]
pub fn b_miss_w() {
    add(&PC_MISS_W, 1);
}
#[inline]
pub fn b_l2_read_sectors(n: u64) {
    add(&L2_READ_SECTORS, n);
}
// ── R1（S1）隔离统计（R2-1 修订）────────────────────────────────────────
//
// 三个指标**语义各不相同，不得互相替代**：
// - `QUARANTINED_PAGES`：**gauge**，**恒等于** `isolated.len()`（当前实例的隔离页数）。
//   由 `isolation_note` 以集合长度**绝对赋值**，因此重复隔离同一页不会虚高，
//   且 `isolation_counters_reset()` **不会**让它与真实状态脱节。
// - `ISOLATED_PAGES_TOTAL`：**累计**，只统计**去重后真正新增**的页数（`after - before`）。
// - `ISOLATION_REJECTS`：**累计**，因请求覆盖隔离页而被拒绝的请求数（按**请求**计，
//   一个跨多页请求只计一次）。
pub static QUARANTINED_PAGES: AtomicU64 = AtomicU64::new(0);
pub static ISOLATED_PAGES_TOTAL: AtomicU64 = AtomicU64::new(0);
pub static ISOLATION_REJECTS: AtomicU64 = AtomicU64::new(0);

/// 隔离动作结束后调用：`len` = 集合当前长度（绝对），`added` = 去重后真正新增的页数。
///
/// gauge 用 `store` 而不是 `fetch_add`：集合是 `BTreeSet`（天然去重），
/// 累加会把重复隔离的页重复计数（同一页二次隔离 ⇒ gauge 虚高），
/// 并且在集合被清空时无法回到 0。
pub fn isolation_note(len: u64, added: u64) {
    QUARANTINED_PAGES.store(len, core::sync::atomic::Ordering::SeqCst);
    if added > 0 {
        ISOLATED_PAGES_TOTAL.fetch_add(added, core::sync::atomic::Ordering::Relaxed);
    }
}

/// 一次"请求覆盖隔离页"的拒绝（按请求计一次）。
pub fn isolation_reject() {
    ISOLATION_REJECTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// `(gauge, 累计隔离页, 累计拒绝请求)`。
pub fn isolation_stats() -> (u64, u64, u64) {
    (
        QUARANTINED_PAGES.load(core::sync::atomic::Ordering::SeqCst),
        ISOLATED_PAGES_TOTAL.load(core::sync::atomic::Ordering::SeqCst),
        ISOLATION_REJECTS.load(core::sync::atomic::Ordering::SeqCst),
    )
}

/// 只重置**累计计数**：`ISOLATED_PAGES_TOTAL` 与 `ISOLATION_REJECTS`。
///
/// **不碰**隔离集合（那是语义状态，不是统计），也**不碰** gauge ——
/// gauge 恒由 `isolation_note(len, …)` 与集合长度对齐。若在此把 gauge 置 0，
/// 会出现"集合里还有 2 页、gauge 却是 0"的脱节（R2-1 修复的正是这一点）。
pub fn isolation_counters_reset() {
    ISOLATED_PAGES_TOTAL.store(0, core::sync::atomic::Ordering::SeqCst);
    ISOLATION_REJECTS.store(0, core::sync::atomic::Ordering::SeqCst);
}

#[inline]
pub fn b_l2_write_sectors(n: u64) {
    add(&L2_WRITE_SECTORS, n);
}
/// 写路径上为了"读-改-写"而额外发出的扇区读（与业务读分开统计）。
#[inline]
pub fn b_rmw_read_sectors(n: u64) {
    add(&RMW_READ_SECTORS, n);
}

// ---------------- C ----------------
#[inline]
pub fn c_read(buf_len: usize) {
    add(&L3_READ_REQ, 1);
    add(&L3_READ_SECTORS, (buf_len / 512) as u64);
}
#[inline]
pub fn c_write(buf_len: usize) {
    add(&L3_WRITE_REQ, 1);
    add(&L3_WRITE_SECTORS, (buf_len / 512) as u64);
}

// ---------------- D ----------------
/// 一次 `read_blocks` = 一个 virtio 请求；`shadow` 决定记到主盘还是影子盘。
#[inline]
pub fn d_read_dev(shadow: bool, buf_len: usize) {
    if shadow {
        add(&S_L4_READ_REQ, 1);
        add(&S_L4_READ_SECTORS, (buf_len / 512) as u64);
    } else {
        add(&L4_READ_REQ, 1);
        add(&L4_READ_SECTORS, (buf_len / 512) as u64);
    }
}
#[inline]
pub fn d_write_dev(shadow: bool, buf_len: usize) {
    if shadow {
        add(&S_L4_WRITE_REQ, 1);
        add(&S_L4_WRITE_SECTORS, (buf_len / 512) as u64);
    } else {
        add(&L4_WRITE_REQ, 1);
        add(&L4_WRITE_SECTORS, (buf_len / 512) as u64);
    }
}
/// 兼容旧调用点：默认按主盘计。
#[inline]
pub fn d_read(buf_len: usize) {
    d_read_dev(false, buf_len)
}
#[inline]
pub fn d_write(buf_len: usize) {
    d_write_dev(false, buf_len)
}
/// `flush` 目前**没有任何调用点**（全仓 grep 不到 `virtio_drivers::Blk::flush` 的使用），
/// 所以这三个计数器在 M0 阶段应当恒为 0。保持为 0 本身就是结论：
/// 「这条路径上根本不存在持久化屏障」。
#[inline]
pub fn d_flush_request_dev(shadow: bool) {
    add(if shadow { &S_L4_FLUSH_REQ } else { &L4_FLUSH_REQ }, 1);
}
#[inline]
pub fn d_flush_ok_dev(shadow: bool) {
    add(if shadow { &S_L4_FLUSH_OK } else { &L4_FLUSH_OK }, 1);
}
#[inline]
pub fn d_flush_err_dev(shadow: bool) {
    add(if shadow { &S_L4_FLUSH_ERR } else { &L4_FLUSH_ERR }, 1);
}
#[inline]
pub fn d_flush_request() {
    d_flush_request_dev(false)
}
#[inline]
pub fn d_flush_ok() {
    d_flush_ok_dev(false)
}
#[inline]
pub fn d_flush_err() {
    d_flush_err_dev(false)
}

fn get(c: &AtomicU64) -> u64 {
    c.load(Ordering::Relaxed)
}

/// 全量快照（用于「每个操作前后的增量」测量，而不是只看最终累计）。
#[derive(Clone, Copy, Default)]
pub struct Totals {
    pub a_calls: u64,
    pub a_bytes: u64,
    pub a_rcalls: u64,
    pub a_rbytes: u64,
    pub b_hit_r: u64,
    pub b_miss_r: u64,
    pub b_rsec: u64,
    pub b_hit_w: u64,
    pub b_miss_w: u64,
    pub b_rmw: u64,
    pub b_wsec: u64,
    pub c_rreq: u64,
    pub c_rsec: u64,
    pub c_wreq: u64,
    pub c_wsec: u64,
    pub d_rreq: u64,
    pub d_rsec: u64,
    pub d_wreq: u64,
    pub d_wsec: u64,
    pub d_flush: u64,
    /// flush 成功完成 / 返回错误（M1 持久化闭环验收用）。
    pub d_flush_ok: u64,
    pub d_flush_err: u64,
}

pub fn totals() -> Totals {
    Totals {
        a_calls: get(&VFS_WRITE_CALLS),
        a_bytes: get(&VFS_WRITE_BYTES),
        a_rcalls: get(&VFS_READ_CALLS),
        a_rbytes: get(&VFS_READ_BYTES),
        b_hit_r: get(&PC_HIT_R),
        b_miss_r: get(&PC_MISS_R),
        b_rsec: get(&L2_READ_SECTORS),
        b_hit_w: get(&PC_HIT_W),
        b_miss_w: get(&PC_MISS_W),
        b_rmw: get(&RMW_READ_SECTORS),
        b_wsec: get(&L2_WRITE_SECTORS),
        c_rreq: get(&L3_READ_REQ),
        c_rsec: get(&L3_READ_SECTORS),
        c_wreq: get(&L3_WRITE_REQ),
        c_wsec: get(&L3_WRITE_SECTORS),
        d_rreq: get(&L4_READ_REQ),
        d_rsec: get(&L4_READ_SECTORS),
        d_wreq: get(&L4_WRITE_REQ),
        d_wsec: get(&L4_WRITE_SECTORS),
        d_flush: get(&L4_FLUSH_REQ),
        d_flush_ok: get(&L4_FLUSH_OK),
        d_flush_err: get(&L4_FLUSH_ERR),
    }
}

/// 两个快照的差（用于单次操作的增量）。
pub fn delta(before: &Totals, after: &Totals) -> Totals {
    Totals {
        a_calls: after.a_calls - before.a_calls,
        a_bytes: after.a_bytes - before.a_bytes,
        a_rcalls: after.a_rcalls - before.a_rcalls,
        a_rbytes: after.a_rbytes - before.a_rbytes,
        b_hit_r: after.b_hit_r - before.b_hit_r,
        b_miss_r: after.b_miss_r - before.b_miss_r,
        b_rsec: after.b_rsec - before.b_rsec,
        b_hit_w: after.b_hit_w - before.b_hit_w,
        b_miss_w: after.b_miss_w - before.b_miss_w,
        b_rmw: after.b_rmw - before.b_rmw,
        b_wsec: after.b_wsec - before.b_wsec,
        c_rreq: after.c_rreq - before.c_rreq,
        c_rsec: after.c_rsec - before.c_rsec,
        c_wreq: after.c_wreq - before.c_wreq,
        c_wsec: after.c_wsec - before.c_wsec,
        d_rreq: after.d_rreq - before.d_rreq,
        d_rsec: after.d_rsec - before.d_rsec,
        d_wreq: after.d_wreq - before.d_wreq,
        d_wsec: after.d_wsec - before.d_wsec,
        d_flush: after.d_flush - before.d_flush,
        d_flush_ok: after.d_flush_ok - before.d_flush_ok,
        d_flush_err: after.d_flush_err - before.d_flush_err,
    }
}

/// 输出一组计数（绝对量或窗口差值，由调用者决定）。
fn print_all(tag: &str, t: &Totals, primary: &DevStats, shadow: &DevStats) {
    platform::println!("[blkstat] ===== begin {} =====", tag);
    platform::println!(
        "[blkstat] A_vfs     write_calls={} write_bytes={} read_calls={} read_bytes={}",
        t.a_calls, t.a_bytes, t.a_rcalls, t.a_rbytes
    );
    platform::println!(
        "[blkstat] B_cache   read_hit={} read_miss={} write_hit={} write_miss={}",
        t.b_hit_r, t.b_miss_r, t.b_hit_w, t.b_miss_w
    );
    platform::println!(
        "[blkstat] B_sector  read={} write={} write_bytes={} rmw_read={}",
        t.b_rsec, t.b_wsec, t.b_wsec * 512, t.b_rmw
    );
    platform::println!(
        "[blkstat] C_lowblk  read_req={} read_sectors={} write_req={} write_sectors={}",
        t.c_rreq, t.c_rsec, t.c_wreq, t.c_wsec
    );
    // 兼容旧口径：D_virtio 是两块盘的合计；论文与实验请用下面两行分开的数字。
    platform::println!(
        "[blkstat] D_virtio  read_req={} read_sectors={} write_req={} write_sectors={} flush_req={} flush_ok={} flush_err={}",
        primary.rreq + shadow.rreq,
        primary.rsec + shadow.rsec,
        primary.wreq + shadow.wreq,
        primary.wsec + shadow.wsec,
        primary.flush_req + shadow.flush_req,
        primary.flush_ok + shadow.flush_ok,
        primary.flush_err + shadow.flush_err
    );
    platform::println!(
        "[blkstat] D_primary read_req={} read_sectors={} write_req={} write_sectors={} write_bytes={} flush_req={} flush_ok={} flush_err={}",
        primary.rreq,
        primary.rsec,
        primary.wreq,
        primary.wsec,
        primary.write_bytes(),
        primary.flush_req,
        primary.flush_ok,
        primary.flush_err
    );
    platform::println!(
        "[blkstat] D_shadow  read_req={} read_sectors={} write_req={} write_sectors={} write_bytes={} flush_req={} flush_ok={} flush_err={}",
        shadow.rreq,
        shadow.rsec,
        shadow.wreq,
        shadow.wsec,
        shadow.write_bytes(),
        shadow.flush_req,
        shadow.flush_ok,
        shadow.flush_err
    );
    platform::println!("[blkstat] ===== end {} =====", tag);
}

/// 一次性输出全部计数器（累计值，进程寿命内单调递增）。
pub fn dump(tag: &str) {
    let (primary, shadow) = dev_totals();
    print_all(tag, &totals(), &primary, &shadow);
}

/// 输出一个测量窗口的差值（`begin_window()` 之后到现在的增量）。
pub fn dump_window(tag: &str, w: &Window) {
    let (t, primary, shadow) = window_delta(w);
    print_all(tag, &t, &primary, &shadow);
}


// ─────────────────────── TAC-1.5 只读探针（M2.3-D） ───────────────────────
// 目的：回答"同一次 write() 内部的相邻页请求，还能合法合并掉多少"。
// 约束：只记录，不参与任何决策、不改写入路径与顺序；关闭时只有一次 relaxed load。
// 记录点：VirtIOBlkWrapper::write_block（真实设备提交点），不是上层调用点。

use core::sync::atomic::{AtomicBool, AtomicU32};

pub const PROBE_CAP: usize = 512;

#[derive(Clone, Copy)]
pub struct ProbeRec {
    /// 第几次 `GenericBlockDevice::write()`（从 1 起），用于区分"同一次调用"
    pub call: u32,
    /// 起始扇区（LBA）
    pub lba: u64,
    /// 扇区数
    pub nsec: u16,
    /// 1 = meta 区（lba < 16），0 = 数据
    pub is_meta: u8,
}

const EMPTY_REC: ProbeRec = ProbeRec { call: 0, lba: 0, nsec: 0, is_meta: 0 };

struct ProbeBuf {
    n: usize,
    recs: [ProbeRec; PROBE_CAP],
}

static PROBE: spin::Mutex<ProbeBuf> = spin::Mutex::new(ProbeBuf {
    n: 0,
    recs: [EMPTY_REC; PROBE_CAP],
});
static PROBE_ON: AtomicBool = AtomicBool::new(false);
static PROBE_CALL: AtomicU32 = AtomicU32::new(0);
static PROBE_DROPPED: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn probe_enabled() -> bool {
    PROBE_ON.load(Ordering::Relaxed)
}

pub fn probe_set(on: bool) {
    PROBE_ON.store(on, Ordering::SeqCst);
}

pub fn probe_reset() {
    PROBE.lock().n = 0;
    PROBE_CALL.store(0, Ordering::SeqCst);
    PROBE_DROPPED.store(0, Ordering::SeqCst);
}

/// 在 `GenericBlockDevice::write` 入口调用：给本次写分配一个调用号。
/// 只在探针开启时递增，关闭时是一次 relaxed load。
#[inline]
pub fn probe_call_begin() {
    if probe_enabled() {
        PROBE_CALL.fetch_add(1, Ordering::Relaxed);
    }
}

/// 在真实设备提交点调用：记录一次设备写请求。影子盘不记（否则同一请求会被记两次）。
pub fn probe_dev_write(shadow: bool, lba: u64, nsec: usize) {
    if shadow || !probe_enabled() {
        return;
    }
    let call = PROBE_CALL.load(Ordering::Relaxed);
    let mut b = PROBE.lock();
    if b.n >= PROBE_CAP {
        drop(b);
        PROBE_DROPPED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let idx = b.n;
    b.recs[idx] = ProbeRec {
        call,
        lba,
        nsec: nsec as u16,
        is_meta: if lba < 16 { 1 } else { 0 },
    };
    b.n = idx + 1;
}

pub fn probe_len() -> usize {
    PROBE.lock().n
}

pub fn probe_get(i: usize) -> Option<ProbeRec> {
    let b = PROBE.lock();
    if i < b.n {
        Some(b.recs[i])
    } else {
        None
    }
}

pub fn probe_dropped() -> u64 {
    PROBE_DROPPED.load(Ordering::Relaxed)
}

// ——— selector 66 专用：捕获「上层交给 write() 的字节」，作为设备内容的独立 oracle ———
//
// 只在 `capture_set` 之后、且探针开启时工作；未开启时 `write()` 里只有一次
// relaxed load + 分支。缓冲区由测试侧用 Vec 申请（不占 .bss，不改变堆起点）。
static CAP_PTR: AtomicUsize = AtomicUsize::new(0);
static CAP_CAP: AtomicUsize = AtomicUsize::new(0);
static CAP_LEN: AtomicUsize = AtomicUsize::new(0);
static CAP_OFF: AtomicUsize = AtomicUsize::new(0);
static CAP_BEST: AtomicUsize = AtomicUsize::new(0);

pub fn capture_set(ptr: usize, cap: usize) {
    CAP_PTR.store(ptr, Ordering::SeqCst);
    CAP_CAP.store(cap, Ordering::SeqCst);
    CAP_LEN.store(0, Ordering::SeqCst);
    CAP_OFF.store(0, Ordering::SeqCst);
    CAP_BEST.store(0, Ordering::SeqCst);
}

/// 记录本批写入中**最大的一次**负载：一次提交里最大的调用就是数据页调用
/// （meta 调用只有 4 KiB，单扇区调用更小）。
pub fn capture_write(offset: usize, buf: &[u8]) {
    let ptr = CAP_PTR.load(Ordering::Relaxed);
    if ptr == 0 || !probe_enabled() {
        return;
    }
    let cap = CAP_CAP.load(Ordering::Relaxed);
    if buf.len() > cap || buf.len() <= CAP_BEST.load(Ordering::Relaxed) {
        return;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(buf.as_ptr(), ptr as *mut u8, buf.len());
    }
    CAP_LEN.store(buf.len(), Ordering::Relaxed);
    CAP_OFF.store(offset, Ordering::Relaxed);
    CAP_BEST.store(buf.len(), Ordering::Relaxed);
}

// ——— TAC-1.5（C 路径）只读统计与合并开关 ———
//
// 三个计数字段**不参与任何生产决策**：只累加、只被测试读取。
// 默认**关闭**（M2-2 / E-05）：默认 ON 会让默认构建的回归也走合并路径，
// 使"TAC-1 单独成立"的复验失去基线；测试要跑 C 路径必须显式
// `tac15_set_enabled(true)`，对照（selector 82）用 `false`。
static TAC15_ON: AtomicBool = AtomicBool::new(false);
static TAC15_MERGE_HIT: AtomicU64 = AtomicU64::new(0);
static TAC15_RMW_PAGES: AtomicU64 = AtomicU64::new(0);
static TAC15_FB_SINGLE: AtomicU64 = AtomicU64::new(0);
static TAC15_FB_CAP: AtomicU64 = AtomicU64::new(0);
static TAC15_FB_ALLOC: AtomicU64 = AtomicU64::new(0);
static TAC15_FB_REVERIFY: AtomicU64 = AtomicU64::new(0);
static TAC15_FB_TOTAL: AtomicU64 = AtomicU64::new(0);

pub const TAC15_FB_SINGLE_PAGE: u8 = 1;
pub const TAC15_FB_OVER_CAP: u8 = 2;
pub const TAC15_FB_ALLOC_FAIL: u8 = 3;
pub const TAC15_FB_REVERIFY_FAIL: u8 = 4;

pub fn tac15_set_enabled(on: bool) {
    TAC15_ON.store(on, Ordering::SeqCst);
}

#[inline]
pub fn tac15_enabled() -> bool {
    TAC15_ON.load(Ordering::Relaxed)
}

pub fn tac15_note_merge(rmw_pages: usize) {
    TAC15_MERGE_HIT.fetch_add(1, Ordering::Relaxed);
    TAC15_RMW_PAGES.fetch_add(rmw_pages as u64, Ordering::Relaxed);
}

pub fn tac15_note_fallback(reason: u8) {
    match reason {
        TAC15_FB_SINGLE_PAGE => TAC15_FB_SINGLE.fetch_add(1, Ordering::Relaxed),
        TAC15_FB_OVER_CAP => TAC15_FB_CAP.fetch_add(1, Ordering::Relaxed),
        TAC15_FB_ALLOC_FAIL => TAC15_FB_ALLOC.fetch_add(1, Ordering::Relaxed),
        TAC15_FB_REVERIFY_FAIL => TAC15_FB_REVERIFY.fetch_add(1, Ordering::Relaxed),
        _ => 0,
    };
    TAC15_FB_TOTAL.fetch_add(1, Ordering::Relaxed);
}

pub fn tac15_reset() {
    TAC15_MERGE_HIT.store(0, Ordering::SeqCst);
    TAC15_RMW_PAGES.store(0, Ordering::SeqCst);
    TAC15_FB_SINGLE.store(0, Ordering::SeqCst);
    TAC15_FB_CAP.store(0, Ordering::SeqCst);
    TAC15_FB_ALLOC.store(0, Ordering::SeqCst);
    TAC15_FB_REVERIFY.store(0, Ordering::SeqCst);
    TAC15_FB_TOTAL.store(0, Ordering::SeqCst);
}

/// `(merge_hit, rmw_pages, fallback_total, single, over_cap, alloc_fail, reverify_fail)`
pub fn tac15_stats() -> (u64, u64, u64, u64, u64, u64, u64) {
    (
        TAC15_MERGE_HIT.load(Ordering::Relaxed),
        TAC15_RMW_PAGES.load(Ordering::Relaxed),
        TAC15_FB_TOTAL.load(Ordering::Relaxed),
        TAC15_FB_SINGLE.load(Ordering::Relaxed),
        TAC15_FB_CAP.load(Ordering::Relaxed),
        TAC15_FB_ALLOC.load(Ordering::Relaxed),
        TAC15_FB_REVERIFY.load(Ordering::Relaxed),
    )
}

/// 返回 `(offset, len, ptr)`；`len == 0` 表示没有捕获到。
pub fn capture_get() -> (usize, usize, *const u8) {
    (
        CAP_OFF.load(Ordering::Relaxed),
        CAP_LEN.load(Ordering::Relaxed),
        CAP_PTR.load(Ordering::Relaxed) as *const u8,
    )
}
