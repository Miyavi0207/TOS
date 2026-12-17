#![no_std]

use core::any::Any;

use constants::{io::RtcTime, AlienResult, LinuxErrno};

pub trait DeviceBase: Sync + Send {
    fn handle_irq(&self);
}

pub trait BlockDevice: DeviceBase {
    fn read(&self, buf: &mut [u8], offset: usize) -> AlienResult<usize>;
    fn write(&self, buf: &[u8], offset: usize) -> AlienResult<usize>;
    fn size(&self) -> usize;
    fn flush(&self) -> AlienResult<()>;
}

/// 系统逻辑扇区大小（字节）。
///
/// Alien 的块设备层把**逻辑扇区固定为 512 B**，不是"RAMDISK 的假设"：
/// 页缓存 4 KiB = 8 扇区、`GenericBlockDevice::size() == capacity() * 512`、
/// TAC-1/TAC-1.5 的合并区间按 512 计算、`blkstat` 的 B/C/D 三层计数均以 512 为单位。
///
/// 若接入逻辑扇区非 512 B 的介质（4Kn NVMe、4096 B SD 等），
/// **必须由该设备的驱动在适配层完成换算**，使 `LowBlockDevice` 对外仍表现为 512 B 扇区；
/// 不得把非 512 B 的粒度泄漏到通用块层。
///
/// 现状限制：`virtio-drivers`（rev 3a9a69c）未暴露 `blk_size`，本层**无法查询**设备真实逻辑扇区。
/// 因此"以设备实际逻辑扇区为准"在当前实现里做不到，本常量即全系统契约。
pub const SECTOR_SIZE: usize = 512;

/// 后端对「持久化屏障」（L2）的支持程度。
///
/// 这个声明与 [`LowBlockDevice::flush`] 的返回值**必须自洽**（`blk_contract_selftest`
/// 会检查）：
///
/// | 取值 | `flush()` 的合法行为 | L2 状态 |
/// |---|---|---|
/// | [`FlushSupport::NoPersistentMedia`] | 允许 `Ok(())`（无介质可刷的空操作） | **不提供**（该级不存在） |
/// | [`FlushSupport::Conditional`] | 设备具备该能力时发真请求，否则必须失败 | 条件支持 |
/// | [`FlushSupport::Unsupported`] | **必须**返回 `EOPNOTSUPP`，不得伪成功 | BLOCKED |
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum FlushSupport {
    /// 没有持久化介质（RAMDISK）：`flush()` 是空操作，**不构成掉电持久性保证**。
    NoPersistentMedia,
    /// 设备可能支持（VirtIO 的 `VIRTIO_BLK_F_FLUSH`）：是否真发请求取决于协商结果。
    Conditional,
    /// 能力不存在（VF2 SDIO 上游无 flush 出口）：调用必须显式失败。
    Unsupported,
}

/// 块设备**初始化状态**：用于区分「容量真实可信」与「尺寸只是假设」。
///
/// 为什么单列一个状态而不是只看 `capacity_is_verified()`：注册路径容易把
/// `capacity()` 能返回一个数当作"设备就绪"，而 VF2 的 32 GiB 是**常量假设**，
/// 与真实 CSD 无关。用命名状态强制调用方在注册时显式处理，而不是默认成功。
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BlkInitState {
    /// 容量已核实（RAMDISK 由内存长度得出、VirtIO 由设备 `capacity` 得出）：可作生产后端。
    ReadyVerified,
    /// 容量**未核实**（VF2 SDIO）：可以跑，但**不得**当作已验证的生产后端，
    /// 不得声称"越界已被容量拒绝"，也不得把假设容量写进论文/答辩材料。
    ReadyCapacityUnverified,
}

/// 低层块设备：以**逻辑扇区**（[`SECTOR_SIZE`]）为单位读写。
///
/// ## 1. 缓冲区语义：一段**连续扇区**，不是一个扇区
///
/// `read_block` / `write_block` / `*_async` 的 `buf` 覆盖
/// `nsec = buf.len() / SECTOR_SIZE` 个**物理连续**的扇区，
/// 起始于 `block_id`，即区间 `[block_id, block_id + nsec)`。
///
/// 必须满足：
/// 1. `buf.len() != 0` 且 `buf.len() % SECTOR_SIZE == 0`；
/// 2. 区间不越过 `capacity()`（当 [`Self::capacity_is_verified`] 为 `true` 时）；
/// 3. 扇区必须连续——不支持分散/聚集（scatter-gather）列表；
/// 4. 违反 1/2 时返回 **`EINVAL`**，**不得在本实现内 `assert!` / `panic!`**。
///
/// ## 2. 批量能力：接口允许 N 扇区，后端可自行分片
///
/// 本接口**允许**一次携带多个连续扇区（TAC-1 最多 8、TAC-1.5 最多 66/128），
/// 但**不要求**后端用一次硬件传输完成它：
///
/// - VirtIO / RAMDISK：一次请求即一次传输/一次内存拷贝；
/// - VF2 SD：适配层把 N 扇区拆成 N 个单扇区 SD 命令（CMD17/CMD24 本身只有单块语义），
///   再按顺序提交。**因此 TAC 在 VF2 上不减少实际硬件请求数**，这是平台适配的性能限制，
///   不能表述为 TAC 的收益。
///
/// **语义边界（易混点）**：[`Self::max_batch_sectors`] 描述的是**单次底层批量传输能力**
/// （一次硬件命令/一次 virtqueue 提交能携带多少扇区），
/// **不是**本接口能接收的请求大小上限。两者必须分开读：
///
/// - 接口层：接受任意 `N >= 1` 的连续扇区请求（只要形状合法）；
/// - 传输层：实现可把该请求拆成多次底层传输，拆分对调用方不可见。
///
/// 因此调用方**不得**按 `max_batch_sectors()` 自行切分——切分是实现的内部事务，
/// 上移会让批量策略泄漏到通用块层。该方法只用于如实描述平台能力
/// （供实验口径、论文表格与性能解释使用）。
///
/// ## 3. 错误分级
///
/// | 情形 | 返回 |
/// |---|---|
/// | 长度非法（0 / 非 512 整数倍）、区间越界、`block_id + nsec` 溢出 | `EINVAL` |
/// | 形状合法但设备/介质失败（含超时、CRC、介质错误） | `EIO` |
/// | 实现不具备该能力（未实现的方法、`flush` 无出口） | `EOPNOTSUPP` / `ENOSYS`，不得 `unimplemented!()` 后在 I/O 路径上炸 |
///
/// 本层只保证**接口边界不 panic**。端到端是否停机取决于调用方：
/// 当前 `GenericBlockDevice` 的 6 处 `write_block`/`read_block` 仍使用 `unwrap`，
/// 即非法请求在完整路径上**仍会停机**——该问题归 M3 / F12，不属于本契约的承诺范围。
///
/// ## 4. 原子性：多扇区请求**不**承诺事务原子性
///
/// - 一个 N 扇区请求即使在设备层是一次传输，也可能因掉电/介质错误**部分完成**；
/// - 返回 `Ok` 只表示「N 个扇区已按实现语义提交」，**不表示已持久化**；
/// - 返回 `Err` 时设备状态**未定义**：可能有 `0..N` 个扇区已落到介质，
///   调用方不得假设「全有或全无」，也不得据此认为可以安全重试而不留残留；
/// - 事务原子性由上层（JammDB 的提交记录 + 恢复流程）保证，**不来自块设备接口**。
///
/// ## 5. 持久化：四级语义必须分开说，不能互相替代
///
/// 「写成功了」这句话在存储栈里至少有四种互不蕴含的含义。
/// rev3 的关键修正是：**L1 要按接口承诺的完成时点读，L3 是数据库逻辑原子性而非块设备物理原子性，
/// 且 L4 不是 L2 + L3 的自动推论。**
///
/// | 级别 | 准确含义 | 由谁保证 / 如何验证 |
/// |---|---|---|
/// | **L1 块设备请求完成** | 该请求已在**接口承诺的完成时点**完成 | 块设备层（见下方"L1 的时点"） |
/// | **L2 后端承诺的缓存刷新** | 后端**自己声明支持的那种**刷新动作已成功完成 | 块设备层（`flush()` + [`Self::flush_support`]） |
/// | **L3 事务逻辑提交** | JammDB 认为该事务已提交：提交记录可见、逻辑上全有或全无 | JammDB（提交记录 + 恢复流程） |
/// | **L4 崩溃恢复后可见** | 崩溃并重新挂载后，已提交事务的状态**重新可见** | L2 + L3 + 正确写序 + 提交记录持久化 + 恢复算法正确（由崩溃恢复实验验证） |
///
/// ### L1 的时点（同步 / 异步必须分开读）
///
/// - 同步 `read_block` / `write_block` 返回 `Ok`：请求**已完成**——
///   RAMDISK 是内存拷贝已落；VirtIO 是已收到 `RespStatus::OK`（设备侧完成）。
/// - 异步 `read_block_async` / `write_block_async` 返回 `Ok`：含义是**实现声明的时点**。
///   本仓库两个实现都在 `complete_*` 取回后返回，因此等价于"已完成"；
///   但接口**不**把"已进入 virtqueue/已提交"当作 `Ok` 的默认含义。
///   调用方不得跨实现假设异步 `Ok` 一定等于完成——必须看实现文档。
/// - 两者都**不**蕴含 L2：`Ok` 时数据可能仍在设备易失缓存里。
///
/// ### L2 的强度按后端声明读（不得统一表述为"已持久化"）
///
/// | 后端 | `flush()` 做什么 | `flush_support()` | 能声称到哪一级 |
/// |---|---|---|---|
/// | RAMDISK（`MemoryFat32Img`） | 空操作（显式声明） | `NoPersistentMedia` | 仅 L1/L3；**L2 不存在**，进程退出即全丢 |
/// | VirtIO（`VirtIOBlkWrapper`） | 真发 `VIRTIO_BLK_T_FLUSH`；设备未 offer `F_FLUSH` 时返回 `EOPNOTSUPP` | `Conditional` | L2（仅当协商成功且请求有回执；协商不可观测，见下） |
/// | VF2 SD（`VF2SDDriver`） | **无法发出**：上游 crate 公开 API 无 flush 出口 → 返回 `EOPNOTSUPP` | `Unsupported` | **L2 未确认（BLOCKED）**；不得声称持久化 |
///
/// ### L2 的四个状态必须分开（offered / supported / negotiated / executed）
///
/// "设备支持 FLUSH"是四件事，逐级加强，**前一级都不蕴含后一级**：
///
/// | 状态 | 含义 | 本层是否可观测 |
/// |---|---|---|
/// | Offered | 设备在 `device_features` 里宣告 `VIRTIO_BLK_F_FLUSH` | ✅ 可读（构造时存 `flush_offered`） |
/// | Supported | 驱动 `SUPPORTED_FEATURES` 含该位 | ⚠️ 只能读上游源码（`blk.rs:14`，随 rev 变） |
/// | Negotiated | 双方协商完成（= Offered ∩ Supported） | ❌ **不可观测**：`negotiated_features` 私有无访问器 |
/// | Executed | 真发了 `T_FLUSH` 并收到 `OK` 回执 | ✅ 可观测（`flush()` 返回 `Ok`） |
///
/// 因此 VirtIO 的 L2 结论链是：`Offered`（日志）+ `Supported`（钉定 rev 已核）
/// ⇒ `Negotiated`（**推理**）⇒ `Executed`（`Ok`）。
/// 中间那步是推理而非观测，这是当前 `virtio-drivers 0.7.2` API 的硬限制；
/// 论文/答辩只能表述为"设备 offer 且驱动实现支持，故协商成功并收到回执"，
/// **不得**写成"驱动读到了协商结果"。
/// 残余风险：上游若在别的 rev 删掉 `SUPPORTED_FEATURES` 里的 FLUSH，
/// 判据会退化成伪成功——防线是 `Cargo.lock` 定版 + 升级时重核。
///
/// 另注：QEMU 侧默认 `cache=writeback`，L2 的"介质"是宿主页缓存 + 镜像文件，
/// 因此本平台上的掉电实验**不等于**真实硬件掉电（见 M1.5 的局限声明）。
///
/// ### L3 的准确含义（最容易被误读的一级）
///
/// **L3 是数据库事务的逻辑原子性，不是 16 KiB / 33 KiB 块设备写入的物理原子性。**
///
/// JammDB 让"多扇区更新成为一个原子单元"靠的是提交记录 + 恢复时的可见性判定，
/// 而不是让底层那次多扇区写变成不可分割的硬件操作。掉电可能把一次 66 扇区写切成
/// 任意前缀（见 §4）。因此：
///
/// - 不得写成"块设备保证 N 扇区写的原子性"；
/// - 不得由"L3 成立"反推"底层多扇区写是原子的"；
/// - 正确表述是："**JammDB 的提交/恢复协议使已提交事务在逻辑上全有或全无**，
///   即便其底层写入被撕裂"。
///
/// ### L4 的成立条件（不能写成 L2 + L3 即自动成立）
///
/// L4 需要**同时**满足：① L1 完成；② 提交前的写入顺序正确（提交记录不得先于数据落盘）；
/// ③ 提交记录本身持久化（依赖 L2，且 RAMDISK 上没有 L2）；④ 恢复算法能在撕裂状态下
/// 判定"该事务是否已提交"；⑤ 恢复后重新挂载的路径确实可见。
///
/// 缺任一条，L2 与 L3 都成立也**不**意味着 L4 成立。故 L4 **只能由崩溃恢复实验验证**
/// （M1.5 / M6），不能由接口层的 `Ok` 推断。
///
/// ### 责任划分（一句话版）
///
/// - 块设备层：负责 L1 的完成时点，以及 L2 的**屏障语义与其声明**；
/// - JammDB 层：负责 L3 的事务提交与逻辑原子性；
/// - 崩溃恢复实验：负责验证 L4。
pub trait LowBlockDevice {
    /// 读 `block_id` 起的 `buf.len()/SECTOR_SIZE` 个连续扇区到 `buf`。契约见 trait 文档。
    fn read_block(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()>;
    /// 写 `buf` 到 `block_id` 起的连续扇区。契约见 trait 文档。**不承诺持久化**。
    fn write_block(&self, block_id: usize, buf: &[u8]) -> AlienResult<()>;
    /// 设备容量，单位是**扇区**（不是字节）。是否为真实值见 [`Self::capacity_is_verified`]。
    fn capacity(&self) -> usize;
    /// 异步读，契约同 [`LowBlockDevice::read_block`]；`Ok` 的完成时点见 trait 文档 §5「L1 的时点」。
    fn read_block_async(&self, block_id: usize, buf: &mut [u8]) -> AlienResult<()>;
    /// 异步写，契约同 [`LowBlockDevice::write_block`]；`Ok` 不表示已持久化。
    fn write_block_async(&self, block_id: usize, buf: &[u8]) -> AlienResult<()>;
    /// **单次底层批量传输**能携带的最大连续扇区数（描述传输粒度，**不是**接口上限）。
    ///
    /// - `None`：一次传输即可覆盖任意合法长度（VirtIO 一次 virtqueue 请求、RAMDISK 一次拷贝）；
    /// - `Some(1)`：硬件命令只有单块语义（VF2 SD 的 CMD17/CMD24）。
    ///
    /// **不要误读**：`Some(1)` 不等于"本接口只能收 1 个扇区"。适配层仍接受 `N` 扇区，
    /// 并在内部按该粒度拆成 N 次传输；拆分对调用方不可见（见 trait 文档 §2）。
    ///
    /// 用途仅限：如实描述平台能力、解释性能差异（如"TAC 在 VF2 上不减少硬件请求数"）、
    /// 以及在论文中标注该平台是否具备真正的多扇区 I/O。
    fn max_batch_sectors(&self) -> Option<usize> {
        None
    }
    /// [`Self::capacity`] 是否为**已核实**的真实介质容量。
    ///
    /// 默认 `true`。返回 `false` 时表示该后端无法查询真实容量，
    /// `capacity()` 只是**假设值**，后果有三：
    ///
    /// 1. 范围校验**不具备安全意义**（实现应跳过范围比较，而不是拿假设值去判边界——
    ///    后者会制造"越界已被拒绝"的虚假安全感）；
    /// 2. 任何实验记录、论文表格、答辩材料**不得**把该值写成实际设备容量；
    /// 3. 该后端只能标为 BLOCKED，不能作为"已完成容量边界校验"的证据。
    fn capacity_is_verified(&self) -> bool {
        true
    }
    /// 初始化状态（rev3）：由 [`Self::capacity_is_verified`] 推导，后端可显式覆盖。
    ///
    /// 注册路径必须按它分支：`ReadyCapacityUnverified` 的设备**不得**被登记为
    /// 已验证的生产后端（见 `devices::block::blk_init_state` 与 boot 日志的 WARN）。
    fn init_state(&self) -> BlkInitState {
        if self.capacity_is_verified() {
            BlkInitState::ReadyVerified
        } else {
            BlkInitState::ReadyCapacityUnverified
        }
    }
    fn handle_irq(&self);
    /// 持久化屏障：要求设备把易失写缓存刷到介质。
    ///
    /// **默认实现是显式失败**（rev3 修正）：`Err(EOPNOTSUPP)`。
    ///
    /// 为什么不再默认 `Ok(())`：默认成功会让"后端其实没有实现屏障"变成
    /// 一段**看不出来的伪持久化**——调用方 `flush()?` 通过，而设备缓存从未被刷。
    /// 反过来，默认失败会立刻在集成时暴露"这个后端还没声明 L2"。
    ///
    /// 各后端的义务：
    /// - 有能力刷新：真发请求；**设备回"不支持"→ `EOPNOTSUPP`，其余失败 → `EIO`**
    ///   （两者语义不同：前者是能力不存在，后者是这次没成）；
    /// - 有介质但无法刷新（VF2 SDIO）：显式 `EOPNOTSUPP`；
    /// - 无持久化介质（RAMDISK）：显式覆盖为 `Ok(())` 并声明 `NoPersistentMedia`，
    ///   表明"没有东西需要刷"，而非"已经刷过了"。
    ///
    /// 返回 `Ok` 只意味着**后端声明的那一级 L2 动作**完成；
    /// 它不蕴含 L3（事务提交），也不蕴含 L4（恢复后可见）。
    fn flush(&self) -> AlienResult<()> {
        Err(LinuxErrno::EOPNOTSUPP.into())
    }
    /// 本后端对 L2 的支持程度。默认 [`FlushSupport::Unsupported`]，与默认 `flush()` 一致。
    fn flush_support(&self) -> FlushSupport {
        FlushSupport::Unsupported
    }
    /// 诊断接口：返回 `(irq_enter, irq_wake)` 计数，用于观测中断是否被合并（R5）与
    /// 完成链是否推进。默认返回 (0,0)；`VirtIOBlkWrapper` 会覆盖为真实计数器。
    fn blk_stats(&self) -> (usize, usize) {
        (0, 0)
    }
}

pub trait GpuDevice: Any + DeviceBase {
    fn update_cursor(&self);
    fn get_framebuffer(&self) -> &mut [u8];
    fn flush(&self);
    fn resolution(&self) -> (u32, u32);
}

pub trait InputDevice: DeviceBase {
    fn is_empty(&self) -> bool;
    fn read_event_async(&self) -> u64;
    fn read_event_without_block(&self) -> Option<u64>;
}

pub trait RtcDevice: DeviceBase {
    fn read_time(&self) -> RtcTime;
}

pub trait UartDevice: DeviceBase {
    fn put(&self, c: u8);
    fn get(&self) -> Option<u8>;
    fn put_bytes(&self, bytes: &[u8]);
    fn have_data_to_get(&self) -> bool;
    fn have_space_to_put(&self) -> bool;
}

pub trait NetDevice: DeviceBase {}
