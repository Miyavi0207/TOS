use alloc::sync::Arc;
#[cfg(not(feature = "dbfs_persist"))]
use alloc::{boxed::Box, vec::Vec};
use platform::println;

use constants::DeviceId;
use device_interface::{BlkInitState, BlockDevice};
use drivers::block_device::GenericBlockDevice;
use spin::Once;
use vfscore::{
    error::VfsError,
    file::VfsFile,
    inode::{InodeAttr, VfsInode},
    utils::{VfsFileStat, VfsNodeType, VfsPollEvents},
    VfsResult,
};
pub static BLOCK_DEVICE: Once<Arc<GenericBlockDevice>> = Once::new();

/// DBFS2 专用的独立块设备（与 /dev/sda 解耦，避免互相干扰）。
/// 由 `init_dbfs_ramdisk` 在内存中造一块零初始化的 RAMDISK，作为 DBFS2 的存储后端，
/// 使 DBFS2 像 diskfs/fat32 一样坐在块设备层之上（满足「块结构」约束）。
/// 当启用 `dbfs_persist` feature 时，则改为由第二块 virtio-blk 盘填充（见 init_block_device）。
pub static DBFS_BLOCK_DEVICE: Once<Arc<GenericBlockDevice>> = Once::new();

/// M1.5 崩溃实验的**影子盘**（`durable` 镜像落点，第三块 virtio-blk）。
///
/// 只有 `crash_test` 构建会挂第三块盘；没有它时崩溃实验直接不启动。
pub static SHADOW_BLOCK_DEVICE: Once<Arc<GenericBlockDevice>> = Once::new();

/// 把扇区写到影子盘（`drivers::crash` 通过函数指针调用，避免 `dyn` 跨 static）。
fn shadow_write(block_id: usize, buf: &[u8]) {
    if let Some(dev) = SHADOW_BLOCK_DEVICE.get() {
        // 影子盘的写也是 write-through，因此宿主机镜像里立刻可见。
        let _ = dev.write(buf, block_id * 512);
    }
}

/// 影子盘的**部分扇区**写：读旧扇区 → 覆盖前 `len` 个字节 → 写回。
/// 用来模拟"一个 512B 扇区只落了一半"的字节级撕裂。
fn shadow_write_partial(block_id: usize, buf: &[u8]) {
    if let Some(dev) = SHADOW_BLOCK_DEVICE.get() {
        let mut sec = [0u8; 512];
        let off = block_id * 512;
        let _ = dev.read(&mut sec, off);
        let n = buf.len().min(512);
        sec[..n].copy_from_slice(&buf[..n]);
        let _ = dev.write(&sec, off);
    }
}

/// virtio-blk 盘序号计数器：第一块给 /dev/sda（fat32/diskfs），
/// 第二块（当 `dbfs_persist` 开启时）给 /dev/dbfs（DBFS2）。
/// 用原子计数区分两块盘，避免依赖 base_addr 的硬编码。
static VIRTIO_BLK_INDEX: spin::Mutex<usize> = spin::Mutex::new(0);

/// 主块设备（`/dev/sda`）的**初始化状态**（rev3）。
///
/// `0` = 尚未登记，`1` = `ReadyVerified`，`2` = `ReadyCapacityUnverified`。
///
/// 为什么需要它：`capacity()` 对"从设备读到真实容量"和"写死 32 GiB 的假设"返回
/// 同一种数（`usize`），注册路径无法区分。把状态单独登记后，
/// 上层（自检、实验脚本、论文表格）可以查 `blk_init_state()`，
/// 而不是把"能算出容量"当成"容量可信"。
static BLK_INIT_STATE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// 读主块设备的初始化状态；`None` 表示尚未登记。
pub fn blk_init_state() -> Option<BlkInitState> {
    match BLK_INIT_STATE.load(core::sync::atomic::Ordering::Relaxed) {
        1 => Some(BlkInitState::ReadyVerified),
        2 => Some(BlkInitState::ReadyCapacityUnverified),
        _ => None,
    }
}

/// 主块设备是否**可作为已验证的生产后端**（容量已核实）。
///
/// VF2 SDIO 恒为 `false`：其容量是常量假设，未经 CSD 核实。
///
/// **这是查询，不是门禁**（rev3 澄清）：本函数**不**拦截挂载、**不**让设备离场，
/// 也没有任何调用点。VF2 即便返回 `false` 仍会照常注册并供文件系统使用——
/// 只是不得被**表述**为"已验证容量 / 生产可信"。真正的判定点只有两个：
/// boot 日志的 `[blk] state=...` 与 `WARN`，以及 `blk_init_state()`。
/// 若将来需要硬门禁（例如拒绝在未核实容量上跑崩溃实验），必须**显式**加在
/// 调用方，而不是假定本函数已经有这个作用。
pub fn blk_is_production_verified() -> bool {
    matches!(blk_init_state(), Some(BlkInitState::ReadyVerified))
}

/// 登记并打印设备状态：未核实容量时打 WARN，且**不**登记为 `ReadyVerified`。
fn record_blk_state(dev: &GenericBlockDevice, tag: &str) {
    let state = dev.init_state();
    let code = match state {
        BlkInitState::ReadyVerified => 1u8,
        BlkInitState::ReadyCapacityUnverified => 2u8,
    };
    BLK_INIT_STATE.store(code, core::sync::atomic::Ordering::Relaxed);
    println!(
        "[blk] backend={} state={:?} cap_sectors={} cap_verified={}",
        tag,
        state,
        dev.low_device().capacity(),
        dev.low_device().capacity_is_verified()
    );
    if state == BlkInitState::ReadyCapacityUnverified {
        // 不是"警告一下继续当正常盘用"：这句话是明确的状态降级声明。
        println!(
            "[blk] WARN: {} registered as CapacityUnverified — NOT a production-verified backend. \
             capacity is an assumption, range checks are skipped, do not cite it as device size.",
            tag
        );
    }
}

/// 专用契约测试盘的识别：读扇区 0，看是否带 `CONTRACT_DISK_MAGIC`。
///
/// 只读 512 B，且仅在 `blk_contract_virtio_write` 构建里执行；
/// 不参与任何生产路径的判定（正常构建里本函数不存在）。
#[cfg(feature = "blk_contract_virtio_write")]
fn is_contract_test_disk(dev: &GenericBlockDevice) -> bool {
    let mut sec = [0u8; 512];
    if dev.read(&mut sec, 0).is_err() {
        return false;
    }
    let magic = drivers::block_device::CONTRACT_DISK_MAGIC;
    sec[..magic.len()] == magic[..]
}

/// 登记一块 virtio-blk 设备：第一块 -> BLOCK_DEVICE(/dev/sda)，第二块 -> DBFS_BLOCK_DEVICE(/dev/dbfs)。
/// `dbfs_persist` feature 关闭时，DBFS2 仍走 RAMDISK（init_dbfs_ramdisk），第二块盘被忽略。
pub fn init_block_device(block_device: Arc<GenericBlockDevice>) {
    // 专用契约测试盘：**按镜像标记识别，不占设备序号**。
    // 放在序号分配之前，避免它把 sda/dbfs/影子盘的编号顶掉。
    #[cfg(feature = "blk_contract_virtio_write")]
    {
        if is_contract_test_disk(&block_device) {
            let (passed, total, stage) = drivers::block_device::virtio_contract_write_test(
                block_device.low_device(),
            );
            println!(
                "[blk-contract] backend=VirtIOBlk(testdisk) {} {}/{} stage={}",
                if passed == total { "PASS" } else { "FAIL" },
                passed,
                total,
                stage
            );
            // 测试盘不注册为 sda/dbfs/影子盘，直接退出，不消耗序号。
            return;
        }
    }

    let mut idx = VIRTIO_BLK_INDEX.lock();
    let n = *idx;
    *idx += 1;
    drop(idx);

    if n == 0 {
        // 第一块：sda（fat32/diskfs 的持久化后端）
        record_blk_state(&block_device, "sda");
        //
        // 契约自检（只读子集）：非法长度/溢出/越界三类必须在提交前被拒（不产生任何 I/O），
        // 外加一次 16 KiB 多扇区**读**——只读不写，不会污染这块盘上的用户数据。
        // 为什么单独一个 feature：该读会进 D 层计数，不能混进 M2/M5 的测量构建。
        #[cfg(feature = "blk_contract_virtio")]
        {
            let (passed, total) =
                drivers::block_device::blk_contract_selftest(block_device.low_device(), false);
            println!(
                "[blk-contract] backend=VirtIOBlk (read-only) {} {}/{}",
                if passed == total { "PASS" } else { "FAIL" },
                passed,
                total
            );
        }
        BLOCK_DEVICE.call_once(|| block_device);
    } else if n == 1 {
        // 第二块：dbfs（DBFS2 的持久化后端）
        // 仅在 dbfs_persist feature 开启时接管；否则忽略（DBFS2 用 RAMDISK）。
        #[cfg(feature = "dbfs_persist")]
        DBFS_BLOCK_DEVICE.call_once(|| block_device);
        #[cfg(not(feature = "dbfs_persist"))]
        {
            let _ = block_device;
            println!("Ignoring 2nd virtio-blk device (dbfs_persist feature disabled)");
        }
    } else if n == 2 {
        // 第三块：崩溃实验的影子盘（durable 镜像）。
        SHADOW_BLOCK_DEVICE.call_once(|| block_device);
        drivers::crash::set_shadow_writer(shadow_write);
        drivers::crash::set_shadow_write_partial(shadow_write_partial);
        // **从 mount 一开始就跟踪**：否则影子盘拿不到格式化期与首次提交的扇区，
        // durable 镜像就是残缺的（第一次跑 P2 就踩到了这个坑：恢复时 DB 被当成空盘重新格式化）。
        drivers::crash::set_enabled(true);
        println!("Init shadow block device (durable image for crash tests)");
    } else {
        println!("Ignoring virtio-blk device index {}", n);
    }
}

/// 构造 DBFS2 的块设备。
///
/// - `dbfs_persist` 关闭（默认）：在堆上分配一块零初始化的 RAMDISK，包装成 GenericBlockDevice。
///   镜像 init_ramdisk 的做法，但使用独立缓冲区，且零初始化（供 JammDB 首次格式化）。
/// - `dbfs_persist` 开启：不造 RAMDISK，DBFS2 改用第二块 virtio-blk 盘（由 init_block_device
///   在 init_device 阶段填充 DBFS_BLOCK_DEVICE），实现真正的持久化（崩溃一致性测试的前提）。
///
/// 必须在 vfs 的 scan_system_devices（注册 /dev/dbfs）之前调用。
pub fn init_dbfs_ramdisk() {
    #[cfg(feature = "dbfs_persist")]
    {
        // 持久化模式：DBFS_BLOCK_DEVICE 已由第二块 virtio-blk 填充。
        // 若未填充（qemu 没挂第二块盘），这里 panic 提示配置错误。
        if DBFS_BLOCK_DEVICE.get().is_none() {
            panic!("dbfs_persist enabled but no 2nd virtio-blk device found (add -drive file=tools/dbfs.img -device virtio-blk-device)");
        }
        // M1.5：把 DBFS 后端标记为崩溃实验的跟踪对象（只有它的写要进易失层）。
        if let Some(dev) = DBFS_BLOCK_DEVICE.get() {
            dev.set_crash_tracked(true);
        }
        println!("Init dbfs block device (persistent virtio-blk) success");
    }

    #[cfg(not(feature = "dbfs_persist"))]
    {
        use drivers::block_device::MemoryFat32Img;

        const DBFS_DISK_SIZE: usize = 16 * 1024 * 1024; // 16MB，对齐 dbfs2 super_blk 的 disk_size

        // 在已初始化的内核堆上分配零化缓冲区，并泄漏为 'static，供 MemoryFat32Img 持有。
        let mut buf: Vec<u8> = Vec::new();
        buf.resize(DBFS_DISK_SIZE, 0u8);
        let buf: &'static mut [u8] = Box::leak(buf.into_boxed_slice());

        let block_device = GenericBlockDevice::new(Box::new(MemoryFat32Img::new(buf)));
        let block_device = Arc::new(block_device);

        // 块设备契约自检（接口层，**不涉及** DBFS2 / TAC 算法）。
        // 必须放在 `call_once` 之前：`call_once` 会移走 Arc。
        // destructive=true 只写自检自己的 256 KiB 缓冲，不触碰这块 16 MiB 的 DBFS 盘。
        #[cfg(feature = "blk_contract")]
        {
            let (passed, total) =
                drivers::block_device::blk_contract_selftest(block_device.low_device(), true);
            println!(
                "[blk-contract] backend=MemoryFat32Img {} {}/{}",
                if passed == total { "PASS" } else { "FAIL" },
                passed,
                total
            );
        }

        DBFS_BLOCK_DEVICE.call_once(|| block_device);
        println!("Init dbfs block device (RAMDISK) success");
    }
}

pub struct BLKDevice {
    device_id: DeviceId,
    device: Arc<GenericBlockDevice>,
}

/// 第一块 virtio-blk 盘的容量（MiB）。用作顺序写对照实验的负载选择器：
/// 1 MiB -> 1x4KiB，2 MiB -> 8x4KiB，3 MiB -> 1x32KiB。仅测量用，正常运行不受影响。
pub fn first_disk_mib() -> usize {
    match BLOCK_DEVICE.get() {
        Some(dev) => dev.size() / (1024 * 1024),
        None => 0,
    }
}

impl BLKDevice {
    pub fn new(device_id: DeviceId, device: Arc<GenericBlockDevice>) -> Self {
        Self { device_id, device }
    }
    pub fn device_id(&self) -> DeviceId {
        self.device_id
    }
}

impl VfsFile for BLKDevice {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> VfsResult<usize> {
        // [blkstat] A：DBFS2 -> VFS 的读调用（与宿主侧 m0-trace 的口径对齐）
        drivers::blkstat::a_read(buf.len());
        self.device
            .read(buf, offset as usize)
            .map_err(|_| VfsError::IoError)
    }
    fn write_at(&self, offset: u64, buf: &[u8]) -> VfsResult<usize> {
        // [blkstat] A：DBFS2 -> VFS 的写调用。注意这是"调用次数/字节"，
        // 不是设备请求数——后者只在 D 层（virtio 提交）才可信。
        drivers::blkstat::a_write(buf.len());
        self.device
            .write(buf, offset as usize)
            .map_err(|_| VfsError::IoError)
    }
    fn poll(&self, _event: VfsPollEvents) -> VfsResult<VfsPollEvents> {
        unimplemented!()
    }
    fn ioctl(&self, _cmd: u32, _arg: usize) -> VfsResult<usize> {
        unimplemented!()
    }
    /// `flush()`：把设备易失缓存刷到介质（M1.2 链路上的一环）。
    /// 不是"回写页缓存"——本层是 write-through，数据早已在设备上。
    fn flush(&self) -> VfsResult<()> {
        self.device.flush().map_err(|_| VfsError::IoError)
    }
    /// `fsync()`：与 `flush()` 等价（本层没有独立的元数据要额外提交）。
    /// 错误必须原样上报，否则用户态 `fsync()` 的成功就失去意义。
    fn fsync(&self) -> VfsResult<()> {
        self.device.flush().map_err(|_| VfsError::IoError)
    }
}

impl VfsInode for BLKDevice {
    fn set_attr(&self, _attr: InodeAttr) -> VfsResult<()> {
        Ok(())
    }
    fn get_attr(&self) -> VfsResult<VfsFileStat> {
        Ok(VfsFileStat {
            st_rdev: self.device_id.id(),
            st_size: self.device.size() as u64,
            st_blksize: 512,
            ..Default::default()
        })
    }
    fn inode_type(&self) -> VfsNodeType {
        VfsNodeType::BlockDevice
    }
}
