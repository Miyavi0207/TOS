//! M1.5 崩溃注入：**故障点**与**易失/持久双镜像模型**（两层，必须分开）。
//!
//! ## 为什么需要两层
//! 已经实测确认：直接 `SIGKILL` QEMU **不能让数据消失**——QEMU 用 `pwrite()` 写宿主文件，
//! 数据进的是宿主页缓存，杀进程不影响它落盘（三种 cache 模式下 fsync/对照组的镜像哈希完全相同）。
//! 所以"杀 QEMU"只能做到**故障点定位**，做不到**断电语义**。
//!
//! 因此这里分成两层：
//!
//! 1. **故障点层**（本模块的 `arm/on_flush_success`）：在指定序号的屏障完成后**原地自旋**，
//!    精确停在"数据页已持久化、meta 未写"这类位置上。
//! 2. **易失性存储模型**（`record_sector` + 影子盘）：把设备内容显式拆成
//!    - `volatile`：所有已发出的写（含未过屏障的）；
//!    - `durable`：**最后一次 FLUSH 成功时**的快照。
//!    每次 `record_sector` 把扇区内容记进 `PENDING`；`on_flush_success` 才把它们复制到影子盘。
//!
//! 崩溃后宿主机用 `durable`（影子盘）覆盖 `volatile`（DB 盘）再重启，
//! 就得到了"丢掉未刷写缓存"的真实崩溃状态。**这比杀进程严格**：它真的丢掉了未持久化的写。
//!
//! ## 边界（不许含糊）
//! - 这是**模拟**设备易失缓存，不是真实硬件掉电测试。结论只能写成"在模拟持久化模型下成立"。
//! - 影子盘只用于崩溃实验（`crash_test` 构建 + 第三块盘），正常测量构建不会走到这里。

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ksync::Mutex;

/// 是否启用崩溃实验（由探针在注入前打开）。关闭时 `record_sector` 是空操作，零开销路径。
static ENABLED: AtomicBool = AtomicBool::new(false);
/// 已完成（设备确认）的屏障计数。
static BARRIER_SEQ: AtomicUsize = AtomicUsize::new(0);
/// 目标屏障序号：`on_flush_success` 里序号命中即自旋。0 = 未设目标。
static TARGET: AtomicUsize = AtomicUsize::new(0);
/// 自上次成功屏障以来写入过的扇区（`volatile` 增量）。
static PENDING: Mutex<Vec<(usize, [u8; 512])>> = Mutex::new(Vec::new());
/// 最近一次屏障**实际固化**的扇区数（= 该次 FLUSH 的规模，不是全过程累计）。
static LAST_FLUSH_SECTORS: AtomicUsize = AtomicUsize::new(0);
/// 自启用以来**实际固化**的扇区数累计。
static CUM_DURABLE_SECTORS: AtomicUsize = AtomicUsize::new(0);
/// 最近 8 次屏障的 (序号, 本次扇区数)，用于区分 PRE 与 COMMIT 两个阶段。
static RING: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
/// 命中故障点时**允许固化**的前导扇区数；`usize::MAX` = 正常固化全部（无撕裂）。
static TORN_KEEP: AtomicUsize = AtomicUsize::new(usize::MAX);
/// 字节级撕裂长度（`usize::MAX` = 不启用）。启用时优先于 `TORN_KEEP`。
static TORN_BYTES: AtomicUsize = AtomicUsize::new(usize::MAX);
/// 故障点**语义**：0 = 未设，1 = 数据页屏障（pending 含 ≥16 号扇区），2 = meta 屏障（pending 全在 <16 号扇区）。
///
/// 为什么不用"第几次屏障"来定位：留痕实测显示一次提交之间存在**carry 0 个扇区**的屏障，
/// 单纯按序号 +1/+2 会打偏（打到空屏障上），"PRE/COMMIT"的语义就失去意义。
static SITE: AtomicUsize = AtomicUsize::new(0);
/// 0 = off; otherwise stop immediately before the matching device FLUSH.
/// Unlike `SITE`, this deliberately leaves the pending writes out of the durable shadow.
static BEFORE_FLUSH_SITE: AtomicUsize = AtomicUsize::new(0);
/// meta 页占据的扇区数：两个 4 KiB 页 = 起始 8 KiB = 16 个 512B 扇区。
const META_SECTORS: usize = 16;
/// **字节级撕裂**：命中故障点时，只把第一个待落扇区的前 N 个字节写进 durable，其余全丢。
///
/// 为什么需要它：`Meta` 结构体（含 32B SHA3）不超过 120B，全部落在**第 0 个扇区**里，
/// 4 KiB 页剩下的 7 个扇区是填充。因此"只落前 k 个 512B 扇区"这个模型（k≥1）
/// **等价于把整个 meta 完整落盘**，测不出撕裂。真正的撕裂只能是扇区内部的。
/// 影子盘写入函数（`durable` 镜像的落点）。
///
/// 用**函数指针**而不是保存设备对象：`dyn LowBlockDevice` 没有 `Sync`，
/// 放进 `static` 需要一堆 unsafe；而设备本身由 devices 层用 `Arc<GenericBlockDevice>` 持有，
/// 这里只要一个"把扇区写到影子盘"的瘦动作。
static SHADOW_WRITER: AtomicUsize = AtomicUsize::new(0);
static SHADOW_WRITE_PARTIAL: AtomicUsize = AtomicUsize::new(0);

pub fn set_shadow_writer(f: fn(usize, &[u8])) {
    SHADOW_WRITER.store(f as usize, Ordering::SeqCst);
}

/// 把一个扇区的**前 `len` 个字节**写进 durable（其余字节保持旧值）。
fn shadow_write_partial(id: usize, buf: &[u8]) {
    let addr = SHADOW_WRITE_PARTIAL.load(Ordering::SeqCst);
    if addr != 0 {
        // SAFETY：只可能由 `set_shadow_write_partial` 存入同一签名的函数指针。
        let f: fn(usize, &[u8]) = unsafe { core::mem::transmute(addr) };
        f(id, buf);
    }
}

pub fn set_shadow_write_partial(f: fn(usize, &[u8])) {
    SHADOW_WRITE_PARTIAL.store(f as usize, Ordering::SeqCst);
}

fn shadow_write(id: usize, buf: &[u8]) {
    let addr = SHADOW_WRITER.load(Ordering::SeqCst);
    if addr != 0 {
        // SAFETY：只可能由 `set_shadow_writer` 存入同一签名的函数指针。
        let f: fn(usize, &[u8]) = unsafe { core::mem::transmute(addr) };
        f(id, buf);
    }
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::SeqCst);
}

#[inline]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// 当前屏障序号（探针用它算"下一个屏障是第几次"）。
#[inline]
pub fn barrier_seq() -> usize {
    BARRIER_SEQ.load(Ordering::SeqCst)
}

/// 最后一次屏障固化的扇区数（区分 PRE / COMMIT 阶段用）。
#[inline]
pub fn last_flush_sectors() -> usize {
    LAST_FLUSH_SECTORS.load(Ordering::SeqCst)
}

/// 启用以来固化扇区累计。
#[inline]
pub fn cum_durable_sectors() -> usize {
    CUM_DURABLE_SECTORS.load(Ordering::SeqCst)
}

/// 最近若干次屏障的 `(序号, 固化扇区数)`。
pub fn barrier_ring() -> Vec<(usize, usize)> {
    RING.lock().clone()
}

/// 在**第 `seq` 次**屏障完成后自旋（`seq` 为绝对序号）。固化全部待落扇区。
pub fn arm_at(seq: usize) {
    TORN_KEEP.store(usize::MAX, Ordering::SeqCst);
    SITE.store(0, Ordering::SeqCst);
    BEFORE_FLUSH_SITE.store(0, Ordering::SeqCst);
    TARGET.store(seq, Ordering::SeqCst);
}

/// **撕裂写模型**：在第 `seq` 次屏障处只固化待落扇区中**前 `keep` 个**，其余丢弃，然后自旋。
///
/// `keep == 0` 就是"屏障完全没完成"（meta 全丢）；`0 < keep < n` 模拟
/// "meta 页跨多个 512B 扇区，只有前若干扇区落到介质上"的撕裂写。
/// 扇区按**写出顺序**保留前导段，这与 write-through 的发出顺序一致。
pub fn arm_torn(seq: usize, keep: usize) {
    TORN_KEEP.store(keep, Ordering::SeqCst);
    SITE.store(0, Ordering::SeqCst);
    BEFORE_FLUSH_SITE.store(0, Ordering::SeqCst);
    TARGET.store(seq, Ordering::SeqCst);
}

/// 按**语义**武装故障点：
/// - `Site::Data`：pending 里出现 ≥16 号扇区（即数据页已写出）的那次屏障；
/// - `Site::Meta`：pending 非空且全部落在 <16 号扇区（即 meta 页写出、数据页已在前面屏障落盘）的那次屏障。
/// `keep` 是该次屏障允许固化的前导扇区数（`usize::MAX` = 全固化，只停机不撕裂）。
pub fn arm_site(site: Site, keep: usize) {
    TORN_BYTES.store(usize::MAX, Ordering::SeqCst);
    TORN_KEEP.store(keep, Ordering::SeqCst);
    BEFORE_FLUSH_SITE.store(0, Ordering::SeqCst);
    TARGET.store(0, Ordering::SeqCst);
    SITE.store(site as usize, Ordering::SeqCst);
}

/// 同上，但命中时只落**第一个待落扇区的前 `bytes` 个字节**（扇区级撕裂的严格版本）。
pub fn arm_site_torn_bytes(site: Site, bytes: usize) {
    TORN_KEEP.store(usize::MAX, Ordering::SeqCst);
    TORN_BYTES.store(bytes, Ordering::SeqCst);
    BEFORE_FLUSH_SITE.store(0, Ordering::SeqCst);
    TARGET.store(0, Ordering::SeqCst);
    SITE.store(site as usize, Ordering::SeqCst);
}

/// Stop before the selected flush reaches the device. The DBFS image may already
/// contain write-through sectors, but the shadow remains at the previous durable
/// point; restoring it models loss of volatile device-cache contents.
pub fn arm_site_before_flush(site: Site) {
    TARGET.store(0, Ordering::SeqCst);
    SITE.store(0, Ordering::SeqCst);
    BEFORE_FLUSH_SITE.store(site as usize, Ordering::SeqCst);
}

/// Called by the tracked DBFS block device immediately before issuing FLUSH.
pub fn before_flush() {
    if !enabled() {
        return;
    }
    let target = BEFORE_FLUSH_SITE.load(Ordering::SeqCst);
    if target == 0 {
        return;
    }
    let (pending, has_data) = {
        let p = PENDING.lock();
        (p.len(), p.iter().any(|(id, _)| *id >= META_SECTORS))
    };
    let hit = match target {
        1 => has_data,
        2 => pending > 0 && !has_data,
        _ => false,
    };
    if !hit {
        return;
    }
    if BEFORE_FLUSH_SITE
        .compare_exchange(target, 0, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    platform::println!(
        "[crash] FAULT_INJECT_PRE_FLUSH site={} pending_sectors={} durable_shadow_unchanged=1 -> spinning",
        if target == 1 { "DATA" } else { "META" },
        pending
    );
    loop {
        core::hint::spin_loop();
    }
}

/// 故障点语义。
#[derive(Clone, Copy)]
pub enum Site {
    Data = 1,
    Meta = 2,
}

/// 清掉故障点与撕裂设置（判卷 boot 用，避免恢复过程被拦）。
pub fn disarm() {
    TARGET.store(0, Ordering::SeqCst);
    SITE.store(0, Ordering::SeqCst);
    BEFORE_FLUSH_SITE.store(0, Ordering::SeqCst);
    TORN_KEEP.store(usize::MAX, Ordering::SeqCst);
}

/// 相对当前序号偏移 `delta` 的屏障（1 = 下一个，2 = 下下个）。
pub fn arm_next(delta: usize) {
    TARGET.store(barrier_seq() + delta, Ordering::SeqCst);
}

/// 记录一个"已发出但尚未过屏障"的扇区内容（易失层）。
#[inline]
pub fn record_sector(id: usize, buf: &[u8]) {
    if !enabled() {
        return;
    }
    let mut p = PENDING.lock();
    if let Some(slot) = p.iter_mut().find(|(sid, _)| *sid == id) {
        slot.1.copy_from_slice(&buf[..512]);
    } else {
        let mut b = [0u8; 512];
        b.copy_from_slice(&buf[..512]);
        p.push((id, b));
    }
}

/// 屏障成功返回时调用：先把易失增量落到 `durable`（影子盘），再判断是否命中故障点。
///
/// 顺序很重要：**先固化再自旋**。这样 P2（PRE 之后）时刻的 `durable` 恰好等于
/// "数据页已持久化 + meta 仍是旧的"，正是我们要判卷的那个状态。
pub fn on_flush_success() {
    if !enabled() {
        return;
    }
    let drained: Vec<(usize, [u8; 512])> = {
        let mut p = PENDING.lock();
        core::mem::take(&mut *p)
    };
    let n = drained.len();
    let first_pending_lba = drained.first().map(|(id, _)| *id).unwrap_or(usize::MAX);
    let seq = BARRIER_SEQ.load(Ordering::SeqCst) + 1;
    let target = TARGET.load(Ordering::SeqCst);
    let site = SITE.load(Ordering::SeqCst);
    let hit = if site != 0 {
        let has_data = drained.iter().any(|(id, _)| *id >= META_SECTORS);
        match site {
            1 => has_data,
            2 => n > 0 && !has_data,
            _ => false,
        }
    } else {
        target != 0 && seq == target
    };
    // 正常情形 keep == n；命中撕裂故障点时只保留前导 keep 个扇区。
    let tear_bytes = TORN_BYTES.load(Ordering::SeqCst);
    let keep = if hit {
        TORN_KEEP.load(Ordering::SeqCst).min(n)
    } else {
        n
    };
    if hit && tear_bytes != usize::MAX && n > 0 {
        // 字节级撕裂：第一个待落扇区只写前 tear_bytes 个字节（读-改-写），其余扇区全丢。
        let (id, buf) = &drained[0];
        let len = tear_bytes.min(512);
        shadow_write_partial(*id, &buf[..len]);
        for (id2, buf2) in drained.iter().skip(1) {
            let _ = (id2, buf2);
        }
    } else {
        for (id, buf) in drained.iter().take(keep) {
            shadow_write(*id, &buf[..]);
        }
    }
    let cum = CUM_DURABLE_SECTORS.fetch_add(keep, Ordering::SeqCst) + keep;
    LAST_FLUSH_SECTORS.store(keep, Ordering::SeqCst);
    {
        let mut r = RING.lock();
        r.push((seq, keep));
        if r.len() > 8 {
            let drop = r.len() - 8;
            r.drain(0..drop);
        }
    }
    BARRIER_SEQ.store(seq, Ordering::SeqCst);
    // 逐屏障留痕：把"crash 层看到的屏障"与"设备真正收到几次 FLUSH"并排记下来。
    // 两者若在同一屏障上不相等，说明这一层的屏障没有穿透到设备（挂载期就出现过）。
    platform::println!(
        "[crash] bar seq={} sectors={} first_pending_lba={} dev_flush={}",
        seq,
        keep,
        first_pending_lba,
        crate::blkstat::totals().d_flush
    );
    if hit {
        // 故障点：CPU 自旋，宿主机超时后 SIGKILL QEMU。
        platform::println!(
            "[crash] FAULT_INJECT seq={} this_flush_sectors={} dropped={} cum={} first_pending_lba={} tear_bytes={} -> spinning",
            seq,
            keep,
            n - keep,
            cum,
            first_pending_lba,
            if tear_bytes == usize::MAX { alloc::string::String::from("none") } else { alloc::format!("{}", tear_bytes) }
        );
        for (s, c) in RING.lock().iter() {
            platform::println!("[crash]   barrier {} -> {} sectors", s, c);
        }
        loop {
            core::hint::spin_loop();
        }
    }
}
