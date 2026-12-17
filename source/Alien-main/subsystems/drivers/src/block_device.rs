use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    vec::Vec,
};
use core::{
    cmp::min,
    fmt::{Debug, Formatter},
    num::NonZeroUsize,
    ops::{Deref, DerefMut},
    ptr::NonNull,
    sync::atomic::{AtomicU8, AtomicUsize, Ordering},
};

use config::FRAME_SIZE;
use constants::{AlienResult, LinuxErrno};
use device_interface::{
    BlkInitState, BlockDevice, DeviceBase, FlushSupport, LowBlockDevice, SECTOR_SIZE,
};
use ksync::{Mutex, RwLock};
use lru::LruCache;
use mem::{alloc_frames, free_frames, try_alloc_frames};
use platform::config::{BLOCK_CACHE_FRAMES, CLOCK_FREQ};
use shim::KTask;
use timer::read_timer;
use virtio_drivers::{
    device::blk::VirtIOBlk,
    transport::mmio::{MmioTransport, VirtIOHeader},
};
pub use visionfive2_sd::Vf2SdDriver;
use visionfive2_sd::{SDIo, SleepOps};

use crate::hal::HalImpl;
const PAGE_CACHE_SIZE: usize = FRAME_SIZE;

// =====================================================================================
// 块设备请求的公共契约校验（契约正文见 `device_interface::LowBlockDevice`）
//
// 背景：RAMDISK 后端原先用 `copy_from_slice` 隐式断言"缓冲区就是 512 字节"，
// 多扇区请求进来直接 panic（`source slice length (4096) does not match ... (512)`）。
// 这里把入参错误降级为可传播的 `EINVAL`，并把"形状"与"范围"分成两步，
// 使调用方能区分"请求本身非法"与"设备失败"（后者必须是 `EIO`）。
// =====================================================================================

/// 校验区间 `[offset, offset + len)` **在 `usize` 内可表示**（M2-2 rev2 / D-15）。
///
/// 为什么单独一层、且放在页缓存入口最前面：`GenericBlockDevice::{read,write}` 后面
/// 的每一步（`page_id * PAGE_CACHE_SIZE`、`offset + len`、`+ byte_end + 511`、切片索引）
/// 都是裸算术。只要终点不可表示，这些式子会在**后端校验之前**先回绕，回绕值看起来
/// 仍是一个合法的页号 / 扇区号，于是错误会以"写到别处"或 panic 的形式出现。
///
/// 语义：**输入范围无效**，与"优化条件不满足"不同——调用方不得把它当成"换个路径再试"。
///
/// 两个判据：
/// 1. `offset + len` 可表示；
/// 2. `offset + len - 1 + SECTOR` 可表示（扇区间隔取整的上界）。
///
/// 与容量无关：容量不可信（VF2 的 32 GiB 是假设值）时这两条仍然成立。
pub(crate) fn validate_span_representable(offset: usize, len: usize) -> AlienResult<()> {
    let end = offset.checked_add(len).ok_or(LinuxErrno::EINVAL)?;
    if len == 0 {
        return Ok(());
    }
    // 上界取整：`ceil((offset+len)/512) * 512` 的最后一个字节必须可表示。
    (end - 1).checked_add(SECTOR_SIZE).ok_or(LinuxErrno::EINVAL)?;
    Ok(())
}

/// 校验请求**形状**，返回本次请求覆盖的扇区数 `nsec = len / SECTOR_SIZE`。
///
/// 失败条件（一律 `EINVAL`，绝不 panic）：`len == 0`；`len % SECTOR_SIZE != 0`。
pub(crate) fn validate_req_shape(len: usize) -> AlienResult<usize> {
    if len == 0 || len % SECTOR_SIZE != 0 {
        return Err(LinuxErrno::EINVAL.into());
    }
    Ok(len / SECTOR_SIZE)
}

/// 校验请求**地址区间不溢出**：`block_id + nsec` 必须能在 `usize` 内表示。
///
/// 为什么单列一步：**形状合法不代表地址合法**。`block_id = usize::MAX` 配一个 512 B
/// 请求，形状完全合法，但 `block_id + 1` 会回绕到 0——一个"合法 LBA"。
/// 这个检查**与容量是否已知无关**：即使 `capacity_is_verified == false`（VF2），
/// 也必须做，否则回绕会把写请求打到设备开头。
pub(crate) fn validate_req_span(block_id: usize, nsec: usize) -> AlienResult<()> {
    block_id.checked_add(nsec).ok_or(LinuxErrno::EINVAL)?;
    Ok(())
}

/// 校验请求**范围**：`[block_id, block_id + nsec)` 必须落在 `[0, cap_sectors)`。
///
/// 失败条件（一律 `EINVAL`）：`block_id + nsec` 溢出（见 [`validate_req_span`]）；
/// 或终点越过 `cap_sectors`。
///
/// **前置条件**：调用方必须已确认 `cap_sectors` 是真实容量
/// （`LowBlockDevice::capacity_is_verified() == true`）。
/// 用假设容量调用本函数会给出"越界已被拒绝"的假结论。
pub(crate) fn validate_req_range(
    block_id: usize,
    nsec: usize,
    cap_sectors: usize,
) -> AlienResult<()> {
    validate_req_span(block_id, nsec)?;
    // 上一步已排除溢出，这里可以安全相加。
    if block_id + nsec > cap_sectors {
        return Err(LinuxErrno::EINVAL.into());
    }
    Ok(())
}

/// 形状校验 + 溢出校验 + （可选）范围校验的组合入口。
///
/// - **溢出校验总是执行**：地址回绕是纯粹的逻辑错误，与后端能力无关；
/// - `cap_verified == false` 时**只跳过与容量的比较**：此时 `cap_sectors` 是假设值，
///   拿它判边界只会制造虚假安全感（VF2 当前即属此列，见 `VF2SDDriver`）。
pub(crate) fn check_sector_req(
    block_id: usize,
    len: usize,
    cap_sectors: usize,
    cap_verified: bool,
) -> AlienResult<usize> {
    let nsec = validate_req_shape(len)?;
    if cap_verified {
        validate_req_range(block_id, nsec, cap_sectors)?;
    } else {
        validate_req_span(block_id, nsec)?;
    }
    Ok(nsec)
}

/// 异步等待者状态（R1 三态原子机）。
///
/// - `WAIT_RUNNING`：请求已提交、等待者已入队，但「是否挂起」尚未决断；
/// - `WAIT_PARKED`：已决断为挂起，等待中断侧唤醒；
/// - `WAIT_WOKEN`：已被唤醒（由中断侧或提交侧续跑），之后绝不再重复唤醒。
///
/// 关键不变量：唤醒动作（中断侧 `to_wakeup + put_task`）**仅当** `swap(WOKEN)`
/// 的返回值是 `WAIT_PARKED` 时才执行。这样无论「中断先到」还是「提交方先决断」，
/// 唤醒最多发生一次，彻底消除 R1 的「双重入队 -> 任务被恢复两次 -> 二次 complete panic」。
const WAIT_RUNNING: u8 = 0;
const WAIT_PARKED: u8 = 1;
const WAIT_WOKEN: u8 = 2;

/// 异步等待者（替代原 `Arc<dyn KTask>` 直接入队）。
///
/// 携带三态原子 `state`，使「是否需要挂起」的判据从易错的 `TaskState`
/// （`to_wakeup()` 会把它改回 Ready，无法区分）改为显式原子机。
struct BlkWait {
    task: Arc<dyn KTask>,
    state: AtomicU8,
}

pub struct GenericBlockDevice {
    device: Box<dyn LowBlockDevice>,
    cache: Mutex<LruCache<usize, FrameTracker>>,
    /// 脏页表（页号）。由 `write` 在修改缓存页后 push；LRU 淘汰与 `flush()` 只回写其中的页。
    ///
    /// 上游（`950ccd84`）已声明该字段、并在两处淘汰路径里 `retain` 它，但**全仓没有任何 push**
    /// ⇒ 恒为空 ⇒ 淘汰时无条件回写（连从未修改过的干净页也回写）。此处补上 push，
    /// 使该字段从僵尸字段变成可用原语。
    ///
    /// 锁序：恒为 `cache` → `dirty`（先持 `cache`，再取 `dirty`）。
    dirty: Mutex<Vec<usize>>,
    /// R1（S1）：**隔离页集合** —— 这些页的内容不可信（失败请求覆盖过的页）。
    ///
    /// 与 `dirty` 严格区分：`dirty` 是"改过的页"（成功写也会 push，用于淘汰回写）；
    /// `isolated` 是"内容不可信"（只用于拒绝读/写与禁止回填）。二者不可合并。
    ///
    /// 不变量：
    /// - I1 一旦加入，**实例生命周期内不清除**（不因 flush、不因后续写成功而清）；
    /// - I2 隔离动作结束时，这些页**不在 `cache` 中**；
    /// - I3 任何路径不得把它们回填进 `cache`；
    /// - I4 与 `io_write_failed` 互不替代。
    ///
    /// 容器用 `BTreeSet`：`alloc` 已在用（同文件的 `BTreeMap`），零新依赖，O(log n)。
    /// 锁序：`isolated` 是三者中**最后**取的一把（`cache` → `dirty` → `isolated`）；
    /// **禁止**持有 `isolated` 再取 `cache` 或 `dirty`（TicketMutex 无锁序检测，违序即死锁）。
    isolated: Mutex<BTreeSet<usize>>,
    /// 是否为"被崩溃实验跟踪的那块设备"（DBFS 的后端）。
    ///
    /// 只有它需要把 write-through 的扇区记进易失层、并在屏障成功时推进 `durable` 影子。
    /// 其它设备（/dev/sda、影子盘自己）必须为 false，否则会互相污染。
    crash_tracked: core::sync::atomic::AtomicBool,
    /// 写路径是否出现过设备 I/O 失败（F12，粘滞）。
    ///
    /// 置位条件：写穿失败、合并写失败、脏页淘汰回写失败。**只置不清**：
    /// 失败发生后，缓存里的新数据没有落到设备，后续写成功也不能证明旧数据已落盘。
    /// `flush()` 据此拒绝返回成功（否则 `fsync()` 会把未持久化读成已持久化）。
    /// 正常路径恒为 `false`，不参与计数、不改变任何 I/O 形状。
    io_write_failed: core::sync::atomic::AtomicBool,
}

#[derive(Debug)]
struct FrameTracker {
    ptr: usize,
}

impl FrameTracker {
    pub fn new(ptr: usize) -> Self {
        Self { ptr }
    }
}

impl Deref for FrameTracker {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        unsafe { core::slice::from_raw_parts(self.ptr as *const u8, FRAME_SIZE) }
    }
}

impl DerefMut for FrameTracker {
    fn deref_mut(&mut self) -> &mut Self::Target {
        unsafe { core::slice::from_raw_parts_mut(self.ptr as *mut u8, FRAME_SIZE) }
    }
}

impl Drop for FrameTracker {
    fn drop(&mut self) {
        free_frames(self.ptr as *mut u8, 1);
    }
}

/// TAC-1.5 暂存区：`frames` 个**连续**物理帧，`Drop` 时按同一 `frames` 归还。
///
/// 生命周期刻意绑定到作用域末尾：只有在 `write_block` 返回、且逐扇区崩溃记录
/// 也写完之后，才允许回收这块内存——设备请求完成前暂存区必须有效。
struct StageBuf {
    ptr: *mut u8,
    frames: usize,
}

impl StageBuf {
    /// 一次性申请 `frames` 个连续帧；失败返回 `None`（调用方据此整调用回退）。
    fn new(frames: usize) -> Option<Self> {
        let ptr = try_alloc_frames(frames)?;
        Some(Self { ptr, frames })
    }

    fn as_mut_slice(&mut self, len: usize) -> &mut [u8] {
        debug_assert!(len <= self.frames * FRAME_SIZE);
        unsafe { core::slice::from_raw_parts_mut(self.ptr, len) }
    }
}

impl Drop for StageBuf {
    fn drop(&mut self) {
        free_frames(self.ptr, self.frames);
    }
}

unsafe impl Send for GenericBlockDevice {}

unsafe impl Sync for GenericBlockDevice {}

impl GenericBlockDevice {
    pub fn new(device: Box<dyn LowBlockDevice>) -> Self {
        Self {
            device,
            cache: Mutex::new(LruCache::new(
                NonZeroUsize::new(BLOCK_CACHE_FRAMES).unwrap(),
            )),
            dirty: Mutex::new(Vec::new()),
            isolated: Mutex::new(BTreeSet::new()),
            crash_tracked: core::sync::atomic::AtomicBool::new(false),
            io_write_failed: core::sync::atomic::AtomicBool::new(false),
        }
    }

    /// 标记本设备为崩溃实验的跟踪对象（只应由 DBFS 后端调用）。
    pub fn set_crash_tracked(&self, on: bool) {
        self.crash_tracked
            .store(on, core::sync::atomic::Ordering::SeqCst);
    }

    /// 记录一次"写路径已发生设备 I/O 失败"（**粘滞**，直到重新挂载）。
    ///
    /// 为什么必须粘滞：写穿失败后，页缓存里的新数据**没有**落到设备；若 `flush()`
    /// 仍清脏表并返回 `Ok`，上层 `fsync()` 就会把"未持久化"读成"已持久化"。
    /// 一次失败之后，后续某个写成功并不能证明**旧**数据已经落盘，所以只置不清。
    /// 正常路径永远是 `false`，不参与任何计数或测量口径。
    fn note_io_write_failed(&self) {
        self.io_write_failed
            .store(true, core::sync::atomic::Ordering::SeqCst);
    }

    /// 整页装入：分配 1 帧后逐扇区 `read_block`，**设备失败即返回错误**（F12-1 / F12-4）。
    ///
    /// 原实现 `.unwrap()` 会把后端 EINVAL/EIO 变成内核 panic。这里在 `FrameTracker`
    /// 仍活着时提前返回：帧随 `Drop` 归还，页缓存**尚未被修改**（`put`/`push` 都还没
    /// 发生），因此失败既不留下半页，也不会伪造一次缓存命中。
    ///
    /// `b_l2_read_sectors` 只在整页读完时记一次：失败时并不存在"完成了一次整页读"。
    fn read_page_frame(&self, page_id: usize) -> AlienResult<FrameTracker> {
        let cache = alloc_frames(1);
        let mut frame = FrameTracker::new(cache as usize);
        let start_block = page_id * PAGE_CACHE_SIZE / 512;
        let end_block = start_block + PAGE_CACHE_SIZE / 512;
        for i in start_block..end_block {
            let target_buf = &mut frame[(i - start_block) * 512..(i - start_block + 1) * 512];
            self.device.read_block(i, target_buf)?;
        }
        crate::blkstat::b_l2_read_sectors((end_block - start_block) as u64);
        Ok(frame)
    }

    /// 脏页整页回写：失败返回错误，**不重试**（F12-2 / F12-3 / F12-5）。
    ///
    /// 多扇区写可能已经部分完成。整体重试会把"已落盘的前 k 个扇区"再写一遍，
    /// 并把一次真失败最终包装成成功。这里停在第一个失败处，把错误原样上抛；
    /// 脏标记由调用方保留——数据此刻仍只有内存这一份，绝不能当它已写回。
    fn writeback_frame(&self, page_id: usize, frame: &FrameTracker) -> AlienResult<()> {
        let start_block = page_id * PAGE_CACHE_SIZE / 512;
        let end_block = start_block + PAGE_CACHE_SIZE / 512;
        for i in start_block..end_block {
            let target_buf = &frame[(i - start_block) * 512..(i - start_block + 1) * 512];
            self.device.write_block(i, target_buf)?;
        }
        // [blkstat] B：脏页淘汰写入——只有整页写回成功才记。
        crate::blkstat::b_l2_write_sectors((end_block - start_block) as u64);
        Ok(())
    }

    /// 把已装好的页放进缓存，并处理"腾位"引起的脏页回写。
    ///
    /// 与原来的 `push` 只差在失败路径：`push` 淘汰时把旧页所有权交出来，写回失败就
    /// 只能把它丢掉——而那是这页**唯一**的副本。这里先 `pop_lru` 再 `put`：
    /// 写回失败时能把帧原样放回、保留脏标记，然后返回错误。
    ///
    /// 语义不变：仍只回写**脏页**（干净页与设备一致，回写纯属冗余）；
    /// 淘汰对象仍是 LRU 尾部，正常路径的 I/O 形状与计数与 `push` 完全一致。
    fn insert_page(
        &self,
        cache_lock: &mut LruCache<usize, FrameTracker>,
        page_id: usize,
        frame: FrameTracker,
    ) -> AlienResult<()> {
        // R1（S1）：隔离页不得回填（对未来的调用方兜底）。
        if self.is_isolated(page_id) {
            return Err(LinuxErrno::EIO.into());
        }
        while cache_lock.len() >= cache_lock.cap().get() {
            let Some((victim_id, victim)) = cache_lock.pop_lru() else {
                break;
            };
            // 锁序保持 `cache` → `dirty`（与本文件既有顺序一致；反序会死锁）。
            if self.dirty.lock().contains(&victim_id) {
                if let Err(e) = self.writeback_frame(victim_id, &victim) {
                    // 写回失败：放回缓存并保留脏标记，绝不随 `victim` 的 Drop 释放。
                    cache_lock.put(victim_id, victim);
                    self.note_io_write_failed();
                    return Err(e);
                }
                // 只有设备确认写回成功，才把它从脏表里删掉。
                self.dirty.lock().retain(|&x| x != victim_id);
            }
        }
        cache_lock.put(page_id, frame);
        Ok(())
    }

    /// 确保 `page_id` 在页缓存中；命中不读设备，缺页执行 TAC-1 原有 RMW。
    ///
    /// 这是 TAC-1 循环与 TAC-1.5 合并路径**共用**的唯一装页实现（R-a）：
    /// - 命中：只记 `b_hit_w`，不读、不改；
    /// - 缺页：记 `b_miss_w` → 分配 1 帧 → 逐扇区 `read_block`（8 次）→ 记
    ///   `b_rmw_read_sectors` → 插入；若腾位驱逐了脏页，按原逻辑回写并 `retain`。
    ///
    /// 与抽取前的唯一差别是**错误传播**（F12）：整页读或脏页回写失败时返回
    /// `Err(EIO)`，不再 panic；此时缓存里没有半页、脏表也没有被误删。
    fn ensure_page_present(
        &self,
        page_id: usize,
        cache_lock: &mut LruCache<usize, FrameTracker>,
    ) -> AlienResult<()> {
        // R1（S1）：隔离页不得装回缓存（防御性二道检查；写/读入口已预扫描）。
        if self.is_isolated(page_id) {
            return Err(LinuxErrno::EIO.into());
        }
        if cache_lock.contains(&page_id) {
            // [blkstat] B：页缓存命中（写路径）
            crate::blkstat::b_hit_w();
            return Ok(());
        }
        // [blkstat] B：页缓存未命中（写路径）——紧随其后的整页读就是为了 RMW
        crate::blkstat::b_miss_w();
        let frame = self.read_page_frame(page_id)?;
        // [blkstat] B：RMW 额外读（写命中缓存时不会有这段）
        crate::blkstat::b_rmw_read_sectors((PAGE_CACHE_SIZE / 512) as u64);
        self.insert_page(cache_lock, page_id, frame)?;
        Ok(())
    }

    /// TAC-1.5 v1（M2.3-D rev5，C 路径）：缺页 RMW 后整调用合并。
    ///
    /// 返回 `Ok(Some(()))`：本次 `write()` 已由合并路径完整完成（缓存、脏表、设备、
    /// 崩溃记录全部处理完毕）。
    /// 返回 `Ok(None)`：**优化条件不满足**（单页 / 超暂存区 / 分配失败 / 复核失败）——
    /// 没有进入合并状态，不标脏、不合并写、不记 sector；唯一可能的副作用是若干已在
    /// 缓存中的**干净**页（与 TAC-1 的 RMW 副作用同构）。调用方可以整调用回退 TAC-1。
    /// 返回 `Err(EINVAL)`：**入参算术溢出**（`offset + len` 或 `last_byte + SECTOR`
    /// 超出 `usize`）——这是**输入范围无效**，不是"优化条件不满足"。
    /// 必须立即失败，**禁止**回退 TAC-1：TAC-1 用的是同一套未加保护的裸算术，
    /// 把越界入参交给它只会把回绕搬到另一条路径上（见 roadmap D-15/D-17）。
    /// 返回 `Err(EIO)`（或后端原样错误）：**设备 I/O 失败**（F12-5）。同样**禁止**
    /// 回退 TAC-1：请求可能已经部分完成，重走逐页写穿只会重复写入并把真失败藏起来。
    ///
    /// 四道门：
    /// 1. `try_alloc_frames` 在任何缓存修改（含 RMW 填充）之前；失败即零副作用回退；
    /// 2. RMW 完成后重新核验全部驻留，缺一即整调用回退；
    /// 3. 组装阶段只 `get`（不 insert、不驱逐、不再 RMW）；
    /// 4. `record_sector` 仍逐扇区、升序，且位置在 `write_block` 之后。
    ///
    /// 区间恒等式：合并写出去的扇区区间
    /// `[floor(offset/512), ceil((offset+len)/512))` 与 TAC-1 逐页写穿的并集完全相同。
    fn tac15_try_merged_write(&self, buf: &[u8], offset: usize) -> AlienResult<Option<()>> {
        const SECTOR: usize = 512;
        /// 允许合并的最大字节数（不是每次都分配 16 页）。
        const STAGE_MAX: usize = 16 * PAGE_CACHE_SIZE;

        let len = buf.len();
        if len == 0 {
            crate::blkstat::tac15_note_fallback(crate::blkstat::TAC15_FB_SINGLE_PAGE);
            return Ok(None);
        }

        let start_page = offset / PAGE_CACHE_SIZE;
        let first_off = offset % PAGE_CACHE_SIZE;
        // M2-2 rev2（P3）：`offset + len` 在极端入参下会回绕。
        //
        // 处置**不是**回退 TAC-1，而是立即失败：回绕意味着区间终点根本不可表示，
        // 该请求在任何路径上都不合法；TAC-1 的 `page_id * PAGE_CACHE_SIZE + byte_end`
        // 用的是同一形状的裸算术，回退只是把回绕搬家。
        //
        // 为什么不算作一次 fallback 计数：`blkstat` 的 tac15 dump 口径是被冻结的
        // 性能测量格式，新增计数会改变 dump 内容、使既有对照不可比；此处只拒绝、只注释。
        // 与容量无关：本检查只看 `usize` 能否表示终点，不依赖 `capacity()` 是否可信。
        let last_byte = match offset.checked_add(len) {
            // len > 0 已由上方的 `len == 0` 分支排除，故 `end - 1` 不会下溢。
            Some(end) => end - 1,
            None => return Err(LinuxErrno::EINVAL.into()),
        };
        let end_page = last_byte / PAGE_CACHE_SIZE;
        // R1（S1）：**合并路径必须自己做隔离预扫描**，且要早于**任何**副作用。
        //
        // `write()` 的预扫描位于本函数**之后**（合并优先），所以只靠那里的检查不够：
        // 本函数会先为 `start_page` 起的页做 `ensure_page_present`（= 设备读 + 缓存回填），
        // 直到撞上隔离页才被 `ensure_page_present` 的二道检查挡住并返回 `EIO`。
        // 那样「零设备读 / 零缓存修改 / 记一次 rejection」在 TAC15 ON 下全部不成立
        // （selector 93 在修复前实测：`dev_reads=8 p9_cached=1 rejects=0`）。
        if self.span_isolated(start_page, end_page) {
            crate::blkstat::isolation_reject();
            return Err(LinuxErrno::EIO.into());
        }
        // 条件 1：跨 ≥2 页。单页调用一律走 TAC-1（页内合并已经足够）。
        if end_page == start_page {
            crate::blkstat::tac15_note_fallback(crate::blkstat::TAC15_FB_SINGLE_PAGE);
            return Ok(None);
        }

        // 条件 3：扇区对齐后的区间长度（R-1：不能直接拿 len 比）。
        // 原式 `(offset + len + SECTOR - 1) / SECTOR` ≡ `(last_byte + SECTOR) / SECTOR`。
        // 第二处回绕同样按"输入范围无效"处置：终点落在地址空间最后 511 字节内，
        // 向上去整到扇区边界就不可表示 —— 拒绝，不回退。
        let start_block = offset / SECTOR;
        let end_block = match last_byte.checked_add(SECTOR) {
            Some(v) => v / SECTOR,
            None => return Err(LinuxErrno::EINVAL.into()),
        };
        let run_bytes = (end_block - start_block) * SECTOR;
        if run_bytes > STAGE_MAX {
            crate::blkstat::tac15_note_fallback(crate::blkstat::TAC15_FB_OVER_CAP);
            return Ok(None);
        }
        let frames = (run_bytes + PAGE_CACHE_SIZE - 1) / PAGE_CACHE_SIZE;

        let mut cache_lock = self.cache.lock();

        // 门 1：分配先于**任何**缓存修改（包括下面的 RMW 填充）。
        let mut stage = match StageBuf::new(frames) {
            Some(s) => s,
            None => {
                crate::blkstat::tac15_note_fallback(crate::blkstat::TAC15_FB_ALLOC_FAIL);
                return Ok(None);
            }
        };

        // 缺页：与 TAC-1 共用 `ensure_page_present`，读请求的形状与数量完全相同。
        let mut rmw_pages = 0usize;
        let mut pid = start_page;
        while pid <= end_page {
            if !cache_lock.contains(&pid) {
                rmw_pages += 1;
            }
            self.ensure_page_present(pid, &mut cache_lock)?;
            pid += 1;
        }

        // 门 2：RMW 之后重新核验（仅生产小缓存可能失败；测试盘 64 MiB > 16 MiB）。
        let mut pid = start_page;
        while pid <= end_page {
            if !cache_lock.contains(&pid) {
                crate::blkstat::tac15_note_fallback(crate::blkstat::TAC15_FB_REVERIFY_FAIL);
                return Ok(None);
            }
            pid += 1;
        }

        // ——以下开始修改内容；到这里不再回退—— //

        // (a) 逐页把调用数据拷进缓存并标脏：页集合与 TAC-1 完全一致。
        {
            let mut dirty = self.dirty.lock(); // 锁序：cache → dirty
            let mut copied = 0usize;
            let mut poff = first_off;
            let mut pid = start_page;
            while copied < len {
                let n = min(PAGE_CACHE_SIZE - poff, len - copied);
                {
                    let page = cache_lock.get_mut(&pid).unwrap();
                    page[poff..poff + n].copy_from_slice(&buf[copied..copied + n]);
                }
                if !dirty.contains(&pid) {
                    dirty.push(pid);
                }
                copied += n;
                poff = 0;
                pid += 1;
            }
        }

        // (b) 门 3：只读组装（`get` 不触发淘汰；此时区间内每页都已驻留）。
        let stage_slice = stage.as_mut_slice(run_bytes);
        let mut s = start_block;
        while s < end_block {
            let abs = s * SECTOR;
            let p = abs / PAGE_CACHE_SIZE;
            let o = abs % PAGE_CACHE_SIZE;
            let d = (s - start_block) * SECTOR;
            {
                let page = cache_lock.get(&p).unwrap();
                stage_slice[d..d + SECTOR].copy_from_slice(&page[o..o + SECTOR]);
            }
            s += 1;
        }

        // (c) 一次同步 write_block：仍是 write-through，仍不延迟、不重排。
        //     F12-5：失败原样上抛。**不得回退 TAC-1 重写一遍**——设备可能已经部分
        //     完成这次 66 扇区请求，再走一次逐页写穿只会重复写入，并把真失败包装成
        //     "另一个路径成功了"。也不记 merge_hit / 不记 B 层扇区：这次合并没有完成。
        if let Err(e) = self.device.write_block(start_block, stage_slice) {
            self.note_io_write_failed();
            // R1（S1）：合并请求覆盖的**整个页区间**都含未确认字节 ⇒ 全部隔离。
            // 仍只隔离"本请求覆盖的页"，不扩大到整设备。
            self.isolate_pages(start_page, end_page, &mut cache_lock);
            return Err(e);
        }

        // (d) 门 4：崩溃记录仍逐扇区、仍按起始 LBA 升序，次数与顺序与 TAC-1 一致。
        if self
            .crash_tracked
            .load(core::sync::atomic::Ordering::Relaxed)
        {
            for i in start_block..end_block {
                let d = (i - start_block) * SECTOR;
                crate::crash::record_sector(i, &stage_slice[d..d + SECTOR]);
            }
        }

        // (e) B 层扇区计数：仍按扇区、只记一次总量（R-2）。
        crate::blkstat::b_l2_write_sectors((end_block - start_block) as u64);

        // 只读统计：合并命中次数与本次因缺页而 RMW 的页数。
        crate::blkstat::tac15_note_merge(rmw_pages);

        // stage 在本函数返回时 Drop → 归还连续帧（此时设备请求与记录都已完成）。
        Ok(Some(()))
    }

    // ── R1（S1）隔离页辅助 ────────────────────────────────────────────────
    //
    // 三个私有入口，字段 `isolated` 不直接暴露，避免散落的 `.lock()` 调用点。
    // 锁序纪律：调用方通常已持 `cache`（故取 `isolated` 合法）；**禁止**反向。

    /// 单页是否已隔离（短临界区，只读）。
    fn is_isolated(&self, page_id: usize) -> bool {
        self.isolated.lock().contains(&page_id)
    }

    /// `[p0,p1]` 是否与隔离集合有交集（区间查询，O(log n)）。
    fn span_isolated(&self, p0: usize, p1: usize) -> bool {
        self.isolated.lock().range(p0..=p1).next().is_some()
    }

    /// 把 `[a,b]` 全部隔离：摘缓存 → 摘脏表 → 记入集合。**顺序不可交换**。
    ///
    /// 反序（先脏表后缓存）会留下"仍在缓存、已不在脏表"的页：它不会被淘汰回写，
    /// 但内容仍是未确认字节，后续写会重新置脏 —— 正是 H3 的复发路径。
    fn isolate_pages(&self, a: usize, b: usize, cache: &mut LruCache<usize, FrameTracker>) {
        for pid in a..=b {
            drop(cache.pop(&pid));
        }
        self.dirty.lock().retain(|&x| x < a || x > b);
        {
            let mut iso = self.isolated.lock();
            let before = iso.len();
            for pid in a..=b {
                iso.insert(pid);
            }
            let after = iso.len();
            // R2-1：gauge 取**集合长度**（绝对赋值），累计只加"去重后真正新增"的页数。
            // 用 `b - a + 1` 会把重复隔离的页重复计数（同页二次隔离 ⇒ gauge 虚高）。
            // 此处仅做原子写，不取任何锁 ⇒ 不改变 `cache → dirty → isolated` 锁序。
            crate::blkstat::isolation_note(after as u64, (after - before) as u64);
        }
    }

    // ── R1 测试支撑（只读探针；`fsync_test` 特性下才编译）─────────────────
    //
    // 约束（2026-12-15 用户批准）：
    // - 只读：用 `peek`（不触碰 LRU 顺序），不触发回填、淘汰或写回；
    // - 不增加默认构建的代码与公开 API（`#[cfg(feature = "fsync_test")]` 门控）；
    // - 获取 `cache` 锁，遵守 `cache → dirty → isolated` 序，不形成反向依赖。
    #[cfg(feature = "fsync_test")]
    pub fn debug_cache_contains(&self, page_id: usize) -> bool {
        self.cache.lock().peek(&page_id).is_some()
    }
    /// 返回该页首字节（仅用于"内容是否被改动"的对照）。页不在缓存时返回 `None`。
    #[cfg(feature = "fsync_test")]
    pub fn debug_page_first_byte(&self, page_id: usize) -> Option<u8> {
        self.cache.lock().peek(&page_id).map(|f| f[0])
    }
    /// 当前实例已隔离的页数（S1 无回收机制 ⇒ 单调不减）。
    #[cfg(feature = "fsync_test")]
    pub fn debug_isolated_len(&self) -> usize {
        self.isolated.lock().len()
    }

    /// Phase 8.1 测试钩子：绕过页缓存，直接向底层 `LowBlockDevice` 发一次**同步**块读。
    /// 仅供 QD=1 async 自检做对照组使用，**不参与** `read/write` 主路径。
    pub fn read_block_raw(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()> {
        self.device.read_block(block_id, buf)
    }

    /// Phase 8.1 测试钩子：绕过页缓存，直接向底层 `LowBlockDevice` 发一次**异步**块读。
    /// 仅供 QD=1 async 自检使用，**不参与** `read/write` 主路径
    /// （缓存层接入异步属于 Phase 8.3，不在本阶段改动范围）。
    pub fn read_block_async_raw(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()> {
        self.device.read_block_async(block_id, buf)
    }

    /// 诊断接口：转发到底层 `LowBlockDevice::blk_stats`（观测 IRQ 计数，用于 R4/R5）。
    pub fn blk_stats(&self) -> (usize, usize) {
        self.device.blk_stats()
    }

    /// 测试钩子：暴露底层 `LowBlockDevice`，供**后端无关**的契约自检
    /// （`blk_contract_selftest`）直接调用。
    ///
    /// 只读访问，不绕过页缓存参与任何生产路径；存在的唯一理由是
    /// "契约属于 `LowBlockDevice` 层，而这一层原本被 `GenericBlockDevice` 封住了"。
    pub fn low_device(&self) -> &dyn LowBlockDevice {
        &*self.device
    }

    /// 设备初始化状态：`ReadyVerified` / `ReadyCapacityUnverified`（见 `BlkInitState` 的类型文档）。
    ///
    /// 注册路径必须读它，而不是只看 `capacity()` 能不能算出一个数——
    /// 后者对"假设 32 GiB"和"从 CSD 读到真实容量"给出完全一样的结果。
    pub fn init_state(&self) -> BlkInitState {
        self.device.init_state()
    }

    /// 设备容量的**字节**表示，用于入口上界校验（D-15）。
    ///
    /// 用 `saturating_mul` 而不是 `*`：容量来自后端，若某天上游返回一个荒谬的扇区数，
    /// 这一层不该成为新的溢出点（上界校验本身必须是无溢出的）。
    ///
    /// 语义边界：VF2 的 `capacity()` 是**假设值**（32 GiB，`capacity_is_verified=false`），
    /// 因此这条上界对 VF2 只能算"软上界"——它保护的是本层的索引算术，不代表设备真实容量。
    fn byte_capacity(&self) -> usize {
        self.device.capacity().saturating_mul(512)
    }
}

impl DeviceBase for GenericBlockDevice {
    fn handle_irq(&self) {
        self.device.handle_irq();
    }
}

impl Debug for GenericBlockDevice {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("QemuBlockDevice").finish()
    }
}

impl BlockDevice for GenericBlockDevice {
    fn read(&self, buf: &mut [u8], offset: usize) -> AlienResult<usize> {
        // D-15 入口校验（rev2 收尾）：起点越界直接拒绝；跨过设备末尾的读按**短读**
        // 语义在进入页缓存之前截断（POSIX `read()` 的 EOF 语义），不把越界尾段交给
        // 页缓存——否则页缓存会为剩余字节再加载一个 `page_id = size / 4096` 的整页
        // （8 个扇区全部越过容量），后端 `check_sector_req` 返回 EINVAL，再被本文件
        // 的 `.unwrap()` 变成 panic（F12）。
        //   - `offset == size`（或 `buf.len() == 0`）→ `Ok(0)`，零 I/O、零计数；
        //   - `offset = size - 100, len = 512` → 只读末尾 100 字节，返回 `Ok(100)`。
        // 减法形式：`offset > size` 已先拦掉，故 `size - offset` 不会下溢；
        // 截断发生在页号 / 页缓存切片运算之前。
        validate_span_representable(offset, buf.len())?;
        let size = self.byte_capacity();
        if offset > size {
            return Err(LinuxErrno::EINVAL.into());
        }
        let len = min(buf.len(), size - offset);
        if len == 0 {
            return Ok(0);
        }
        let span_p0 = offset / PAGE_CACHE_SIZE;
        let span_p1 = (offset + len - 1) / PAGE_CACHE_SIZE;
        let mut page_id = offset / PAGE_CACHE_SIZE;
        let mut offset = offset % PAGE_CACHE_SIZE;

        let mut cache_lock = self.cache.lock();
        // R1（S1）：请求覆盖任一隔离页 ⇒ **整请求拒绝**，执行前预扫描：
        // 不读设备、不回填、不改缓存、不返回部分 `count`（隔离是策略性拒绝，
        // 与 M3-2b C2 的"执行中短读可回前缀"是两个不同阶段）。
        if self.span_isolated(span_p0, span_p1) {
            crate::blkstat::isolation_reject();
            return Err(LinuxErrno::EIO.into());
        }
        let mut count = 0;

        while count < len {
            if !cache_lock.contains(&page_id) {
                // [blkstat] B：页缓存未命中（读路径）
                crate::blkstat::b_miss_r();
                // F12-1 / M3-2b（C2）：整页读失败 / 淘汰回写失败都**不再 panic**。
                // 已拷入 `buf[..count]` 的前缀是确认过的：`count > 0` 时返回短读，
                // 调用方只能相信 `[0, count)`；`count == 0` 时返回原错误。
                // `count` 同样不要求 4 KiB 倍数（非页对齐起点时首段更短），
                // 对齐约束在绝对终点；尾部保持调用方原内容（不写、不清零），
                // 且读失败**不置位**写失败粘滞标志。
                match self.read_page_frame(page_id) {
                    Ok(frame) => {
                        if let Err(e) = self.insert_page(&mut cache_lock, page_id, frame) {
                            if count == 0 {
                                return Err(e);
                            }
                            return Ok(count);
                        }
                    }
                    Err(e) => {
                        if count == 0 {
                            return Err(e);
                        }
                        return Ok(count);
                    }
                }
            } else {
                // [blkstat] B：页缓存命中（读路径）
                crate::blkstat::b_hit_r();
            }
            let cache = cache_lock.get(&page_id).unwrap();
            let copy_len = min(PAGE_CACHE_SIZE - offset, len - count);
            buf[count..count + copy_len].copy_from_slice(&cache[offset..offset + copy_len]);
            count += copy_len;
            offset = 0;
            page_id += 1;
        }
        Ok(len)
    }
    fn write(&self, buf: &[u8], offset: usize) -> AlienResult<usize> {
        // M2-2 rev2（P3）第 1 层：区间终点必须可由 `usize` 表示。
        //
        // 这是**输入合法性**判定，不是优化开关：终点回绕的区间在任何路径上都算不对，
        // 包括 TAC-1 的裸算术（`page_id * PAGE_CACHE_SIZE + byte_end + 511`）。
        // 因此它在做任何页号 / 扇区号 / 切片运算之前执行，并且**在 `tac15_enabled()`
        // 分支之前**——同一入参不能在 ON / OFF 两种配置下得到不同处置。
        validate_span_representable(offset, buf.len())?;
        // D-15 第 2 层：容量上界。**减法形式**，先判 `offset > size` 再相减，
        // 这样这条断言本身不会溢出——用 `offset + len <= size` 写会在判断时就回绕，
        // 那正是本项要消灭的错误。
        //
        // 写与读不同：块设备写入没有"扩展"语义，越过设备末尾的写必须失败，
        // 不能交给后端去回一个 EIO（那样上层的 `unwrap` 会把它变成 panic，见 F12）。
        let size = self.byte_capacity();
        if offset > size || buf.len() > size - offset {
            return Err(LinuxErrno::EINVAL.into());
        }
        // D-15 入口语义（rev2 收尾）：零长度写是**空操作成功**（`Ok(0)`）：
        // 不标脏、不写盘、不触碰 B/C/D 任何计数，也不进入 TAC-1.5 的 fallback 计数
        // （`tac15_try_merged_write` 的 `len == 0` 分支会记一次 `SINGLE_PAGE`）。
        // 位置在容量校验之后：`offset > size` 仍是非法入参（`EINVAL`），
        // `offset == size` 允许（EOF 处零字节写返回 0，与 POSIX `write(fd, buf, 0)` 一致）。
        // 显式在 `last_byte = offset + len - 1` 之前返回，杜绝 `len == 0` 下溢。
        if buf.len() == 0 {
            return Ok(0);
        }
        // M2.3-D：只读探针的调用号（关闭时是一次 relaxed load，不影响写入路径）。
        crate::blkstat::probe_call_begin();
        // selector 66 专用：捕获上层负载作为内容 oracle（关闭时只是一次 relaxed load）。
        crate::blkstat::capture_write(offset, buf);
        // TAC-1.5（M2.3-D 第 3 步）：整调用二值判定。
        // 命中 → 本次 write() 已全部完成；`Ok(None)` → 无副作用，继续走下面的
        // TAC-1 原路径（完整回退，不做部分合并）；`Err` → 入参算术溢出，立即失败。
        if crate::blkstat::tac15_enabled() {
            if self.tac15_try_merged_write(buf, offset)?.is_some() {
                return Ok(buf.len());
            }
        }
        let span_p0 = offset / PAGE_CACHE_SIZE;
        let span_p1 = (offset + buf.len() - 1) / PAGE_CACHE_SIZE;
        let mut page_id = offset / PAGE_CACHE_SIZE;
        let mut offset = offset % PAGE_CACHE_SIZE;
        let mut cache_lock = self.cache.lock();
        // R1（S1）：请求覆盖任一隔离页 ⇒ 整请求 `EIO`（零 I/O、零缓存修改）。
        // 不允许"跳过隔离页、只写其余页"：那会让调用方拿到 `Ok(n<len)` 却不知道
        // 被跳过的是哪一段，且破坏 `Ok(count)` 的"连续已确认前缀"语义。
        if self.span_isolated(span_p0, span_p1) {
            crate::blkstat::isolation_reject();
            return Err(LinuxErrno::EIO.into());
        }
        let len = buf.len();
        let mut count = 0;
        while count < len {
            // 确保本页在缓存中：命中不读；缺页执行 TAC-1 原有 RMW。
            // TAC-1.5 的合并路径调用**同一个**函数（R-a），两条路径只有一套装页逻辑。
            // F12-2：整页 RMW 读失败 → 直接返回错误，不进入下面的写穿段。
            //
            // M3-2b（C1/C5）：装页失败时**已确认前缀可能非零**（本调用此前已成功写穿 k 页）。
            //   - `count == 0`：仍返回原错误；普通整页读失败**不置位**粘滞标志
            //     （淘汰回写失败由 `insert_page` 自己置位，M3-1 既有逻辑）。
            //   - `count > 0`：本写请求已有成功介质前缀、却因后续错误未能完整完成 ⇒
            //     返回 `Ok(count)` 且**必须置位**，否则 M3-1 的 `flush()` 闸门会放行。
            // 判据是"是否已有成功前缀"，不是"失败来源是 read 还是 write"。
            if let Err(e) = self.ensure_page_present(page_id, &mut cache_lock) {
                if count == 0 {
                    return Err(e);
                }
                self.note_io_write_failed();
                return Ok(count);
            }
            let cache = cache_lock.get_mut(&page_id).unwrap();
            let copy_len = min(PAGE_CACHE_SIZE - offset, len - count);
            cache[offset..offset + copy_len].copy_from_slice(&buf[count..count + copy_len]);

            // 标记脏页：该缓存页已被修改，淘汰 / flush 时需要（且只需要）回写它。
            // 锁序：此处已持 `cache`，再取 `dirty` ⇒ 仍是 `cache` → `dirty`。
            {
                let mut dirty = self.dirty.lock();
                if !dirty.contains(&page_id) {
                    dirty.push(page_id);
                }
            }

            // 关键修复（崩溃一致性/持久化）：write-through 到真实块设备。
            //
            // 原实现只把数据写进 LruCache，从不落盘，仅靠 LRU 淘汰时顺带 write-back；
            // 且 flush() 被注释成空实现。导致 DBFS2 的「write-through 持久化」假设失效：
            // 数据停留在内存 cache 中，qemu 一关即丢失，重启后全 MISSING。
            //
            // 这里在写完 cache 后，把受影响的那部分扇区立即 write_block 写回真实设备，
            // 使 BlockDevFile::write -> BLKDevice::write_at -> 本 write 真正 write-through，
            // 与 virtio-blk 的持久化语义对齐。
            {
                // 计算本次写涉及的起始/结束扇区（512 字节对齐，落在当前 page 内）。
                // ⚠️ TAC-1：这两个表达式**一个字都不改**——合并的区间必须等于
                // 逐扇区循环原本覆盖的区间，不得为了少发请求把未修改扇区一起写出去。
                let byte_start = offset;
                let byte_end = offset + copy_len;
                let start_block = (page_id * PAGE_CACHE_SIZE + byte_start) / 512;
                let end_block = (page_id * PAGE_CACHE_SIZE + byte_end + 511) / 512;
                // TAC-1（M2.3）：同一页内这段连续扇区**一次**发给设备，
                // 而不是每扇区一次。区间、内容、时机（write-through）均不变，
                // 改变的只有请求的粒度：N 个单扇区请求 → 1 个 N 扇区请求。
                // 不跨页（本循环天然按页切）、不跨调用（不缓存、不延迟）、不重排。
                {
                    let base = start_block * 512 - page_id * PAGE_CACHE_SIZE;
                    let len = (end_block - start_block) * 512;
                    let target_buf = &cache[base..base + len];
                    // F12-3：设备写失败必须原样上抛（EINVAL 仍是 EINVAL，EIO 仍是 EIO），
                    // 不再 `.unwrap()` 把一次 I/O 失败升级成内核 panic。
                    // 已写出的扇区不回滚、也不整体重试（多扇区请求可能部分完成）；
                    // 页仍在缓存且保持脏标记，粘滞标志让后续 `flush()` 不能报成功。
                    if let Err(e) = self.device.write_block(start_block, target_buf) {
                        self.note_io_write_failed();
                        // R1（S1）：本页含未确认字节 ⇒ 整页隔离（不是整设备）。
                        self.isolate_pages(page_id, page_id, &mut cache_lock);
                        // M3-2b（C1）：`count` 是**相对于本次请求起点**、连续且已确认完成
                        // 的字节前缀（只在 `write_block` 返回 Ok 后累加）。它不一定是 4096
                        // 的整数倍（页内起始偏移使首段更短），对齐约束在绝对终点
                        // `offset + count`；扇区级部分完成不可知，既不推算也不计入。
                        // `count == 0` 时仍是整调用失败：由 D3 的 fail-closed 保证
                        // 上层不会把它当成文件字节进度。
                        if count == 0 {
                            return Err(e);
                        }
                        return Ok(count);
                    }
                    // M1.5：记进「易失层」。仍按**扇区**逐条记录，崩溃模型不变
                    //（只有真正过了一次 FLUSH，这些扇区才会被复制到 durable 影子盘）。
                    if self
                        .crash_tracked
                        .load(core::sync::atomic::Ordering::Relaxed)
                    {
                        for i in start_block..end_block {
                            let b = i * 512 - page_id * PAGE_CACHE_SIZE;
                            crate::crash::record_sector(i, &cache[b..b + 512]);
                        }
                    }
                }
                // [blkstat] B：write-through 扇区写
                crate::blkstat::b_l2_write_sectors((end_block - start_block) as u64);
            }

            count += copy_len;
            offset = (offset + copy_len) % PAGE_CACHE_SIZE;
            page_id += 1;
        }
        Ok(buf.len())
    }
    fn size(&self) -> usize {
        self.device.capacity() * 512
    }
    /// 持久化屏障：**只发设备 flush，绝不重写脏页**。
    ///
    /// ## 为什么不再"按脏页表回写"
    /// 本层是 **write-through** 的：`write()` 在更新页缓存之后立刻把受影响扇区
    /// `write_block` 到底层设备（见 `write()` 里的 write-through 段），
    /// 并把这些页记进 `dirty` 只是为了让「哪些页确实改过」可查。
    /// 也就是说：**`flush()` 被调用时，脏页早已在设备上**。
    /// 若在这里按 `dirty` 再逐页 `write_block` 一遍，同一份数据会被写第二次——
    /// 这是凭空引入的额外写放大，会让后续 CE/TAC 的基线失真（M1 明确禁止）。
    ///
    /// ## 因此 flush 的语义收敛为一件事
    /// 把底层设备的**易失写缓存**刷到介质上（`VIRTIO_BLK_T_FLUSH`）。
    /// 错误必须向上传递：`fsync()` 的返回值就是用户程序判断"是否真的落盘"的唯一依据，
    /// 不能再用 `Ok(())` 掩盖。
    fn flush(&self) -> AlienResult<()> {
        // F12：写路径曾经失败时，缓存里至少有一页的新数据没有确认落到设备。
        // 此时既不能清脏表（那等于宣布"已写回"），也不能返回 `Ok`——`fsync()` 的
        // 返回值是用户程序判断"是否真的落盘"的唯一依据。错误码用 EIO：
        // 这不是入参非法（EINVAL），也不是后端不支持屏障（EOPNOTSUPP）。
        if self
            .io_write_failed
            .load(core::sync::atomic::Ordering::SeqCst)
        {
            return Err(LinuxErrno::EIO.into());
        }
        // 脏页表在这里只是"已被写通过"的记录，清掉即可（不重写）。
        self.dirty.lock().clear();
        // M3-3: the crash harness can stop before the real device FLUSH. In that
        // case write-through bytes exist in the volatile DBFS image but must not
        // be copied into the durable shadow; reboot restores the prior snapshot.
        if self
            .crash_tracked
            .load(core::sync::atomic::Ordering::Relaxed)
        {
            crate::crash::before_flush();
        }
        let res = self.device.flush();
        // M1.5：**设备确认之后**才把易失增量固化为 durable（顺序不能反），
        // 然后判断是否命中故障注入点（命中则原地自旋）。
        if res.is_ok()
            && self
                .crash_tracked
                .load(core::sync::atomic::Ordering::Relaxed)
        {
            crate::crash::on_flush_success();
        }
        res
    }
}

pub struct VirtIOBlkWrapper {
    device: Mutex<VirtIOBlk<HalImpl, MmioTransport>>,
    /// 异步等待队列：token -> 等待者（R1 三态状态机）。
    /// 唤醒即 `remove` 取走，绝不保留陈旧项（R3 防 token 复用串台）。
    wait_queue: Mutex<BTreeMap<u16, Arc<BlkWait>>>,
    /// R4 隔离/观测计数：当前在飞的异步请求数。
    /// 同步读/写路径入（断言）时必须为 0，否则说明 sync/async 在同一 wrapper 上混飞 ——
    /// 立即 assert 失败（宁可显式 panic，也不要让 virtqueue 静默楔死）。
    in_flight: AtomicUsize,
    /// Phase 8.1 观测计数器：`handle_irq` 被进入的次数。
    ///
    /// 用于验证「virtio request -> IRQ -> handle_irq」这一段是否真的接通。
    /// 只要它大于 0，就说明 enable_interrupts + PLIC 注册已经生效。
    irq_enter: AtomicUsize,
    /// 这块盘是否承担「崩溃实验影子盘(durable 镜像)」角色。
    ///
    /// 只影响 D 层统计归属（主盘 / 影子盘各记一组），不改变任何 I/O 行为。
    /// 由 `devices::init_block_device` 按 virtio-blk 枚举序号（>=2）设置一次。
    stat_shadow: bool,
    /// 观测计数器：成功从 `wait_queue` 取出并唤醒等待任务的次数（含完成链续链唤醒）。
    ///
    /// 只有真正走异步路径（`read_block_async`）才会增加；
    /// 同步路径产生的中断不会增加它。
    irq_wake: AtomicUsize,
    /// 容量缓存（扇区）。**构造时读一次**，之后只读。
    ///
    /// 为什么缓存：`VirtIOBlk::capacity()` 需要 `self.device.lock()`，
    /// 而契约校验发生在**每笔 I/O 的前面**。若不缓存，每笔 I/O 会多一次设备锁获取，
    /// 污染 M5 的延迟类测量（请求计数不变，时间会变）。容量是设备的静态属性，
    /// 只可能在校验与被校验之间被并发改写的概率为零，缓存不引入语义变化。
    cap_sectors: usize,
    /// 设备是否 offer 了 `VIRTIO_BLK_F_FLUSH`（bit 9），构造时读一次。
    ///
    /// 用来把 `flush()` 的"静默成功"堵住：`virtio-drivers` rev 3a9a69c 在
    /// **未协商** FLUSH 时直接 `Ok(())` 且不发请求（见其 `blk.rs::flush`），
    /// 而 `negotiated_features` 是私有字段、本层读不到。
    /// 该 crate 的 `SUPPORTED_FEATURES` 含 FLUSH，因此「设备 offer ⇒ 协商成功」；
    /// 于是用构造时读到的 `device_features` 作为可判定的代理：
    /// 没 offer 就**不发**、直接返回 `EOPNOTSUPP`，不再伪装成刷新成功。
    flush_offered: bool,
}

impl VirtIOBlkWrapper {
    pub fn new(addr: usize) -> Self {
        let header = NonNull::new(addr as *mut VirtIOHeader).unwrap();
        let mut transport = unsafe { MmioTransport::new(header) }.unwrap();
        // M1.4：在 init 之前读一次 device features，确认设备**真的 offer 了**
        // `VIRTIO_BLK_F_FLUSH`（bit 9）。这一步是"flush 不是静默 no-op"的唯一硬证据：
        // `VirtIOBlk::flush()` 在未协商该 feature 时会直接返回 Ok(()) 而不发任何请求。
        use virtio_drivers::transport::Transport;
        let dev_features = transport.read_device_features();
        let offers_flush = (dev_features >> 9) & 1 == 1;
        platform::println!(
            "[virtio-blk] device_features={:#x} flush_offered={} (offered, NOT negotiated)",
            dev_features,
            offers_flush
        );
        let mut blk = VirtIOBlk::<HalImpl, MmioTransport>::new(transport)
            .expect("failed to create blk driver");
        // Phase 8.1：打开 device -> driver 方向的完成通知。
        //
        // `enable_interrupts()` 等价于 `queue.set_dev_notify(true)`，即把 avail ring 的
        // VIRTQ_AVAIL_F_NO_INTERRUPT 标志清 0，允许设备在完成请求后拉起中断。
        //
        // 已知边界：若与设备协商了 VIRTIO_F_EVENT_IDX，该调用是 no-op
        // （中断抑制改由 avail.used_event 控制）。此时若观测不到中断，
        // 需要另行处理 EVENT_IDX，属于 Phase 8.1 的验证项之一。
        blk.enable_interrupts();
        let cap_sectors = blk.capacity() as usize;
        Self {
            device: Mutex::new(blk),
            wait_queue: Mutex::new(BTreeMap::new()),
            in_flight: AtomicUsize::new(0),
            irq_enter: AtomicUsize::new(0),
            stat_shadow: false,
            irq_wake: AtomicUsize::new(0),
            cap_sectors,
            flush_offered: offers_flush,
        }
    }

    pub fn from_mmio(mut mmio_transport: MmioTransport, stat_shadow: bool) -> Self {
        // M1.4：init 之前读一次 device features，确认设备真的 offer 了 `VIRTIO_BLK_F_FLUSH`(bit 9)。
        // `VirtIOBlk::flush()` 在未协商该 feature 时会**静默**返回 Ok(()) 而不发请求，
        // 所以"flush 不是空操作"必须有这一条硬证据，不能只看计数。
        let mut flush_offered = false;
        {
            use virtio_drivers::transport::Transport;
            let dev_features = mmio_transport.read_device_features();
            platform::println!(
                "[virtio-blk] device_features={:#x} flush_offered={} (offered, NOT negotiated)",
                dev_features,
                (dev_features >> 9) & 1 == 1
            );
            flush_offered = (dev_features >> 9) & 1 == 1;
        }
        let mut blk = VirtIOBlk::<HalImpl, MmioTransport>::new(mmio_transport)
            .expect("failed to create blk driver");
        // 同上：使能设备完成中断。
        blk.enable_interrupts();
        let cap_sectors = blk.capacity() as usize;
        Self {
            device: Mutex::new(blk),
            wait_queue: Mutex::new(BTreeMap::new()),
            in_flight: AtomicUsize::new(0),
            irq_enter: AtomicUsize::new(0),
            stat_shadow,
            irq_wake: AtomicUsize::new(0),
            cap_sectors,
            flush_offered,
        }
    }

    /// Phase 8.1 观测接口：返回 `(进入中断次数, 唤醒任务次数)`。
    pub fn irq_stats(&self) -> (usize, usize) {
        (
            self.irq_enter.load(Ordering::Relaxed),
            self.irq_wake.load(Ordering::Relaxed),
        )
    }

    /// 唤醒 used ring 队首 token 对应的等待者，并续链（R4 完成链核心原语）。
    ///
    /// 调用点：
    /// 1. `handle_irq()`：`ack_interrupt()` 之后调用（取代原「取一个 token 唤醒」）；
    /// 2. `read/write_block_async` 的 `complete_*` 返回之后调用。
    ///
    /// 为什么对「批量完成只来一次中断」免疫：链路推进不依赖新中断，
    /// 而依赖「前一个请求完成 -> 推进 `last_used_idx` -> 唤醒新队首」。
    ///
    /// 安全性：不 panic。
    /// - `peek_used()` 为 `None`（无完成）直接返回；
    /// - token 不在 `wait_queue`（同步请求的中断）也安全返回，不触碰。
    fn wake_head(&self) -> bool {
        let mut device = self.device.lock();
        let Some(token) = device.peek_used() else {
            return false;
        };
        let wait = self.wait_queue.lock().remove(&token);
        drop(device);
        if let Some(wait) = wait {
            // 仅当状态为 PARKED 才真正唤醒；否则（RUNNING=提交方将自行续跑 /
            // WOKEN=已被唤醒过）都不应重复唤醒。
            if wait.state.swap(WAIT_WOKEN, Ordering::AcqRel) == WAIT_PARKED {
                wait.task.to_wakeup();
                shim::put_task(wait.task.clone());
                self.irq_wake.fetch_add(1, Ordering::Relaxed);
                platform::println!(
                    "[blk-irq] WAKE token={:?} -> task resumed by IRQ/chain",
                    token
                );
                return true;
            }
        }
        false
    }
}

impl LowBlockDevice for VirtIOBlkWrapper {
    fn read_block(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()> {
        // 契约校验先于计数与提交：非法请求既不该被记成一次有效设备调用，
        // 更不能把越界 LBA 交给 virtio（那会读越界/触发设备错误），
        // 也不能让它走到 `virtio-drivers` 内部的 `assert_ne!/assert_eq!` 变成 panic。
        check_sector_req(block_id, buf.len(), self.cap_sectors, true)?;
        // [blkstat] C：LowBlockDevice 被调用一次（不代表设备请求数，见 D 层）
        crate::blkstat::c_read(buf.len());
        // 注：R4（sync/async 不得在同一 wrapper 上同时 in-flight）在本阶段靠**测试结构**保证
        // （QD=2 测试期间只发异步读、不并发同步 I/O），不在同步路径里硬编码断言——
        // 否则并发调度的 init 进程在异步 in-flight 窗口内做同步读会误触发 panic。
        // `in_flight` 计数仅作诊断（见 `blk_stats`）。
        //
        // [blkstat] D：一次 `read_blocks` = **一个** virtio 请求（可携带 N 个扇区）。
        crate::blkstat::d_read_dev(self.stat_shadow, buf.len());
        let res = self
            .device
            .lock()
            .read_blocks(block_id, buf)
            .map_err(|_| LinuxErrno::EIO.into());
        res
    }
    fn write_block(&self, block_id: usize, buf: &[u8]) -> AlienResult<()> {
        // 契约校验先于计数与提交（同 read_block）。
        check_sector_req(block_id, buf.len(), self.cap_sectors, true)?;
        // [blkstat] C：LowBlockDevice 被调用一次
        crate::blkstat::c_write(buf.len());
        // [blkstat] D：一次 `write_blocks` = **一个** virtio 请求（可携带 N 个扇区）。
        // 这是「75 个扇区 vs 75 个请求」这一区分的唯一可信来源：
        // 若将来在 B 层做合并，D 的 requests 会明显小于 sectors。
        crate::blkstat::d_write_dev(self.stat_shadow, buf.len());
        // M2.3-D：在真实提交点记一条 (call, lba, nsec)；只记录，不参与决策。
        crate::blkstat::probe_dev_write(self.stat_shadow, block_id as u64, buf.len() / 512);
        self.device
            .lock()
            .write_blocks(block_id, buf)
            .map_err(|_| LinuxErrno::EIO.into())
    }

    fn capacity(&self) -> usize {
        // 缓存值，见 `cap_sectors` 字段文档：不在热路径上再取设备锁。
        self.cap_sectors
    }

    /// 设备级持久化屏障：一次 `VIRTIO_BLK_T_FLUSH` 请求。
    ///
    /// M0 结束时全仓**没有任何调用点**（`d_flush_*` 恒为 0），
    /// 也就是"DBFS2 从来没有向设备要过屏障"。这里补上唯一入口。
    ///
    /// ## 为什么先看 `flush_offered`（rev3）
    /// `virtio-drivers 0.7.2`（rev 3a9a69c）的 `VirtIOBlk::flush()`：
    /// 只有协商到 `VIRTIO_BLK_F_FLUSH` 才真正发请求，**否则静默 `Ok(())`**。
    /// 直接转发会让 L2 在"设备没这个能力"时也报成功——这正是 rev3 要消灭的伪成功。
    ///
    /// 因此本包装器把构造时读到的 `device_features` bit 9 存进 `flush_offered`：
    /// 未 offer 时**不调用**上游 flush，直接 `EOPNOTSUPP`。
    ///
    /// ## offered ≠ negotiated：这条推理的前提必须写明白
    ///
    /// `flush_offered` 只说明**设备宣告**支持 `VIRTIO_BLK_F_FLUSH`。
    /// 上游真正发不发请求，取决于 `VirtIOBlk::negotiated_features`（= 设备 offer ∩
    /// 驱动 `SUPPORTED_FEATURES`），而该字段在 0.7.2 里是**私有、无访问器**——
    /// 本层**无法观测协商结果**，只能靠前提推出：
    ///
    /// ```text
    /// 协商集合 = device_features & SUPPORTED_FEATURES      (transport/mod.rs:79)
    /// SUPPORTED_FEATURES = RO | FLUSH | RING_INDIRECT_DESC | RING_EVENT_IDX
    ///                                                        (device/blk.rs:14-17)
    /// ⇒ FLUSH ∈ device_features ⇒ FLUSH ∈ 协商集合
    /// ```
    ///
    /// 前提已按锁定的 rev 核实：`Cargo.lock` 钉在 `3a9a69c`，本机唯一副本即该 checkout
    /// （无 registry 版本），`blk.rs:14` 确含 `BlkFeature::FLUSH`。
    /// 复核命令见 `research/decisions/interface-contract-fix-2026-12-14-v3-review.md` §8。
    ///
    /// **残余风险**（登记而非隐藏）：若上游换了 rev 并从 `SUPPORTED_FEATURES` 删掉 FLUSH，
    /// 本判据会退化为"设备 offer 但未协商"，`flush()` 又会静默成功。
    /// 防线是 `Cargo.lock` 定版 + 升级该依赖时必须重跑 §8 的核查与本节自检。
    ///
    /// ## 错误映射（rev3 修正）
    ///
    /// 设备回 `VIRTIO_BLK_S_UNSUPP` 时上游给 `Error::Unsupported`，它表示
    /// **能力不存在**，不是"这次失败了"，故映射 `EOPNOTSUPP` 而非 `EIO`；
    /// 其余（`IoError` / `NotReady` / 队列故障）才是 `EIO`。
    ///
    /// ## 与先前异步写的顺序（rev3 说明）
    ///
    /// `flush()` 能覆盖先前的 `write_block_async`，靠的不是"队列先进先出"
    /// （上游文档明确设备可能乱序处理同队列请求），而是三点：
    ///
    /// 1. `write_block_async` 返回 `Ok` **之前**已 `complete_write_blocks` 并断言
    ///    `resp.status() == RespStatus::OK`——即该写**已被设备回报完成**；
    /// 2. 本方法提交 flush 时取同一把 `device` 锁，wrapper 层不会与提交中/完成中的写交错；
    /// 3. virtio 对 `VIRTIO_BLK_F_FLUSH` 的语义是：**在 flush 提交前已回报完成的写，
    ///    必须在 flush 完成前落到介质**。该保证锚定"完成回报早于提交"，与设备是否乱序无关。
    ///
    /// 因此 `write_block_async(...)? ; flush()?` 这个顺序是有效的，
    /// 而"先 flush 再等写完成"无效。**若异步写尚未返回（in-flight）就调用 flush，
    /// 本层不提供任何顺序保证**——该约束由调用方（JammDB 提交序列）负责。
    fn flush(&self) -> AlienResult<()> {
        if !self.flush_offered {
            // 不发请求、也不记 `d_flush_request`：根本没到设备。
            return Err(LinuxErrno::EOPNOTSUPP.into());
        }
        crate::blkstat::d_flush_request_dev(self.stat_shadow);
        let res = self.device.lock().flush();
        match res {
            Ok(()) => {
                crate::blkstat::d_flush_ok_dev(self.stat_shadow);
                Ok(())
            }
            Err(e) => {
                crate::blkstat::d_flush_err_dev(self.stat_shadow);
                // 错误必须向上传递到用户态（/sbin/fsync 的返回值），不能吞掉。
                match e {
                    virtio_drivers::Error::Unsupported => Err(LinuxErrno::EOPNOTSUPP.into()),
                    _ => Err(LinuxErrno::EIO.into()),
                }
            }
        }
    }

    /// VirtIO 的 L2 是**条件支持**：取决于设备是否 offer `VIRTIO_BLK_F_FLUSH`。
    fn flush_support(&self) -> FlushSupport {
        if self.flush_offered {
            FlushSupport::Conditional
        } else {
            FlushSupport::Unsupported
        }
    }

    /// 非阻塞读（Phase 8.1 QD=1 实证 + Phase 8.2 QD>1 完成链）。
    ///
    /// 链路：`read_blocks_nb()` 提交请求 -> 入队 `BlkWait{state=RUNNING}` ->
    ///       三态 CAS 决断挂起 / 续跑 -> 让出 CPU
    ///       -> virtio IRQ -> `handle_irq()` -> `wake_head()` 唤醒队首
    ///       -> 任务恢复 -> `complete_read_blocks()` 取回数据 -> `wake_head()` 续链唤醒下一个。
    ///
    /// QD>1 由多任务并发提交驱动（单任务一次只能挂起等一个 token，见设计文档 §3）；
    /// 完成顺序被 used ring 锁死（只能完成队首），故用「顺序完成链」逐个唤醒。
    ///
    /// 前置条件：
    /// - 必须处在 task 上下文（`shim::take_current_task()` 返回 `Some`），否则降级为同步读；
    /// - `buf.len()` 必须是 512 的非零倍数。
    ///
    /// 关键约束（沿用 Phase 8.1）：让出 CPU 前必须释放 `device` 锁；必须先提交成功再取 task。
    ///
    /// ## 返回时机（rev3 明确）
    /// 本实现**不是**"入队即返回"：`Ok(())` 出现在 `complete_read_blocks()` 取回并确认
    /// `RespStatus::OK` 之后。因此对本后端而言 `*_async` 的 `Ok` 等价于 L1 完成，
    /// 而不只是"已进 virtqueue"。这是实现声明，不是接口默认含义（见 trait 文档 §5）。
    fn read_block_async(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()> {
        // 契约校验（与同步路径同一套判据），放在**提交之前**：
        // `read_blocks_nb` 内部的断言会让非法长度直接 panic，且提交后再报错会留下半提交状态。
        check_sector_req(block_id, buf.len(), self.cap_sectors, true)?;
        use virtio_drivers::device::blk::{BlkReq, BlkResp, RespStatus};
        let mut resp = BlkResp::default();
        let mut req = BlkReq::default();
        let mut device = self.device.lock();
        let submit = unsafe { device.read_blocks_nb(block_id, &mut req, buf, &mut resp) };
        // 第一阶段：只处理提交结果。此时尚未触碰 task 上下文，降级/报错都是安全的。
        let token = match submit {
            Ok(token) => token,
            // 队列满：降级为同步读。直接走 device，绕过 R4 断言（此时本请求尚未计入 in_flight，
            // 但其它异步请求可能在飞 -> 同步 fallback 本就属 R4 边缘情况；QD 远小于 16 不会触发）。
            Err(virtio_drivers::Error::QueueFull) => {
                drop(device);
                return self
                    .device
                    .lock()
                    .read_blocks(block_id, buf)
                    .map_err(|_| LinuxErrno::EIO.into());
            }
            Err(_) => {
                drop(device);
                return Err(LinuxErrno::EIO.into());
            }
        };
        // 提交成功，计入 in_flight（R4 隔离计数）。
        self.in_flight.fetch_add(1, Ordering::Relaxed);
        // 第二阶段：提交已成功，此时才取 task 上下文。
        //
        // 关键修复（QN 8.2 R1 else 分支 panic）：必须用 `current_task()`（只读克隆），
        // **不能**用 `take_current_task()`。`take_current_task()` 会 `cpu.task.take()`
        // 把当前 cpu.task 清成 None；一旦 R1 竞态（中断在 take 与 CAS 之间先 swap(WOKEN)）
        // 命中 else 分支（未真正 park，不调用 schedule_now），任务会继续执行且 cpu.task 永远为
        // None，最终在 idle 的 `do_suspend()`/`schedule()` 处 `unwrap` panic。
        // `current_task()` 只克隆 Arc，保留 cpu.task，彻底消除该窗口。
        let task = match shim::current_task() {
            Some(task) => task,
            None => {
                // 没有 task 上下文（例如 boot 早期）：无法让出，请求已在飞，
                // 只能持锁原地等待完成（等价于一次同步读）。
                unsafe {
                    device
                        .complete_read_blocks(token, &req, buf, &mut resp)
                        .unwrap();
                }
                assert_eq!(
                    resp.status(),
                    RespStatus::OK,
                    "Error {:?} reading block.",
                    resp.status()
                );
                self.in_flight.fetch_sub(1, Ordering::Relaxed);
                return Ok(());
            }
        };
        // 第三阶段：登记等待者并让出 CPU。
        //
        // R1 三态状态机：
        // - 先 `to_wait()` 保持 TaskState 语义（Waiting）；
        // - 入队 `BlkWait { state = RUNNING }`；
        // - drop(device) 开中断后，由 CAS(RUNNING->PARKED) 决定「是否挂起」：
        //     * 成功 -> 确实挂起，交给 `schedule_now`；
        //     * 失败（中断侧已 swap(WOKEN)）-> 不挂起，恢复 TaskState 并清理后直接续跑到 complete。
        // 无论哪条路径，唤醒最多发生一次（中断侧仅当 swap 返回 PARKED 才唤醒）。
        task.to_wait();
        let wait = Arc::new(BlkWait {
            task: task.clone(),
            state: AtomicU8::new(WAIT_RUNNING),
        });
        self.wait_queue.lock().insert(token, wait.clone());
        drop(device);
        if wait
            .state
            .compare_exchange(WAIT_RUNNING, WAIT_PARKED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            shim::schedule_now(task);
        } else {
            // 中断侧已抢先 swap(WOKEN)：本任务未真正挂起，恢复 TaskState 并清理队列项
            // （中断侧已在 wake_head 中 remove 过，这里再 remove 是幂等保险）。
            task.to_wakeup();
            self.wait_queue.lock().remove(&token);
        }
        // 被唤醒后（或续跑）回到这里：请求已完成，取回数据。
        let res = unsafe {
            self.device
                .lock()
                .complete_read_blocks(token, &req, buf, &mut resp)
        };
        // 无论成功失败，先回收 in_flight，并续链唤醒下一个队首（R6：错误路径不能断链）。
        self.in_flight.fetch_sub(1, Ordering::Relaxed);
        self.wake_head();
        match res {
            Ok(()) => {
                assert_eq!(
                    resp.status(),
                    RespStatus::OK,
                    "Error {:?} reading block.",
                    resp.status()
                );
                Ok(())
            }
            Err(e) => {
                platform::println!(
                    "[blk-async] read complete_read_blocks err={:?} token={} (chain continued)",
                    e, token
                );
                Err(LinuxErrno::EIO.into())
            }
        }
    }

    /// 非阻塞写（Phase 8.1 QD=1 实证 + Phase 8.2 QD>1 完成链，与 `read_block_async` 对称）。
    ///
    /// 约束、R1 三态状态机、完成链逻辑同 `read_block_async`，参见那里的说明。
    /// 返回时机同 `read_block_async`：`Ok(())` 表示完成已取回并确认，不是"已入队"。
    fn write_block_async(&self, block_id: usize, buf: &[u8]) -> AlienResult<()> {
        // 契约校验（与同步路径同一套判据），放在**提交之前**（同 read_block_async）。
        check_sector_req(block_id, buf.len(), self.cap_sectors, true)?;
        use virtio_drivers::device::blk::{BlkReq, BlkResp, RespStatus};
        let mut resp = BlkResp::default();
        let mut req = BlkReq::default();
        let mut device = self.device.lock();
        let submit = unsafe { device.write_blocks_nb(block_id, &mut req, buf, &mut resp) };
        let token = match submit {
            Ok(token) => token,
            // 队列满：降级为同步写，直接走 device 绕过 R4 断言（同 read 的注释）。
            Err(virtio_drivers::Error::QueueFull) => {
                drop(device);
                return self
                    .device
                    .lock()
                    .write_blocks(block_id, buf)
                    .map_err(|_| LinuxErrno::EIO.into());
            }
            Err(_) => {
                drop(device);
                return Err(LinuxErrno::EIO.into());
            }
        };
        self.in_flight.fetch_add(1, Ordering::Relaxed);
        let task = match shim::current_task() {
            Some(task) => task,
            None => {
                unsafe {
                    device
                        .complete_write_blocks(token, &req, buf, &mut resp)
                        .unwrap();
                }
                assert_eq!(
                    resp.status(),
                    RespStatus::OK,
                    "Error {:?} writing block.",
                    resp.status()
                );
                self.in_flight.fetch_sub(1, Ordering::Relaxed);
                return Ok(());
            }
        };
        task.to_wait();
        let wait = Arc::new(BlkWait {
            task: task.clone(),
            state: AtomicU8::new(WAIT_RUNNING),
        });
        self.wait_queue.lock().insert(token, wait.clone());
        drop(device);
        if wait
            .state
            .compare_exchange(WAIT_RUNNING, WAIT_PARKED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            shim::schedule_now(task);
        } else {
            task.to_wakeup();
            self.wait_queue.lock().remove(&token);
        }
        let res = unsafe {
            self.device
                .lock()
                .complete_write_blocks(token, &req, buf, &mut resp)
        };
        self.in_flight.fetch_sub(1, Ordering::Relaxed);
        self.wake_head();
        match res {
            Ok(()) => {
                assert_eq!(
                    resp.status(),
                    RespStatus::OK,
                    "Error {:?} writing block.",
                    resp.status()
                );
                Ok(())
            }
            Err(e) => {
                platform::println!(
                    "[blk-async] write complete_write_blocks err={:?} token={} (chain continued)",
                    e, token
                );
                Err(LinuxErrno::EIO.into())
            }
        }
    }

    /// virtio-blk 完成中断处理（Phase 8.1 实证 + Phase 8.2 完成链）。
    ///
    /// 进入后只做两件事：
    /// 1. `ack_interrupt()` 应答设备；
    /// 2. `wake_head()` 唤醒 used ring 队首 token 对应的等待者（取代原「取一个 token 唤醒」）。
    ///
    /// 不在这里完成请求本身（`complete_*` 需要调用方持有栈上 buffer，中断上下文拿不到）；
    /// 完成动作由被唤醒的任务在自己的上下文里做，做完再 `wake_head()` 续链。
    ///
    /// `wake_head` 对「token 不在异步队列」是安全空操作（同步读的中断会走自己的 `pop_used`），
    /// 因此这里**绝不**需要 `unwrap()`。
    fn handle_irq(&self) {
        let n = self
            .irq_enter
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        let acked = {
            let mut device = self.device.lock();
            device.ack_interrupt()
        };
        let woke = self.wake_head();
        // 诊断：前 8 次中断 + 任何真正唤醒，都打印计数，用于 R5（中断抑制）观测。
        // `platform::println!` 基于 `format_args!`（不分配内存），内部用 ksync 锁（持锁期间关中断），
        // 在中断上下文中调用安全。
        if n <= 8 || woke {
            let (ie, iw) = self.irq_stats();
            let inf = self.in_flight.load(Ordering::Relaxed);
            platform::println!(
                "[blk-irq] #{} ack={} woke={} irq_enter={} irq_wake={} in_flight={}",
                n, acked, woke, ie, iw, inf
            );
        }
    }

    /// 诊断接口（覆盖 `LowBlockDevice` 默认实现）：返回 `(irq_enter, irq_wake)`。
    fn blk_stats(&self) -> (usize, usize) {
        self.irq_stats()
    }
}

pub struct MemoryFat32Img {
    data: RwLock<&'static mut [u8]>,
    /// 容量（扇区），`new()` 时由 `data.len()/SECTOR_SIZE` 得出后不再变化。
    ///
    /// 这样 `capacity()` 与契约校验都不必取 `data` 的锁——校验因此可以放在加锁之前，
    /// 非法请求不会独占写锁，热路径也少一次原子操作。
    cap_sectors: usize,
}

// —— 诊断：RAMDISK 后端请求长度观测（默认关闭，仅实验期打开）——
//
// 为什么在这里测：RAMDISK 不经过 virtio，blkstat 的 C/D 层对它恒为 0，
// 无法从上层计数反推「后端到底收到过多长的请求」。要判定 TAC-1/TAC-1.5
// 是否把多扇区请求送到后端，只能在实现入口直接量。
const MEMFAT_REQ_TRACE: bool = false;
static MEMFAT_SEQ: AtomicUsize = AtomicUsize::new(0);
static MEMFAT_MAX_BYTES: AtomicUsize = AtomicUsize::new(0);
static MEMFAT_MULTI: AtomicUsize = AtomicUsize::new(0);

fn memfat_log(op: char, block_id: usize, bytes: usize) {
    if !MEMFAT_REQ_TRACE {
        return;
    }
    let seq = MEMFAT_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    if bytes > 512 {
        MEMFAT_MULTI.fetch_add(1, Ordering::Relaxed);
    }
    let prev = MEMFAT_MAX_BYTES.load(Ordering::Relaxed);
    let new_max = bytes > prev;
    if new_max {
        MEMFAT_MAX_BYTES.store(bytes, Ordering::Relaxed);
    }
    // 前 400 条 + 每次刷新最大值都打印；其余只计数，避免刷屏。
    if seq <= 400 || new_max {
        platform::println!(
            "[blk-req] backend=MemoryFat32Img op={} blk={} bytes={} sectors={} tac15={} seq={}{}",
            op,
            block_id,
            bytes,
            bytes / 512,
            if crate::blkstat::tac15_enabled() { 1 } else { 0 },
            seq,
            if new_max { " NEW_MAX" } else { "" }
        );
    }
}

// >> MEMFAT_IMPL_BEGIN
impl LowBlockDevice for MemoryFat32Img {
    fn read_block(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()> {
        // 先校验、后取锁：非法请求不该占用读锁，也不该被记成一次有效后端调用。
        let nsec = check_sector_req(block_id, buf.len(), self.cap_sectors, true)?;
        memfat_log('R', block_id, buf.len());
        let start = block_id * SECTOR_SIZE;
        let end = start + nsec * SECTOR_SIZE;
        let data = self.data.read();
        buf.copy_from_slice(&data[start..end]);
        Ok(())
    }
    fn write_block(&self, block_id: usize, buf: &[u8]) -> AlienResult<()> {
        // 先校验、后取**写**锁：非法请求不该独占写锁（原实现先 `lock()` 再判断）。
        let nsec = check_sector_req(block_id, buf.len(), self.cap_sectors, true)?;
        memfat_log('W', block_id, buf.len());
        let start = block_id * SECTOR_SIZE;
        let end = start + nsec * SECTOR_SIZE;
        let mut data = self.data.write();
        data[start..end].copy_from_slice(buf);
        Ok(())
    }
    fn capacity(&self) -> usize {
        // 缓存值：`cap_sectors` 在 `new()` 里由 `data.len()/SECTOR_SIZE` 得出且之后不变。
        self.cap_sectors
    }
    /// RAMDISK 的 `max_batch_sectors` 保持默认 `None`：一次请求就是一次 `copy_from_slice`，
    /// 扇区数只影响拷贝长度，不存在硬件传输粒度限制。
    fn read_block_async(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()> {
        self.read_block(block_id, buf)
    }
    fn write_block_async(&self, block_id: usize, buf: &[u8]) -> AlienResult<()> {
        self.write_block(block_id, buf)
    }
    /// RAMDISK 的屏障是**显式声明过的空操作**（rev3）。
    ///
    /// 返回 `Ok(())` 不违反契约，因为 `flush_support()` 如实报 `NoPersistentMedia`：
    /// 这里没有持久化介质，L2 这一级**不存在**，`Ok` 只表示"没有任何东西需要刷"。
    ///
    /// 强调（论文/答辩口径）：`flush() == Ok` 在这条后端上**不构成掉电持久性保证**，
    /// 进程退出/主机重启后 RAMDISK 内容全部丢失。
    fn flush(&self) -> AlienResult<()> {
        Ok(())
    }
    /// 无持久化介质：L2 不提供（不是"提供了但很弱"）。
    fn flush_support(&self) -> FlushSupport {
        FlushSupport::NoPersistentMedia
    }
    fn handle_irq(&self) {}
}
// << MEMFAT_IMPL_END

impl MemoryFat32Img {
    pub fn new(data: &'static mut [u8]) -> Self {
        // 容量在这里算一次（`data.len()/SECTOR_SIZE`），之后作为不可变字段使用：
        // 既让 `capacity()` 不必取锁，也让校验能在取锁之前完成。
        let cap_sectors = data.len() / SECTOR_SIZE;
        Self {
            data: RwLock::new(data),
            cap_sectors,
        }
    }
}

/// 块设备契约自检（**后端无关**，只验证接口语义，不涉及 DBFS2 / TAC 算法）。
///
/// ## 两种模式
///
/// - `destructive == true`：跑完整套件，含 512 B / 1 KiB / 4 KiB / 16 KiB / 33792 B（66 扇区）
///   写入、最后合法扇区、相邻扇区偏移交叉校验、内容往返、异步往返。
///   **只允许对 RAMDISK 使用**（它写的是自检专用的 256 KiB 缓冲，不碰任何真实磁盘）。
/// - `destructive == false`：只跑**不产生写入**的用例——非法长度、溢出、越界、
///   以及一次 16 KiB 多扇区**读**。适用于真实盘（`/dev/sda`、DBFS 持久化盘），
///   因为这些用例要么在提交前就被拒（不会发出任何 I/O），要么只读。
///
/// ## 为什么不能只用 RAMDISK 的 PASS 代表 VirtIO
///
/// RAMDISK 的 `copy_from_slice` 与 virtio 的 virtqueue 是两条完全不同的实现路径；
/// 前者只能证明"入参校验正确"，不能证明"多扇区请求真的被设备接受"。
/// 因此 VirtIO 必须单独跑一次（至少含一次真实的多扇区读）。
///
/// 返回 `(通过数, 总数)`。
pub fn blk_contract_selftest(dev: &dyn LowBlockDevice, destructive: bool) -> (usize, usize) {
    /// 自检专用缓冲：512 扇区 = 256 KiB。仅 `destructive` 模式使用。
    const BACKING_SECTORS: usize = 512;

    fn record(label: &str, expect_ok: bool, res: AlienResult<()>) -> bool {
        let ok = res.is_ok() == expect_ok;
        // rev3：打印**真实** errno，而不是把所有失败都写成 EINVAL。
        // 错误分级本身是契约的一部分（EINVAL / EOPNOTSUPP / EIO 语义不同），
        // 日志若把它们糊成一个词，证据就无法支撑"错误映射正确"这一结论。
        platform::println!(
            "[blk-contract] {:<12} expect={:<4} got={:?} {}",
            label,
            if expect_ok { "Ok" } else { "Err" },
            res,
            if ok { "PASS" } else { "FAIL" }
        );
        ok
    }

    let mut total = 0usize;
    let mut pass = 0usize;
    macro_rules! case {
        ($label:expr, $expect:expr, $call:expr) => {{
            total += 1;
            if record($label, $expect, $call) {
                pass += 1;
            }
        }};
    }

    let cap = dev.capacity();
    let cap_ok = dev.capacity_is_verified();

    // ---- flush 声明与实现必须自洽（rev3 新增；不产生任何数据写入）----
    //
    // 这是把 rev2 的"语义矛盾"变成可执行判据的地方：
    // - 声明 `Unsupported` ⇒ `flush()` 必须失败（不得伪成功）；
    // - 声明 `NoPersistentMedia` ⇒ 允许 `Ok`，但语义务必是"无介质可刷"；
    // - 声明 `Conditional` ⇒ 两种结果都合法，取决于设备是否 offer 该能力。
    {
        let sup = dev.flush_support();
        let res = dev.flush();
        let ok = match sup {
            FlushSupport::Unsupported => res.is_err(),
            FlushSupport::NoPersistentMedia => res.is_ok(),
            FlushSupport::Conditional => true,
        };
        total += 1;
        if ok {
            pass += 1;
        }
        platform::println!(
            "[blk-contract] {:<12} support={:?} flush={} {}",
            "flush_decl",
            sup,
            if res.is_ok() { "Ok" } else { "Err" },
            if ok { "PASS" } else { "INCONSISTENT" }
        );
    }

    // ---- 无副作用用例：形状非法 / 溢出 / 越界（全部必须在提交前被拒）----
    let b512 = [0x11u8; SECTOR_SIZE];
    let b513 = [0x55u8; 513]; // 非 512 对齐
    let mut b16k: Vec<u8> = Vec::new();
    b16k.resize(16384, 0x44);
    let mut rd16k: Vec<u8> = Vec::new();
    rd16k.resize(16384, 0);

    case!("w0", false, dev.write_block(0, &b512[..0]));
    case!("w513", false, dev.write_block(0, &b513));
    case!("r0", false, dev.read_block(0, &mut rd16k[..0]));
    case!(
        "wid_max",
        false,
        dev.write_block(usize::MAX, &b512) // checked_add 必须拒绝，不得回绕成合法 LBA
    );
    if cap_ok {
        case!("w_oob", false, dev.write_block(cap - 1, &b16k[..1024]));
        case!("w_cross_end", false, dev.write_block(cap - 8, &b16k));
        case!("r_oob", false, dev.read_block(cap, &mut rd16k[..SECTOR_SIZE]));
    }
    // 异步入口同一套判据（这里用非法长度，不产生任何提交）。
    case!("wa0", false, dev.write_block_async(0, &b512[..0]));
    case!("ra513", false, dev.read_block_async(0, &mut rd16k[..513]));

    // ---- 只读用例：真实多扇区读（对任何后端都安全）----
    case!("r16k", true, dev.read_block(0, &mut rd16k));

    if !destructive {
        return (pass, total);
    }

    // ---- 以下仅 RAMDISK：写入自检专用缓冲 ----
    let mut backing: Vec<u8> = Vec::new();
    backing.resize(BACKING_SECTORS * SECTOR_SIZE, 0u8);
    let backing: &'static mut [u8] = Box::leak(backing.into_boxed_slice());
    let mem = MemoryFat32Img::new(backing);
    let d: &dyn LowBlockDevice = &mem;
    let dcap = d.capacity();

    let b1k = [0x22u8; 1024];
    let b4k = [0x33u8; 4096];
    let mut b33792: Vec<u8> = Vec::new();
    b33792.resize(66 * SECTOR_SIZE, 0x77); // 与 TAC-1.5 实测最大请求形状一致

    case!("w512", true, d.write_block(0, &b512));
    case!("w1k", true, d.write_block(8, &b1k));
    case!("w4k", true, d.write_block(16, &b4k));
    case!("w16k", true, d.write_block(32, &b16k));
    case!("w33792", true, d.write_block(64, &b33792));
    case!("w_async", true, d.write_block_async(200, &b4k));
    let mut async_back = [0u8; 4096];
    case!("r_async", true, d.read_block_async(200, &mut async_back));
    total += 1;
    if async_back.iter().all(|b| *b == 0x33) {
        pass += 1;
        platform::println!("[blk-contract] {:<12} expect=0x33 got=0x33 PASS", "async_content");
    } else {
        platform::println!("[blk-contract] {:<12} expect=0x33 got=MISMATCH FAIL", "async_content");
    }

    // 边界：最后一个合法扇区必须成功（与 w_oob 成对，证明判据是 `<=` 而不是 `<`）。
    case!("w_last_legal", true, d.write_block(dcap - 1, &b512));

    // 偏移交叉校验：相邻扇区写不同 pattern，再逐扇区读回；
    // 专门抓 `start_block * SECTOR_SIZE` 这类"整体错位一个扇区"的错误。
    {
        let pat = [0xAAu8; SECTOR_SIZE];
        let _ = d.write_block(100, &pat);
        let pat = [0xBBu8; SECTOR_SIZE];
        let _ = d.write_block(101, &pat);
        let pat = [0xCCu8; SECTOR_SIZE];
        let _ = d.write_block(102, &pat);
        total += 1;
        let mut probe = [0u8; SECTOR_SIZE];
        let mut ok = true;
        for (i, want) in [(100usize, 0xAAu8), (101, 0xBB), (102, 0xCC)] {
            if d.read_block(i, &mut probe).is_err() || probe.iter().any(|b| *b != want) {
                ok = false;
            }
        }
        if ok {
            pass += 1;
        }
        platform::println!(
            "[blk-contract] {:<12} expect=sector-exact got={} {}",
            "w_off_x3",
            if ok { "sector-exact" } else { "MISALIGNED" },
            if ok { "PASS" } else { "FAIL" }
        );
    }

    // 内容往返：16 KiB 写 0x44，读回必须逐字节一致。
    {
        let mut back: Vec<u8> = Vec::new();
        back.resize(16384, 0);
        total += 1;
        let ok = d.read_block(32, &mut back).is_ok() && back.iter().all(|b| *b == 0x44);
        if ok {
            pass += 1;
        }
        platform::println!(
            "[blk-contract] {:<12} expect=0x44 got={} {}",
            "content16k",
            if ok { "0x44" } else { "MISMATCH" },
            if ok { "PASS" } else { "FAIL" }
        );
    }

    (pass, total)
}

/// 专用契约测试盘的**识别标记**（写在扇区 0 的头部）。
///
/// 为什么用标记而不是设备序号：序号会随 `crash_test` 的影子盘（第三块）漂移，
/// 一旦错位就会把测试写打到真实盘上。用标记则满足两条硬约束：
/// 1. **只测自己**：镜像由 `tools/make_contract_disk.sh` 生成时打上该标记；
/// 2. **绝不在未知用途的盘上写数据**：没有标记就不跑，避免"以为在测测试盘，
///    实际在测 sdcard.img / dbfs.img"这类事故。
pub const CONTRACT_DISK_MAGIC: &[u8; 21] = b"ALIEN-BLK-CONTRACT-V1";

/// 持久性标记所在扇区（跨重启可见）。
const CONTRACT_PERSIST_SECTOR: usize = 8;
/// 持久性标记内容。
const CONTRACT_PERSIST_MAGIC: &[u8; 16] = b"ALIEN-PERSIST-V1";

/// 破坏性测试区域起始扇区（16 KiB 用例占 64..96；66 扇区用例占 128..194）。均为测试盘专属。
const CONTRACT_TEST_SECTOR: usize = 64;
const CONTRACT_BIG_SECTOR: usize = 128;

/// VirtIO **专用测试盘**上的破坏性契约测试：真写、真读回、`flush`、跨重启校验。
///
/// 这是 RAMDISK 21 例无法替代的一条证据：`copy_from_slice` 与 virtqueue 是两条实现路径，
/// 前者只能证明"入参校验正确"，不能证明"多扇区请求真的被设备接受并原样回来"。
///
/// ## 安全边界
///
/// - 只对带 [`CONTRACT_DISK_MAGIC`] 的盘调用（判定在 `devices::init_block_device`）；
/// - 每个用例先读原始内容，测完**原样写回**，不留下垃圾；
/// - 只在 `blk_contract_virtio_write` feature 下编译，普通 `make run` 不会执行。
///
/// ## 返回值
///
/// `(通过数, 总数, 阶段)`：阶段用于区分"本次首次写入标记"与"重启后标记仍在"。
pub fn virtio_contract_write_test(dev: &dyn LowBlockDevice) -> (usize, usize, &'static str) {
    fn record(label: &str, ok: bool) -> bool {
        platform::println!(
            "[blk-contract] {:<14} {}",
            label,
            if ok { "PASS" } else { "FAIL" }
        );
        ok
    }

    let mut total = 0usize;
    let mut pass = 0usize;

    let cap = dev.capacity();
    platform::println!(
        "[blk-contract] backend=VirtIOBlk(testdisk) cap_sectors={} cap_verified={} max_batch={:?} flush_support={:?}",
        cap,
        dev.capacity_is_verified(),
        dev.max_batch_sectors(),
        dev.flush_support()
    );

    // ---- 阶段 0：持久性标记（跨重启）----
    // 首次启动：写入标记 + flush，并明确打印"需再跑一次验证"。
    // 第二次启动：标记仍在 → 证明「写 + flush + 重启」后数据可达（L2→L4 的最小证据）。
    let mut sec = [0u8; SECTOR_SIZE];
    total += 1;
    let stage = match dev.read_block(CONTRACT_PERSIST_SECTOR, &mut sec) {
        Err(_) => {
            let _ = record("persist_read", false);
            "PERSIST_READ_ERR"
        }
        Ok(()) => {
            if sec[..CONTRACT_PERSIST_MAGIC.len()] == CONTRACT_PERSIST_MAGIC[..] {
                pass += 1;
                let _ = record("persist_reboot", true);
                "PERSIST_OK_AFTER_REBOOT"
            } else {
                // 打标记：内容里带一个易识别字符，便于宿主侧直接 od 验证。
                let mut mark = [0u8; SECTOR_SIZE];
                mark[..CONTRACT_PERSIST_MAGIC.len()].copy_from_slice(CONTRACT_PERSIST_MAGIC);
                mark[SECTOR_SIZE - 1] = 0x5A;
                let w = dev.write_block(CONTRACT_PERSIST_SECTOR, &mark);
                let f = dev.flush();
                let ok = w.is_ok() && f.is_ok();
                if ok {
                    pass += 1;
                }
                let _ = record("persist_write", ok);
                "PERSIST_WRITTEN_RERUN_TO_VERIFY"
            }
        }
    };

    // ---- 用例 1：16 KiB 多扇区写 → 读回逐字节比对 → 复原 ----
    let mut orig: Vec<u8> = Vec::new();
    orig.resize(16384, 0u8);
    let mut back: Vec<u8> = Vec::new();
    back.resize(16384, 0u8);

    total += 1;
    let read_orig = dev.read_block(CONTRACT_TEST_SECTOR, &mut orig).is_ok();
    if read_orig {
        pass += 1;
    }
    let _ = record("read_orig16k", read_orig);

    let payload: Vec<u8> = {
        let mut v = Vec::new();
        v.resize(16384, 0x5Au8);
        v
    };
    total += 1;
    let w = dev.write_block(CONTRACT_TEST_SECTOR, &payload);
    let r = dev.read_block(CONTRACT_TEST_SECTOR, &mut back);
    let ok = w.is_ok() && r.is_ok() && back.iter().all(|b| *b == 0x5A);
    if ok {
        pass += 1;
    }
    let _ = record("write16k_readback", ok);

    // 复原：原样写回并读回确认，保证测试盘回到测试前状态。
    total += 1;
    let w = dev.write_block(CONTRACT_TEST_SECTOR, &orig);
    let r = dev.read_block(CONTRACT_TEST_SECTOR, &mut back);
    let ok = w.is_ok() && r.is_ok() && back[..] == orig[..];
    if ok {
        pass += 1;
    }
    let _ = record("restore16k", ok);

    // ---- 用例 2：66 扇区（33792 B，TAC-1.5 实测最大请求形状）----
    let mut big_orig: Vec<u8> = Vec::new();
    big_orig.resize(66 * SECTOR_SIZE, 0u8);
    let mut big_back: Vec<u8> = Vec::new();
    big_back.resize(66 * SECTOR_SIZE, 0u8);
    let big_payload: Vec<u8> = {
        let mut v = Vec::new();
        v.resize(66 * SECTOR_SIZE, 0x77u8);
        v
    };
    total += 1;
    let roi = dev.read_block(CONTRACT_BIG_SECTOR, &mut big_orig).is_ok();
    let w = dev.write_block(CONTRACT_BIG_SECTOR, &big_payload);
    let r = dev.read_block(CONTRACT_BIG_SECTOR, &mut big_back);
    let ok = roi && w.is_ok() && r.is_ok() && big_back.iter().all(|b| *b == 0x77);
    if ok {
        pass += 1;
    }
    let _ = record("write66sec_readback", ok);

    total += 1;
    let w = dev.write_block(CONTRACT_BIG_SECTOR, &big_orig);
    let r = dev.read_block(CONTRACT_BIG_SECTOR, &mut big_back);
    let ok = w.is_ok() && r.is_ok() && big_back[..] == big_orig[..];
    if ok {
        pass += 1;
    }
    let _ = record("restore66sec", ok);

    // ---- 用例 3：真实 virtio 上的非法请求必须在提交前被拒（不产生任何 I/O）----
    let b512 = [0u8; SECTOR_SIZE];
    let b513 = [0u8; 513];
    total += 1;
    let ok = dev.write_block(0, &b512[..0]).is_err();
    if ok {
        pass += 1;
    }
    let _ = record("reject_w0", ok);

    total += 1;
    let ok = dev.write_block(0, &b513).is_err();
    if ok {
        pass += 1;
    }
    let _ = record("reject_w513", ok);

    total += 1;
    let ok = dev.write_block(cap, &b512).is_err();
    if ok {
        pass += 1;
    }
    let _ = record("reject_w_oob", ok);

    total += 1;
    let ok = dev.write_block(usize::MAX, &b512).is_err();
    if ok {
        pass += 1;
    }
    let _ = record("reject_wid_max", ok);

    // ---- 用例 4：flush 与声明自洽（rev3：不再假定"必然 Ok"）----
    total += 1;
    let ok = match dev.flush_support() {
        FlushSupport::Unsupported => dev.flush().is_err(),
        _ => dev.flush().is_ok(),
    };
    if ok {
        pass += 1;
    }
    let _ = record("flush", ok);

    (pass, total, stage)
}

/// VF2 SDIO 的**假定**容量（扇区）＝ 32 GiB / 512。
///
/// 这是**未经核实**的值：`visionfive2-sd`（rev `dae131e`）的公开 API 只有
/// `new/init/read_block/write_block`，不暴露容量；其内部 `check_csd` 只把响应的状态位打印出来，
/// **没有解析 CSD 的 `c_size`**，结构体也没有容量字段。
///
/// 使用约束（四条，缺一即违规）：
/// 1. 本实现把 [`LowBlockDevice::capacity_is_verified`] 报为 `false`；
/// 2. 因此**只跳过与容量的比较**，绝不声称"越界已被拒绝"——该值不是从卡上读到的，
///    拿它判边界只会制造虚假的安全感；
/// 3. 初始化状态一律是 [`BlkInitState::ReadyCapacityUnverified`]，注册路径会打印 WARN，
///    **不会**拿到 `ReadyVerified`（`devices::block::blk_init_state()`）；
/// 4. **不得**把 32 GiB 写进论文/答辩材料当作实际设备容量；VF2 SDIO 后端整体标为 BLOCKED，
///    不能作为"已完成容量边界校验"的生产后端。
///
/// 真实容量的取得方式见 `research/decisions/interface-contract-fix-2026-12-14.md` §VF2。
const VF2_ASSUMED_SECTORS: usize = 32 * 1024 * 1024 * 1024 / SECTOR_SIZE;

pub struct VF2SDDriver {
    driver: Mutex<Vf2SdDriver<SdIoImpl, SleepOpsImpl>>,
    /// `handle_irq` 被调用的次数。
    ///
    /// 本后端**不应**收到中断（SDIO 分支不注册到 PLIC，走同步轮询）。
    /// 保留计数而不是空实现：万一将来有人把它接到中断上，
    /// 这里会留下可观测证据，而不是把中断静默吞掉。
    ///
    /// **这不是中断处理实现**（rev3 明确）：真值恒为 0；一旦 PLIC 注册出现，
    /// 必须换成"读并清除 SDIO 中断状态 + 完成链推进"的真实现，计数只能作为回归护栏。
    irq_unexpected: AtomicUsize,
}

impl VF2SDDriver {
    pub fn new() -> Self {
        Self {
            driver: Mutex::new(Vf2SdDriver::new(SdIoImpl)),
            irq_unexpected: AtomicUsize::new(0),
        }
    }
    pub fn init(&mut self) {
        self.driver.lock().init();
    }
    /// 诊断：`handle_irq` 被误调用的次数（正常应恒为 0）。
    pub fn irq_unexpected_count(&self) -> usize {
        self.irq_unexpected.load(Ordering::Relaxed)
    }
}

impl LowBlockDevice for VF2SDDriver {
    /// 多扇区读 → **适配层内部拆成 N 个单扇区 SD 命令**。
    ///
    /// 为什么要拆：`visionfive2-sd` 的底层实现是
    /// `assert_eq!(buf.len(), 512)` + `Cmd::ReadSingleBlock`（CMD17），
    /// 一次只接受一个扇区；直接把 16 KiB 送进去会在断言处 panic。
    ///
    /// 语义声明：**这里拆分不改变接口契约**——`LowBlockDevice` 允许 N 扇区，
    /// 由后端按硬件能力落地。代价是 TAC-1 / TAC-1.5 在 VF2 上**不减少实际硬件请求数**，
    /// 只是把 N 个请求在适配层按序发出；论文必须如实标注这一点，不得计入 TAC 收益。
    fn read_block(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()> {
        // 形状校验在拆分之前：非 512 整数倍在这里就被拒，不会走到下游断言。
        let nsec = validate_req_shape(buf.len())?;
        // 地址溢出校验**必须做**（与容量是否已知无关）：`block_id + nsec` 回绕会把
        // 请求打到设备开头。容量比较则跳过，见 VF2_ASSUMED_SECTORS。
        validate_req_span(block_id, nsec)?;
        let mut driver = self.driver.lock();
        for i in 0..nsec {
            let off = i * SECTOR_SIZE;
            // 逐个扇区再算一次 checked_add：即使 span 校验通过，也不依赖 `block_id + i`
            // 在无符号下不回绕这一隐含假设（例如本函数被别处以非法 span 调用）。
            let sector = block_id.checked_add(i).ok_or(LinuxErrno::EINVAL)?;
            // 第三方驱动在 I/O 失败时内部 `.unwrap()` → 这里**无法**把错误映射成 EIO。
            // 属已知缺陷（BLOCKED，需上游修改），不得据此声称 VF2 已具备错误传播能力。
            driver.read_block(sector, &mut buf[off..off + SECTOR_SIZE]);
        }
        Ok(())
    }

    /// 多扇区写 → 适配层内部拆成 N 个单扇区 CMD24。
    ///
    /// **部分完成语义**：第 N 个扇区失败时，前 N-1 个可能已经落到卡上；
    /// 本实现不做也不承诺回滚（块设备层没有事务能力），见 trait 文档 §4。
    fn write_block(&self, block_id: usize, buf: &[u8]) -> AlienResult<()> {
        let nsec = validate_req_shape(buf.len())?;
        validate_req_span(block_id, nsec)?;
        let mut driver = self.driver.lock();
        for i in 0..nsec {
            let off = i * SECTOR_SIZE;
            let sector = block_id.checked_add(i).ok_or(LinuxErrno::EINVAL)?;
            driver.write_block(sector, &buf[off..off + SECTOR_SIZE]);
        }
        Ok(())
    }

    /// 假定容量（扇区）。**不是**从卡上读到的真实容量，见 `VF2_ASSUMED_SECTORS`。
    fn capacity(&self) -> usize {
        VF2_ASSUMED_SECTORS
    }

    /// 诚实标注：容量是假设值，不是从卡上读到的。
    fn capacity_is_verified(&self) -> bool {
        false
    }

    /// 初始化状态：容量未核实（rev3）。
    ///
    /// 刻意**覆盖**而不是靠默认推导：调用方（`devices::block::init_block_device`）
    /// 会据此打印 WARN 并登记 `CapacityUnverified`，使这块后端**拿不到**
    /// `ReadyVerified` 的生产设备状态——即使将来有人把 `capacity_is_verified`
    /// 误改成 `true`，这一行仍是显式的第二道声明。
    fn init_state(&self) -> BlkInitState {
        BlkInitState::ReadyCapacityUnverified
    }

    /// 硬件传输粒度是单扇区；接口仍接受 N 扇区（由本适配层拆分）。
    fn max_batch_sectors(&self) -> Option<usize> {
        Some(1)
    }

    fn read_block_async(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()> {
        self.read_block(block_id, buf)
    }

    fn write_block_async(&self, block_id: usize, buf: &[u8]) -> AlienResult<()> {
        self.write_block(block_id, buf)
    }

    /// **没有持久化屏障可用**，因此返回 `EOPNOTSUPP` 而不是伪成功（rev3 修正）。
    ///
    /// `visionfive2-sd` 的公开 API 只有 `new/init/read_block/write_block`，
    /// 没有任何 flush / CMD / ACMD 出口，也没有能发出 `CMD6`/`ACMD41` 之类
    /// 缓存控制的入口。也就是说：**本后端无法完成设备缓存刷新**。
    ///
    /// rev2 曾在这里返回 `Ok(())`，造成契约矛盾——调用方 `device.flush()?` 看到成功，
    /// 就会认为易失写缓存已刷到介质。rev3 改为显式失败：
    ///
    /// - 返回 [`LinuxErrno::EOPNOTSUPP`]：能力不存在，而不是"这次失败了"；
    /// - 调用方（`BlockDevice::flush` → `VfsFile::fsync`）会把错误上抛，
    ///   于是 `fsync()` 在 VF2 上**不会**假报成功；
    /// - 该后端的 L2 状态：**BLOCKED / 未确认**，不得在任何材料里声称持久化。
    ///
    /// 注意"刷不了"不等于"数据一定丢"：卡可能自己会在空闲时回写，
    /// 但那是设备内部行为，没有可验证的完成点，因此不能作为 L2 证据。
    fn flush(&self) -> AlienResult<()> {
        Err(LinuxErrno::EOPNOTSUPP.into())
    }

    /// 明确声明"不支持可靠刷新"，与 `flush()` 的返回值一致。
    fn flush_support(&self) -> FlushSupport {
        FlushSupport::Unsupported
    }

    /// 本后端**不注册**到 PLIC（见 `devices::init_block_device` 的 SDIO 分支），
    /// 因此该函数正常不可能被调用。
    ///
    /// 但**不做静默空实现**：改为计数 + 首次打印。理由是把 `unimplemented!()` 换成 `{}`
    /// 会让"中断被误接、然后被悄悄丢弃"变成不可观测的故障；
    /// 计数至少让下一次有人把它接到中断上时，能在统计里立刻看到。
    ///
    /// **边界（rev3 明确）**：计数 + 告警**不是**中断处理。
    /// 它只保证"被误调用时不会静默"，不保证中断被应答（ack）或完成链被推进。
    /// 若未来 PLIC 注册路径变化，必须用真实现替换本函数
    /// （读 SDIO 中断状态 → 清除 → 推进完成链），不能把本计数当作已处理。
    fn handle_irq(&self) {
        let n = self.irq_unexpected.fetch_add(1, Ordering::Relaxed);
        if n == 0 {
            platform::println!(
                "[blk] WARN: VF2SDDriver::handle_irq entered — this is NOT an IRQ handler \
                 (no ack, no completion). This backend is polling-only; if you wired SDIO to \
                 PLIC, implement a real handler or remove the registration."
            );
        }
    }
}


pub struct SdIoImpl;
pub const SDIO_BASE: usize = 0x16020000;

impl SDIo for SdIoImpl {
    fn read_reg_at(&self, offset: usize) -> u32 {
        let addr = (SDIO_BASE + offset) as *mut u32;
        unsafe { addr.read_volatile() }
    }
    fn write_reg_at(&mut self, offset: usize, val: u32) {
        let addr = (SDIO_BASE + offset) as *mut u32;
        unsafe { addr.write_volatile(val) }
    }
    fn read_data_at(&self, offset: usize) -> u64 {
        let addr = (SDIO_BASE + offset) as *mut u64;
        unsafe { addr.read_volatile() }
    }
    fn write_data_at(&mut self, offset: usize, val: u64) {
        let addr = (SDIO_BASE + offset) as *mut u64;
        unsafe { addr.write_volatile(val) }
    }
}

pub struct SleepOpsImpl;

impl SleepOps for SleepOpsImpl {
    fn sleep_ms(ms: usize) {
        sleep_ms(ms)
    }
    fn sleep_ms_until(ms: usize, f: impl FnMut() -> bool) {
        sleep_ms_until(ms, f)
    }
}

fn sleep_ms(ms: usize) {
    let start = read_timer();
    while read_timer() - start < ms * CLOCK_FREQ / 1000 {
        core::hint::spin_loop();
    }
}

fn sleep_ms_until(ms: usize, mut f: impl FnMut() -> bool) {
    let start = read_timer();
    while read_timer() - start < ms * CLOCK_FREQ / 1000 {
        if f() {
            return;
        }
        core::hint::spin_loop();
    }
}
