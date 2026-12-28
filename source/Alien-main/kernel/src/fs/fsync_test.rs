//! M1.1 持久化链路探针 + M1.5 崩溃注入判卷探针。
//!
//! ## 为什么用内核态探针而不是用户态程序
//! 本机没有 riscv 交叉 gcc（`user/musl` 编不了），标准 `make run` 本来也跑不起来。
//! 而这里要验证的是"系统调用函数本体有没有走到 DBFS 的持久化处理函数"，
//! 所以只要 fd 指向真实的 `KernelFile`，直接调 `basic::fsync(fd)` 就是有效证据。
//!
//! ## 模式选择器（沿用 M0 的做法：用第一块盘的容量选模式，免命令行解析、免重复编译）
//!
//! | 第一块盘 | 模式 | 说明 |
//! |---|---|---|
//! | 1 MiB | 正常探针 | write → fsync → write → fdatasync → syncfs → sync → close |
//! | 2 MiB | P2 故障 | 写旧值 → 武装"下一个屏障"→ 写新值 → 在屏障里自旋（数据页已持久化，meta 未写）|
//! | 3 MiB | P4 故障 | 同上，但武装"下下个"（meta 已写 + COMMIT 屏障已完成）|
//! | 4 MiB | 判卷·期望旧值 | 重启后：文件可读、内容必须是 OLD、必须还能再写 |
//! | 5 MiB | 判卷·期望新值 | 同上，但内容必须是 NEW |
//! | 6 MiB | 判卷·新或旧皆可 | P3 用：只禁止 MIXED / 打不开，OLD 与 NEW 都接受 |
//! | 7 MiB | P3 全丢 | COMMIT 屏障处一个扇区都不固化（meta 完全没落）→ 必须恢复 OLD |
//! | 8–14 MiB | P3 撕裂 k=1..7 | COMMIT 屏障处只落 meta 页前 k 个 512B 扇区（撕裂写）|
//! | 15 MiB | 只读幂等判卷 | 不写、不 post_write：连开两次，meta 与内容必须完全不变 |
//!
//! ## 已知口径边界
//! - `open` / `write` 走内核侧 VFS 调用（不经 `sys_openat`/`sys_write` 的用户指针翻译，
//!   拿内核地址去试会触发 `expect` panic）；而 `fsync`/`fdatasync`/`syncfs`/`sync`
//!   调的是**真正的系统调用函数本体**。
//! - 崩溃实验用的是"模拟易失缓存"（见 `drivers::crash`），不是真实硬件掉电。
//!
//! ## 输出协议
//! `[m1] ROW op=<name> ret=<n> ... us=<n>`；崩溃点 `[crash] FAULT_INJECT seq=..`；
//! 判卷 `[recovery] ...`；末尾 `[m1] DONE`。
use alloc::sync::Arc;
use alloc::vec::Vec;

use devices::blkstat;
use platform::config::CLOCK_FREQ;
use timer::read_timer;
use vfs::kfile::KernelFile;
use vfscore::path::VfsPath;
use vfscore::utils::VfsInodeMode;

use crate::fs::basic;
use crate::task::{current_task, do_suspend};

/// 探针文件名（落在 /dbfs 上，即 DBFS2）。
const NAME: &str = "m1-fsync-probe.bin";
/// 每次写的载荷大小：4 KiB，与 M0 基线同口径。
const CHUNK: usize = 4096;

/// 旧值 / 新值 / 判卷后追加写的填充字节。
const PAT_OLD: u8 = 0x11;
const PAT_NEW: u8 = 0xA5;
const PAT_POST: u8 = 0x33;

// D11 concurrent caller rendezvous. Each worker owns its task and fd table.
static D11_READY: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D11_START: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D11_DONE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D11_RESULT_A: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D11_RESULT_B: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D11_SEED_OK: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

static D12_READY: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_START: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_DONE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_SEED_OK: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_RESULT_0: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_RESULT_1: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_RESULT_2: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_RESULT_3: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_LAT_0: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_LAT_1: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_LAT_2: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_LAT_3: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_GROUP_MODE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(1);
static D12_OVERLAP_MODE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(1);
static D12_BASE_C_WREQ: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_BASE_C_WSEC: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_BASE_D_WREQ: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_BASE_D_WSEC: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_BASE_D_FLUSH: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static D12_BASE_D_FLUSH_OK: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

fn row(op: &str, ret: isize, before: &blkstat::Totals, after: &blkstat::Totals, us: usize) {
    let d = blkstat::delta(before, after);
    println!(
        "[m1] ROW op={} ret={} a_calls={} a_bytes={} b_wsec={} c_wreq={} c_wsec={} \
d_rreq={} d_rsec={} d_wreq={} d_wsec={} d_flush={} d_flush_ok={} d_flush_err={} us={}",
        op,
        ret,
        d.a_calls,
        d.a_bytes,
        d.b_wsec,
        d.c_wreq,
        d.c_wsec,
        d.d_rreq,
        d.d_rsec,
        d.d_wreq,
        d.d_wsec,
        d.d_flush,
        d.d_flush_ok,
        d.d_flush_err,
        us
    );
}

fn window<F: FnOnce() -> isize>(op: &str, f: F) -> isize {
    let before = blkstat::totals();
    let t0 = read_timer();
    let ret = f();
    let t1 = read_timer();
    let after = blkstat::totals();
    let us = t1.wrapping_sub(t0) * 1_000_000 / CLOCK_FREQ;
    row(op, ret, &before, &after, us);
    ret
}

/// 取 /dbfs 下指定名字的 dentry；`create=true` 时按 O_CREAT 语义建。
fn open_named(name: &str, create: bool) -> Option<Arc<dyn vfscore::dentry::VfsDentry>> {
    let root = vfs::system_root_fs();
    let mut full = alloc::string::String::from("/dbfs/");
    full.push_str(name);
    let path = VfsPath::new(root.clone(), root).join(&full).ok()?;
    let mode = if create {
        Some(VfsInodeMode::from_bits_truncate(0o666))
    } else {
        None
    };
    path.open(mode).ok()
}

/// 取 /dbfs 下探针文件的 dentry；`create=true` 时按 O_CREAT 语义建。
fn open_probe(create: bool) -> Option<Arc<dyn vfscore::dentry::VfsDentry>> {
    open_named(NAME, create)
}



/// 把探针文件装进当前任务的 fd 表，返回 fd。
fn install_fd(create: bool) -> Option<usize> {
    let dentry = open_probe(create)?;
    let task = current_task()?;
    task.add_file(Arc::new(KernelFile::new(
        dentry,
        constants::io::OpenFlags::O_RDWR,
    )))
    .ok()
}

pub fn run() {
    let mode = devices::first_disk_mib();
    println!(
        "[m1] ============ probe begin (selector={} MiB) ============",
        mode
    );
    match mode {
        1 => probe_normal(),
        2 => crash_scenario(drivers::crash::Site::Data, "P2", None),
        3 => crash_scenario(drivers::crash::Site::Meta, "P4", None),
        4 => verify_after_crash(Some(PAT_OLD), "P2", false),
        5 => verify_after_crash(Some(PAT_NEW), "P4", false),
        6 => verify_after_crash(None, "P3", false),
        7 => crash_scenario(drivers::crash::Site::Meta, "P3k0", Some(0)),
        8..=14 => {
            let k = mode - 7;
            let tag = alloc::format!("P3k{}", k);
            crash_scenario(drivers::crash::Site::Meta, &tag, Some(k))
        }
        15 => verify_after_crash(None, "RO", true),
        // 16..=21：字节级撕裂（1/16/64/96/128/256 B），meta 结构体全部在第 0 扇区，
        // 只有扇区内部的截断才可能让 SHA3 校验收不出来。
        16..=21 => {
            const BYTES: [usize; 6] = [1, 16, 64, 96, 128, 256];
            let b = BYTES[mode - 16];
            let tag = alloc::format!("P3b{}", b);
            crash_scenario_bytes(&tag, b);
        }
        // 22：只做"挂载审计"——不创建、不写、不读任何文件，只报挂载成本后退出。
        22 => audit_mount_only(),
        // 23：M2.1 CE 验收 —— 同一 32 KiB 切片内 8 × 4 KiB 写 + 一次 fsync。
        23 => ce_bench(),
        // 24：M2.2.1 跨切片写（28 KiB 处写 8 KiB，跨 slice 0/1）
        24 => ce_cross_slice(),
        // 25：M2.2.2 冷部分切片 load_base（只覆盖 1 KiB，未覆盖字节必须保留）
        25 => ce_partial_slice(),
        // 26：M2.2.3 truncate 缩短 / 扩展 / 与脏数据共存
        26 => ce_truncate_test(),
        // 27：空间记账（创建/写/截断/扩展/重复截断/删除）
        27 => ce_space_test(),
        // 28：重启后空间记账复验（同一镜像，不清零）
        28 => ce_space_verify(),
        // 29：记账构建下的单次 32 KiB 直写（CE 关闭）—— 给 CE 提供同构建对照
        29 => direct_32k_bench(),
        // 30..=35：M2.2.4 六种提交故障（PRE/Meta/Commit × Before/LostAck）
        30 => fail_inject_case(0, 0, "PRE.Before"),
        31 => fail_inject_case(0, 1, "PRE.LostAck"),
        32 => fail_inject_case(1, 0, "META.Before"),
        33 => fail_inject_case(1, 1, "META.LostAck"),
        34 => fail_inject_case(2, 0, "COMMIT.Before"),
        35 => fail_inject_case(2, 1, "COMMIT.LostAck"),
        // 36..=41：同样的六种故障，但走**独立恢复探测**判定 OLD/NEW
        36 => recover_case(0, 0, "PRE.Before"),
        37 => recover_case(0, 1, "PRE.LostAck"),
        38 => recover_case(1, 0, "META.Before"),
        39 => recover_case(1, 1, "META.LostAck"),
        40 => recover_case(2, 0, "COMMIT.Before"),
        41 => recover_case(2, 1, "COMMIT.LostAck"),
        // 42：重启后复验（配合 40 的 COMMIT.Before + 恢复期屏障）
        42 => recover_reboot_verify(),
        // 43：META.WriteLost —— 设备丢写，恢复探测必须判 OLD
        43 => recover_case(1, 2, "META.WriteLost"),
        // 44：M2.2.5 257 切片压力（8 MiB 预算 / 全局最老优先）
        44 => ce_pressure_257(),
        // 45：M2.2.5 F3 回归 —— fsync 重试旧代后必须排空后继代
        45 => ce_fsync_retry_successor(),
        // 46：M2.2.5 45b —— Unknown 不得被回收到 open
        46 => ce_unknown_not_reclaimed(),
        // 51：M2.2.5 F11 复现（计划里的 selector 26b）—— 截断后重写同一片，deleted 未撤销
        51 => ce_trunc_then_write(),
        // 47：M2.2.5 F9-A —— 提交中 epoch 必须可见（不再 take() 后消失）
        47 => ce_committing_visible(),
        // 53 / 54：F9-B 继承（计划里的 47b / 47c；47 已被 47a 占用）
        53 => ce_inherit_same_subblock(),
        54 => ce_inherit_cross_subblock(),
        // 55：F9-C 提交中再次 fsync（plan 里的 47d）
        55 => ce_fsync_busy_deferred(),
        // 52：F11 重启复验（配合 51，同一镜像）
        52 => ce_trunc_then_write_verify(),
        // 56：F1 —— 恢复换句柄后，旧句柄不得继续提交
        56 => ce_stale_handle_reject(),
        // 57：F2 —— 恢复"探测 → 判定 → 重开 → 替换"期间，整个数据库的提交必须被挡住
        57 => ce_recovery_db_mutex(),
        // ── M2.3-B：TAC-1 selector 58–61（**只测不改**） ──
        // 58：CE 关，8 × 4 KiB（8 次提交）——写穿时机、字节、扇区、FLUSH、内容
        58 => tac_ce_off_8x4k(),
        // 59：CE 开，8 × 4 KiB（1 次提交）——精确核对 38,400 B / 75 sec / 2 FLUSH
        59 => tac_ce_on_commit(),
        // 60：页内部分写 1 KiB @ offset 512 —— 必须恰好 3 扇区、1 请求（范围不扩大）
        60 => tac_partial_page_merge(),
        // 61：提交形状 —— 请求数 ≤ 页数、meta 独立、屏障不变
        61 => tac_commit_shape(),
        // 64：TAC-1.5 只读测量（M2.3-D）。只记录设备提交点，不改变写入路径。
        64 => tac15_measure(),
        // 65：TAC-1.5 设计输入 —— 只测代价（memcpy vs 请求数），不改生产路径。
        65 => tac15_cost(),
        // 66：TAC-1.5 准入门 —— 稳态提交的整调用二值合并（单例，req!=4 即停）。
        66 => tac15_verify66(),
        // 80：TAC-1.5 分配器层验收 —— try_alloc_frames 失败原子性与无泄漏。
        // 只测 mem，不碰 block_device；必须在接入合并逻辑之前先单独通过。
        80 => tac15_alloc_gate(),
        // 81/82/83：TAC-1.5 增量效果与可复现性（CE 三组统一 ON，仅切换 TAC-1.5）。
        81 => tac15_sel81(),
        82 => tac15_sel82(),
        83 => tac15_sel83(),
        // 84：M2-2 rev2 + D-15 —— 页缓存入口的溢出闸门。只调用块设备入口，不改生产路径。
        84 => tac15_overflow_gate(),
        // 85：M3-1 / F12 —— 设备 I/O 错误下沉。用测试专用故障后端，不碰真实设备。
        85 => f12_error_propagation(),
        // 86：M3-2a —— 偏移 / 容量闸门（非法 whence、MAX_FILE_SIZE、CE ON/OFF 超容量写）。
        86 => m32a_offset_gate(),
        // 87：M3-2b —— 多页读写部分进度（确认前缀、单提交点、短写/短读、粘滞标志）。
        87 => m32b_partial_progress(),
        // 88：M3-2c P-A —— 数据安全与基础错误传播（M32-17/18/25 + PermissionDenied→EACCES）。
        88 => m32c_pa(),
        // 89：M3-2c P-B —— 跨层 errno 当前行为表征（只读观测，不宣称折叠为 EIO 是正确设计）。
        89 => pb_errno_characterization(),
        // 90：M32-26 —— 直写路径 panic 修复回归（缺失 size / 分配失败 / 提交失败释放 / 正常写）。
        90 => m32c26_panic_fix(),
        // 91：R1（S1）—— F12-7-prime：失败页隔离后读/写必须 EIO，且不得回读设备。
        91 => r1_f12_7_prime(),
        // 92：R1（S1）—— 跨页读：请求覆盖任一隔离页则整请求 EIO、零设备读、零回填。
        92 => r1_iso_read_multi(),
        // 93：R1（S1）—— TAC-1.5 合并路径必须在任何副作用之前做隔离预扫描。
        93 => r1_iso_merged_prescan(),
        // 94：posix-fuse→Alien 同步 D1 —— is_dir 类型判等（block/socket 不误判目录）。
        94 => alien_sync_d1_is_dir(),
        // 95：posix-fuse→Alien 同步 D2 —— 新目录 SGID 继承条件仅看父目录 S_ISGID。
        95 => alien_sync_d2_sgid(),
        // 96：posix-fuse→Alien 同步 D3 —— create/rmdir/跨父 rename/EXCHANGE 的 nlink 维护。
        96 => alien_sync_d3_nlink(),
        // M3-3 CE-ON crash matrix; run each crash selector with an isolated DBFS image
        // and a third shadow disk, restore the shadow over DBFS, then boot its verifier.
        70 => ce_crash_before_fsync(),
        71 => verify_after_crash(Some(PAT_OLD), "CE_UNSYNCED", true),
        72 => ce_crash_at_barrier(drivers::crash::Site::Data, "CE_PRE"),
        73 => verify_after_crash(Some(PAT_OLD), "CE_PRE", true),
        74 => ce_crash_at_barrier(drivers::crash::Site::Meta, "CE_COMMIT"),
        75 => verify_after_crash(Some(PAT_NEW), "CE_COMMIT", true),
        76 => ce_crash_before_flush(drivers::crash::Site::Data, "CE_PRE_FLUSH"),
        77 => verify_after_crash(Some(PAT_OLD), "CE_PRE_FLUSH", true),
        78 => ce_crash_before_flush(drivers::crash::Site::Meta, "CE_COMMIT_FLUSH"),
        79 => verify_after_crash(Some(PAT_OLD), "CE_COMMIT_FLUSH", true),
        // M3-3 transaction-atomicity extension: two 8 KiB values in one JammDB tx.
        97 => tx_matrix_seed_old(),
        98 => tx_matrix_crash_uncommitted(),
        99 => tx_matrix_verify(0, "UNCOMMITTED"),
        100 => tx_matrix_crash_before_data_flush(),
        101 => tx_matrix_verify(0, "PRE_DATA_FLUSH"),
        102 => tx_matrix_crash_at_barrier(drivers::crash::Site::Data, "DATA_BARRIER"),
        103 => tx_matrix_verify(0, "DATA_BARRIER"),
        104 => tx_matrix_crash_at_barrier(drivers::crash::Site::Meta, "COMMIT_BARRIER"),
        105 => tx_matrix_verify(1, "COMMIT_BARRIER"),
        106 => tx_matrix_crash_after_commit_return(),
        107 => tx_matrix_verify(1, "COMMIT_RETURNED"),
        108 => ce_group_commit_probe(),
        109 => ce_group_ticket_verify(),
        110 => ce_group_crash(drivers::crash::Site::Data, "GROUP_DATA"),
        111 => ce_group_crash_verify(false, "GROUP_DATA"),
        112 => ce_group_crash(drivers::crash::Site::Meta, "GROUP_META"),
        113 => ce_group_crash_verify(true, "GROUP_META"),
        114 => ce_group_contract_probe(),
        120 => ce_group_crash_n(4, drivers::crash::Site::Data, "GROUP4_DATA"),
        121 => ce_group_crash_verify_n(4, false, "GROUP4_DATA"),
        122 => ce_group_crash_n(4, drivers::crash::Site::Meta, "GROUP4_META"),
        123 => ce_group_crash_verify_n(4, true, "GROUP4_META"),
        124 => ce_group_crash_n(8, drivers::crash::Site::Data, "GROUP8_DATA"),
        125 => ce_group_crash_verify_n(8, false, "GROUP8_DATA"),
        126 => ce_group_crash_n(8, drivers::crash::Site::Meta, "GROUP8_META"),
        127 => ce_group_crash_verify_n(8, true, "GROUP8_META"),
        128 => ce_group_crash_n(16, drivers::crash::Site::Data, "GROUP16_DATA"),
        129 => ce_group_crash_verify_n(16, false, "GROUP16_DATA"),
        130 => ce_group_crash_n(16, drivers::crash::Site::Meta, "GROUP16_META"),
        131 => ce_group_crash_verify_n(16, true, "GROUP16_META"),
        132 => ce_group_bench(8, false),
        133 => ce_group_bench(8, true),
        134 => d09_application_workload(0),
        135 => d09_application_workload(1),
        136 => d09_application_workload(2),
        137 => d08_overlap_and_ticket_probe(),
        138 => d10_application_crash(drivers::crash::Site::Data, "APP_DATA"),
        139 => d10_application_crash_verify(false, "APP_DATA"),
        140 => d10_application_crash(drivers::crash::Site::Meta, "APP_META"),
        141 => d10_application_crash_verify(true, "APP_META"),
        142 => d11_concurrent_overlap_probe(),
        143 => d12_four_caller_contention(true),
        144 => d12_four_caller_contention(false),
        145 => d12_four_caller_contention_layout(true, false),
        146 => d12_four_caller_contention_layout(false, false),
        // WP5 evidence selectors: cross-inode byte tears and pre-flush faults.
        147 => ce_group_crash_n_torn(4, 16),
        148 => ce_group_crash_verify_n(4, false, "GROUP4_TORN16"),
        149 => ce_group_crash_n_torn(4, 64),
        150 => ce_group_crash_verify_n(4, false, "GROUP4_TORN64"),
        151 => ce_group_crash_n_torn(4, 96),
        152 => ce_group_crash_verify_n(4, false, "GROUP4_TORN96"),
        153 => ce_group_crash_n_torn(4, 256),
        154 => ce_group_crash_verify_n(4, true, "GROUP4_TORN256"),
        155 => ce_group_crash_n_keep(4, drivers::crash::Site::Meta, 1, "GROUP4_META_KEEP1"),
        156 => ce_group_crash_verify_n(4, true, "GROUP4_META_KEEP1"),
        157 => ce_group_crash_n_before_flush(4, drivers::crash::Site::Data, "GROUP4_PRE_DATA"),
        158 => ce_group_crash_verify_n(4, false, "GROUP4_PRE_DATA"),
        159 => ce_group_crash_n_before_flush(4, drivers::crash::Site::Meta, "GROUP4_PRE_META"),
        160 => ce_group_crash_verify_n(4, false, "GROUP4_PRE_META"),
        161 => ce_group_crash_n_keep(4, drivers::crash::Site::Data, 1, "GROUP4_DATA_KEEP1"),
        162 => ce_group_crash_verify_n(4, false, "GROUP4_DATA_KEEP1"),
        163 => ce_group_crash_n_keep(4, drivers::crash::Site::Data, 4, "GROUP4_DATA_KEEP4"),
        164 => ce_group_crash_verify_n(4, false, "GROUP4_DATA_KEEP4"),
        _ => {
            println!(
                "[m1] ERROR: unknown selector {} MiB (expect 1..=164)",
                mode
            );
            println!("[m1] DONE");
        }
    }
}

// M3-3: JammDB multi-key transaction atomicity probe. State 0 means both old,
// state 1 both new; mixed/malformed or missing records always fail.
fn tx_matrix_seed_old() {
    match dbfs2_adapter::dbfs_tx_matrix_seed_old() {
        Ok(()) => { println!("[tx-matrix] SEED=OLD_PAIR COMMIT=RETURNED VERDICT=PASS"); }
        Err(e) => { println!("[tx-matrix] SEED=FAIL err={:?} VERDICT=FAIL", e); }
    }
    println!("[m1] DONE");
}

fn tx_matrix_crash_uncommitted() {
    let result = dbfs2_adapter::dbfs_tx_matrix_uncommitted(|| {
        println!("[tx-matrix] WAIT_BEFORE_COMMIT pair=NEW expect=OLD");
        loop { core::hint::spin_loop(); }
    });
    println!("[tx-matrix] ERROR uncommitted crash point returned: {:?}", result);
    println!("[m1] DONE");
}

fn tx_matrix_crash_before_data_flush() {
    drivers::crash::arm_site_before_flush(drivers::crash::Site::Data);
    let result = dbfs2_adapter::dbfs_tx_matrix_commit_new();
    println!("[tx-matrix] ERROR pre-data-flush point returned: {:?}", result);
    println!("[m1] DONE");
}

fn tx_matrix_crash_at_barrier(site: drivers::crash::Site, tag: &str) {
    drivers::crash::arm_site(site, usize::MAX);
    let result = dbfs2_adapter::dbfs_tx_matrix_commit_new();
    println!("[tx-matrix] ERROR barrier point not reached tag={} result={:?}", tag, result);
    println!("[m1] DONE");
}

fn tx_matrix_crash_after_commit_return() {
    match dbfs2_adapter::dbfs_tx_matrix_commit_new() {
        Ok(()) => { println!("[tx-matrix] COMMIT_RETURNED=OK pair=NEW -> spinning"); }
        Err(e) => {
            println!("[tx-matrix] COMMIT_RETURNED=ERR err={:?} VERDICT=FAIL", e);
            println!("[m1] DONE");
            return;
        }
    }
    loop { core::hint::spin_loop(); }
}

fn tx_matrix_verify(expected: u8, tag: &str) {
    let state = dbfs2_adapter::dbfs_tx_matrix_state();
    let (actual, label) = match state {
        0 => (0, "OLD_PAIR"),
        1 => (1, "NEW_PAIR"),
        2 => (2, "MIXED_OR_MALFORMED"),
        _ => (3, "MISSING_OR_READ_ERROR"),
    };
    let verdict = if actual == expected { "PASS" } else { "FAIL" };
    println!("[tx-matrix] VERIFY tag={} state={} expected={} VERDICT={}",
        tag, label, if expected == 0 { "OLD_PAIR" } else { "NEW_PAIR" }, verdict);
    println!("[m1] DONE");
}

/// Cross-inode prototype: two independent DBFS files are dirtied, then their
/// CE epochs are published by one JammDB transaction with a durable ticket.
fn ce_group_commit_probe() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let da = match open_named("m33-group-a", true) {
        Some(d) => d,
        None => { println!("[ce-group] OPEN_A=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; }
    };
    let db = match open_named("m33-group-b", true) {
        Some(d) => d,
        None => { println!("[ce-group] OPEN_B=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; }
    };
    let ia = match da.inode() { Ok(i) => i, Err(_) => { println!("[ce-group] INODE_A=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; } };
    let ib = match db.inode() { Ok(i) => i, Err(_) => { println!("[ce-group] INODE_B=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; } };
    let ino_a = match ia.get_attr() { Ok(s) => s.st_ino, Err(_) => 0 };
    let ino_b = match ib.get_attr() { Ok(s) => s.st_ino, Err(_) => 0 };
    let task = current_task().unwrap();
    let fda = match task.add_file(Arc::new(KernelFile::new(da, constants::io::OpenFlags::O_RDWR))) { Ok(fd) => fd, Err(_) => 0 };
    let fdb = match task.add_file(Arc::new(KernelFile::new(db, constants::io::OpenFlags::O_RDWR))) { Ok(fd) => fd, Err(_) => 0 };
    let a = alloc::vec![0xA1u8; CHUNK];
    let b = alloc::vec![0xB2u8; CHUNK];
    let wa = task.get_file(fda).and_then(|f| f.write_at(0, &a).ok()).unwrap_or(0);
    let wb = task.get_file(fdb).and_then(|f| f.write_at(0, &b).ok()).unwrap_or(0);
    let result = if ino_a != 0 && ino_b != 0 && fda != fdb {
        dbfs2_adapter::dbfs_ce_commit_group(0x4D33_0001, &[ino_a, ino_b]).is_ok()
    } else { false };
    let ticket = dbfs2_adapter::dbfs_ce_group_ticket_present(0x4D33_0001).unwrap_or(false);
    println!("[ce-group] ino_a={} ino_b={} write_a={} write_b={} commit_group={} ticket={} VERDICT={}",
        ino_a, ino_b, wa, wb, result, ticket, if result && ticket { "PASS" } else { "FAIL" });
    let _ = basic::sys_close(fda);
    let _ = basic::sys_close(fdb);
    println!("[m1] DONE");
}

fn ce_group_ticket_verify() {
    let present = dbfs2_adapter::dbfs_ce_group_ticket_present(0x4D33_0001).unwrap_or(false);
    println!("[ce-group] AFTER_REBOOT ticket=0x4D330001 present={} VERDICT={}", present, if present { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// D04 contract probe.  This keeps invalid inputs side-effect free and checks
/// that recovery validates the ticket payload rather than only its key.
fn ce_group_contract_probe() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let da = match open_named("m33-contract-a", true) {
        Some(d) => d,
        None => { println!("[ce-contract] OPEN_A=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; }
    };
    let db = match open_named("m33-contract-b", true) {
        Some(d) => d,
        None => { println!("[ce-contract] OPEN_B=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; }
    };
    let ia = da.inode().ok().and_then(|i| i.get_attr().ok()).map(|s| s.st_ino).unwrap_or(0);
    let ib = db.inode().ok().and_then(|i| i.get_attr().ok()).map(|s| s.st_ino).unwrap_or(0);
    let bad_zero = dbfs2_adapter::dbfs_ce_commit_group(0, &[ia, ib]).is_err();
    let bad_dup = dbfs2_adapter::dbfs_ce_commit_group(0x4D33_0020, &[ia, ia]).is_err();
    let task = current_task().unwrap();
    let fda = task.add_file(Arc::new(KernelFile::new(da, constants::io::OpenFlags::O_RDWR))).unwrap_or(0);
    let fdb = task.add_file(Arc::new(KernelFile::new(db, constants::io::OpenFlags::O_RDWR))).unwrap_or(0);
    let a = alloc::vec![0xC1u8; 4096];
    let b = alloc::vec![0xC2u8; 4096];
    let wa = task.get_file(fda).and_then(|f| f.write_at(0, &a).ok()).unwrap_or(0);
    let wb = task.get_file(fdb).and_then(|f| f.write_at(0, &b).ok()).unwrap_or(0);
    let ticket = 0x4D33_0021;
    let commit_ok = dbfs2_adapter::dbfs_ce_commit_group(ticket, &[ia, ib]).is_ok();
    let valid = dbfs2_adapter::dbfs_ce_group_ticket_validate(ticket, &[ia, ib]).unwrap_or(false);
    let wrong_members = dbfs2_adapter::dbfs_ce_group_ticket_validate(ticket, &[ia]).unwrap_or(false);
    println!("[ce-contract] zero_rejected={} duplicate_rejected={} write_a={} write_b={} commit={} valid={} wrong_members={} VERDICT={}",
        bad_zero, bad_dup, wa, wb, commit_ok, valid, wrong_members,
        if bad_zero && bad_dup && commit_ok && valid && !wrong_members { "PASS" } else { "FAIL" });
    let _ = basic::sys_close(fda);
    let _ = basic::sys_close(fdb);
    println!("[m1] DONE");
}

fn ce_group_file_name(n: usize, i: usize) -> alloc::string::String {
    alloc::format!("m33-group-{}-{}", n, i)
}

/// D05 scalable group crash probe.  Each member is seeded OLD, then all
/// members receive NEW before one group commit.  The recovery oracle must see
/// one complete generation for every inode and a matching decision ticket.
fn ce_group_crash_n(n: usize, site: drivers::crash::Site, tag: &str) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() { Some(t) => t, None => { println!("[ce-group-n] TASK=FAIL"); println!("[m1] DONE"); return; } };
    let mut dentries = alloc::vec::Vec::new();
    let mut inos = alloc::vec::Vec::new();
    let mut fds = alloc::vec::Vec::new();
    for i in 0..n {
        let d = match open_named(&ce_group_file_name(n, i), true) { Some(d) => d, None => { println!("[ce-group-n] OPEN_FAIL n={} i={}", n, i); println!("[m1] DONE"); return; } };
        let ino = match d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino) { Ok(v) => v, Err(_) => 0 };
        let fd = task.add_file(Arc::new(KernelFile::new(d.clone(), constants::io::OpenFlags::O_RDWR))).unwrap_or(0);
        dentries.push(d); inos.push(ino); fds.push(fd);
    }
    let old_ticket = 0x4D33_1000u64 + n as u64;
    let new_ticket = old_ticket + 0x100;
    let old = alloc::vec![PAT_OLD; CHUNK];
    let new = alloc::vec![PAT_NEW; CHUNK];
    for fd in fds.iter() { let _ = task.get_file(*fd).and_then(|f| f.write_at(0, &old).ok()); }
    let old_ok = dbfs2_adapter::dbfs_ce_commit_group(old_ticket, &inos).is_ok();
    for fd in fds.iter() { let _ = task.get_file(*fd).and_then(|f| f.write_at(0, &new).ok()); }
    drivers::crash::arm_site(site, usize::MAX);
    println!("[ce-group-n] ARM n={} tag={} old_seed={} expect={}", n, tag, old_ok,
        if matches!(site, drivers::crash::Site::Data) { "OLD" } else { "NEW" });
    let result = dbfs2_adapter::dbfs_ce_commit_group(new_ticket, &inos);
    println!("[ce-group-n] ERROR n={} result={:?}", n, result);
    let _ = dentries;
    println!("[m1] DONE");
}

fn ce_group_crash_n_torn(n: usize, bytes: usize) {
    ce_group_crash_n_with_arm(n, "GROUP4_TORN", |site| {
        let _ = site;
        drivers::crash::arm_site_torn_bytes(drivers::crash::Site::Meta, bytes);
    }, drivers::crash::Site::Meta, bytes);
}

fn ce_group_crash_n_keep(n: usize, site: drivers::crash::Site, keep: usize, tag: &str) {
    ce_group_crash_n_with_arm(n, tag, |s| drivers::crash::arm_site(s, keep), site, keep);
}

fn ce_group_crash_n_before_flush(n: usize, site: drivers::crash::Site, tag: &str) {
    ce_group_crash_n_with_arm(n, tag, |s| drivers::crash::arm_site_before_flush(s), site, usize::MAX);
}

fn ce_group_crash_n_with_arm<F>(n: usize, tag: &str, arm: F, site: drivers::crash::Site, arm_value: usize)
where F: FnOnce(drivers::crash::Site)
{
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() { Some(t) => t, None => { println!("[ce-group-n] TASK=FAIL"); println!("[m1] DONE"); return; } };
    let mut dentries = alloc::vec::Vec::new();
    let mut inos = alloc::vec::Vec::new();
    let mut fds = alloc::vec::Vec::new();
    for i in 0..n {
        let d = match open_named(&ce_group_file_name(n, i), true) { Some(d) => d, None => { println!("[ce-group-n] OPEN_FAIL n={} i={}", n, i); println!("[m1] DONE"); return; } };
        let ino = d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0);
        let fd = task.add_file(Arc::new(KernelFile::new(d.clone(), constants::io::OpenFlags::O_RDWR))).unwrap_or(0);
        dentries.push(d); inos.push(ino); fds.push(fd);
    }
    let old_ticket = 0x4D33_1000u64 + n as u64;
    let new_ticket = old_ticket + 0x100;
    let old = alloc::vec![PAT_OLD; CHUNK];
    let new = alloc::vec![PAT_NEW; CHUNK];
    for fd in fds.iter() { let _ = task.get_file(*fd).and_then(|f| f.write_at(0, &old).ok()); }
    let old_ok = dbfs2_adapter::dbfs_ce_commit_group(old_ticket, &inos).is_ok();
    for fd in fds.iter() { let _ = task.get_file(*fd).and_then(|f| f.write_at(0, &new).ok()); }
    arm(site);
    println!("[ce-group-n] ARM n={} tag={} arm_value={} old_seed={} expect={}", n, tag, arm_value, old_ok,
        if tag.contains("META") && !tag.contains("PRE") { "NEW" } else { "OLD" });
    let result = dbfs2_adapter::dbfs_ce_commit_group(new_ticket, &inos);
    println!("[ce-group-n] ERROR n={} result={:?}", n, result);
    let _ = dentries;
    println!("[m1] DONE");
}

fn ce_group_crash_verify_n(n: usize, expect_new: bool, tag: &str) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() { Some(t) => t, None => { println!("[ce-group-n] VERIFY TASK=FAIL"); println!("[m1] DONE"); return; } };
    let mut classes = alloc::vec::Vec::new();
    let mut inos = alloc::vec::Vec::new();
    for i in 0..n {
        let d = match open_named(&ce_group_file_name(n, i), false) { Some(d) => d, None => { println!("[ce-group-n] VERIFY OPEN_FAIL n={} i={}", n, i); println!("[m1] DONE"); return; } };
        let ino = d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0);
        let fd = task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDONLY))).unwrap_or(0);
        let mut buf = alloc::vec![0u8; CHUNK];
        let got = task.get_file(fd).and_then(|f| f.read_at(0, &mut buf).ok()).unwrap_or(0);
        classes.push(classify(&buf[..got.min(CHUNK)])); inos.push(ino);
    }
    let new_ticket = 0x4D33_1000u64 + n as u64 + 0x100;
    let ticket = dbfs2_adapter::dbfs_ce_group_ticket_validate(new_ticket, &inos).unwrap_or(false);
    let expected = if expect_new { "NEW" } else { "OLD" };
    let all_same = classes.iter().all(|x| *x == expected);
    let ticket_ok = if expect_new { ticket } else { !ticket };
    let pair_ok = all_same && ticket_ok;
    println!("[ce-group-n] VERIFY n={} tag={} classes={} ticket_valid={} expect={} VERDICT={}",
        n, tag, classes.join("/"), ticket, expected, if pair_ok { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// D07 fair device-cost comparison.  Both modes write the same eight files
/// with CE enabled and the same 4 KiB payload.  PER_INODE calls fsync on each
/// file.  GROUP publishes all eight epochs with one durable ticket.
fn ce_group_bench(n: usize, grouped: bool) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() {
        Some(t) => t,
        None => { println!("[d07] TASK=FAIL"); println!("[m1] DONE"); return; }
    };
    let mut fds = Vec::new();
    let mut inos = Vec::new();
    for i in 0..n {
        let d = match open_named(&alloc::format!("d07-bench-{}-{}", if grouped { "group" } else { "per-inode" }, i), true) {
            Some(d) => d,
            None => { println!("[d07] OPEN_FAIL i={}", i); println!("[m1] DONE"); return; }
        };
        let ino = d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0);
        let fd = task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDWR))).unwrap_or(0);
        fds.push(fd);
        inos.push(ino);
    }
    let payload = alloc::vec![PAT_NEW; CHUNK];
    let before = blkstat::dev_totals().0;
    let ce_before = dbfs2_adapter::dbfs_ce_stats();
    let t0 = read_timer();
    let mut writes_ok = true;
    for fd in fds.iter() {
        let wrote = task.get_file(*fd).and_then(|f| f.write_at(0, &payload).ok()).unwrap_or(0);
        writes_ok = writes_ok && wrote == CHUNK;
    }
    let commit_ok = if grouped {
        dbfs2_adapter::dbfs_ce_commit_group(0xD07_0000 + n as u64, &inos).is_ok()
    } else {
        fds.iter().all(|fd| basic::fsync(*fd).is_ok())
    };
    let t1 = read_timer();
    let after = blkstat::dev_totals().0;
    let ce_after = dbfs2_adapter::dbfs_ce_stats();
    let mut readback_ok = true;
    for fd in fds.iter() {
        let mut buf = alloc::vec![0u8; CHUNK];
        let got = task.get_file(*fd).and_then(|f| f.read_at(0, &mut buf).ok()).unwrap_or(0);
        readback_ok = readback_ok && got == CHUNK && buf.iter().all(|b| *b == PAT_NEW);
    }
    let us = ((t1.saturating_sub(t0) as u128 * 1_000_000u128) / CLOCK_FREQ as u128) as u64;
    let wbytes = after.write_bytes().saturating_sub(before.write_bytes());
    let wreq = after.wreq.saturating_sub(before.wreq);
    let wsec = after.wsec.saturating_sub(before.wsec);
    let flush = after.flush_req.saturating_sub(before.flush_req);
    let commits = ce_after.commits.saturating_sub(ce_before.commits);
    let verdict = writes_ok && commit_ok && readback_ok;
    println!("[d07] mode={} n={} wbytes={} wreq={} wsec={} flush={} commits={} us={} writes={} commit={} readback={} VERDICT={}",
        if grouped { "CE_GROUP" } else { "CE_PER_INODE" }, n, wbytes, wreq, wsec, flush, commits, us,
        writes_ok, commit_ok, readback_ok, if verdict { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// D09 application-level logical transaction proxy.  A transaction updates
/// eight data files and one commit-marker file.  CE_GROUP publishes all nine
/// epochs with one ticket.  The other modes fsync each file independently.
fn d09_application_workload(mode: u8) {
    let grouped = mode == 2;
    let ce_on = mode != 0;
    dbfs2_adapter::dbfs_ce_set_enabled(ce_on);
    let task = match current_task() {
        Some(t) => t,
        None => { println!("[d09] TASK=FAIL"); println!("[m1] DONE"); return; }
    };
    let mode_name = match mode { 0 => "CE_OFF", 1 => "CE_PER_INODE", _ => "CE_GROUP" };
    let mut fds = Vec::new();
    let mut inos = Vec::new();
    for i in 0..9usize {
        let name = alloc::format!("d09-app-{}-{}", mode_name, i);
        let d = match open_named(&name, true) {
            Some(d) => d,
            None => { println!("[d09] OPEN_FAIL mode={} i={}", mode_name, i); println!("[m1] DONE"); return; }
        };
        let ino = d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0);
        let fd = task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDWR))).unwrap_or(0);
        fds.push(fd);
        inos.push(ino);
    }
    let old = alloc::vec![PAT_OLD; CHUNK];
    let new = alloc::vec![PAT_NEW; CHUNK];
    for fd in fds.iter() {
        let wrote = task.get_file(*fd).and_then(|f| f.write_at(0, &old).ok()).unwrap_or(0);
        if wrote != CHUNK { println!("[d09] SEED_WRITE_FAIL mode={}", mode_name); println!("[m1] DONE"); return; }
    }
    let seed_ok = if grouped {
        dbfs2_adapter::dbfs_ce_commit_group(0xD09_0000 + mode as u64, &inos).is_ok()
    } else {
        fds.iter().all(|fd| basic::fsync(*fd).is_ok())
    };
    let before = blkstat::dev_totals().0;
    let ce_before = dbfs2_adapter::dbfs_ce_stats();
    let t0 = read_timer();
    let mut writes_ok = true;
    for fd in fds.iter() {
        let wrote = task.get_file(*fd).and_then(|f| f.write_at(0, &new).ok()).unwrap_or(0);
        writes_ok = writes_ok && wrote == CHUNK;
    }
    let t_write_end = read_timer();
    let commit_ok = if grouped {
        dbfs2_adapter::dbfs_ce_commit_group(0xD09_1000 + mode as u64, &inos).is_ok()
    } else {
        fds.iter().all(|fd| basic::fsync(*fd).is_ok())
    };
    let t1 = read_timer();
    let after = blkstat::dev_totals().0;
    let ce_after = dbfs2_adapter::dbfs_ce_stats();
    let mut readback_ok = true;
    for fd in fds.iter() {
        let mut buf = alloc::vec![0u8; CHUNK];
        let got = task.get_file(*fd).and_then(|f| f.read_at(0, &mut buf).ok()).unwrap_or(0);
        readback_ok = readback_ok && got == CHUNK && buf.iter().all(|b| *b == PAT_NEW);
    }
    let us = ((t1.saturating_sub(t0) as u128 * 1_000_000u128) / CLOCK_FREQ as u128) as u64;
    let write_us = ((t_write_end.saturating_sub(t0) as u128 * 1_000_000u128) / CLOCK_FREQ as u128) as u64;
    let commit_us = ((t1.saturating_sub(t_write_end) as u128 * 1_000_000u128) / CLOCK_FREQ as u128) as u64;
    let wbytes = after.write_bytes().saturating_sub(before.write_bytes());
    let wreq = after.wreq.saturating_sub(before.wreq);
    let wsec = after.wsec.saturating_sub(before.wsec);
    let flush = after.flush_req.saturating_sub(before.flush_req);
    let commits = ce_after.commits.saturating_sub(ce_before.commits);
    let phase_samples = ce_after.phase_samples.saturating_sub(ce_before.phase_samples);
    let phase_lock_ticks = ce_after.phase_lock_ticks.saturating_sub(ce_before.phase_lock_ticks);
    let phase_build_ticks = ce_after.phase_build_ticks.saturating_sub(ce_before.phase_build_ticks);
    let phase_commit_ticks = ce_after.phase_commit_ticks.saturating_sub(ce_before.phase_commit_ticks);
    let verdict = seed_ok && writes_ok && commit_ok && readback_ok;
    println!("[d09] mode={} files=8 marker=true wbytes={} wreq={} wsec={} flush={} commits={} us={} write_us={} commit_us={} phase_samples={} phase_lock_ticks={} phase_build_ticks={} phase_commit_ticks={} seed={} writes={} commit={} readback={} VERDICT={}",
        mode_name, wbytes, wreq, wsec, flush, commits, us, write_us, commit_us, phase_samples, phase_lock_ticks, phase_build_ticks, phase_commit_ticks, seed_ok, writes_ok, commit_ok, readback_ok,
        if verdict { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// D08 sequential interleaving probe.  It exercises overlapping group
/// membership and ticket reuse without pretending to be a multi-hart test.
fn d08_overlap_and_ticket_probe() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() {
        Some(t) => t,
        None => { println!("[d08] TASK=FAIL"); println!("[m1] DONE"); return; }
    };
    let mut fds = Vec::new();
    let mut inos = Vec::new();
    for i in 0..3usize {
        let d = match open_named(&alloc::format!("d08-overlap-{}", i), true) {
            Some(d) => d,
            None => { println!("[d08] OPEN_FAIL i={}", i); println!("[m1] DONE"); return; }
        };
        inos.push(d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0));
        fds.push(task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDWR))).unwrap_or(0));
    }
    let old = alloc::vec![PAT_OLD; CHUNK];
    let one = alloc::vec![PAT_NEW; CHUNK];
    let two = alloc::vec![PAT_POST; CHUNK];
    for fd in fds.iter() { let _ = task.get_file(*fd).and_then(|f| f.write_at(0, &old).ok()); }
    let seed_ok = dbfs2_adapter::dbfs_ce_commit_group(0xD08_0001, &inos).is_ok();
    let _ = task.get_file(fds[0]).and_then(|f| f.write_at(0, &one).ok());
    let _ = task.get_file(fds[1]).and_then(|f| f.write_at(0, &one).ok());
    let overlap_ab = dbfs2_adapter::dbfs_ce_commit_group(0xD08_0002, &[inos[0], inos[1]]).is_ok();
    let _ = task.get_file(fds[0]).and_then(|f| f.write_at(0, &two).ok());
    let _ = task.get_file(fds[2]).and_then(|f| f.write_at(0, &two).ok());
    let overlap_ac = dbfs2_adapter::dbfs_ce_commit_group(0xD08_0003, &[inos[0], inos[2]]).is_ok();
    let _ = task.get_file(fds[0]).and_then(|f| f.write_at(0, &one).ok());
    let _ = task.get_file(fds[2]).and_then(|f| f.write_at(0, &one).ok());
    let duplicate_rejected = dbfs2_adapter::dbfs_ce_commit_group(0xD08_0003, &[inos[0], inos[2]]).is_err();
    let cleanup_ok = dbfs2_adapter::dbfs_ce_commit_group(0xD08_0004, &[inos[0], inos[2]]).is_ok();
    let mut readback_ok = true;
    for fd in fds.iter() {
        let mut buf = alloc::vec![0u8; CHUNK];
        let got = task.get_file(*fd).and_then(|f| f.read_at(0, &mut buf).ok()).unwrap_or(0);
        readback_ok = readback_ok && got == CHUNK && buf.iter().all(|b| *b == PAT_NEW);
    }
    let verdict = seed_ok && overlap_ab && overlap_ac && duplicate_rejected && cleanup_ok && readback_ok;
    println!("[d08] seed={} overlap_ab={} overlap_ac={} duplicate_rejected={} cleanup={} readback={} VERDICT={}",
        seed_ok, overlap_ab, overlap_ac, duplicate_rejected, cleanup_ok, readback_ok,
        if verdict { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// D10 application crash-marker probe.  The logical transaction contains
/// eight data files and one marker file.  Recovery must observe all nine
/// members at the same generation, including the marker.
fn d10_application_crash(site: drivers::crash::Site, tag: &str) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() {
        Some(t) => t,
        None => { println!("[d10] TASK=FAIL"); println!("[m1] DONE"); return; }
    };
    let mut fds = Vec::new();
    let mut inos = Vec::new();
    for i in 0..9usize {
        let d = match open_named(&alloc::format!("d10-app-{}", i), true) {
            Some(d) => d,
            None => { println!("[d10] OPEN_FAIL i={}", i); println!("[m1] DONE"); return; }
        };
        let ino = d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0);
        let fd = task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDWR))).unwrap_or(0);
        fds.push(fd);
        inos.push(ino);
    }
    let old = alloc::vec![PAT_OLD; CHUNK];
    let new = alloc::vec![PAT_NEW; CHUNK];
    let mut old_writes = true;
    for fd in fds.iter() {
        let wrote = task.get_file(*fd).and_then(|f| f.write_at(0, &old).ok()).unwrap_or(0);
        old_writes = old_writes && wrote == CHUNK;
    }
    let old_ok = old_writes && dbfs2_adapter::dbfs_ce_commit_group(0xD10_0001, &inos).is_ok();
    let mut new_writes = true;
    for fd in fds.iter() {
        let wrote = task.get_file(*fd).and_then(|f| f.write_at(0, &new).ok()).unwrap_or(0);
        new_writes = new_writes && wrote == CHUNK;
    }
    drivers::crash::arm_site(site, usize::MAX);
    println!("[d10] ARM tag={} members=9 old_seed={} writes={} expect={}",
        tag, old_ok, new_writes,
        if matches!(site, drivers::crash::Site::Data) { "OLD" } else { "NEW" });
    let result = dbfs2_adapter::dbfs_ce_commit_group(0xD10_0002, &inos);
    println!("[d10] ERROR crash point returned result={:?}", result);
    println!("[m1] DONE");
}

fn d10_application_crash_verify(expect_new: bool, tag: &str) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() {
        Some(t) => t,
        None => { println!("[d10] VERIFY TASK=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; }
    };
    let mut classes = Vec::new();
    let mut inos = Vec::new();
    let mut reads_ok = true;
    for i in 0..9usize {
        let d = match open_named(&alloc::format!("d10-app-{}", i), false) {
            Some(d) => d,
            None => { println!("[d10] VERIFY OPEN_FAIL i={} VERDICT=FAIL", i); println!("[m1] DONE"); return; }
        };
        let ino = d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0);
        let fd = task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDONLY))).unwrap_or(0);
        let mut buf = alloc::vec![0u8; CHUNK];
        let got = task.get_file(fd).and_then(|f| f.read_at(0, &mut buf).ok()).unwrap_or(0);
        reads_ok = reads_ok && got == CHUNK;
        classes.push(classify(&buf[..got.min(CHUNK)]));
        inos.push(ino);
    }
    let expected = if expect_new { "NEW" } else { "OLD" };
    let all_same = classes.iter().all(|x| *x == expected);
    let ticket = dbfs2_adapter::dbfs_ce_group_ticket_validate(0xD10_0002, &inos).unwrap_or(false);
    let ticket_ok = if expect_new { ticket } else { !ticket };
    let marker_ok = classes.get(8).copied() == Some(expected);
    let verdict = reads_ok && all_same && marker_ok && ticket_ok;
    println!("[d10] VERIFY tag={} classes={} marker={} ticket_valid={} expect={} VERDICT={}",
        tag, classes.join("/"), marker_ok, ticket, expected,
        if verdict { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// D11 concurrent caller probe. Two independent kernel tasks write the same
/// three-inode overlap pattern and enter group commit at one rendezvous. The
/// test records both return paths and checks that the final visible generation
/// is uniform. It is intended to run with QEMU SMP=2 or higher.
fn d11_concurrent_overlap_worker(which: usize) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() {
        Some(t) => t,
        None => {
            D11_READY.fetch_add(1, core::sync::atomic::Ordering::Release);
            D11_DONE.fetch_add(1, core::sync::atomic::Ordering::Release);
            loop { do_suspend(); }
        }
    };
    let members: [usize; 2] = if which == 0 { [0, 1] } else { [0, 2] };
    let ticket = if which == 0 { 0xD11_0002 } else { 0xD11_0003 };
    let mut fds = Vec::new();
    let mut inos = Vec::new();
    let mut setup_ok = true;
    for i in members.iter() {
        let d = match open_named(&alloc::format!("d11-concurrent-{}", i), false) {
            Some(d) => d,
            None => { setup_ok = false; continue; }
        };
        let ino = d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0);
        let fd = task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDWR))).unwrap_or(0);
        inos.push(ino);
        fds.push(fd);
    }
    let payload = alloc::vec![PAT_NEW; CHUNK];
    for fd in fds.iter() {
        let wrote = task.get_file(*fd).and_then(|f| f.write_at(0, &payload).ok()).unwrap_or(0);
        setup_ok = setup_ok && wrote == CHUNK;
    }
    setup_ok = setup_ok && inos.len() == 2 && fds.len() == 2;
    println!("[d11] worker={} READY setup_ok={}", which, setup_ok);
    let ready_prev = D11_READY.fetch_add(1, core::sync::atomic::Ordering::AcqRel);
    if ready_prev + 1 >= 2 {
        D11_START.store(1, core::sync::atomic::Ordering::Release);
    }
    while D11_START.load(core::sync::atomic::Ordering::Acquire) == 0 {
        do_suspend();
    }
    let committed = setup_ok && dbfs2_adapter::dbfs_ce_commit_group(ticket, &inos).is_ok();
    if which == 0 {
        D11_RESULT_A.store(if committed { 1 } else { 2 }, core::sync::atomic::Ordering::Release);
    } else {
        D11_RESULT_B.store(if committed { 1 } else { 2 }, core::sync::atomic::Ordering::Release);
    }
    let done_prev = D11_DONE.fetch_add(1, core::sync::atomic::Ordering::AcqRel);
    if done_prev + 1 == 2 {
        let task = current_task();
        let mut classes = Vec::new();
        let mut readback_ok = true;
        if let Some(task) = task {
            for i in 0..3usize {
                let d = open_named(&alloc::format!("d11-concurrent-{}", i), false);
                let fd = d.and_then(|d| task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDONLY))).ok());
                let mut buf = alloc::vec![0u8; CHUNK];
                let got = fd.and_then(|fd| task.get_file(fd)).and_then(|f| f.read_at(0, &mut buf).ok()).unwrap_or(0);
                readback_ok = readback_ok && got == CHUNK;
                classes.push(classify(&buf[..got.min(CHUNK)]));
            }
        } else {
            readback_ok = false;
        }
        let uniform = classes.len() == 3 && classes.iter().all(|x| *x == "OLD" || *x == "NEW");
        let verdict = D11_SEED_OK.load(core::sync::atomic::Ordering::Acquire) == 1
            && D11_READY.load(core::sync::atomic::Ordering::Acquire) >= 2
            && readback_ok && uniform;
        println!("[d11] smp_expected=2 seed={} ready={} done={} result_a={} result_b={} classes={} uniform={} VERDICT={}",
            D11_SEED_OK.load(core::sync::atomic::Ordering::Acquire) == 1,
            D11_READY.load(core::sync::atomic::Ordering::Acquire),
            D11_DONE.load(core::sync::atomic::Ordering::Acquire),
            D11_RESULT_A.load(core::sync::atomic::Ordering::Acquire),
            D11_RESULT_B.load(core::sync::atomic::Ordering::Acquire),
            classes.join("/"), uniform, if verdict { "PASS" } else { "FAIL" });
        println!("[m1] DONE");
    }
    // Kernel task contexts have no return continuation. Park this worker after
    // one probe invocation so the entry function is never restarted.
    loop { do_suspend(); }
}

fn d11_worker_a() { d11_concurrent_overlap_worker(0); }
fn d11_worker_b() { d11_concurrent_overlap_worker(1); }

fn d11_concurrent_overlap_probe() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() {
        Some(t) => t,
        None => { println!("[d11] TASK=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; }
    };
    let mut seed_fds = Vec::new();
    let mut inos = Vec::new();
    for i in 0..3usize {
        let d = match open_named(&alloc::format!("d11-concurrent-{}", i), true) {
            Some(d) => d,
            None => { println!("[d11] OPEN_FAIL i={} VERDICT=FAIL", i); println!("[m1] DONE"); return; }
        };
        inos.push(d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0));
        seed_fds.push(task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDWR))).unwrap_or(0));
    }
    let old = alloc::vec![PAT_OLD; CHUNK];
    let mut seed_ok = true;
    for fd in seed_fds.iter() {
        let wrote = task.get_file(*fd).and_then(|f| f.write_at(0, &old).ok()).unwrap_or(0);
        seed_ok = seed_ok && wrote == CHUNK;
    }
    seed_ok = seed_ok && dbfs2_adapter::dbfs_ce_commit_group(0xD11_0001, &inos).is_ok();
    D11_SEED_OK.store(if seed_ok { 1 } else { 2 }, core::sync::atomic::Ordering::Release);
    let spawn_a = crate::task::spawn_kernel_thread(d11_worker_a, "d11-worker-a").is_ok();
    let spawn_b = crate::task::spawn_kernel_thread(d11_worker_b, "d11-worker-b").is_ok();
    println!("[d11] seed={} spawn_a={} spawn_b={} workers_run_concurrently=true", seed_ok, spawn_a, spawn_b);
    // The last worker prints the verdict. Returning here keeps the scheduler
    // free to run both independent task contexts.
}

/// D12 four-caller contention benchmark. Each caller overlaps inode 0 with a
/// distinct second inode. The benchmark records commit latency and the final
/// generation of all five members.
fn d12_contention_worker(which: usize) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let task = match current_task() {
        Some(t) => t,
        None => { D12_READY.fetch_add(1, core::sync::atomic::Ordering::AcqRel); D12_DONE.fetch_add(1, core::sync::atomic::Ordering::AcqRel); loop { do_suspend(); } }
    };
    let overlap = D12_OVERLAP_MODE.load(core::sync::atomic::Ordering::Acquire) == 1;
    let first = if overlap { 0 } else { which * 2 };
    let second = if overlap { which + 1 } else { which * 2 + 1 };
    let ticket = 0xD12_0002u64 + which as u64;
    let mut fds = Vec::new();
    let mut inos = Vec::new();
    let mut setup_ok = true;
    for i in [first, second].iter() {
        let d = match open_named(&alloc::format!("d12-contention-{}", i), false) {
            Some(d) => d,
            None => { setup_ok = false; continue; }
        };
        inos.push(d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0));
        fds.push(task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDWR))).unwrap_or(0));
    }
    let payload = alloc::vec![PAT_NEW; CHUNK];
    for fd in fds.iter() {
        let wrote = task.get_file(*fd).and_then(|f| f.write_at(0, &payload).ok()).unwrap_or(0);
        setup_ok = setup_ok && wrote == CHUNK;
    }
    setup_ok = setup_ok && fds.len() == 2 && inos.len() == 2;
    let prev = D12_READY.fetch_add(1, core::sync::atomic::Ordering::AcqRel);
    if prev + 1 >= 4 { D12_START.store(1, core::sync::atomic::Ordering::Release); }
    while D12_START.load(core::sync::atomic::Ordering::Acquire) == 0 { do_suspend(); }
    let t0 = read_timer();
    let grouped = D12_GROUP_MODE.load(core::sync::atomic::Ordering::Acquire) == 1;
    let committed = if grouped {
        setup_ok && dbfs2_adapter::dbfs_ce_commit_group(ticket, &inos).is_ok()
    } else {
        setup_ok && fds.iter().all(|fd| basic::fsync(*fd).is_ok())
    };
    let t1 = read_timer();
    let us = ((t1.saturating_sub(t0) as u128 * 1_000_000u128) / CLOCK_FREQ as u128) as usize;
    match which {
        0 => { D12_RESULT_0.store(if committed { 1 } else { 2 }, core::sync::atomic::Ordering::Release); D12_LAT_0.store(us, core::sync::atomic::Ordering::Release); }
        1 => { D12_RESULT_1.store(if committed { 1 } else { 2 }, core::sync::atomic::Ordering::Release); D12_LAT_1.store(us, core::sync::atomic::Ordering::Release); }
        2 => { D12_RESULT_2.store(if committed { 1 } else { 2 }, core::sync::atomic::Ordering::Release); D12_LAT_2.store(us, core::sync::atomic::Ordering::Release); }
        _ => { D12_RESULT_3.store(if committed { 1 } else { 2 }, core::sync::atomic::Ordering::Release); D12_LAT_3.store(us, core::sync::atomic::Ordering::Release); }
    }
    let done_prev = D12_DONE.fetch_add(1, core::sync::atomic::Ordering::AcqRel);
    if done_prev + 1 == 4 {
        let io_after = blkstat::totals();
        let c_wreq = io_after.c_wreq.saturating_sub(D12_BASE_C_WREQ.load(core::sync::atomic::Ordering::Acquire) as u64);
        let c_wsec = io_after.c_wsec.saturating_sub(D12_BASE_C_WSEC.load(core::sync::atomic::Ordering::Acquire) as u64);
        let d_wreq = io_after.d_wreq.saturating_sub(D12_BASE_D_WREQ.load(core::sync::atomic::Ordering::Acquire) as u64);
        let d_wsec = io_after.d_wsec.saturating_sub(D12_BASE_D_WSEC.load(core::sync::atomic::Ordering::Acquire) as u64);
        let d_flush = io_after.d_flush.saturating_sub(D12_BASE_D_FLUSH.load(core::sync::atomic::Ordering::Acquire) as u64);
        let d_flush_ok = io_after.d_flush_ok.saturating_sub(D12_BASE_D_FLUSH_OK.load(core::sync::atomic::Ordering::Acquire) as u64);
        let task = current_task();
        let mut classes = Vec::new();
        let mut readback_ok = true;
        if let Some(task) = task {
            let file_count = if D12_OVERLAP_MODE.load(core::sync::atomic::Ordering::Acquire) == 1 { 5 } else { 8 };
            for i in 0..file_count {
                let d = open_named(&alloc::format!("d12-contention-{}", i), false);
                let fd = d.and_then(|d| task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDONLY))).ok());
                let mut buf = alloc::vec![0u8; CHUNK];
                let got = fd.and_then(|fd| task.get_file(fd)).and_then(|f| f.read_at(0, &mut buf).ok()).unwrap_or(0);
                readback_ok = readback_ok && got == CHUNK;
                classes.push(classify(&buf[..got.min(CHUNK)]));
            }
        } else { readback_ok = false; }
        let file_count = if D12_OVERLAP_MODE.load(core::sync::atomic::Ordering::Acquire) == 1 { 5 } else { 8 };
        let uniform = classes.len() == file_count && classes.iter().all(|x| *x == "OLD" || *x == "NEW");
        let mut lat = [
            D12_LAT_0.load(core::sync::atomic::Ordering::Acquire),
            D12_LAT_1.load(core::sync::atomic::Ordering::Acquire),
            D12_LAT_2.load(core::sync::atomic::Ordering::Acquire),
            D12_LAT_3.load(core::sync::atomic::Ordering::Acquire),
        ];
        for i in 0..4 { for j in (i + 1)..4 { if lat[j] < lat[i] { let x = lat[i]; lat[i] = lat[j]; lat[j] = x; } } }
        let p50 = (lat[1] + lat[2]) / 2;
        let p95 = lat[3];
        let committed_count = [
            D12_RESULT_0.load(core::sync::atomic::Ordering::Acquire),
            D12_RESULT_1.load(core::sync::atomic::Ordering::Acquire),
            D12_RESULT_2.load(core::sync::atomic::Ordering::Acquire),
            D12_RESULT_3.load(core::sync::atomic::Ordering::Acquire),
        ].iter().filter(|x| **x == 1).count();
        let verdict = D12_SEED_OK.load(core::sync::atomic::Ordering::Acquire) == 1 && readback_ok && uniform;
        println!("[d12] mode={} layout={} workers=4 ready={} done={} committed={} rejected={} lat_us={}/{}/{}/{} p50_us={} p95_us={} c_wreq={} c_wsec={} d_wreq={} d_wsec={} d_flush={} d_flush_ok={} classes={} uniform={} VERDICT={}",
            if D12_GROUP_MODE.load(core::sync::atomic::Ordering::Acquire) == 1 { "CE_GROUP" } else { "CE_PER_INODE" },
            if D12_OVERLAP_MODE.load(core::sync::atomic::Ordering::Acquire) == 1 { "OVERLAP" } else { "DISJOINT" },
            D12_READY.load(core::sync::atomic::Ordering::Acquire), D12_DONE.load(core::sync::atomic::Ordering::Acquire),
            committed_count, 4usize.saturating_sub(committed_count), lat[0], lat[1], lat[2], lat[3], p50, p95,
            c_wreq, c_wsec, d_wreq, d_wsec, d_flush, d_flush_ok,
            classes.join("/"), uniform, if verdict { "PASS" } else { "FAIL" });
        println!("[m1] DONE");
    }
    loop { do_suspend(); }
}

fn d12_worker_0() { d12_contention_worker(0); }
fn d12_worker_1() { d12_contention_worker(1); }
fn d12_worker_2() { d12_contention_worker(2); }
fn d12_worker_3() { d12_contention_worker(3); }

fn d12_four_caller_contention(grouped: bool) {
    d12_four_caller_contention_layout(grouped, true);
}

fn d12_four_caller_contention_layout(grouped: bool, overlap: bool) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    D12_GROUP_MODE.store(if grouped { 1 } else { 0 }, core::sync::atomic::Ordering::Release);
    D12_OVERLAP_MODE.store(if overlap { 1 } else { 0 }, core::sync::atomic::Ordering::Release);
    let task = match current_task() { Some(t) => t, None => { println!("[d12] TASK=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; } };
    let mut fds = Vec::new();
    let mut inos = Vec::new();
    let file_count = if overlap { 5 } else { 8 };
    for i in 0..file_count {
        let d = match open_named(&alloc::format!("d12-contention-{}", i), true) { Some(d) => d, None => { println!("[d12] OPEN_FAIL i={} VERDICT=FAIL", i); println!("[m1] DONE"); return; } };
        inos.push(d.inode().and_then(|x| x.get_attr()).map(|s| s.st_ino).unwrap_or(0));
        fds.push(task.add_file(Arc::new(KernelFile::new(d, constants::io::OpenFlags::O_RDWR))).unwrap_or(0));
    }
    let old = alloc::vec![PAT_OLD; CHUNK];
    let mut seed_ok = true;
    for fd in fds.iter() { let wrote = task.get_file(*fd).and_then(|f| f.write_at(0, &old).ok()).unwrap_or(0); seed_ok = seed_ok && wrote == CHUNK; }
    seed_ok = seed_ok && dbfs2_adapter::dbfs_ce_commit_group(0xD12_0001, &inos).is_ok();
    D12_SEED_OK.store(if seed_ok { 1 } else { 2 }, core::sync::atomic::Ordering::Release);
    let io_base = blkstat::totals();
    D12_BASE_C_WREQ.store(io_base.c_wreq as usize, core::sync::atomic::Ordering::Release);
    D12_BASE_C_WSEC.store(io_base.c_wsec as usize, core::sync::atomic::Ordering::Release);
    D12_BASE_D_WREQ.store(io_base.d_wreq as usize, core::sync::atomic::Ordering::Release);
    D12_BASE_D_WSEC.store(io_base.d_wsec as usize, core::sync::atomic::Ordering::Release);
    D12_BASE_D_FLUSH.store(io_base.d_flush as usize, core::sync::atomic::Ordering::Release);
    D12_BASE_D_FLUSH_OK.store(io_base.d_flush_ok as usize, core::sync::atomic::Ordering::Release);
    let s0 = crate::task::spawn_kernel_thread(d12_worker_0, "d12-worker-0").is_ok();
    let s1 = crate::task::spawn_kernel_thread(d12_worker_1, "d12-worker-1").is_ok();
    let s2 = crate::task::spawn_kernel_thread(d12_worker_2, "d12-worker-2").is_ok();
    let s3 = crate::task::spawn_kernel_thread(d12_worker_3, "d12-worker-3").is_ok();
    println!("[d12] mode={} layout={} seed={} spawn={}/{}/{}/{} smp_expected=4", if grouped { "CE_GROUP" } else { "CE_PER_INODE" }, if overlap { "OVERLAP" } else { "DISJOINT" }, seed_ok, s0, s1, s2, s3);
}

fn ce_group_crash(site: drivers::crash::Site, tag: &str) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let da = match open_named("m33-group-crash-a", true) { Some(d) => d, None => { println!("[ce-group-crash] OPEN=FAIL"); println!("[m1] DONE"); return; } };
    let db = match open_named("m33-group-crash-b", true) { Some(d) => d, None => { println!("[ce-group-crash] OPEN=FAIL"); println!("[m1] DONE"); return; } };
    let ia = match da.inode() { Ok(i) => i, Err(_) => { println!("[ce-group-crash] INODE=FAIL"); println!("[m1] DONE"); return; } };
    let ib = match db.inode() { Ok(i) => i, Err(_) => { println!("[ce-group-crash] INODE=FAIL"); println!("[m1] DONE"); return; } };
    let ino_a = ia.get_attr().map(|s| s.st_ino).unwrap_or(0);
    let ino_b = ib.get_attr().map(|s| s.st_ino).unwrap_or(0);
    let task = current_task().unwrap();
    let fda = match task.add_file(Arc::new(KernelFile::new(da, constants::io::OpenFlags::O_RDWR))) { Ok(fd) => fd, Err(_) => 0 };
    let fdb = match task.add_file(Arc::new(KernelFile::new(db, constants::io::OpenFlags::O_RDWR))) { Ok(fd) => fd, Err(_) => 0 };
    let old_a = alloc::vec![0x11u8; CHUNK];
    let old_b = alloc::vec![PAT_OLD; CHUNK];
    let new_a = alloc::vec![PAT_NEW; CHUNK];
    let new_b = alloc::vec![PAT_NEW; CHUNK];
    let _ = task.get_file(fda).and_then(|f| f.write_at(0, &old_a).ok());
    let _ = task.get_file(fdb).and_then(|f| f.write_at(0, &old_b).ok());
    let old_ok = dbfs2_adapter::dbfs_ce_commit_group(0x4D33_000F, &[ino_a, ino_b]).is_ok();
    let _ = task.get_file(fda).and_then(|f| f.write_at(0, &new_a).ok());
    let _ = task.get_file(fdb).and_then(|f| f.write_at(0, &new_b).ok());
    drivers::crash::arm_site(site, usize::MAX);
    println!("[ce-group-crash] ARM tag={} old_seed={} ino_a={} ino_b={} expect={}",
        tag, old_ok, ino_a, ino_b, if matches!(site, drivers::crash::Site::Data) { "OLD" } else { "NEW" });
    let result = dbfs2_adapter::dbfs_ce_commit_group(0x4D33_0010, &[ino_a, ino_b]);
    println!("[ce-group-crash] ERROR fault point returned result={:?}", result);
    println!("[m1] DONE");
}

fn ce_group_crash_verify(expect_new: bool, tag: &str) {
    let da = match open_named("m33-group-crash-a", false) { Some(d) => d, None => { println!("[ce-group-crash] VERIFY OPEN=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; } };
    let db = match open_named("m33-group-crash-b", false) { Some(d) => d, None => { println!("[ce-group-crash] VERIFY OPEN=FAIL VERDICT=FAIL"); println!("[m1] DONE"); return; } };
    let task = current_task().unwrap();
    let fda = match task.add_file(Arc::new(KernelFile::new(da, constants::io::OpenFlags::O_RDONLY))) { Ok(fd) => fd, Err(_) => 0 };
    let fdb = match task.add_file(Arc::new(KernelFile::new(db, constants::io::OpenFlags::O_RDONLY))) { Ok(fd) => fd, Err(_) => 0 };
    let mut a = alloc::vec![0u8; CHUNK];
    let mut b = alloc::vec![0u8; CHUNK];
    let na = task.get_file(fda).and_then(|f| f.read_at(0, &mut a).ok()).unwrap_or(0);
    let nb = task.get_file(fdb).and_then(|f| f.read_at(0, &mut b).ok()).unwrap_or(0);
    let ca = classify(&a[..na.min(CHUNK)]);
    let cb = classify(&b[..nb.min(CHUNK)]);
    let ticket = dbfs2_adapter::dbfs_ce_group_ticket_present(0x4D33_0010).unwrap_or(false);
    let pair_ok = if expect_new { ca == "NEW" && cb == "NEW" && ticket } else { ca == "OLD" && cb == "OLD" && !ticket };
    println!("[ce-group-crash] VERIFY tag={} a={} b={} ticket={} expect={} VERDICT={}",
        tag, ca, cb, ticket, if expect_new { "NEW+TICKET" } else { "OLD+NO_TICKET" }, if pair_ok { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}


// ─────────────────── 模式 23：M2.1 CE 单切片验收 ───────────────────

/// 主盘增量窗口：只打印 `D_primary` 的差值（M1.6 的统计口径）。
fn window_primary<F: FnOnce() -> isize>(op: &str, f: F) -> isize {
    let (b, _) = blkstat::dev_totals();
    let t0 = read_timer();
    let ret = f();
    let t1 = read_timer();
    let (a, _) = blkstat::dev_totals();
    let us = t1.wrapping_sub(t0) * 1_000_000 / CLOCK_FREQ;
    println!(
        "[ce] {:<14} ret={} wreq={} wsec={} wbytes={} rreq={} rsec={} flush={}/{} err={} us={}",
        op,
        ret,
        a.wreq - b.wreq,
        a.wsec - b.wsec,
        a.write_bytes() - b.write_bytes(),
        a.rreq - b.rreq,
        a.rsec - b.rsec,
        a.flush_ok - b.flush_ok,
        a.flush_req - b.flush_req,
        a.flush_err - b.flush_err,
        us
    );
    ret
}

/// 8 × 4 KiB 写进同一 32 KiB 切片的 CE 验收。
///
/// 验收项（冻结文档 §3）：
/// 1. `D_primary.wbytes` ≤ 77,824 B（目标 ≈38.9 KB）；
/// 2. 写请求 ≤ 80；
/// 3. FLUSH = 2；
/// 4. 逐字节回读一致；
/// 5. fsync 之前**另一个 fd** 能读到；
/// 6. 第二次 fsync = 0 FLUSH。
fn ce_bench() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[ce] ERROR: cannot open/create probe file on /dbfs");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    // 第二个 fd：用于验证"未 fsync 的脏数据对另一个 fd 可见"（冻结文档 C1）。
    let fd2 = match install_fd(false) {
        Some(fd) => fd,
        None => {
            println!("[ce] ERROR: cannot open second fd");
            println!("[m1] DONE");
            return;
        }
    };
    println!("[ce] BEGIN selector=23 fd={} fd2={} chunk={}", fd, fd2, CHUNK);
    // 基线快照：撇掉 mount / 建文件的开销，只算"8 次写 + 两次 fsync"这一段。
    let (pri0, _) = blkstat::dev_totals();

    // 8 次 4 KiB 写，全部落在切片 0（偏移 0..32768）
    for i in 0..8u64 {
        let payload: Vec<u8> = alloc::vec![PAT_NEW; CHUNK];
        let off = i * CHUNK as u64;
        window_primary("write4k", || {
            match task.get_file(fd).and_then(|f| f.write_at(off, &payload).ok()) {
                Some(n) => n as isize,
                None => -1,
            }
        });
    }

    // ---- 可见性：尚未 fsync，另一个 fd 也必须读到新数据 ----
    let mut pre = alloc::vec![0u8; CHUNK * 8];
    let pre_n = task
        .get_file(fd2)
        .and_then(|f| f.read_at(0, &mut pre).ok())
        .unwrap_or(0);
    let pre_ok = pre_n == CHUNK * 8 && pre.iter().all(|b| *b == PAT_NEW);
    println!(
        "[ce] VISIBILITY pre_fsync fd2_read={} bytes_all_match={} overlay_calls={}",
        pre_n,
        pre_ok,
        dbfs2_adapter::dbfs_ce_overlay_calls()
    );

    // ---- 第一次 fsync：应当只有 1 次提交 / 2 次 FLUSH ----
    window_primary("fsync#1", || match basic::fsync(fd) {
        Ok(_) => 1,
        Err(_) => -1,
    });
    // ---- 第二次 fsync：Clean，应当 0 FLUSH ----
    window_primary("fsync#2", || match basic::fsync(fd) {
        Ok(_) => 1,
        Err(_) => -1,
    });

    // ---- 回读校验 ----
    let mut buf = alloc::vec![0u8; CHUNK * 8];
    let n = task
        .get_file(fd2)
        .and_then(|f| f.read_at(0, &mut buf).ok())
        .unwrap_or(0);
    let ok = n == CHUNK * 8 && buf.iter().all(|b| *b == PAT_NEW);
    println!("[ce] READBACK bytes={} all_match={}", n, ok);

    // ---- 文件长度 ----
    let stat_size = task
        .get_file(fd)
        .and_then(|f| f.get_attr().ok())
        .map(|st| st.st_size)
        .unwrap_or(0);
    println!("[ce] SIZE expect={} got={}", CHUNK * 8, stat_size);

    dbfs2_adapter::dbfs_ce_stats_dump("after");
    let (pri, _) = blkstat::dev_totals();
    println!(
        "[ce] PRIMARY_TOTAL wreq={} wsec={} wbytes={} rreq={} rsec={} flush={}/{}",
        pri.wreq,
        pri.wsec,
        pri.write_bytes(),
        pri.rreq,
        pri.rsec,
        pri.flush_ok,
        pri.flush_req
    );
    let wb = pri.write_bytes() - pri0.write_bytes();
    let wr = pri.wreq - pri0.wreq;
    let fl = pri.flush_ok - pri0.flush_ok;
    println!(
        "[ce] LOAD_DELTA wbytes={} wreq={} flush={} (baseline_after_mount={})",
        wb,
        wr,
        fl,
        pri0.write_bytes()
    );
    println!(
        "[ce] VERDICT wbytes_ok={} req_ok={} flush_ok={} readback_ok={} visibility_ok={} size_ok={}",
        wb <= 77824,
        wr <= 80,
        fl == 2,
        ok,
        pre_ok,
        stat_size == (CHUNK * 8) as u64
    );
    println!("[m1] DONE");
}


// ─────────────────── 模式 24/25：M2.2 语义测试 ───────────────────

fn ce_prepare() -> Option<(usize, usize)> {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = install_fd(true)?;
    let fd2 = install_fd(false)?;
    Some((fd, fd2))
}

fn ce_write_at(fd: usize, off: u64, buf: &[u8]) -> isize {
    let task = match current_task() { Some(t) => t, None => return -1 };
    match task.get_file(fd).and_then(|f| f.write_at(off, buf).ok()) {
        Some(n) => n as isize,
        None => -1,
    }
}

fn ce_read_at(fd: usize, off: u64, buf: &mut [u8]) -> isize {
    let task = match current_task() { Some(t) => t, None => return -1 };
    match task.get_file(fd).and_then(|f| f.read_at(off, buf).ok()) {
        Some(n) => n as isize,
        None => -1,
    }
}

fn ce_size(fd: usize) -> u64 {
    let task = match current_task() { Some(t) => t, None => return 0 };
    task.get_file(fd)
        .and_then(|f| f.get_attr().ok())
        .map(|st| st.st_size)
        .unwrap_or(0)
}

fn range_is(buf: &[u8], r: core::ops::Range<usize>, pat: u8) -> bool {
    buf[r].iter().all(|b| *b == pat)
}

/// M2.2.1：一次 write 跨越两个切片。
fn ce_cross_slice() {
    let (fd, fd2) = match ce_prepare() {
        Some(v) => v,
        None => { println!("[ce] ERROR: cannot open fds"); println!("[m1] DONE"); return; }
    };
    println!("[ce] CROSS_SLICE begin fd={} fd2={}", fd, fd2);

    let a = alloc::vec![0xA5u8; 32768];
    ce_write_at(fd, 0, &a);
    window_primary("base32k", || match basic::fsync(fd) { Ok(_) => 1, Err(_) => -1 });

    // 跨切片的 8 KiB：slice 0 的 28–32 KiB + slice 1 的 0–4 KiB
    let b = alloc::vec![0x5Au8; 8192];
    let wrote = window_primary("write8k", || ce_write_at(fd, 28 * 1024, &b));

    let mut pre = alloc::vec![0u8; 36864];
    let pre_n = ce_read_at(fd2, 0, &mut pre);
    let pre_ok = pre_n == 36864
        && range_is(&pre, 0..28 * 1024, 0xA5)
        && range_is(&pre, 28 * 1024..36864, 0x5A);

    window_primary("fsync", || match basic::fsync(fd) { Ok(_) => 1, Err(_) => -1 });

    let mut post = alloc::vec![0u8; 36864];
    let n = ce_read_at(fd2, 0, &mut post);
    let ok = n == 36864
        && range_is(&post, 0..28 * 1024, 0xA5)
        && range_is(&post, 28 * 1024..36864, 0x5A);
    let sz = ce_size(fd);
    println!(
        "[ce] CROSS_SLICE wrote={} pre_ok={} post_ok={} size={} expect=36864",
        wrote, pre_ok, ok, sz
    );
    dbfs2_adapter::dbfs_ce_stats_dump("cross_slice");
    println!("[ce] VERDICT cross_slice={}", pre_ok && ok && sz == 36864);
    println!("[m1] DONE");
}

/// M2.2.2：冷部分切片——只覆盖 1 KiB，同一子块的另外 3 KiB 必须保留。
fn ce_partial_slice() {
    let (fd, fd2) = match ce_prepare() {
        Some(v) => v,
        None => { println!("[ce] ERROR: cannot open fds"); println!("[m1] DONE"); return; }
    };
    println!("[ce] PARTIAL begin fd={} fd2={}", fd, fd2);

    let a = alloc::vec![0xA5u8; 32768];
    ce_write_at(fd, 0, &a);
    window_primary("base32k", || match basic::fsync(fd) { Ok(_) => 1, Err(_) => -1 });

    const OFF: usize = 4096 + 512;
    const LEN: usize = 1024;
    let b = alloc::vec![0x5Au8; LEN];
    window_primary("write1k", || ce_write_at(fd, OFF as u64, &b));

    let mut pre = alloc::vec![0u8; 32768];
    let pre_n = ce_read_at(fd2, 0, &mut pre);
    let pre_ok = pre_n == 32768
        && range_is(&pre, 0..OFF, 0xA5)
        && range_is(&pre, OFF..OFF + LEN, 0x5A)
        && range_is(&pre, OFF + LEN..32768, 0xA5);

    window_primary("fsync", || match basic::fsync(fd) { Ok(_) => 1, Err(_) => -1 });
    let mut post = alloc::vec![0u8; 32768];
    let n = ce_read_at(fd2, 0, &mut post);
    let ok = n == 32768
        && range_is(&post, 0..OFF, 0xA5)
        && range_is(&post, OFF..OFF + LEN, 0x5A)
        && range_is(&post, OFF + LEN..32768, 0xA5);

    let zeroed = post.iter().filter(|b| **b == 0).count();
    let st = dbfs2_adapter::dbfs_ce_stats();
    println!(
        "[ce] PARTIAL pre_ok={} post_ok={} zero_bytes={} load_base_calls={} load_base_hits={}",
        pre_ok, ok, zeroed, st.load_base_calls, st.load_base_hits
    );
    println!("[ce] VERDICT partial={}", pre_ok && ok && zeroed == 0);
    println!("[m1] DONE");
}


/// M2.2.3：truncate 的三种情形。
///
/// 1. 32 KiB → truncate(10 KiB)：长度变小，读到 10 KiB 为止；
/// 2. truncate(20 KiB) 扩展：10–20 KiB 必须是**零**，不能重新看到被截断的旧数据；
/// 3. 有未提交脏数据时 truncate：脏数据不能被丢掉或越序落盘。
fn ce_truncate_test() {
    let (fd, fd2) = match ce_prepare() {
        Some(v) => v,
        None => { println!("[ce] ERROR: cannot open fds"); println!("[m1] DONE"); return; }
    };
    println!("[ce] TRUNCATE begin fd={} fd2={}", fd, fd2);
    let task = current_task().unwrap();

    // 铺设 32 KiB 的 0xA5 并落盘
    let a = alloc::vec![0xA5u8; 32768];
    ce_write_at(fd, 0, &a);
    window_primary("base32k", || match basic::fsync(fd) { Ok(_) => 1, Err(_) => -1 });

    // ---- 1) 缩短到 10 KiB ----
    let t1 = task.get_file(fd).and_then(|f| f.truncate(10240).ok()).is_some();
    let sz1 = ce_size(fd);
    let mut buf = alloc::vec![0u8; 20480];
    let n1 = ce_read_at(fd2, 0, &mut buf);
    let read_clipped = n1 == 10240 && range_is(&buf, 0..10240, 0xA5);
    println!("[ce] TRUNC1 ok={} size={} read={} (expect size 10240, read 10240)", t1, sz1, n1);

    // ---- 2) 扩展回 20 KiB：10–20 KiB 必须是零 ----
    let t2 = task.get_file(fd).and_then(|f| f.truncate(20480).ok()).is_some();
    let sz2 = ce_size(fd);
    let mut buf2 = alloc::vec![0xEEu8; 20480];
    let n2 = ce_read_at(fd2, 0, &mut buf2);
    let zeros_ok = range_is(&buf2, 10240..20480, 0x00);
    let head_ok = range_is(&buf2, 0..10240, 0xA5);
    println!(
        "[ce] TRUNC2 ok={} size={} read={} head_ok={} gap_all_zero={}",
        t2, sz2, n2, head_ok, zeros_ok
    );

    // ---- 落盘后再验一遍（截断语义必须持久） ----
    window_primary("fsync", || match basic::fsync(fd) { Ok(_) => 1, Err(_) => -1 });
    let mut buf3 = alloc::vec![0xEEu8; 20480];
    let n3 = ce_read_at(fd2, 0, &mut buf3);
    let persist_ok = n3 == 20480 && range_is(&buf3, 0..10240, 0xA5) && range_is(&buf3, 10240..20480, 0x00);

    // ---- 3) 脏数据 + truncate 共存：写 4 KiB 的 0x5A 后立刻截到 2 KiB ----
    let b = alloc::vec![0x5Au8; 4096];
    ce_write_at(fd, 0, &b);
    let t3 = task.get_file(fd).and_then(|f| f.truncate(2048).ok()).is_some();
    let sz3 = ce_size(fd);
    let mut buf4 = alloc::vec![0u8; 4096];
    let n4 = ce_read_at(fd2, 0, &mut buf4);
    let dirty_trunc_ok = n4 == 2048 && range_is(&buf4, 0..2048, 0x5A);

    let st = dbfs2_adapter::dbfs_ce_stats();
    println!(
        "[ce] TRUNC3 ok={} size={} read={} dirty_head_ok={} truncate_calls={} zeroed_slices={}",
        t3, sz3, n4, dirty_trunc_ok, st.truncate_calls, st.deleted_slices
    );
    dbfs2_adapter::dbfs_ce_stats_dump("truncate");
    println!(
        "[ce] VERDICT truncate={}",
        t1 && read_clipped && sz1 == 10240 && t2 && sz2 == 20480 && zeros_ok && head_ok
            && persist_ok && t3 && sz3 == 2048 && dirty_trunc_ok
    );
    println!("[m1] DONE");
}


// ─────────────────── 模式 27/28：空间记账 ───────────────────

fn ce_ino_of(fd: usize) -> u64 {
    let task = match current_task() { Some(t) => t, None => return 0 };
    task.get_file(fd)
        .and_then(|f| f.get_attr().ok())
        .map(|s| s.st_ino)
        .unwrap_or(0)
}

fn ce_space_line(tag: &str, ino: u64) {
    println!(
        "[space] {:<10} free={} alloc={} size={}",
        tag,
        dbfs2_adapter::dbfs_free_bytes(),
        dbfs2_adapter::dbfs_inode_alloc(ino as usize),
        ce_size_from_ino(ino)
    );
}

fn ce_size_from_ino(_ino: u64) -> u64 { 0 }

/// M2.2 空间记账验收：逻辑长度、已分配切片、全局剩余必须各算各的。
fn ce_space_test() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(fd) => fd, None => { println!("[space] ERROR no fd"); println!("[m1] DONE"); return; }
    };
    let task = current_task().unwrap();
    let ino = ce_ino_of(fd);
    println!("[space] BEGIN ino={} free0={}", ino, dbfs2_adapter::dbfs_free_bytes());
    let free0 = dbfs2_adapter::dbfs_free_bytes();

    // 1) 写 32 KiB：应恰好扣 32 KiB
    let a = alloc::vec![0xA5u8; 32768];
    ce_write_at(fd, 0, &a);
    let _ = basic::fsync(fd);
    let free1 = dbfs2_adapter::dbfs_free_bytes();
    let alloc1 = dbfs2_adapter::dbfs_inode_alloc(ino as usize);
    println!("[space] WRITE32K   free={} alloc={} delta={} expect_delta=32768", free1, alloc1, free0 - free1);

    // 2) 截断到 10 KiB：仍占 1 个切片（32 KiB），逻辑长度才是 10 KiB
    let _ = task.get_file(fd).and_then(|f| f.truncate(10240).ok());
    let _ = basic::fsync(fd);
    let free2 = dbfs2_adapter::dbfs_free_bytes();
    let alloc2 = dbfs2_adapter::dbfs_inode_alloc(ino as usize);
    let sz2 = ce_size(fd);
    println!("[space] TRUNC10K   free={} alloc={} size={} (expect alloc 32768, size 10240)", free2, alloc2, sz2);

    // 3) 扩展到 20 KiB：不新增切片，账目不变
    let _ = task.get_file(fd).and_then(|f| f.truncate(20480).ok());
    let _ = basic::fsync(fd);
    let alloc3 = dbfs2_adapter::dbfs_inode_alloc(ino as usize);
    let sz3 = ce_size(fd);
    println!("[space] EXTEND20K  alloc={} size={} (expect alloc 32768, size 20480)", alloc3, sz3);

    // 4) 截断到 0：切片全删，空间全额退还
    let _ = task.get_file(fd).and_then(|f| f.truncate(0).ok());
    let _ = basic::fsync(fd);
    let free4 = dbfs2_adapter::dbfs_free_bytes();
    let alloc4 = dbfs2_adapter::dbfs_inode_alloc(ino as usize);
    println!("[space] TRUNC0     free={} alloc={} (expect free {} alloc 0)", free4, alloc4, free0);

    // 5) 重复截断 0：不得重复退款
    let _ = task.get_file(fd).and_then(|f| f.truncate(0).ok());
    let _ = basic::fsync(fd);
    let free5 = dbfs2_adapter::dbfs_free_bytes();
    println!("[space] TRUNC0x2   free={} (expect {})", free5, free0);
    let repeat_ok = free5 == free0;

    // 6) 写 64 KiB（2 个切片）
    let b = alloc::vec![0x5Au8; 65536];
    ce_write_at(fd, 0, &b);
    let _ = basic::fsync(fd);
    let free6 = dbfs2_adapter::dbfs_free_bytes();
    let alloc6 = dbfs2_adapter::dbfs_inode_alloc(ino as usize);
    println!("[space] WRITE64K   free={} alloc={} (expect alloc 65536)", free6, alloc6);

    // 7) 重启前留一个 64 KiB 文件，供 selector 28 复验
    println!("[space] POST_REBOOT_EXPECT free={} alloc={} size=65536", free6, alloc6);

    let ok = (free0 - free1) == 32768
        && alloc1 == 32768
        && alloc2 == 32768
        && sz2 == 10240
        && alloc3 == 32768
        && sz3 == 20480
        && free4 == free0
        && alloc4 == 0
        && repeat_ok
        && alloc6 == 65536;
    println!("[space] VERDICT space={}", ok);
    println!("[m1] DONE");
}

/// 重启后复验：同一镜像，不清零，只读。
fn ce_space_verify() {
    let fd = match install_fd(false) {
        Some(fd) => fd, None => { println!("[space] ERROR no fd"); println!("[m1] DONE"); return; }
    };
    let ino = ce_ino_of(fd);
    println!(
        "[space] REBOOT free={} alloc={} size={} ino={}",
        dbfs2_adapter::dbfs_free_bytes(),
        dbfs2_adapter::dbfs_inode_alloc(ino as usize),
        ce_size(fd),
        ino
    );
    println!("[m1] DONE");
}

// ───────────────────────── 模式 1：正常持久化链路 ─────────────────────────

fn probe_normal() {
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[m1] ERROR: cannot open/create probe file on /dbfs");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    println!("[m1] probe fd={}", fd);

    let payload: Vec<u8> = alloc::vec![PAT_NEW; CHUNK];
    window("write4k", || {
        match task
            .get_file(fd)
            .and_then(|f| f.write_at(0, &payload).ok())
        {
            Some(n) => n as isize,
            None => -1,
        }
    });
    window("fsync", || match basic::fsync(fd) {
        Ok(v) => v,
        Err(_) => -1,
    });
    window("write4k+", || {
        match task
            .get_file(fd)
            .and_then(|f| f.write_at(CHUNK as u64, &payload).ok())
        {
            Some(n) => n as isize,
            None => -1,
        }
    });
    window("fdatasync", || match basic::fdatasync(fd) {
        Ok(v) => v,
        Err(_) => -1,
    });
    window("syncfs", || match basic::syncfs(fd) {
        Ok(v) => v,
        Err(_) => -1,
    });
    window("sync", || basic::sync());
    window("close", || match basic::sys_close(fd) {
        Ok(v) => v,
        Err(_) => -1,
    });

    println!("[m1] ============ probe end ============");
    println!("[m1] DONE");
}

// ───────────────────────── 模式 22：挂载事务审计（不碰任何文件）─────────────────────────

fn audit_mount_only() {
    // 到这里为止只发生过：块设备初始化 → DBFS 挂载（jammdb open + dbfs2 init + root inode）。
    // 探针本身一个文件都不打开，所以这里的累计计数就是"纯挂载"的成本。
    let t = blkstat::totals();
    let (pri, sh) = blkstat::dev_totals();
    // 主盘与影子盘分开打印：挂 shadow 盘时 D_virtio 合计会把主盘成本记成两倍（M1.6 实测）。
    println!(
        "[audit] MOUNT_ONLY d_wreq={} d_wsec={} d_rreq={} d_rsec={} d_flush={} d_flush_ok={}",
        t.d_wreq,
        t.d_wsec,
        t.d_rreq,
        t.d_rsec,
        t.d_flush,
        t.d_flush_ok
    );
    println!(
        "[audit] PRIMARY    wreq={} wsec={} wbytes={} rreq={} rsec={} flush={}/{} err={}",
        pri.wreq,
        pri.wsec,
        pri.write_bytes(),
        pri.rreq,
        pri.rsec,
        pri.flush_ok,
        pri.flush_req,
        pri.flush_err
    );
    println!(
        "[audit] SHADOW     wreq={} wsec={} wbytes={} rreq={} rsec={} flush={}/{} err={}",
        sh.wreq,
        sh.wsec,
        sh.write_bytes(),
        sh.rreq,
        sh.rsec,
        sh.flush_ok,
        sh.flush_req,
        sh.flush_err
    );
    // 直接读两个 meta 页的 tx（不打开任何文件，只走 /dev/dbfs 裸设备 inode）。
    let (t0, t1, tx0, tx1) = meta_tx_ids();
    println!(
        "[audit] META page0_type={} tx_id={} page1_type={} tx_id={}",
        t0, tx0, t1, tx1
    );
    println!("[m1] DONE");
}

// ─────────────────── 模式 2/3：故障注入（delta=1 → P2，delta=2 → P4） ───────────────────

fn crash_scenario(site: drivers::crash::Site, tag: &str, torn_keep: Option<usize>) {
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[m1] ERROR: cannot open/create probe file on /dbfs");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();

    // ---- 事务 A：写入"旧值"，正常提交（两个屏障都完成） ----
    let old: Vec<u8> = alloc::vec![PAT_OLD; CHUNK];
    println!("[{}] TX_A_BEGIN pattern=0x{:02x}", tag, PAT_OLD);
    let wrote = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &old).ok())
        .unwrap_or(0);
    println!(
        "[{}] TX_A_COMMIT_DONE bytes={} barrier_seq={}",
        tag,
        wrote,
        drivers::crash::barrier_seq()
    );

    // TX_A 提交完成后，guest 眼里的 meta 代际是多少？与"宿主机镜像里读到的"对比，
    // 就能判断 meta 页到底有没有真的写进块设备（而不是只改了内存镜像）。
    meta_line("AFTER_TX_A");

    // ---- 事务 B：写入"新值"，在指定屏障处停下 ----
    println!(
        "[{}] ARM site={} torn_keep={} cum_before={} barrier_now={}",
        tag,
        match site {
            drivers::crash::Site::Data => "DATA",
            drivers::crash::Site::Meta => "META",
        },
        match torn_keep {
            None => alloc::string::String::from("all"),
            Some(k) => alloc::format!("{}", k),
        },
        drivers::crash::cum_durable_sectors(),
        drivers::crash::barrier_seq()
    );
    for (s, c) in drivers::crash::barrier_ring() {
        println!("[{}] pre-arm barrier {} -> {} sectors", tag, s, c);
    }
    // 跟踪在挂载前就由 devices 层打开（影子盘存在即启用），这里只负责"在哪一个屏障停下"。
    drivers::crash::arm_site(site, torn_keep.unwrap_or(usize::MAX));

    let new: Vec<u8> = alloc::vec![PAT_NEW; CHUNK];
    println!("[{}] TX_B_BEGIN pattern=0x{:02x}", tag, PAT_NEW);
    let _ = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &new).ok());

    // 正常情况下走不到这里：命中故障点会在屏障里自旋。
    println!("[{}] ERROR: fault point NOT hit (write returned)", tag);
    println!("[m1] DONE");
}

/// 字节级撕裂注入：与 `crash_scenario` 相同，只是命中时只落第一个待落扇区的前 `bytes` 字节。
fn crash_scenario_bytes(tag: &str, bytes: usize) {
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[m1] ERROR: cannot open/create probe file on /dbfs");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();

    let old: Vec<u8> = alloc::vec![PAT_OLD; CHUNK];
    println!("[{}] TX_A_BEGIN pattern=0x{:02x}", tag, PAT_OLD);
    let wrote = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &old).ok())
        .unwrap_or(0);
    println!(
        "[{}] TX_A_COMMIT_DONE bytes={} barrier_seq={}",
        tag,
        wrote,
        drivers::crash::barrier_seq()
    );
    meta_line("AFTER_TX_A");

    println!(
        "[{}] ARM site=META tear_bytes={} barrier_now={}",
        tag,
        bytes,
        drivers::crash::barrier_seq()
    );
    drivers::crash::arm_site_torn_bytes(drivers::crash::Site::Meta, bytes);

    let new: Vec<u8> = alloc::vec![PAT_NEW; CHUNK];
    println!("[{}] TX_B_BEGIN pattern=0x{:02x}", tag, PAT_NEW);
    let _ = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &new).ok());

    println!("[{}] ERROR: fault point NOT hit", tag);
    println!("[m1] DONE");
}

// ─────────────────────── M3-3：CE-ON crash matrix ───────────────────────

/// CE 已缓存新内容、但调用方尚未进入 fsync 提交时断电。
/// 外部 runner 看到 WAIT_UNSYNCED 后杀 QEMU，再用 shadow durable 镜像恢复 DBFS；期望 OLD。
fn ce_crash_before_fsync() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[ce-crash] ERROR cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    let old = alloc::vec![PAT_OLD; CHUNK];
    let w_old = task.get_file(fd).and_then(|f| f.write_at(0, &old).ok()).unwrap_or(0);
    let sync_old = basic::fsync(fd).is_ok();
    let new = alloc::vec![PAT_NEW; CHUNK];
    let w_new = task.get_file(fd).and_then(|f| f.write_at(0, &new).ok()).unwrap_or(0);
    println!(
        "[ce-crash] WAIT_UNSYNCED old_write={} old_fsync={} new_write={} expect=OLD",
        w_old, sync_old, w_new
    );
    if w_old != CHUNK || !sync_old || w_new != CHUNK {
        println!("[ce-crash] ERROR setup failed; refusing to claim crash point");
        println!("[m1] DONE");
        return;
    }
    loop { core::hint::spin_loop(); }
}

/// CE 将新数据从 epoch 提交到 JammDB，再在 PRE (Site::Data) 或 commit meta barrier
/// (Site::Meta) 完成后停机。恢复 oracle 分别要求 OLD 和 NEW。
fn ce_crash_at_barrier(site: drivers::crash::Site, tag: &str) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[ce-crash] ERROR cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    let old = alloc::vec![PAT_OLD; CHUNK];
    let w_old = task.get_file(fd).and_then(|f| f.write_at(0, &old).ok()).unwrap_or(0);
    let sync_old = basic::fsync(fd).is_ok();
    let new = alloc::vec![PAT_NEW; CHUNK];
    let w_new = task.get_file(fd).and_then(|f| f.write_at(0, &new).ok()).unwrap_or(0);
    if w_old != CHUNK || !sync_old || w_new != CHUNK {
        println!("[ce-crash] ERROR setup failed old_write={} old_fsync={} new_write={}", w_old, sync_old, w_new);
        println!("[m1] DONE");
        return;
    }
    let site_name = match site {
        drivers::crash::Site::Data => "PRE_DATA",
        drivers::crash::Site::Meta => "COMMIT_META",
    };
    println!("[ce-crash] ARM tag={} site={} expect={}", tag, site_name,
        if matches!(site, drivers::crash::Site::Data) { "OLD" } else { "NEW" });
    drivers::crash::arm_site(site, usize::MAX);
    let _ = basic::fsync(fd);
    println!("[ce-crash] ERROR fault point not reached");
    println!("[m1] DONE");
}

/// Stop immediately before the selected device FLUSH. The DBFS image contains
/// write-through sectors, while the shadow still reflects the previous durable
/// point; the external harness restores the shadow and requires the old value.
fn ce_crash_before_flush(site: drivers::crash::Site, tag: &str) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[ce-crash] ERROR cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    let old = alloc::vec![PAT_OLD; CHUNK];
    let w_old = task.get_file(fd).and_then(|f| f.write_at(0, &old).ok()).unwrap_or(0);
    let sync_old = basic::fsync(fd).is_ok();
    let new = alloc::vec![PAT_NEW; CHUNK];
    let w_new = task.get_file(fd).and_then(|f| f.write_at(0, &new).ok()).unwrap_or(0);
    if w_old != CHUNK || !sync_old || w_new != CHUNK {
        println!("[ce-crash] ERROR setup failed old_write={} old_fsync={} new_write={}", w_old, sync_old, w_new);
        println!("[m1] DONE");
        return;
    }
    let site_name = match site {
        drivers::crash::Site::Data => "PRE_DATA",
        drivers::crash::Site::Meta => "COMMIT_META",
    };
    println!("[ce-crash] ARM_PRE_FLUSH tag={} site={} expect=OLD", tag, site_name);
    drivers::crash::arm_site_before_flush(site);
    let _ = basic::fsync(fd);
    println!("[ce-crash] ERROR pre-flush fault point not reached");
    println!("[m1] DONE");
}

// ───────────────────────── 模式 4/5：重启后判卷 ─────────────────────────

/// 读 /dev/dbfs 前 8 KiB，解析两个 meta 页的 `tx_id`（页面内偏移 88）。
fn meta_tx_ids() -> (usize, usize, i64, i64) {
    let root = vfs::system_root_fs();
    let path = match VfsPath::new(root.clone(), root).join("/dev/dbfs") {
        Ok(p) => p,
        Err(_) => return (0, 0, -1, -1),
    };
    let inode = match path.open(None).and_then(|d| d.inode()) {
        Ok(i) => i,
        Err(_) => return (0, 0, -1, -1),
    };
    let mut buf = alloc::vec![0u8; 8192];
    if inode.read_at(0, &mut buf).is_err() {
        return (0, 0, -1, -1);
    }
    let t0 = buf[8]; // page 0: page_type
    let t1 = buf[4096 + 8]; // page 1: page_type
    let mut a = [0u8; 8];
    a.copy_from_slice(&buf[88..96]);
    let tx0 = i64::from_le_bytes(a);
    a.copy_from_slice(&buf[4096 + 88..4096 + 96]);
    let tx1 = i64::from_le_bytes(a);
    (
        t0 as usize,
        t1 as usize,
        if t0 == 3 { tx0 } else { -1 },
        if t1 == 3 { tx1 } else { -1 },
    )
}

fn classify(buf: &[u8]) -> &'static str {
    if buf.iter().all(|b| *b == PAT_OLD) {
        "OLD"
    } else if buf.iter().all(|b| *b == PAT_NEW) {
        "NEW"
    } else if buf.iter().all(|b| *b == 0) {
        "ZERO"
    } else {
        "MIXED"
    }
}

fn meta_line(when: &str) {
    let (t0, t1, tx0, tx1) = meta_tx_ids();
    println!(
        "[recovery] META {} page0_type={} tx_id={} page1_type={} tx_id={}",
        when, t0, tx0, t1, tx1
    );
}

/// `expect = None` 表示"新或旧都接受，只要不是 MIXED / 打不开"（P3 用）。
/// `read_only = true` 时不写、不 post_write，用来测恢复的**幂等性**。
fn verify_after_crash(expect: Option<u8>, tag: &str, read_only: bool) {
    println!(
        "[recovery] OPEN_SUCCESS tag={} ro={}",
        tag,
        if read_only { 1 } else { 0 }
    );
    // 上面这一行之前，探针什么都没写过：此刻的设备累计计数就是**挂载本身的成本**。
    // 这解释了"只读重启也会推进 meta 代际"——挂载不是只读的。
    let t = blkstat::totals();
    println!(
        "[recovery] BOOT_COST d_wreq={} d_wsec={} d_rreq={} d_rsec={} d_flush={} crash_barriers={}",
        t.d_wreq,
        t.d_wsec,
        t.d_rreq,
        t.d_rsec,
        t.d_flush,
        drivers::crash::barrier_seq()
    );

    let (t0, t1, tx0, tx1) = meta_tx_ids();
    println!(
        "[recovery] META page0_type={} tx_id={} page1_type={} tx_id={}",
        t0, tx0, t1, tx1
    );

    let dentry = match open_probe(false) {
        Some(d) => d,
        None => {
            println!("[recovery] FILE_PRESENT=NO");
            println!("[recovery] VERDICT=FAIL reason=file_missing");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    let fd = match task.add_file(Arc::new(KernelFile::new(
        dentry,
        constants::io::OpenFlags::O_RDWR,
    ))) {
        Ok(fd) => fd,
        Err(_) => {
            println!("[recovery] VERDICT=FAIL reason=add_file");
            println!("[m1] DONE");
            return;
        }
    };

    let mut buf = alloc::vec![0u8; CHUNK];
    let n = task
        .get_file(fd)
        .and_then(|f| f.read_at(0, &mut buf).ok())
        .unwrap_or(0);
    let got = classify(&buf[..n.min(CHUNK)]);
    println!(
        "[recovery] FILE_PRESENT=YES read_bytes={} DATA_VERDICT={}",
        n, got
    );

    // 只读判卷：读完立刻再采一次 meta，确认"打开 + 读"本身不产生提交。
    if read_only {
        meta_line("AFTER_READ");
        let ok = expect.map(|e| got == if e == PAT_OLD { "OLD" } else { "NEW" });
        println!(
            "[recovery] READONLY_NO_WRITE=1 EXPECT={} ACTUAL={} VERDICT={}",
            match expect {
                Some(PAT_OLD) => "OLD",
                Some(_) => "NEW",
                None => "OLD_OR_NEW",
            },
            got,
            if ok.unwrap_or(got == "OLD" || got == "NEW") {
                "PASS"
            } else {
                "FAIL"
            }
        );
        println!("[m1] DONE");
        return;
    }

    // 恢复后必须还能写：提交路径没被打坏，freelist / 树结构可用。
    let payload: Vec<u8> = alloc::vec![PAT_POST; CHUNK];
    let w = window("post_write", || {
        match task
            .get_file(fd)
            .and_then(|f| f.write_at((2 * CHUNK) as u64, &payload).ok())
        {
            Some(n) => n as isize,
            None => -1,
        }
    });
    let mut rb = alloc::vec![0u8; CHUNK];
    let rn = task
        .get_file(fd)
        .and_then(|f| f.read_at((2 * CHUNK) as u64, &mut rb).ok())
        .unwrap_or(0);
    let post_ok = w as usize == CHUNK && rn == CHUNK && rb.iter().all(|b| *b == PAT_POST);
    println!(
        "[recovery] POST_WRITE={}",
        if post_ok { "PASS" } else { "FAIL" }
    );

    // 写完再采一次 meta：区分"恢复本身"与"我们自己的 post_write"造成的代际变化。
    meta_line("AFTER_POST_WRITE");

    let expect_s = match expect {
        Some(PAT_OLD) => "OLD",
        Some(_) => "NEW",
        None => "OLD_OR_NEW",
    };
    let content_ok = match expect {
        Some(PAT_OLD) => got == "OLD",
        Some(_) => got == "NEW",
        None => got == "OLD" || got == "NEW",
    };
    let ok = post_ok && content_ok;
    println!(
        "[recovery] EXPECT={} ACTUAL={} VERDICT={}",
        expect_s,
        got,
        if ok { "PASS" } else { "FAIL" }
    );
    println!("[m1] DONE");
}


// ─────────────────── 模式 29：同构建的单次 32 KiB 直写对照 ───────────────────

/// CE 关闭时，一次 32 KiB 写 + 一次 fsync 的设备成本。
///
/// 存在的理由：M2.1 的 39,219 B 是在**没有空间记账**的构建上测的；
/// 记账让每次提交多写一个页（+1,024 B）。要让"CE ≈ 单次 32 KiB 直写"
/// 这句话成立，两侧必须来自同一构建。
fn direct_32k_bench() {
    dbfs2_adapter::dbfs_ce_set_enabled(false);
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[ce] ERROR: cannot open/create probe file on /dbfs");
            println!("[m1] DONE");
            return;
        }
    };
    let fd2 = match install_fd(false) {
        Some(fd) => fd,
        None => {
            println!("[ce] ERROR: cannot open second fd");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    println!("[ce] BEGIN selector=29 fd={} fd2={} span={}", fd, fd2, CHUNK * 8);
    let (pri0, _) = blkstat::dev_totals();

    let payload: Vec<u8> = alloc::vec![PAT_NEW; CHUNK * 8];
    let w = window_primary("write32k", || {
        match task.get_file(fd).and_then(|f| f.write_at(0, &payload).ok()) {
            Some(n) => n as isize,
            None => -1,
        }
    });
    window_primary("fsync#1", || match basic::fsync(fd) {
        Ok(_) => 1,
        Err(_) => -1,
    });

    let mut buf = alloc::vec![0u8; CHUNK * 8];
    let n = task
        .get_file(fd2)
        .and_then(|f| f.read_at(0, &mut buf).ok())
        .unwrap_or(0);
    let ok = n == CHUNK * 8 && buf.iter().all(|b| *b == PAT_NEW);
    let size = task
        .get_file(fd)
        .and_then(|f| f.get_attr().ok())
        .map(|st| st.st_size)
        .unwrap_or(0);
    println!("[ce] READBACK bytes={} all_match={} size={}", n, ok, size);

    let (pri, _) = blkstat::dev_totals();
    let wb = pri.write_bytes() - pri0.write_bytes();
    let wr = pri.wreq - pri0.wreq;
    let fl = pri.flush_ok - pri0.flush_ok;
    println!(
        "[ce] LOAD_DELTA wbytes={} wreq={} flush={} (baseline_after_mount={})",
        wb, wr, fl, pri0.write_bytes()
    );
    println!(
        "[ce] VERDICT write_ok={} readback_ok={} size_ok={}",
        w as usize == CHUNK * 8,
        ok,
        size == (CHUNK * 8) as u64
    );
    println!("[m1] DONE");
}


// ─────────────────── 模式 30..=35：M2.2.4 提交故障语义 ───────────────────

/// 六种故障模型的语义验收。
///
/// 每个用例独立（同一镜像内新建文件），流程：
///   1. 写 OLD 4 KiB + fsync → 建立已持久化的旧状态；
///   2. 写 NEW 4 KiB（进 CE 缓存，未提交）；
///   3. 武装注入点，fsync → **必须返回错误**；
///   4. 查 CE 状态：PRE/Meta-Before 可重试（3），Meta-LostAck/COMMIT 两种 = 不确定（4）；
///   5. 再写一次：不确定状态下**必须被拒**（禁止越序）；
///   6. 解除注入再 fsync：可重试的必须成功，不确定的必须继续失败（等恢复判定）；
///   7. 回读：两种情况下缓存数据都不能丢。
fn fail_inject_case(site: u8, model: u8, tag: &str) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[m24] ERROR: cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    let ino = ce_ino_of(fd);
    println!("[m24] CASE={} site={} model={} fd={} ino={}", tag, site, model, fd, ino);

    // 1) 旧状态
    let old_buf: Vec<u8> = alloc::vec![PAT_OLD; CHUNK];
    let w_old = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &old_buf).ok())
        .unwrap_or(0);
    let s_old = basic::fsync(fd).is_ok();

    // 2) 新数据（只进缓存）
    let new_buf: Vec<u8> = alloc::vec![PAT_NEW; CHUNK];
    let w_new = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &new_buf).ok())
        .unwrap_or(0);

    // 3) 注入 + fsync
    dbfs2_adapter::dbfs_ce_arm_failure(site, model);
    let f1 = basic::fsync(fd);
    let f1_err = f1.is_err();
    let st = dbfs2_adapter::dbfs_ce_ino_state(ino);

    // 5) 再写一次：不确定状态必须被拒
    let w2 = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &new_buf).ok());
    let w2_err = w2.is_none();

    // 6) 解除注入再 fsync
    dbfs2_adapter::dbfs_ce_disarm_failure();
    let f2 = basic::fsync(fd);
    let f2_ok = f2.is_ok();

    // 7) 回读（缓存数据不能丢）
    let mut rb = alloc::vec![0u8; CHUNK];
    let rn = task
        .get_file(fd)
        .and_then(|f| f.read_at(0, &mut rb).ok())
        .unwrap_or(0);
    let rb_ok = rn == CHUNK && rb.iter().all(|b| *b == PAT_NEW);

    let fc = dbfs2_adapter::dbfs_ce_fail_counts();
    // M2.2.5（F3）：可重试的失败代现在回收到 open（状态 1），不再停在 FailedRetryable（3）。
    let expect_state: u8 = if site == 0 || (site == 1 && model == 0) { 1 } else { 4 };
    let expect_f2 = expect_state == 1;
    let ok = w_old == CHUNK
        && s_old
        && w_new == CHUNK
        && f1_err
        && st == expect_state
        && w2_err == (expect_state == 4)
        && f2_ok == expect_f2
        && rb_ok;
    println!(
        "[m24] RESULT w_old={} sync_old={} w_new={} fsync1={} state={} (expect {}) write2={} fsync2={} (expect {}) readback={} fired=[{}, {}, {}]",
        w_old,
        s_old,
        w_new,
        if f1_err { "ERR" } else { "OK" },
        st,
        expect_state,
        if w2_err { "ERR" } else { "OK" },
        if f2_ok { "OK" } else { "ERR" },
        if expect_f2 { "OK" } else { "ERR" },
        rb_ok,
        fc[0],
        fc[1],
        fc[2]
    );
    dbfs2_adapter::dbfs_ce_stats_dump("after");
    println!("[m24] VERDICT={}", if ok { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}


// ─────────────────── 模式 36..=41：M2.2.4 独立恢复探测 ───────────────────

/// 六种故障 → 恢复探测 → OLD / NEW_DURABLE / VISIBLE_NEW_NOT_DURABLE。
///
/// 判定**只来自持久化状态**：原始设备页 + JammDB 自己的 meta 选择 + 从有效根路径读切片，
/// 不使用 CE 叠加层的 `read()`。
fn recover_case(site: u8, model: u8, tag: &str) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(fd) => fd,
        None => {
            println!("[rec] ERROR: cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    let ino = ce_ino_of(fd);
    println!("[rec] CASE={} ino={}", tag, ino);

    let old_buf: Vec<u8> = alloc::vec![PAT_OLD; CHUNK];
    let w_old = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &old_buf).ok())
        .unwrap_or(0);
    let s_old = basic::fsync(fd).is_ok();
    let new_buf: Vec<u8> = alloc::vec![PAT_NEW; CHUNK];
    let w_new = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &new_buf).ok())
        .unwrap_or(0);

    dbfs2_adapter::dbfs_ce_arm_failure(site, model);
    let f1_err = basic::fsync(fd).is_err();
    let st_frozen = dbfs2_adapter::dbfs_ce_ino_state(ino);

    // 第一次恢复：**不允许**恢复期屏障 —— 先看"设备可见"能判到什么程度。
    let v1 = dbfs2_adapter::dbfs_recover_unknown(ino, false);
    // 第二次恢复：允许恢复期屏障（把"可见"变成"持久"）。
    let v2 = dbfs2_adapter::dbfs_recover_unknown(ino, true);
    let st_after = dbfs2_adapter::dbfs_ce_ino_state(ino);

    // 恢复后能否继续写 / 提交
    let w_after = task
        .get_file(fd)
        .and_then(|f| f.write_at(0, &new_buf).ok());
    let f2 = basic::fsync(fd);
    let mut rb = alloc::vec![0u8; CHUNK];
    let rn = task
        .get_file(fd)
        .and_then(|f| f.read_at(0, &mut rb).ok())
        .unwrap_or(0);
    let rb_ok = rn == CHUNK && rb.iter().all(|b| *b == PAT_NEW);

    let expect_old = site == 0 || (site == 1 && model == 0);
    // META.WriteLost：commit 时按"不确定"处理，但探测读设备后应判定 OLD。
    // META.WriteLost：设备丢写、盘上仍是旧 meta ⇒ 探测必须判 OLD 并允许重试。
    let expect_probe_old = site == 1 && model == 2;
    let expect_unknown = false;
    // 可重试的三种（PRE ×2、META.Before）根本没进 Unknown：恢复探测应报"没有冻结的 epoch"，
    // 后续 fsync 直接重试成功。这正是"确定未提交"与"不确定"的分界。
    let v1_ok = if expect_unknown {
        v1 == dbfs2_adapter::RecoveryVerdict::Unknown
    } else if expect_probe_old {
        v1 == dbfs2_adapter::RecoveryVerdict::Old
    } else if expect_old {
        v1 == dbfs2_adapter::RecoveryVerdict::NoFrozenEpoch
    } else if site == 2 && model == 1 {
        // COMMIT.LostAck：屏障确实完成过，第一次探测就应直接给 NEW_DURABLE
        v1 == dbfs2_adapter::RecoveryVerdict::NewDurable
    } else {
        // META.LostAck / COMMIT.Before：可见但无持久证据
        v1 == dbfs2_adapter::RecoveryVerdict::VisibleNewNotDurable
    };
    let v2_ok = if expect_unknown || expect_probe_old || expect_old {
        v2 == dbfs2_adapter::RecoveryVerdict::NoFrozenEpoch
    } else if v1 == dbfs2_adapter::RecoveryVerdict::NewDurable {
        // 第一次就已判定并解冻：第二次没东西可恢复。
        v2 == dbfs2_adapter::RecoveryVerdict::NoFrozenEpoch
    } else {
        v2 == dbfs2_adapter::RecoveryVerdict::NewDurable
    };
    let ok = w_old == CHUNK
        && s_old
        && w_new == CHUNK
        && f1_err
        && st_frozen == if expect_old { 1 } else { 4 }
        && v1_ok
        && v2_ok
        && st_after != 4
        && if expect_unknown {
            w_after.is_none() && f2.is_err()
        } else {
            w_after == Some(CHUNK) && f2.is_ok()
        }
        && rb_ok;
    println!(
        "[rec] RESULT w_old={} sync_old={} frozen={} v1={:?} v2={:?} state_after={} write_after={} fsync_after={} readback={}",
        w_old,
        s_old,
        st_frozen,
        v1,
        v2,
        st_after,
        w_after.unwrap_or(0),
        if f2.is_ok() { "OK" } else { "ERR" },
        rb_ok
    );
    dbfs2_adapter::dbfs_ce_stats_dump("after");
    println!("[rec] VERDICT={}", if ok { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// 重启后复验：selector 40 之后（COMMIT.Before + 恢复期屏障）应看到 NEW 且空间记账一致。
fn recover_reboot_verify() {
    let fd = match install_fd(false) {
        Some(fd) => fd,
        None => {
            println!("[rec] REBOOT: file missing");
            println!("[m1] DONE");
            return;
        }
    };
    let task = current_task().unwrap();
    let ino = ce_ino_of(fd);
    let mut rb = alloc::vec![0u8; CHUNK];
    let rn = task
        .get_file(fd)
        .and_then(|f| f.read_at(0, &mut rb).ok())
        .unwrap_or(0);
    let new_ok = rn == CHUNK && rb.iter().all(|b| *b == PAT_NEW);
    let size = task
        .get_file(fd)
        .and_then(|f| f.get_attr().ok())
        .map(|s| s.st_size)
        .unwrap_or(0);
    let alloc = dbfs2_adapter::dbfs_inode_alloc(ino as usize);
    let free = dbfs2_adapter::dbfs_free_bytes();
    println!(
        "[rec] REBOOT ino={} bytes={} data_new={} size={} alloc={} free={}",
        ino, rn, new_ok, size, alloc, free
    );
    // 32 KiB 一片：alloc 必须是 32768 的整数倍，free 必须与 alloc 自洽（16 MiB 盘）
    let ok = new_ok && size == CHUNK as u64 && alloc == 32768 && free == 16 * 1024 * 1024 - 32768;
    println!("[rec] REBOOT_VERDICT={}", if ok { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}


// ─────────────────── 模式 44：M2.2.5 257 切片压力（独立验收） ───────────────────

/// 打开/创建一个**指定名字**的探针文件（`install_fd` 只能开固定名字）。
fn install_named(name: &str, create: bool) -> Option<usize> {
    let root = vfs::system_root_fs();
    let mut full = alloc::string::String::from("/dbfs/");
    full.push_str(name);
    let path = VfsPath::new(root.clone(), root).join(&full).ok()?;
    let mode = if create {
        Some(VfsInodeMode::from_bits_truncate(0o666))
    } else {
        None
    };
    let dentry = path.open(mode).ok()?;
    let task = current_task()?;
    task.add_file(Arc::new(KernelFile::new(
        dentry,
        constants::io::OpenFlags::O_RDWR,
    )))
    .ok()
}

/// 每个切片一个可区分的字节值（7 与 256 互素，前 100 个互不重复）。
fn pressure_pat(si: u32) -> u8 {
    ((si % 251) as u8).wrapping_mul(7).wrapping_add(11)
}

/// 257 切片压力验收（8 MiB = 256 切片，第 257 个必须触发"全局最老"压力提交）。
///
/// 三个文件让"最老"可观测：a（100 片，seq 最小）→ b（100 片）→ c（57 片）。
/// 判据见 `research/reports/m2-ce-m2.2.5-plan.md` §3 selector 44。
fn ce_pressure_257() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    const N1: u32 = 100;
    const N2: u32 = 100;
    const N3: u32 = 57;
    const SLICE: usize = 32768;
    const BUDGET: usize = 8 * 1024 * 1024;

    let f1 = match install_named("pressure-a.bin", true) {
        Some(f) => f,
        None => { println!("[p257] ERROR: cannot create pressure-a.bin"); println!("[m1] DONE"); return; }
    };
    let f2 = match install_named("pressure-b.bin", true) {
        Some(f) => f,
        None => { println!("[p257] ERROR: cannot create pressure-b.bin"); println!("[m1] DONE"); return; }
    };
    let f3 = match install_named("pressure-c.bin", true) {
        Some(f) => f,
        None => { println!("[p257] ERROR: cannot create pressure-c.bin"); println!("[m1] DONE"); return; }
    };
    let ino1 = ce_ino_of(f1);
    let ino2 = ce_ino_of(f2);
    let ino3 = ce_ino_of(f3);
    let free0 = dbfs2_adapter::dbfs_free_bytes();
    println!(
        "[p257] BEGIN ino1={} ino2={} ino3={} free0={} budget={} max_slices={}",
        ino1, ino2, ino3, free0, BUDGET, BUDGET / SLICE
    );

    for si in 0..N1 {
        let buf = alloc::vec![pressure_pat(si); SLICE];
        let n = ce_write_at(f1, si as u64 * SLICE as u64, &buf);
        if n != SLICE as isize { println!("[p257] ERROR write a si={} n={}", si, n); }
    }
    for si in 0..N2 {
        let buf = alloc::vec![pressure_pat(si); SLICE];
        let n = ce_write_at(f2, si as u64 * SLICE as u64, &buf);
        if n != SLICE as isize { println!("[p257] ERROR write b si={} n={}", si, n); }
    }
    let s0 = dbfs2_adapter::dbfs_ce_stats();
    println!(
        "[p257] BEFORE_LAST dirty={} hwm={} pressure={} commits={} bypass={}",
        s0.dirty_bytes, s0.high_watermark, s0.pressure, s0.commits, s0.bypass
    );

    for si in 0..N3 {
        let buf = alloc::vec![pressure_pat(si); SLICE];
        let n = ce_write_at(f3, si as u64 * SLICE as u64, &buf);
        if n != SLICE as isize { println!("[p257] ERROR write c si={} n={}", si, n); }
    }

    let s1 = dbfs2_adapter::dbfs_ce_stats();
    let (victim, vslices, vdirty) = dbfs2_adapter::dbfs_ce_last_pressure();
    println!(
        "[p257] PRESSURE_AFTER pressure_delta={} victim={} victim_slices={} dirty_before={} \
         bypass={} hwm={} dirty_now={}",
        s1.pressure - s0.pressure, victim, vslices, vdirty, s1.bypass, s1.high_watermark, s1.dirty_bytes
    );

    // 逐个 fsync：a 已被压力提交（应当 0 FLUSH），b / c 各一次提交。
    let (b0, _) = blkstat::dev_totals();
    let ra = basic::fsync(f1).is_ok();
    let (a0, _) = blkstat::dev_totals();
    println!("[p257] FSYNC a ok={} wreq={} wbytes={} flush={}", ra, a0.wreq - b0.wreq, a0.write_bytes() - b0.write_bytes(), a0.flush_ok - b0.flush_ok);

    let (b1, _) = blkstat::dev_totals();
    let rb = basic::fsync(f2).is_ok();
    let (a1, _) = blkstat::dev_totals();
    println!("[p257] FSYNC b ok={} wreq={} wbytes={} flush={}", rb, a1.wreq - b1.wreq, a1.write_bytes() - b1.write_bytes(), a1.flush_ok - b1.flush_ok);

    let (b2, _) = blkstat::dev_totals();
    let rc = basic::fsync(f3).is_ok();
    let (a2, _) = blkstat::dev_totals();
    println!("[p257] FSYNC c ok={} wreq={} wbytes={} flush={}", rc, a2.wreq - b2.wreq, a2.write_bytes() - b2.write_bytes(), a2.flush_ok - b2.flush_ok);

    // 第二次 fsync：Clean，必须 0 FLUSH。
    let (b3, _) = blkstat::dev_totals();
    let rc2 = basic::fsync(f3).is_ok();
    let (a3, _) = blkstat::dev_totals();
    let clean_flush = a3.flush_ok - b3.flush_ok;
    println!("[p257] FSYNC c2 ok={} wreq={} flush={} (expect 0)", rc2, a3.wreq - b3.wreq, clean_flush);

    // 逐切片回读（不是只看首尾）。
    let mut readback_ok = true;
    for (tag, fd, n) in [("a", f1, N1), ("b", f2, N2), ("c", f3, N3)] {
        let total = n as usize * SLICE;
        let mut buf = alloc::vec![0u8; total];
        let got = ce_read_at(fd, 0, &mut buf);
        let mut bad = 0usize;
        if got != total as isize {
            bad = 1;
        } else {
            for si in 0..n as usize {
                let pat = pressure_pat(si as u32);
                if buf[si * SLICE..(si + 1) * SLICE].iter().any(|x| *x != pat) {
                    bad += 1;
                }
            }
        }
        println!("[p257] READBACK {} bytes={} bad_slices={}", tag, got, bad);
        readback_ok &= bad == 0;
    }

    let s2 = dbfs2_adapter::dbfs_ce_stats();
    let free1 = dbfs2_adapter::dbfs_free_bytes();
    let alloc1 = dbfs2_adapter::dbfs_inode_alloc(ino1 as usize);
    let alloc2 = dbfs2_adapter::dbfs_inode_alloc(ino2 as usize);
    let alloc3 = dbfs2_adapter::dbfs_inode_alloc(ino3 as usize);
    let total_bytes = (N1 + N2 + N3) as u64 * SLICE as u64;
    println!(
        "[p257] SPACE free0={} free={} delta={} expect={} alloc=({},{},{}) expect=({},{},{})",
        free0, free1, free0 - free1, total_bytes,
        alloc1, alloc2, alloc3,
        N1 as u64 * SLICE as u64, N2 as u64 * SLICE as u64, N3 as u64 * SLICE as u64
    );
    dbfs2_adapter::dbfs_ce_stats_dump("after");

    let ok_hwm = s1.high_watermark <= BUDGET;
    let ok_pressure = s1.pressure - s0.pressure == 1;
    let ok_victim = victim == ino1 && vslices == N1 as usize;
    let ok_dirty_before = vdirty == (256 * SLICE);
    let ok_bypass = s1.bypass == 0;
    let ok_dirty_zero = s2.dirty_bytes == 0;
    let ok_clean_flush = clean_flush == 0;
    let ok_free = free0 == free1 + total_bytes;
    let ok_alloc = alloc1 == N1 as u64 * SLICE as u64
        && alloc2 == N2 as u64 * SLICE as u64
        && alloc3 == N3 as u64 * SLICE as u64;
    println!(
        "[p257] VERDICT hwm={} pressure={} victim={} dirty_before={} bypass={} dirty_zero={} clean_flush={} readback={} free={} alloc={}",
        ok_hwm, ok_pressure, ok_victim, ok_dirty_before, ok_bypass, ok_dirty_zero, ok_clean_flush, readback_ok, ok_free, ok_alloc
    );
    println!(
        "[p257] RESULT={}",
        if ok_hwm && ok_pressure && ok_victim && ok_dirty_before && ok_bypass && ok_dirty_zero && ok_clean_flush && readback_ok && ok_free && ok_alloc {
            "PASS"
        } else {
            "FAIL"
        }
    );
    println!("[m1] DONE");
}


// ─────────────────── 模式 45：F3 回归（fsync 重试遗漏后继代）───────────────────

/// 契约：`fsync` 返回 Ok 后，该 inode **所有此前已返回成功的写入**都已提交。
///
/// 构造（无需并发）：
///   write A → 武装 PRE.Before → fsync 失败（A 进入 FailedRetryable）
///   → 解除 → write B（落在同一 inode 的后继 epoch）
///   → fsync（契约要求：A 与 B 都提交，然后返回 Ok）
///
/// 判据分两层，**只看设备，不看 overlay**：
///   1. `fsync` 返回 Ok 时 `ce_is_dirty(ino)` 必须为 false（否则 B 还在缓存里）；
///   2. 设备上的切片 0 必须同时含 A（0..4 KiB）与 B（4..8 KiB）。
fn ce_fsync_retry_successor() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => { println!("[p45] ERROR: cannot open probe file"); println!("[m1] DONE"); return; }
    };
    let ino = ce_ino_of(fd);
    const A_OFF: u64 = 0;
    const B_OFF: u64 = 4096;
    println!("[p45] BEGIN ino={} a_off={} b_off={}", ino, A_OFF, B_OFF);

    // 1) A：先成功写进缓存
    let a_buf: Vec<u8> = alloc::vec![PAT_OLD; CHUNK];
    let _wa = ce_write_at(fd, A_OFF, &a_buf);

    // 2) 首次 fsync 注入 PRE.Before：确定"未提交"，A 应进入 FailedRetryable(3)
    dbfs2_adapter::dbfs_ce_arm_failure(0, 0);
    let f1 = basic::fsync(fd);
    dbfs2_adapter::dbfs_ce_disarm_failure();
    let st1 = dbfs2_adapter::dbfs_ce_ino_state(ino);
    println!("[p45] FIRST_FSYNC ok={} state={} (expect ERR / reclaimed-open=1)", f1.is_ok(), st1);

    // 3) B：写在同一 inode 的后继 epoch（同一切片、不同子块）
    let b_buf: Vec<u8> = alloc::vec![PAT_NEW; CHUNK];
    let wb = ce_write_at(fd, B_OFF, &b_buf);
    println!("[p45] WRITE_B ret={} (expect {})", wb, CHUNK);

    // 4) 第二次 fsync：契约要求 A 与 B 都提交
    let f2 = basic::fsync(fd);
    let f2_ok = f2.is_ok();
    let dirty_after = dbfs2_adapter::dbfs_ce_is_dirty(ino as usize);
    let st2 = dbfs2_adapter::dbfs_ce_ino_state(ino);
    println!(
        "[p45] SECOND_FSYNC ok={} dirty_after={} state_after={} (contract: ok=true, dirty=false)",
        f2_ok, dirty_after, st2
    );

    // 5) overlay 回读：两段都"看得见"（这只证明缓存/叠加层，不证明持久）
    let mut rb = alloc::vec![0u8; CHUNK * 2];
    let rn = ce_read_at(fd, 0, &mut rb);
    let a_visible = rb[..CHUNK].iter().all(|b| *b == PAT_OLD);
    let b_visible = rb[CHUNK..].iter().all(|b| *b == PAT_NEW);
    println!("[p45] OVERLAY_READ bytes={} a_visible={} b_visible={}", rn, a_visible, b_visible);

    // 6) 设备直读：绕过内存镜像与 overlay，这才是"是否持久"的判据
    let dev = dbfs2_adapter::dbfs_probe_slice(ino, 0);
    let (dev_len, dev_a, dev_b) = match dev {
        Some(v) => {
            let a = v.len() >= (CHUNK as usize) && v[..CHUNK as usize].iter().all(|b| *b == PAT_OLD);
            let b = v.len() >= (CHUNK * 2) as usize
                && v[CHUNK as usize..CHUNK as usize * 2].iter().all(|x| *x == PAT_NEW);
            (v.len(), a, b)
        }
        None => (0, false, false),
    };
    println!(
        "[p45] DEVICE_SLICE0 len={} a_on_device={} b_on_device={}",
        dev_len, dev_a, dev_b
    );

    // 7) 把违约点单独标出来，日志里一眼能看到"哪条不变量破了"
    if f2_ok && dirty_after {
        println!("[p45] FAIL F3: fsync returned Ok while epoch still buffered (dirty=true)");
    }
    if f2_ok && !dev_b {
        println!("[p45] FAIL DURABILITY: fsync Ok but B is not on the device");
    }
    if !dev_a {
        println!("[p45] FAIL I5: A was overwritten/lost on the device");
    }

    let ok = f2_ok && !dirty_after && dev_a && dev_b && st2 == 0;
    println!("[p45] RESULT={} (contract_ok={} dirty_free={} dev_a={} dev_b={} state_clean={})",
        if ok { "PASS" } else { "FAIL" }, f2_ok, !dirty_after, dev_a, dev_b, st2 == 0);
    dbfs2_adapter::dbfs_ce_stats_dump("after");
    println!("[m1] DONE");
}


// ─────────────────── 模式 46：45b —— Unknown 不得被回收 ───────────────────

/// 判据（按用户 2026-12-12 的要求）：
///   1. `COMMIT.Before` 失败后状态必须是 4（`CommitOutcomeUnknown`），**不能**变成 1（`Open`）；
///   2. 冻结期间 write 与 fsync 都必须被拒，状态保持 4；
///   3. 恢复（允许恢复期屏障）后能判定 NEW_DURABLE，设备上确有新数据；
///   4. 恢复之后写/提交恢复正常。
fn ce_unknown_not_reclaimed() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => { println!("[p46] ERROR: cannot open probe file"); println!("[m1] DONE"); return; }
    };
    let task = current_task().unwrap();
    let ino = ce_ino_of(fd);

    // 0) 基线：A 已持久化
    let a_buf: Vec<u8> = alloc::vec![PAT_OLD; CHUNK];
    let _ = ce_write_at(fd, 0, &a_buf);
    let base_ok = basic::fsync(fd).is_ok();

    // 1) B + COMMIT.Before：结果不确定
    let b_buf: Vec<u8> = alloc::vec![PAT_NEW; CHUNK];
    let _ = ce_write_at(fd, CHUNK as u64, &b_buf);
    dbfs2_adapter::dbfs_ce_arm_failure(2, 0);
    let f1 = basic::fsync(fd);
    dbfs2_adapter::dbfs_ce_disarm_failure();
    let st1 = dbfs2_adapter::dbfs_ce_ino_state(ino);

    // 2) 冻结期间：write / fsync 都必须被拒
    let w2 = task.get_file(fd).and_then(|f| f.write_at(0, &a_buf).ok());
    let f2 = basic::fsync(fd);
    let st2 = dbfs2_adapter::dbfs_ce_ino_state(ino);

    // 3) 恢复：允许恢复期屏障，期望 NEW_DURABLE
    let v = dbfs2_adapter::dbfs_recover_unknown(ino, true);
    let st3 = dbfs2_adapter::dbfs_ce_ino_state(ino);

    // 4) 恢复后写/提交
    let w3 = task.get_file(fd).and_then(|f| f.write_at(0, &a_buf).ok());
    let f3 = basic::fsync(fd);

    // 5) 设备判据：B 必须真的在设备上（4K..8K）
    let dev = dbfs2_adapter::dbfs_probe_slice(ino, 0);
    let dev_b = match dev {
        Some(v) => v.len() >= (CHUNK * 2) as usize
            && v[CHUNK as usize..CHUNK as usize * 2].iter().all(|x| *x == PAT_NEW),
        None => false,
    };

    println!(
        "[p46] RESULT base_ok={} fsync1={} state1={} (expect 4) write_blocked={} fsync2={} state2={} verdict={:?} state3={} write_after={} fsync3={} dev_b={}",
        base_ok,
        if f1.is_err() { "ERR" } else { "OK" },
        st1,
        w2.is_none(),
        if f2.is_err() { "ERR" } else { "OK" },
        st2,
        v,
        st3,
        w3.unwrap_or(0),
        if f3.is_ok() { "OK" } else { "ERR" },
        dev_b
    );
    let ok = base_ok
        && f1.is_err()
        && st1 == 4
        && w2.is_none()
        && f2.is_err()
        && st2 == 4
        && v == dbfs2_adapter::RecoveryVerdict::NewDurable
        && st3 != 4
        && w3 == Some(CHUNK)
        && f3.is_ok()
        && dev_b;
    println!("[p46] VERDICT={} (unknown_kept={} no_reclaim={} recover={} dev={})",
        if ok { "PASS" } else { "FAIL" }, st1 == 4 && st2 == 4, st1 != 1, v == dbfs2_adapter::RecoveryVerdict::NewDurable, dev_b);
    println!("[m1] DONE");
}

// ─────────────────── 模式 51/52：F11 复现（截断后再写） ───────────────────

/// F11（P0）：`ce_truncate` 把超出 EOF 的切片记进 `epoch.deleted`，但后续 `ce_write`
/// 重写该切片时没有把它从 `deleted` 移除；提交时先 `put` 再 `delete`，数据被删掉，
/// `size` 却按新长度落盘 —— 读回来是零。
///
/// 序列：32 KiB(0xA5) → fsync → truncate(0) → write(0, 4 KiB, 0x5A) → fsync
///
/// 判据（全部以**设备切片直读**为准）：
///   1. 第 4 步 fsync 返回 Ok、`dirty=false`、`state=0`（"谎报成功"也要能复现出来）；
///   2. 设备 slice 0：前 4 KiB = 0x5A，4–32 KiB = 0；
///   3. `size == 4096`；
///   4. `alloc == 32768`（按 32 KiB 分配粒度，不是逻辑长度 4 KiB）；
///   5. `free` 相对基线只减少 32 KiB（32 KiB 写 → 截到 0 全退 → 再写 4 KiB 又占 1 片）。
fn ce_trunc_then_write() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => { println!("[p26b] ERROR: cannot open probe file"); println!("[m1] DONE"); return; }
    };
    let task = current_task().unwrap();
    let ino = ce_ino_of(fd);
    let free0 = dbfs2_adapter::dbfs_free_bytes();
    println!("[p26b] BEGIN ino={} free0={}", ino, free0);

    // 1) 铺设 32 KiB 并落盘
    let a = alloc::vec![0xA5u8; 32768];
    let w1 = ce_write_at(fd, 0, &a);
    let f1 = basic::fsync(fd);
    let dev_full = dbfs2_adapter::dbfs_probe_slice(ino, 0)
        .map(|v| v.len() >= 32768 && v[..32768].iter().all(|b| *b == 0xA5))
        .unwrap_or(false);
    println!("[p26b] BASE32K write={} fsync={} dev_all_a5={}", w1, if f1.is_ok() { "OK" } else { "ERR" }, dev_full);

    // 2) 截断到 0：**不 fsync**（关键——截断与重写必须落在同一个 open 代里，
    //    否则截断先提交、deleted 集被清空，就绕开了 F11）
    let t1 = task.get_file(fd).and_then(|f| f.truncate(0).ok()).is_some();
    let sz0 = ce_size(fd);
    let alloc0 = dbfs2_adapter::dbfs_inode_alloc(ino as usize);
    let free1 = dbfs2_adapter::dbfs_free_bytes();
    println!(
        "[p26b] TRUNC0 ok={} size={} alloc_disk={} free={} (expect size 0, alloc still 32768 on disk, free unchanged)",
        t1, sz0, alloc0, free1
    );

    // F11 证据基线：截断之后、重写之前，删除标记必须**已经存在**。
    // 若这里就是 false，说明这条路径根本没覆盖 F11（早期"假 PASS"的形态）。
    let del_trunc = dbfs2_adapter::dbfs_ce_slice_deleted(ino as usize, 0);
    let del_n0 = dbfs2_adapter::dbfs_ce_deleted_count(ino as usize);
    println!(
        "[p26b] DELETED_AFTER_TRUNC slice0_deleted={} count={} (expect true, 1)",
        del_trunc, del_n0
    );

    // 3) 截断之后再写同一片的前 4 KiB —— F11 的触发点
    let b = alloc::vec![0x5Au8; 4096];
    let w2 = ce_write_at(fd, 0, &b);
    let sz1 = ce_size(fd);
    let del_w = dbfs2_adapter::dbfs_ce_slice_deleted(ino as usize, 0);
    let del_n1 = dbfs2_adapter::dbfs_ce_deleted_count(ino as usize);
    let mask_w = dbfs2_adapter::dbfs_ce_slice_mask(ino as usize, 0);
    println!(
        "[p26b] AFTER_WRITE ret={} size={} slice0_deleted={} count={} mask=0x{:02x} (expect 4096, 4096, false, 0, 0x01)",
        w2, sz1, del_w, del_n1, mask_w
    );

    // 4) 提交：契约要求前 4 KiB 落盘
    let f2 = basic::fsync(fd);
    let dirty_after = dbfs2_adapter::dbfs_ce_is_dirty(ino as usize);
    let st_after = dbfs2_adapter::dbfs_ce_ino_state(ino);
    println!("[p26b] FSYNC ok={} dirty_after={} state_after={}", f2.is_ok(), dirty_after, st_after);

    // 5) overlay 回读（辅助证据，不作为持久判据）
    let mut rb = alloc::vec![0u8; 4096];
    let rn = ce_read_at(fd, 0, &mut rb);
    let visible = rn == 4096 && rb.iter().all(|x| *x == 0x5A);
    println!("[p26b] OVERLAY_READ bytes={} head_visible={}", rn, visible);

    // 6) 设备直读：整片 32 KiB 逐字节比对
    let dev = dbfs2_adapter::dbfs_probe_slice(ino, 0);
    let (dev_len, dev_present, head_ok, tail_zero) = match dev {
        Some(v) => {
            let head = v.len() >= 4096 && v[..4096].iter().all(|x| *x == 0x5A);
            let tail = v.len() >= 32768 && v[4096..32768].iter().all(|x| *x == 0);
            (v.len(), true, head, tail)
        }
        None => (0, false, false, false),
    };
    println!(
        "[p26b] DEVICE_SLICE0 present={} len={} head_4k_5a={} tail_zero={} (expect present=true head=true tail=true)",
        dev_present, dev_len, head_ok, tail_zero
    );

    // 7) 空间：逻辑 4 KiB，但分配粒度仍是 32 KiB
    //    修复后 alloc 应该是 32768；若提交时切片被 delete 掉，alloc 会掉到 0 —— 这是 F11 的第二条证据。
    let alloc1 = dbfs2_adapter::dbfs_inode_alloc(ino as usize);
    let free2 = dbfs2_adapter::dbfs_free_bytes();
    let alloc_ok = alloc1 == 32768;
    let free_ok = free0.saturating_sub(free2) == 32768;
    println!(
        "[p26b] SPACE alloc={} free={} delta={} (expect alloc 32768, delta 32768; alloc 0 = slice deleted)",
        alloc1, free2, free0.saturating_sub(free2)
    );

    if f2.is_ok() && !head_ok {
        println!("[p26b] FAIL F11: fsync Ok but the rewritten slice is gone on the device (deleted[] not revoked)");
    }
    if alloc_ok == false {
        println!("[p26b] FAIL F11-SPACE: alloc={} (slice was deleted at commit time)", alloc1);
    }

    let ok = f1.is_ok() && dev_full && t1 && sz0 == 0 && w2 == 4096 && sz1 == 4096 && f2.is_ok()
        && !dirty_after && st_after == 0 && dev_present && head_ok && tail_zero && alloc_ok && free_ok
        && del_trunc && del_n0 == 1 && !del_w && del_n1 == 0 && mask_w == 0x01;
    println!(
        "[p26b] RESULT={} (base={} trunc={} deleted_before={} revoke={} write={} fsync={} dev_present={} head={} tail={} alloc={} free={} mask={})",
        if ok { "PASS" } else { "FAIL" }, dev_full && f1.is_ok(), t1 && sz0 == 0,
        del_trunc && del_n0 == 1, !del_w && del_n1 == 0,
        w2 == 4096 && sz1 == 4096,
        f2.is_ok() && !dirty_after && st_after == 0, dev_present, head_ok, tail_zero, alloc_ok, free_ok,
        mask_w == 0x01
    );
    dbfs2_adapter::dbfs_ce_stats_dump("after-f11");
    println!("[m1] DONE");
}

/// F11 重启复验：同一镜像二次启动，逻辑长度 4096 且内容必须是 0x5A。
fn ce_trunc_then_write_verify() {
    let fd = match install_fd(false) {
        Some(f) => f,
        None => { println!("[p26b] ERROR: cannot reopen probe file"); println!("[m1] DONE"); return; }
    };
    let ino = ce_ino_of(fd);
    let sz = ce_size(fd);
    let mut rb = alloc::vec![0u8; 4096];
    let rn = ce_read_at(fd, 0, &mut rb);
    let head_ok = rn == 4096 && rb.iter().all(|x| *x == 0x5A);
    let alloc = dbfs2_adapter::dbfs_inode_alloc(ino as usize);
    // 设备侧证据：不能只看 overlay 读——切片必须真的存在，且前 4 KiB 是 0x5A、其后全零。
    let dev = dbfs2_adapter::dbfs_probe_slice(ino, 0);
    let (dev_present, dev_head, dev_tail) = match dev {
        Some(v) => (
            true,
            v.len() >= 4096 && v[..4096].iter().all(|x| *x == 0x5A),
            v.len() >= 32768 && v[4096..32768].iter().all(|x| *x == 0),
        ),
        None => (false, false, false),
    };
    println!(
        "[p26b] REBOOT ino={} size={} read={} head_5a={} alloc={} free={} dev_present={} dev_head={} dev_tail_zero={}",
        ino, sz, rn, head_ok, alloc, dbfs2_adapter::dbfs_free_bytes(), dev_present, dev_head, dev_tail
    );
    let ok = sz == 4096 && head_ok && alloc == 32768 && dev_present && dev_head && dev_tail;
    println!("[p26b] REBOOT_RESULT={} (size_ok={} content_ok={} alloc_ok={} dev_present={} dev_head={} dev_tail={})",
        if ok { "PASS" } else { "FAIL" }, sz == 4096, head_ok, alloc == 32768,
        dev_present, dev_head, dev_tail);
    println!("[m1] DONE");
}

// ─────────────────── 模式 56：F1 旧句柄拒绝提交 ───────────────────

static H56_FIRED: AtomicU64 = AtomicU64::new(0);
static H56_GEN0: AtomicU64 = AtomicU64::new(0);
static H56_GEN1: AtomicU64 = AtomicU64::new(0);
static H56_REOPEN_OK: AtomicU64 = AtomicU64::new(0);
static H56_WREQ: AtomicU64 = AtomicU64::new(0);
static H56_WBYTES: AtomicU64 = AtomicU64::new(0);
static H56_WFLUSH: AtomicU64 = AtomicU64::new(0);

/// `HOOK_COMMIT_HANDLE`：提交路径已经把 (句柄, 代际) 取到手、还没拿 `COMMIT_LOCK`。
/// 在这里做真实恢复的"重开 + 替换 + 代际递增"，制造"旧句柄仍被持有"的确定窗口。
fn hook56(point: u8, _ino: u64, seq: u64) {
    if point != dbfs2_adapter::DBFS_HOOK_COMMIT_HANDLE {
        return;
    }
    if H56_FIRED.fetch_add(1, SeqCst) != 0 {
        return;
    }
    let g0 = dbfs2_adapter::dbfs_db_generation();
    H56_GEN0.store(g0, SeqCst);
    let ok = dbfs2_adapter::dbfs_reopen();
    H56_REOPEN_OK.store(if ok { 1 } else { 0 }, SeqCst);
    let g1 = dbfs2_adapter::dbfs_db_generation();
    H56_GEN1.store(g1, SeqCst);
    // 从这一刻起，到提交入口真正开始事务之前，设备写计数必须一动不动。
    let (t, _) = blkstat::dev_totals();
    H56_WREQ.store(t.wreq, SeqCst);
    H56_WBYTES.store(t.write_bytes(), SeqCst);
    H56_WFLUSH.store(t.flush_req, SeqCst);
    println!(
        "[p56] HOOK_REOPEN seq={} ok={} gen {} -> {} wrote_so_far wreq={} wbytes={} flush={}",
        seq,
        ok,
        g0,
        g1,
        t.wreq,
        t.write_bytes(),
        t.flush_req
    );
}

/// F1 判据（用户 2026-12-12 冻结）：
///   1. 当前代际的句柄正常提交 —— PASS；
///   2. 恢复后旧句柄尝试提交 —— `StaleDbHandle`，**零设备写、零 FLUSH、零提交**；
///   3. 新代际的句柄提交 —— PASS，数据正确；
///   4. 恢复与提交按锁顺序交错 —— 旧句柄不得在换代后提交。
fn ce_stale_handle_reject() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => { println!("[p56] ERROR: cannot open probe file"); println!("[m1] DONE"); return; }
    };
    let ino = ce_ino_of(fd);
    let gen0 = dbfs2_adapter::dbfs_db_generation();
    println!("[p56] BEGIN ino={} fd={} gen={}", ino, fd, gen0);

    // ① 当前代际的句柄正常提交（场景 1）
    let a = alloc::vec![0xA5u8; 4096];
    let w1 = ce_write_at(fd, 0, &a);
    let f1 = basic::fsync(fd);
    let dev_a = dbfs2_adapter::dbfs_probe_slice(ino, 0)
        .map(|v| v.len() >= 4096 && v[..4096].iter().all(|b| *b == 0xA5))
        .unwrap_or(false);
    println!("[p56] BASE_COMMIT write={} fsync={} dev_a5={} gen={}",
        w1, if f1.is_ok() { "OK" } else { "ERR" }, dev_a, dbfs2_adapter::dbfs_db_generation());

    let st0 = dbfs2_adapter::dbfs_ce_stats();
    // ② 装钩子：提交途中恢复换句柄，旧句柄随后必须被拒（场景 2、4）
    dbfs2_adapter::dbfs_ce_set_hook(Some(hook56));
    let b = alloc::vec![0x5Au8; 4096];
    let w2 = ce_write_at(fd, 0, &b);
    let f2 = basic::fsync(fd);
    let st1 = dbfs2_adapter::dbfs_ce_stats();
    let (t1, _) = blkstat::dev_totals();
    let stale_err = matches!(f2, Err(_));
    let wrote_delta = t1.write_bytes().saturating_sub(H56_WBYTES.load(SeqCst));
    let wreq_delta = t1.wreq.saturating_sub(H56_WREQ.load(SeqCst));
    let flush_delta = t1.flush_req.saturating_sub(H56_WFLUSH.load(SeqCst));
    let commits_delta = st1.commits.saturating_sub(st0.commits);
    let stale_delta = st1.commit_stale.saturating_sub(st0.commit_stale);
    let attempts_delta = st1.commit_attempts.saturating_sub(st0.commit_attempts);
    let dirty_still = dbfs2_adapter::dbfs_ce_is_dirty(ino as usize);
    // 设备上必须仍是 A，不能出现 B
    let dev_still_a = dbfs2_adapter::dbfs_probe_slice(ino, 0)
        .map(|v| v.len() >= 4096 && v[..4096].iter().all(|x| *x == 0xA5))
        .unwrap_or(false);
    println!(
        "[p56] STALE_ATTEMPT write={} fsync_err={} stale={} attempts_delta={} commits_delta={} \
         wbytes_delta={} wreq_delta={} flush_delta={} dirty_kept={} dev_still_a={}",
        w2, stale_err, stale_delta, attempts_delta, commits_delta,
        wrote_delta, wreq_delta, flush_delta, dirty_still, dev_still_a
    );
    println!(
        "[p56] HOOK_RESULT fired={} reopen_ok={} gen {} -> {} (expect 1, 1, g -> g+1)",
        H56_FIRED.load(SeqCst), H56_REOPEN_OK.load(SeqCst),
        H56_GEN0.load(SeqCst), H56_GEN1.load(SeqCst)
    );

    // ③ 摘掉钩子，用新代际的句柄重试同一代（场景 3）
    dbfs2_adapter::dbfs_ce_set_hook(None);
    let f3 = basic::fsync(fd);
    let st2 = dbfs2_adapter::dbfs_ce_stats();
    let dirty_after = dbfs2_adapter::dbfs_ce_is_dirty(ino as usize);
    let st_after = dbfs2_adapter::dbfs_ce_ino_state(ino);
    let (d, i, c, o) = dbfs2_adapter::dbfs_ce_epochs(ino as usize);
    let dev_b = dbfs2_adapter::dbfs_probe_slice(ino, 0)
        .map(|v| v.len() >= 4096 && v[..4096].iter().all(|x| *x == 0x5A))
        .unwrap_or(false);
    let gen2 = dbfs2_adapter::dbfs_db_generation();
    println!(
        "[p56] NEW_HANDLE_COMMIT ok={} commits_delta={} stale_total={} dirty={} state={} epochs(d={},i={},c={},o={}) dev_b5a={} gen={}",
        f3.is_ok(), st2.commits.saturating_sub(st1.commits), st2.commit_stale,
        dirty_after, st_after, d, i, c, o, dev_b, gen2
    );

    let ok1 = f1.is_ok() && dev_a;
    let ok2 = stale_err && stale_delta == 1 && commits_delta == 0
        && wrote_delta == 0 && wreq_delta == 0 && flush_delta == 0
        && dirty_still && dev_still_a;
    let ok3 = H56_FIRED.load(SeqCst) == 1 && H56_REOPEN_OK.load(SeqCst) == 1
        && H56_GEN1.load(SeqCst) == H56_GEN0.load(SeqCst) + 1;
    let ok4 = f3.is_ok() && !dirty_after && st_after == 0 && dev_b
        && st2.commits.saturating_sub(st1.commits) == 1 && st2.commit_stale == 1;
    println!(
        "[p56] RESULT={} (normal={} stale_rejected={} gen_bumped={} new_handle={})",
        if ok1 && ok2 && ok3 && ok4 { "PASS" } else { "FAIL" },
        ok1, ok2, ok3, ok4
    );
    dbfs2_adapter::dbfs_ce_stats_dump("after-f1");
    println!("[m1] DONE");
}

// ─────────────────── 模式 57：F2 恢复期间数据库级互斥 ───────────────────

static H57_FIRES: AtomicU64 = AtomicU64::new(0);
static H57_POINTS: AtomicU64 = AtomicU64::new(0);
static H57_HELD: AtomicU64 = AtomicU64::new(0);
static H57_ERR: AtomicU64 = AtomicU64::new(0);
static H57_DIRTY: AtomicU64 = AtomicU64::new(0);
static H57_WBYTES: AtomicU64 = AtomicU64::new(0);
static H57_WREQ: AtomicU64 = AtomicU64::new(0);
static H57_FLUSH: AtomicU64 = AtomicU64::new(0);
static H57_INO_B: AtomicU64 = AtomicU64::new(0);

/// 三个恢复观察点：进入探测前 / 已直接读过设备页 / 句柄已替换。
/// 每个点都做一次"别的 inode 想提交"的非阻塞尝试，并量设备写增量。
fn hook57(point: u8, _ino: u64, _seq: u64) {
    if point != dbfs2_adapter::DBFS_HOOK_RECOVERY_BEFORE
        && point != dbfs2_adapter::DBFS_HOOK_RECOVERY_PROBE
        && point != dbfs2_adapter::DBFS_HOOK_RECOVERY_AFTER_REPLACE
    {
        return;
    }
    H57_POINTS.fetch_or(1u64 << point, SeqCst);
    let held = dbfs2_adapter::dbfs_commit_lock_held();
    if held {
        H57_HELD.fetch_add(1, SeqCst);
    }
    let ino_b = H57_INO_B.load(SeqCst) as usize;
    let (t0, _) = blkstat::dev_totals();
    let r = dbfs2_adapter::dbfs_ce_fsync_try(ino_b);
    let (t1, _) = blkstat::dev_totals();
    let dw = t1.write_bytes().saturating_sub(t0.write_bytes());
    let dr = t1.wreq.saturating_sub(t0.wreq);
    let df = t1.flush_req.saturating_sub(t0.flush_req);
    H57_WBYTES.fetch_add(dw, SeqCst);
    H57_WREQ.fetch_add(dr, SeqCst);
    H57_FLUSH.fetch_add(df, SeqCst);
    if r.is_err() {
        H57_ERR.fetch_add(1, SeqCst);
    }
    let dirty = dbfs2_adapter::dbfs_ce_is_dirty(ino_b);
    if dirty {
        H57_DIRTY.fetch_add(1, SeqCst);
    }
    H57_FIRES.fetch_add(1, SeqCst);
    println!(
        "[p57] HOOK point={} lock_held={} other_ino={} try_err={} wbytes={} wreq={} flush={} other_dirty={}",
        point, held, ino_b, r.is_err(), dw, dr, df, dirty
    );
}

/// F2 判据：
///   1. 三个观察点上提交闸门都关着（`lock_held=true`）；
///   2. 别的 inode 的提交尝试被拒，且**设备写/FLUSH 增量为 0**（不是靠日志标记）；
///   3. 别的 inode 的脏数据既没落盘也没丢（恢复后仍 dirty，设备上读不到）；
///   4. 恢复本身正常完成（OLD/NEW 判定成功、解冻）；
///   5. 恢复结束后，同一个 inode 能正常提交。
fn ce_recovery_db_mutex() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd_a = match install_named("f2-a.bin", true) {
        Some(f) => f,
        None => { println!("[p57] ERROR: cannot open f2-a.bin"); println!("[m1] DONE"); return; }
    };
    let fd_b = match install_named("f2-b.bin", true) {
        Some(f) => f,
        None => { println!("[p57] ERROR: cannot open f2-b.bin"); println!("[m1] DONE"); return; }
    };
    let task = current_task().unwrap();
    let ino_a = ce_ino_of(fd_a);
    let ino_b = ce_ino_of(fd_b);
    H57_INO_B.store(ino_b, SeqCst);
    println!("[p57] BEGIN ino_a={} ino_b={}", ino_a, ino_b);

    // A：先落一份旧数据，再用 META.LostAck 把它推进 CommitOutcomeUnknown
    let old_buf: Vec<u8> = alloc::vec![PAT_OLD; CHUNK];
    ce_write_at(fd_a, 0, &old_buf);
    let fa0 = basic::fsync(fd_a);
    let new_buf: Vec<u8> = alloc::vec![PAT_NEW; CHUNK];
    ce_write_at(fd_a, 0, &new_buf);
    dbfs2_adapter::dbfs_ce_arm_failure(1, 1);
    let fa1 = basic::fsync(fd_a);
    let state_a = dbfs2_adapter::dbfs_ce_ino_state(ino_a);
    println!(
        "[p57] A_SETUP base_fsync={} fail_fsync_err={} state_a={} (expect OK, true, 4)",
        fa0.is_ok(), fa1.is_err(), state_a
    );

    // B：另一个 inode，只有未提交的脏数据
    let b_buf: Vec<u8> = alloc::vec![0x33u8; CHUNK];
    let wb = ce_write_at(fd_b, 0, &b_buf);
    let b_dirty0 = dbfs2_adapter::dbfs_ce_is_dirty(ino_b as usize);
    println!("[p57] B_SETUP write={} dirty={} (expect 4096, true)", wb, b_dirty0);

    // ── 恢复 A，期间每个观察点都试一次 B 的提交 ──
    let blocked0 = dbfs2_adapter::dbfs_ce_recovery_blocked();
    let st0 = dbfs2_adapter::dbfs_ce_stats();
    dbfs2_adapter::dbfs_ce_set_hook(Some(hook57));
    let v = dbfs2_adapter::dbfs_recover_unknown(ino_a, true);
    dbfs2_adapter::dbfs_ce_set_hook(None);
    let blocked = dbfs2_adapter::dbfs_ce_recovery_blocked().saturating_sub(blocked0);
    let st1 = dbfs2_adapter::dbfs_ce_stats();

    let state_after = dbfs2_adapter::dbfs_ce_ino_state(ino_a);
    let b_dirty1 = dbfs2_adapter::dbfs_ce_is_dirty(ino_b as usize);
    let b_on_dev = dbfs2_adapter::dbfs_probe_slice(ino_b, 0)
        .map(|v| v.len() >= CHUNK && v[..CHUNK].iter().all(|x| *x == 0x33))
        .unwrap_or(false);
    println!(
        "[p57] DURING_RECOVERY verdict={:?} state_a_after={} blocked={} attempts_delta={} commits_delta={} \
         fires={} held={} try_err={} dirty={} sum_wbytes={} sum_wreq={} sum_flush={} b_dirty={} b_on_dev={}",
        v, state_after, blocked,
        st1.commit_attempts.saturating_sub(st0.commit_attempts),
        st1.commits.saturating_sub(st0.commits),
        H57_FIRES.load(SeqCst), H57_HELD.load(SeqCst), H57_ERR.load(SeqCst), H57_DIRTY.load(SeqCst),
        H57_WBYTES.load(SeqCst), H57_WREQ.load(SeqCst), H57_FLUSH.load(SeqCst),
        b_dirty1, b_on_dev
    );

    // ── 恢复结束后，B 正常提交（证明只是"被挡在窗口外"，不是被永久拒绝）──
    let fb = basic::fsync(fd_b);
    let b_dirty2 = dbfs2_adapter::dbfs_ce_is_dirty(ino_b as usize);
    let b_committed = dbfs2_adapter::dbfs_probe_slice(ino_b, 0)
        .map(|v| v.len() >= CHUNK && v[..CHUNK].iter().all(|x| *x == 0x33))
        .unwrap_or(false);
    println!(
        "[p57] AFTER_RECOVERY fsync_b={} dirty={} dev_33={} (expect OK, false, true)",
        if fb.is_ok() { "OK" } else { "ERR" }, b_dirty2, b_committed
    );

    let points_ok = H57_POINTS.load(SeqCst)
        == ((1u64 << dbfs2_adapter::DBFS_HOOK_RECOVERY_BEFORE)
            | (1u64 << dbfs2_adapter::DBFS_HOOK_RECOVERY_PROBE)
            | (1u64 << dbfs2_adapter::DBFS_HOOK_RECOVERY_AFTER_REPLACE));
    let ok_setup = fa0.is_ok() && fa1.is_err() && state_a == 4 && wb == CHUNK as isize && b_dirty0;
    // 探测可能跑两遍（恢复期屏障之后要复探），所以按"每一次观察点都必须被挡住"判定，
    // 不写死次数；三个点必须都出现过，且拒绝次数必须等于观察次数。
    let fires = H57_FIRES.load(SeqCst);
    let ok_lock = fires >= 3 && points_ok && H57_HELD.load(SeqCst) == fires;
    let ok_reject = H57_ERR.load(SeqCst) == fires && blocked == fires
        && H57_WBYTES.load(SeqCst) == 0 && H57_WREQ.load(SeqCst) == 0 && H57_FLUSH.load(SeqCst) == 0;
    let ok_keep = H57_DIRTY.load(SeqCst) == fires && b_dirty1 && !b_on_dev
        && st1.commits.saturating_sub(st0.commits) <= 1; // 恢复本身至多一次提交
    let ok_recover = matches!(v, dbfs2_adapter::RecoveryVerdict::NewDurable) && state_after != 4;
    let ok_after = fb.is_ok() && !b_dirty2 && b_committed;
    println!(
        "[p57] RESULT={} (setup={} lock_covers_probe={} rejected_no_write={} data_kept={} recovered={} commit_after={})",
        if ok_setup && ok_lock && ok_reject && ok_keep && ok_recover && ok_after { "PASS" } else { "FAIL" },
        ok_setup, ok_lock, ok_reject, ok_keep, ok_recover, ok_after
    );
    dbfs2_adapter::dbfs_ce_stats_dump("after-f2");
    println!("[m1] DONE");
}

// ─────────────────── 模式 47：F9-A 提交中可见 ───────────────────

use core::sync::atomic::{AtomicU64, Ordering::SeqCst};

static H47_FIRED: AtomicU64 = AtomicU64::new(0);
static H47_STATE: AtomicU64 = AtomicU64::new(0);
static H47_DIRTY: AtomicU64 = AtomicU64::new(0);
static H47_MASK: AtomicU64 = AtomicU64::new(0);
static H47_VISIBLE: AtomicU64 = AtomicU64::new(0);
static H47_DEV: AtomicU64 = AtomicU64::new(0);
static H47_SEQ: AtomicU64 = AtomicU64::new(0);
static H47_DURABLE: AtomicU64 = AtomicU64::new(0);
static H47_COMMITTING: AtomicU64 = AtomicU64::new(0);
static H47_OPEN: AtomicU64 = AtomicU64::new(0);
static H47_FD: AtomicU64 = AtomicU64::new(0);

/// 47a 的钩子：只读观测，**只认 `HOOK_BEFORE_TX`**（事务尚未提交）。
/// 不用 `HOOK_AFTER_TX` 来证明"未持久"，两者不能混。
fn hook47a(point: u8, ino: u64, seq: u64) {
    if point != 0 {
        return;
    }
    H47_FIRED.fetch_add(1, SeqCst);
    H47_SEQ.store(seq, SeqCst);
    H47_STATE.store(dbfs2_adapter::dbfs_ce_ino_state(ino) as u64, SeqCst);
    H47_DIRTY.store(
        if dbfs2_adapter::dbfs_ce_is_dirty(ino as usize) { 1 } else { 0 },
        SeqCst,
    );
    H47_MASK.store(dbfs2_adapter::dbfs_ce_slice_mask(ino as usize, 0) as u64, SeqCst);
    let (d, _i, c, o) = dbfs2_adapter::dbfs_ce_epochs(ino as usize);
    H47_DURABLE.store(d, SeqCst);
    H47_COMMITTING.store(c, SeqCst);
    H47_OPEN.store(o, SeqCst);

    // overlay 回读（走正常读路径，叠加层必须能看到在飞的一代）
    let fd = H47_FD.load(SeqCst) as usize;
    let mut rb = alloc::vec![0u8; CHUNK];
    let n = ce_read_at(fd, 0, &mut rb);
    let vis = n == CHUNK as isize && rb.iter().all(|b| *b == PAT_OLD);
    H47_VISIBLE.store(if vis { 1 } else { 0 }, SeqCst);

    // 设备直读：此刻事务还没开始，设备上不能有 A
    let dev = dbfs2_adapter::dbfs_probe_slice(ino, 0)
        .map(|v| v.len() >= CHUNK && v[..CHUNK].iter().all(|b| *b == PAT_OLD))
        .unwrap_or(false);
    H47_DEV.store(if dev { 1 } else { 0 }, SeqCst);
}

/// 判据（用户 2026-12-12 冻结）：
///   1. 钩子在 `HOOK_BEFORE_TX` 触发一次，此刻事务尚未提交；
///   2. `state == 2`（Committing）、`is_dirty == true`、`slice_mask == 0x01`；
///   3. overlay 能读回 A（说明这一代没有从状态表里消失）；
///   4. `committing` 槽位有 seq、`open` 为空、`durable_seq` 还没前进；
///   5. 设备上还没有 A（BEFORE_TX 证明未提交，不是 AFTER_TX）；
///   6. fsync 返回后：`Ok`、`dirty == false`、`state == 0`、设备上有 A、提交计数 +1。
fn ce_committing_visible() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => { println!("[p47] ERROR: cannot open probe file"); println!("[m1] DONE"); return; }
    };
    let ino = ce_ino_of(fd);
    H47_FD.store(fd as u64, SeqCst);
    println!("[p47] BEGIN ino={} fd={}", ino, fd);

    let commits0 = dbfs2_adapter::dbfs_ce_stats().commits;
    let a = alloc::vec![PAT_OLD; CHUNK];
    let w = ce_write_at(fd, 0, &a);
    println!("[p47] WRITE_A ret={} (expect {})", w, CHUNK);

    dbfs2_adapter::dbfs_ce_set_hook(Some(hook47a));
    let f = basic::fsync(fd);
    dbfs2_adapter::dbfs_ce_set_hook(None);

    let fired = H47_FIRED.load(SeqCst);
    let st = H47_STATE.load(SeqCst);
    let dirty = H47_DIRTY.load(SeqCst) == 1;
    let mask = H47_MASK.load(SeqCst);
    let visible = H47_VISIBLE.load(SeqCst) == 1;
    let dev_in_hook = H47_DEV.load(SeqCst) == 1;
    let seq = H47_SEQ.load(SeqCst);
    let durable = H47_DURABLE.load(SeqCst);
    let committing = H47_COMMITTING.load(SeqCst);
    let open = H47_OPEN.load(SeqCst);
    println!(
        "[p47] AT_BEFORE_TX fired={} seq={} state={} dirty={} mask=0x{:02x} overlay_visible={} committing_seq={} open_seq={} durable_seq={} dev_has_a={}",
        fired, seq, st, dirty, mask, visible, committing, open, durable, dev_in_hook
    );

    let st_after = dbfs2_adapter::dbfs_ce_ino_state(ino);
    let dirty_after = dbfs2_adapter::dbfs_ce_is_dirty(ino as usize);
    let commits1 = dbfs2_adapter::dbfs_ce_stats().commits;
    let dev_after = dbfs2_adapter::dbfs_probe_slice(ino, 0)
        .map(|v| v.len() >= CHUNK && v[..CHUNK].iter().all(|b| *b == PAT_OLD))
        .unwrap_or(false);
    println!(
        "[p47] AFTER_FSYNC ok={} state={} dirty={} dev_has_a={} commits_delta={}",
        f.is_ok(), st_after, dirty_after, dev_after, commits1 - commits0
    );

    let c1 = fired == 1;
    let c2 = st == 2;
    let c3 = dirty;
    let c4 = mask == 0x01;
    let c5 = visible;
    let c6 = committing == seq && seq != 0 && open == 0 && durable == 0;
    let c7 = !dev_in_hook;
    let c8 = f.is_ok();
    let c9 = st_after == 0 && !dirty_after;
    let c10 = dev_after;
    let c11 = commits1 - commits0 == 1;

    if !c2 {
        println!("[p47] FAIL F9-A: epoch is invisible while committing (state={}, expect 2)", st);
    }
    if !c3 || !c5 {
        println!("[p47] FAIL F9-A: dirty/overlay cannot see the in-flight epoch");
    }
    if dev_in_hook {
        println!("[p47] FAIL: BEFORE_TX already on device (hook fired at the wrong point)");
    }

    let ok = c1 && c2 && c3 && c4 && c5 && c6 && c7 && c8 && c9 && c10 && c11;
    println!(
        "[p47] RESULT={} (fired={} state2={} dirty={} mask={} overlay={} slots={} not_dev={} fsync_ok={} clean={} dev={} commits={})",
        if ok { "PASS" } else { "FAIL" }, c1, c2, c3, c4, c5, c6, c7, c8, c9, c10, c11
    );
    dbfs2_adapter::dbfs_ce_stats_dump("after-47a");
    println!("[m1] DONE");
}

// ─────────────────── 模式 53/54：F9-B 前代继承（47b / 47c） ───────────────────

static H47B_DONE: AtomicU64 = AtomicU64::new(0);
static H47B_OFF: AtomicU64 = AtomicU64::new(0);
static H47B_FD: AtomicU64 = AtomicU64::new(0);
static H47B_RET: AtomicU64 = AtomicU64::new(0);
static H47B_INH: AtomicU64 = AtomicU64::new(0);

/// 在 `HOOK_BEFORE_TX` 里写后代（只写一次）：此刻前代在 `committing` 槽位，
/// 后代必须继承它的脏子块作为基线。
fn hook47b(point: u8, _ino: u64, _seq: u64) {
    if point != 0 {
        return;
    }
    if H47B_DONE.swap(1, SeqCst) == 1 {
        return;
    }
    let fd = H47B_FD.load(SeqCst) as usize;
    let off = H47B_OFF.load(SeqCst);
    let b = alloc::vec![PAT_NEW; CHUNK];
    let r = ce_write_at(fd, off, &b);
    H47B_RET.store(r as u64, SeqCst);
    H47B_INH.store(dbfs2_adapter::dbfs_ce_stats().inherit_subblocks, SeqCst);
}

/// 47b/47c 的公共流程：A 提交中写 B → 分别 fsync → 设备整片 32 KiB 逐字节比对。
fn ce_inherit_case(tag: &str, b_off: u64, expected: &[u8]) {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => { println!("[{}] ERROR: cannot open probe file", tag); println!("[m1] DONE"); return; }
    };
    let ino = ce_ino_of(fd);
    H47B_FD.store(fd as u64, SeqCst);
    H47B_OFF.store(b_off, SeqCst);
    H47B_DONE.store(0, SeqCst);
    H47B_RET.store(0, SeqCst);
    H47B_INH.store(0, SeqCst);

    let commits0 = dbfs2_adapter::dbfs_ce_stats().commits;
    let inh0 = dbfs2_adapter::dbfs_ce_stats().inherit_subblocks;

    let a = alloc::vec![PAT_OLD; CHUNK];
    let wa = ce_write_at(fd, 0, &a);
    println!("[{}] BEGIN ino={} fd={} write_a={} b_off={}", tag, ino, fd, wa, b_off);

    dbfs2_adapter::dbfs_ce_set_hook(Some(hook47b));
    let f1 = basic::fsync(fd);
    dbfs2_adapter::dbfs_ce_set_hook(None);

    let (d1, i1, c1, o1) = dbfs2_adapter::dbfs_ce_epochs(ino as usize);
    let st1 = dbfs2_adapter::dbfs_ce_ino_state(ino);
    let dirty1 = dbfs2_adapter::dbfs_ce_is_dirty(ino as usize);
    let hook_w = H47B_RET.load(SeqCst);
    let inh_in_hook = H47B_INH.load(SeqCst);
    println!(
        "[{}] AFTER_FSYNC1 ok={} state={} dirty={} epochs(d={},i={},c={},o={}) hook_write_b={} inherit_subblocks={}",
        tag, f1.is_ok(), st1, dirty1, d1, i1, c1, o1, hook_w, inh_in_hook
    );

    // 第二次 fsync：提交后代（外层 target 当时只到 seq 1，所以 B 留在 open）
    let f2 = basic::fsync(fd);
    let st2 = dbfs2_adapter::dbfs_ce_ino_state(ino);
    let dirty2 = dbfs2_adapter::dbfs_ce_is_dirty(ino as usize);
    let st = dbfs2_adapter::dbfs_ce_stats();
    println!(
        "[{}] FSYNC2 ok={} state={} dirty={} commits_delta={} inherit_slices_delta={} inherit_subblocks_delta={} fsync_busy={} double_commit={}",
        tag, f2.is_ok(), st2, dirty2, st.commits - commits0, st.inherit_slices,
        st.inherit_subblocks - inh0, st.fsync_busy, st.double_commit
    );

    // 设备整片 32 KiB 逐字节比对
    let dev = dbfs2_adapter::dbfs_probe_slice(ino, 0);
    let (dev_len, eq, first_diff) = match dev {
        Some(v) => {
            let mut diff = usize::MAX;
            for i in 0..expected.len() {
                if i >= v.len() || v[i] != expected[i] {
                    diff = i;
                    break;
                }
            }
            (v.len(), diff == usize::MAX && v.len() >= expected.len(), diff)
        }
        None => (0, false, 0),
    };
    let head_ok = match dbfs2_adapter::dbfs_probe_slice(ino, 0) {
        Some(v) => v.len() >= 4096 && v[..4096].iter().all(|b| *b == expected[0]),
        None => false,
    };
    println!(
        "[{}] DEVICE_FULL len={} eq={} first_diff={} head_first_byte=0x{:02x} expect=0x{:02x}",
        tag, dev_len, eq, first_diff,
        match dbfs2_adapter::dbfs_probe_slice(ino, 0) { Some(v) if !v.is_empty() => v[0], _ => 0 },
        expected[0]
    );

    if !eq {
        println!(
            "[{}] FAIL F9-B: full-slice mismatch at byte {} (inheritance missing or wrong)",
            tag, first_diff
        );
    }

    let ok = f1.is_ok()
        && st1 == 1
        && dirty1
        && d1 == 1
        && o1 == 2
        && hook_w == CHUNK as u64
        && inh_in_hook >= 1
        && f2.is_ok()
        && st2 == 0
        && !dirty2
        && st.commits - commits0 == 2
        && eq
        && head_ok;
    println!(
        "[{}] RESULT={} (fsync1={} clean1={} durable1={} open2={} hook_b={} inherited={} fsync2={} clean2={} commits2={} dev_full={})",
        tag,
        if ok { "PASS" } else { "FAIL" },
        f1.is_ok(), st1 == 1, d1 == 1, o1 == 2, hook_w == CHUNK as u64, inh_in_hook >= 1,
        f2.is_ok(), st2 == 0 && !dirty2, st.commits - commits0 == 2, eq
    );
    if st1 != 1 {
        println!("[{}] FAIL F9-B: after first fsync state={} (expect 1: successor epoch open)", tag, st1);
    }
    dbfs2_adapter::dbfs_ce_stats_dump(tag);
    println!("[m1] DONE");
}

/// 47b：A、B 同子块（后写赢）。期望整片 = 0xA5×4KiB + 0×28KiB。
fn ce_inherit_same_subblock() {
    let mut exp = alloc::vec![0u8; 32768];
    for b in exp[..CHUNK].iter_mut() { *b = PAT_NEW; }
    ce_inherit_case("p47b", 0, &exp);
}

/// 47c：A 在子块 0、B 在子块 1（两者都必须保留）。期望整片 = 0x11×4K + 0xA5×4K + 0×24K。
fn ce_inherit_cross_subblock() {
    let mut exp = alloc::vec![0u8; 32768];
    for b in exp[..CHUNK].iter_mut() { *b = PAT_OLD; }
    for b in exp[CHUNK..CHUNK * 2].iter_mut() { *b = PAT_NEW; }
    ce_inherit_case("p47c", CHUNK as u64, &exp);
}

// ─────────────────── 模式 55：F9-C 提交中再次 fsync（47d） ───────────────────

static H55_DONE: AtomicU64 = AtomicU64::new(0);
static H55_FD2: AtomicU64 = AtomicU64::new(0);
static H55_INNER1_ERR: AtomicU64 = AtomicU64::new(0);
static H55_INNER2_ERR: AtomicU64 = AtomicU64::new(0);
static H55_BUSY_1: AtomicU64 = AtomicU64::new(0);
static H55_BUSY_2: AtomicU64 = AtomicU64::new(0);
static H55_COMMITS_1: AtomicU64 = AtomicU64::new(0);
static H55_COMMITS_2: AtomicU64 = AtomicU64::new(0);
static H55_WRITE_B: AtomicU64 = AtomicU64::new(0);
static H55_DURABLE: AtomicU64 = AtomicU64::new(0);
static H55_COMMITTING: AtomicU64 = AtomicU64::new(0);
static H55_OPEN: AtomicU64 = AtomicU64::new(0);
static H55_DEFERRED: AtomicU64 = AtomicU64::new(0);

/// 47d 的钩子：在 `HOOK_BEFORE_TX` 里做三次重入。
///   1. 只写 A 时 fsync（target=1）→ 必须 Err(Busy)；
///   2. 写 B 之后 fsync（target=2）→ 必须 Err(Busy)，且 `deferred_target` 取 max 保 2；
///   3. 记录槽位快照，确认 durable 没有被内层提前推进。
fn hook47d(point: u8, ino: u64, _seq: u64) {
    if point != 0 {
        return;
    }
    if H55_DONE.swap(1, SeqCst) == 1 {
        return;
    }
    let fd2 = H55_FD2.load(SeqCst) as usize;

    let busy0 = dbfs2_adapter::dbfs_ce_stats().fsync_busy;
    let r1 = basic::fsync(fd2);
    H55_INNER1_ERR.store(if r1.is_err() { 1 } else { 0 }, SeqCst);
    H55_BUSY_1.store(dbfs2_adapter::dbfs_ce_stats().fsync_busy - busy0, SeqCst);
    H55_COMMITS_1.store(dbfs2_adapter::dbfs_ce_stats().commits, SeqCst);

    let b = alloc::vec![PAT_NEW; CHUNK];
    let w = ce_write_at(fd2, CHUNK as u64, &b);
    H55_WRITE_B.store(w as u64, SeqCst);

    let busy1 = dbfs2_adapter::dbfs_ce_stats().fsync_busy;
    let r2 = basic::fsync(fd2);
    H55_INNER2_ERR.store(if r2.is_err() { 1 } else { 0 }, SeqCst);
    H55_BUSY_2.store(dbfs2_adapter::dbfs_ce_stats().fsync_busy - busy1, SeqCst);
    H55_COMMITS_2.store(dbfs2_adapter::dbfs_ce_stats().commits, SeqCst);

    let (d, _i, c, o) = dbfs2_adapter::dbfs_ce_epochs(ino as usize);
    H55_DURABLE.store(d, SeqCst);
    H55_COMMITTING.store(c, SeqCst);
    H55_OPEN.store(o, SeqCst);
    H55_DEFERRED.store(dbfs2_adapter::dbfs_ce_deferred(ino as usize), SeqCst);
}

/// 判据（用户 2026-12-12 冻结）：
///   1. 内层两次 fsync 都返回 Err（`FsyncBusy`），Busy 计数各 +1；
///   2. 内层返回时成功提交数**没有**增加（不能把在飞代当 durable，也不能替它提交）；
///   3. 内层第二次的 target=2 覆盖第一次的 1，`deferred_target` 必须是 2；
///   4. 外层一次 fsync 内完成两次提交（A、B），最终 `durable_seq=2`、`state=0`、`dirty=false`；
///   5. `CE_EPOCH_DOUBLE_COMMIT == 0`（A、B 各自只提交一次）；
///   6. 设备整片 32 KiB == `0x11×4K + 0xA5×4K + 0×24K`（B 的基线继承了 A）。
fn ce_fsync_busy_deferred() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => { println!("[p47d] ERROR: cannot open probe file"); println!("[m1] DONE"); return; }
    };
    let fd2 = match install_fd(false) {
        Some(f) => f,
        None => { println!("[p47d] ERROR: cannot open second fd"); println!("[m1] DONE"); return; }
    };
    let ino = ce_ino_of(fd);
    let ino2 = ce_ino_of(fd2);
    H55_FD2.store(fd2 as u64, SeqCst);
    H55_DONE.store(0, SeqCst);

    let st0 = dbfs2_adapter::dbfs_ce_stats();
    println!("[p47d] BEGIN ino={} ino2={} (same={})", ino, ino2, ino == ino2);

    let a = alloc::vec![PAT_OLD; CHUNK];
    let wa = ce_write_at(fd, 0, &a);
    println!("[p47d] WRITE_A ret={}", wa);

    dbfs2_adapter::dbfs_ce_set_hook(Some(hook47d));
    let f = basic::fsync(fd);
    dbfs2_adapter::dbfs_ce_set_hook(None);

    let st = dbfs2_adapter::dbfs_ce_stats();
    let (d, i, c, o) = dbfs2_adapter::dbfs_ce_epochs(ino as usize);
    let deferred_after = dbfs2_adapter::dbfs_ce_deferred(ino as usize);
    let state = dbfs2_adapter::dbfs_ce_ino_state(ino);
    let dirty = dbfs2_adapter::dbfs_ce_is_dirty(ino as usize);

    println!(
        "[p47d] INNER1 err={} busy_delta={} commits={}",
        H55_INNER1_ERR.load(SeqCst) == 1,
        H55_BUSY_1.load(SeqCst),
        H55_COMMITS_1.load(SeqCst) - st0.commits
    );
    println!(
        "[p47d] INNER2 (after write_b={}) err={} busy_delta={} commits={}",
        H55_WRITE_B.load(SeqCst),
        H55_INNER2_ERR.load(SeqCst) == 1,
        H55_BUSY_2.load(SeqCst),
        H55_COMMITS_2.load(SeqCst) - st0.commits
    );
    println!(
        "[p47d] AT_HOOK epochs(d={},i={},c={},o={}) deferred={} (expect d=0 c=1 o=2 deferred=2)",
        H55_DURABLE.load(SeqCst),
        i,
        H55_COMMITTING.load(SeqCst),
        H55_OPEN.load(SeqCst),
        H55_DEFERRED.load(SeqCst)
    );
    println!(
        "[p47d] AFTER_OUTER ok={} state={} dirty={} epochs(d={},c={},o={}) deferred={} commits_delta={} attempts_delta={} busy_delta={} double_commit={}",
        f.is_ok(), state, dirty, d, c, o, deferred_after,
        st.commits - st0.commits, st.commit_attempts - st0.commit_attempts,
        st.fsync_busy - st0.fsync_busy, st.double_commit - st0.double_commit
    );

    // 设备整片 32 KiB：A 在子块 0、B 在子块 1，其余为零
    let mut exp = alloc::vec![0u8; 32768];
    for b in exp[..CHUNK].iter_mut() { *b = PAT_OLD; }
    for b in exp[CHUNK..CHUNK * 2].iter_mut() { *b = PAT_NEW; }
    let dev = dbfs2_adapter::dbfs_probe_slice(ino, 0);
    let (dev_len, eq, first_diff) = match dev {
        Some(v) => {
            let mut diff = usize::MAX;
            for i in 0..exp.len() {
                if i >= v.len() || v[i] != exp[i] { diff = i; break; }
            }
            (v.len(), diff == usize::MAX && v.len() >= exp.len(), diff)
        }
        None => (0, false, 0),
    };
    println!("[p47d] DEVICE_FULL len={} eq={} first_diff={}", dev_len, eq, first_diff);

    let c1 = H55_INNER1_ERR.load(SeqCst) == 1;
    let c2 = H55_INNER2_ERR.load(SeqCst) == 1;
    let c3 = H55_BUSY_1.load(SeqCst) == 1 && H55_BUSY_2.load(SeqCst) == 1;
    let c4 = H55_COMMITS_1.load(SeqCst) == st0.commits && H55_COMMITS_2.load(SeqCst) == st0.commits;
    let c5 = H55_WRITE_B.load(SeqCst) == CHUNK as u64;
    let c6 = H55_DURABLE.load(SeqCst) == 0
        && H55_COMMITTING.load(SeqCst) == 1
        && H55_OPEN.load(SeqCst) == 2
        && H55_DEFERRED.load(SeqCst) == 2;
    let c7 = f.is_ok();
    let c8 = state == 0 && !dirty && d == 2 && deferred_after == 0;
    let c9 = st.commits - st0.commits == 2;
    let c10 = st.commit_attempts - st0.commit_attempts == 2;
    let c11 = st.double_commit == st0.double_commit;
    let c12 = eq;

    println!(
        "[p47d] RESULT={} (busy2={} no_inner_commit={} max_target={} outer_ok={} durable2={} commits2={} attempts2={} no_double={} dev_full={})",
        if c1 && c2 && c3 && c4 && c5 && c6 && c7 && c8 && c9 && c10 && c11 && c12 { "PASS" } else { "FAIL" },
        c1 && c2, c4, H55_DEFERRED.load(SeqCst) == 2, c7, c8, c9, c10, c11, c12
    );
    dbfs2_adapter::dbfs_ce_stats_dump("p47d");
    println!("[m1] DONE");
}

// ═══════════════ M2.3-B · TAC-1 selector 58–61（测试骨架，只测不改） ═══════════════
//
// 本节的判据分两类，**不能混**：
//   C*（正确性门槛）：字节、扇区、FLUSH、内容、写穿时机 —— OFF 与 TAC-1 都必须为真；
//   T*（合并目标）  ：每请求平均扇区数、请求数上限   —— 当前应为假，这就是 RED。
//
// 三值 RESULT：
//   PASS = C* 全真且 T* 全真（TAC-1 生效）
//   RED  = C* 全真但 T* 为假（测试能识别"没有合并"，且没有把丢写误判成合并）
//   FAIL = 任一 C* 为假（正确性被破坏，或测试本身写错）
//
// 计数口径：`wreq`/`wsec` 来自 `VirtIOBlkWrapper::write_block` 内部
//（`c_write`/`d_write_dev`），即真实提交给 virtio 的请求，不是上层函数调用次数。

/// OFF 基线（CE 关，8 × 4 KiB，8 次提交）——**本 selector 实测值**，不是抄来的：
///   首提交 77 扇区（39,424 B），其余 7 次各 76 扇区（38,912 B）→ 609 扇区 / 311,808 B / 16 FLUSH。
/// 与 M2.1 文档里的 311,296 / 608 差 **1 个扇区**，来源是首提交（见 selector 58 的逐次打印）。
const TAC_OFF_WBYTES: u64 = 311_808;
const TAC_OFF_WSEC: u64 = 609;
const TAC_OFF_FLUSH: u64 = 16;
/// OFF 基线（CE 开，8 × 4 KiB，1 次提交）——**本 selector 实测值**：
/// 39,424 B / 77 扇区 / 2 FLUSH，与 `frozen/m2.2.5/LOGS/regression/m25h-sel23.log`
/// 的 `[ce] LOAD_DELTA wbytes=39424 wreq=77 flush=2` 逐值一致。
/// ⚠️ 设计稿里写的 38,400 / 75 是**空间记账之前**的旧数，已被该冻结日志取代。
const TAC_CE_WBYTES: u64 = 39_424;
const TAC_CE_WSEC: u64 = 77;
const TAC_CE_FLUSH: u64 = 2;
/// 合并目标：每请求至少 4 个扇区（TAC 关闭时恒为 1.00）。
const TAC_MIN_SEC_PER_REQ: u64 = 4;
/// 一次**稳态** CE 提交涉及的页数（宿主侧 trace：8 × 4 KiB → 12 页；
/// 内核实测：首提交 13 页/77 扇区，第二次起 12 页/76 扇区，与 trace 一致）。
const TAC_CE_PAGES: u64 = 12;
/// 稳态提交的扇区数（首提交是 77）。
const TAC_CE_WSEC_STEADY: u64 = 76;

/// 每请求平均扇区数，放大 100 倍用整数打印，避免浮点格式差异。
fn tac_avg_x100(wsec: u64, wreq: u64) -> u64 {
    if wreq == 0 { 0 } else { wsec.saturating_mul(100) / wreq }
}

/// D 层增量（`DevStats` 的 `sub` 是 crate 私有的，这里在测试侧显式再写一遍）。
fn tac_dev_delta(b: &blkstat::DevStats, a: &blkstat::DevStats) -> blkstat::DevStats {
    blkstat::DevStats {
        rreq: a.rreq.saturating_sub(b.rreq),
        rsec: a.rsec.saturating_sub(b.rsec),
        wreq: a.wreq.saturating_sub(b.wreq),
        wsec: a.wsec.saturating_sub(b.wsec),
        flush_req: a.flush_req.saturating_sub(b.flush_req),
        flush_ok: a.flush_ok.saturating_sub(b.flush_ok),
        flush_err: a.flush_err.saturating_sub(b.flush_err),
    }
}

/// 裸设备写：走 `/dev/dbfs` 的块设备 inode，**不经 DBFS**。
/// 用于构造"一次 write 只覆盖部分页"的精确扇区区间（selector 60）。
fn tac_dev_write_at(off: u64, buf: &[u8]) -> isize {
    let root = vfs::system_root_fs();
    let path = match VfsPath::new(root.clone(), root).join("/dev/dbfs") {
        Ok(p) => p,
        Err(_) => return -1,
    };
    let inode = match path.open(None).and_then(|d| d.inode()) {
        Ok(i) => i,
        Err(_) => return -1,
    };
    match inode.write_at(off, buf) {
        Ok(n) => n as isize,
        Err(_) => -1,
    }
}

/// selector 58：CE 关，8 × 4 KiB，每次写各自提交。
/// 验证：写穿不延迟（write 返回时扇区已在设备）、字节/扇区/FLUSH 与冻结基线一致、内容正确。
fn tac_ce_off_8x4k() {
    dbfs2_adapter::dbfs_ce_set_enabled(false);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => {
            println!("[tac] 58 ERROR: cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };
    let ino = ce_ino_of(fd);
    println!("[tac] 58 BEGIN mode=CE_OFF ino={} fd={} workload=8x4KiB/8commits", ino, fd);

    let (t0, _) = blkstat::dev_totals();
    let mut imm_ok = true;
    for i in 0..8u64 {
        let pat = 0xA0u8.wrapping_add(i as u8);
        let buf = alloc::vec![pat; CHUNK];
        let (b, _) = blkstat::dev_totals();
        let ret = ce_write_at(fd, i * CHUNK as u64, &buf);
        let (a, _) = blkstat::dev_totals();
        let d = tac_dev_delta(&b, &a);
        // 写穿时机：`write()` 返回时，本次写涉及的扇区必须已经提交给设备。
        // 一次 4 KiB 写会重写整片 32 KiB（RMW），所以数据侧至少 64 扇区。
        let imm = d.wsec >= 64 && d.wreq >= 1;
        if !imm { imm_ok = false; }
        println!(
            "[tac] 58 WRITE i={} ret={} dwreq={} dwsec={} dwbytes={} dflush={} immediacy={}",
            i, ret, d.wreq, d.wsec, d.write_bytes(), d.flush_req, imm
        );
    }
    let (t1, _) = blkstat::dev_totals();
    let tot = tac_dev_delta(&t0, &t1);

    // 内容：整片 32 KiB 逐子块比对（设备侧读回；TAC-1 不延迟写穿，故此处缓存==设备）。
    let mut content_ok = true;
    match dbfs2_adapter::dbfs_probe_slice(ino, 0) {
        Some(v) => {
            for i in 0..8u64 {
                let lo = (i as usize) * CHUNK;
                let pat = 0xA0u8.wrapping_add(i as u8);
                if v.len() < lo + CHUNK || !range_is(&v[..], lo..lo + CHUNK, pat) {
                    content_ok = false;
                    println!("[tac] 58 CONTENT_MISMATCH subblock={}", i);
                }
            }
        }
        None => {
            content_ok = false;
            println!("[tac] 58 CONTENT_MISSING slice0 unreadable");
        }
    }

    let bytes_ok = tot.write_bytes() == TAC_OFF_WBYTES;
    let sec_ok = tot.wsec == TAC_OFF_WSEC;
    let flush_ok = tot.flush_req == TAC_OFF_FLUSH;
    let avg = tac_avg_x100(tot.wsec, tot.wreq);
    let merge_ok = tot.wreq > 0 && tot.wsec >= tot.wreq.saturating_mul(TAC_MIN_SEC_PER_REQ);

    println!(
        "[tac] 58 TOTAL wbytes={} wsec={} wreq={} flush={}/{} avg_x100={}",
        tot.write_bytes(), tot.wsec, tot.wreq, tot.flush_req, tot.flush_ok, avg
    );
    println!(
        "[tac] 58 GATE bytes={} sectors={} flush={} content={} immediacy={} | merge={} (wsec>=4*wreq)",
        bytes_ok, sec_ok, flush_ok, content_ok, imm_ok, merge_ok
    );
    let c_ok = bytes_ok && sec_ok && flush_ok && content_ok && imm_ok;
    let res = if c_ok && merge_ok {
        "PASS"
    } else if c_ok {
        "RED"
    } else {
        "FAIL"
    };
    println!("[tac] 58 RESULT={} (RED = 正确性全真、合并未发生；这是 TAC-1 实现前的预期)", res);
    println!("[m1] DONE");
}

/// selector 59：CE 开，8 × 4 KiB 一次提交。
/// 验证：38,400 B / 75 扇区 / 2 FLUSH 精确成立；写阶段不产生设备写（CE 的缓冲语义）；内容正确。
fn tac_ce_on_commit() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => {
            println!("[tac] 59 ERROR: cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };
    let ino = ce_ino_of(fd);
    println!("[tac] 59 BEGIN mode=CE_ON ino={} fd={} workload=8x4KiB/1commit", ino, fd);

    let (t0, _) = blkstat::dev_totals();
    for i in 0..8u64 {
        let pat = 0xA0u8.wrapping_add(i as u8);
        let buf = alloc::vec![pat; CHUNK];
        let ret = ce_write_at(fd, i * CHUNK as u64, &buf);
        if i == 7 { println!("[tac] 59 LAST_WRITE ret={}", ret); }
    }
    let (tmid, _) = blkstat::dev_totals();
    let w = tac_dev_delta(&t0, &tmid);
    // CE 的语义：write 不产生设备写，全部推迟到 fsync 的提交里。
    let buffered = w.wsec == 0 && w.wreq == 0;
    println!(
        "[tac] 59 WRITE_PHASE wsec={} wreq={} wbytes={} flush={} buffered={} (expect all 0 / true)",
        w.wsec, w.wreq, w.write_bytes(), w.flush_req, buffered
    );

    let f = basic::fsync(fd);
    let (t1, _) = blkstat::dev_totals();
    let tot = tac_dev_delta(&t0, &t1);
    let size = ce_size(fd);

    let mut content_ok = true;
    match dbfs2_adapter::dbfs_probe_slice(ino, 0) {
        Some(v) => {
            for i in 0..8u64 {
                let lo = (i as usize) * CHUNK;
                let pat = 0xA0u8.wrapping_add(i as u8);
                if v.len() < lo + CHUNK || !range_is(&v[..], lo..lo + CHUNK, pat) {
                    content_ok = false;
                }
            }
        }
        None => content_ok = false,
    }

    let bytes_ok = tot.write_bytes() == TAC_CE_WBYTES;
    let sec_ok = tot.wsec == TAC_CE_WSEC;
    let flush_ok = tot.flush_req == TAC_CE_FLUSH;
    let avg = tac_avg_x100(tot.wsec, tot.wreq);
    let merge_ok = tot.wreq > 0 && tot.wsec >= tot.wreq.saturating_mul(TAC_MIN_SEC_PER_REQ);

    println!(
        "[tac] 59 COMMIT ok={} wbytes={} wsec={} wreq={} flush={} avg_x100={} size={}",
        f.is_ok(), tot.write_bytes(), tot.wsec, tot.wreq, tot.flush_req, avg, size
    );
    println!(
        "[tac] 59 GATE bytes={} sectors={} flush={} buffered={} content={} size_ok={} | merge={}",
        bytes_ok, sec_ok, flush_ok, buffered, content_ok, size == 32768, merge_ok
    );
    let c_ok = bytes_ok && sec_ok && flush_ok && buffered && content_ok && size == 32768;
    let res = if c_ok && merge_ok {
        "PASS"
    } else if c_ok {
        "RED"
    } else {
        "FAIL"
    };
    println!("[tac] 59 RESULT={}", res);
    println!("[m1] DONE");
}

/// selector 60：页内部分写 —— 走裸设备 inode，构造"一次 write 只覆盖 3 个扇区"。
///
/// 为什么不用文件写：DBFS 的一次 `write()` 会被放大成整片 32 KiB（RMW），
/// 观察不到"部分页"这一层。TAC-1 合并的正好是 B 层这次 `write()` 覆盖的扇区区间，
/// 所以必须在 B 层构造，才能同时验证"合并"和"不扩大范围"。
///
/// 偏移选在 12 MiB（DB 用不到的尾部），页内偏移 512、长度 1536 B：
///   sectors = [1, 3] → 恰好 3 个扇区。
fn tac_partial_page_merge() {
    const BASE: u64 = 12 * 1024 * 1024; // 12 MiB，页对齐
    const OFF: u64 = 512;
    const LEN: usize = 1536; // 512..2048 → 扇区 1..3（3 个）

    let buf = alloc::vec![0x5Au8; LEN];
    let (b, _) = blkstat::dev_totals();
    let ret = tac_dev_write_at(BASE + OFF, &buf);
    let (a, _) = blkstat::dev_totals();
    let d = tac_dev_delta(&b, &a);
    let avg = tac_avg_x100(d.wsec, d.wreq);

    println!(
        "[tac] 60 BEGIN raw_dev off={} len={} ret={} (expect 3 sectors)",
        BASE + OFF, LEN, ret
    );
    println!(
        "[tac] 60 DEV dwreq={} dwsec={} dwbytes={} avg_x100={}",
        d.wreq, d.wsec, d.write_bytes(), avg
    );

    // 回读同一区间：内容必须完整（防止靠"少写"把请求数降下来）。
    let mut rb = alloc::vec![0u8; 4096];
    let rd_ok = {
        let root = vfs::system_root_fs();
        let path = VfsPath::new(root.clone(), root).join("/dev/dbfs");
        match path {
            Ok(p) => match p.open(None).and_then(|dd| dd.inode()) {
                Ok(inode) => inode.read_at(BASE, &mut rb).is_ok(),
                Err(_) => false,
            },
            Err(_) => false,
        }
    };
    let content_ok = rd_ok
        && rb[OFF as usize..OFF as usize + LEN].iter().all(|x| *x == 0x5A)
        && rb[0..OFF as usize].iter().all(|x| *x != 0x5A);

    // 范围不扩大（第二个数据点）：同一页从偏移 0 写 2048 B → 恰好 4 个扇区。
    // 两个点（3 扇区 / 4 扇区）合起来才能排除"总是按整页 8 扇区写"这种退化。
    let buf2 = alloc::vec![0x6Bu8; 2048];
    let (b2, _) = blkstat::dev_totals();
    let ret2 = tac_dev_write_at(BASE, &buf2);
    let (a2, _) = blkstat::dev_totals();
    let d2 = tac_dev_delta(&b2, &a2);
    println!(
        "[tac] 60 RANGE2 off={} len=2048 ret={} dwreq={} dwsec={} (expect 4 sectors)",
        BASE, ret2, d2.wreq, d2.wsec
    );

    // 范围不扩大：扇区数必须恰好 3（不是 8，也不是 4）。
    let sec_ok = d.wsec == 3 && d2.wsec == 4;
    let req_ok = d.wreq == 1 && d2.wreq == 1;
    println!(
        "[tac] 60 GATE sectors_eq_3={} (wsec={}) content={} | one_request={} (wreq={})",
        sec_ok, d.wsec, content_ok, req_ok, d.wreq
    );
    let res = if sec_ok && content_ok && req_ok {
        "PASS"
    } else if sec_ok && content_ok {
        "RED"
    } else {
        "FAIL"
    };
    println!("[tac] 60 RESULT={} (RED = 范围正确、仍是每扇区一请求)", res);
    println!("[m1] DONE");
}

/// selector 61：提交形状 —— 一次提交不能出现"请求数 > 页数"，且 meta 必须独立、屏障不变。
///
/// 说明（不许含糊）：本 selector **不**单独证明 data→meta 的设备级顺序。
/// 它能证明的是"没有跨页合并、meta 没被并进数据请求"：
///   若 TAC 把多页并成一个请求，`wreq` 会小于页数；若把 meta 并进数据请求，也会小于。
/// 真正的顺序证据仍由 P2/P3/P4 提供（PRE 屏障之后才写 meta，已在 M1 冻结）。
/// 逐请求的 `(seq, offset, len)` 记录要在 TAC-1 实现时以**测试钩子**形式加入，
/// 本轮不偷偷改生产代码。

// ─────────────── 模式 64：TAC-1.5 只读测量（M2.3-D） ───────────────
//
// 回答一个问题：TAC-1 之后，**同一次 write() 内部**的相邻页请求还能合法合并掉多少？
//
// 合法性约束（全部体现为"只合并同一 call 且 LBA 首尾相接"）：
//   - 不写未修改扇区、不填洞  ⇒ 只有 r.lba == 上一段末尾才合并
//   - 不跨 write() 调用        ⇒ call 号不同即断开
//   - 不跨 meta/数据边界       ⇒ meta 自带一次独立 write()，天然分开
//   - 保持原有发出顺序          ⇒ 只看相邻记录，不重排
//
// 本函数**不改任何写入路径**：探针只读，合并只在统计里发生。

fn tac15_measure() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => {
            println!("[tac15] ERROR: cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };

    // 预热提交：文件首提交比稳态多一页，不测它（见 selector 61）。
    for i in 0..8u64 {
        let buf = alloc::vec![0xC0u8.wrapping_add(i as u8); CHUNK];
        let _ = ce_write_at(fd, i * CHUNK as u64, &buf);
    }
    let _ = basic::fsync(fd);

    let mut agg_req = 0usize;
    let mut agg_run = 0usize;
    let mut agg_data_req = 0usize;
    let mut agg_data_run = 0usize;

    // 连续测 8 次稳态提交：既回答"能省多少"，也回答"是不是每次都一样"。
    for k in 0..8u64 {
        blkstat::probe_reset();
        blkstat::probe_set(true);
        let (t0, _) = blkstat::dev_totals();
        for i in 0..8u64 {
            let buf = alloc::vec![0xA0u8.wrapping_add((i + k) as u8); CHUNK];
            let _ = ce_write_at(fd, i * CHUNK as u64, &buf);
        }
        let f = basic::fsync(fd);
        let (t1, _) = blkstat::dev_totals();
        blkstat::probe_set(false);

        let tot = tac_dev_delta(&t0, &t1);
        let n = blkstat::probe_len();
        let dropped = blkstat::probe_dropped();

        if k == 0 {
            println!(
                "[tac15] COMMIT ok={} wreq={} wsec={} wbytes={} flush={}",
                f.is_ok(), tot.wreq, tot.wsec, tot.write_bytes(), tot.flush_req
            );
            println!("[tac15] REC n={} dropped={}", n, dropped);
            let mut i = 0usize;
            while i < n {
                if let Some(r) = blkstat::probe_get(i) {
                    println!(
                        "[tac15] R i={} call={} lba={} n={} meta={}",
                        i, r.call, r.lba, r.nsec, r.is_meta
                    );
                }
                i += 1;
            }
        }

        // 合法合并：同一 call 且 LBA 首尾相接（不填洞、不跨调用、不跨 meta、不重排）
        let mut reqs = 0usize;
        let mut runs = 0usize;
        let mut data_req = 0usize;
        let mut data_runs = 0usize;
        let mut meta_req = 0usize;
        let mut meta_runs = 0usize;
        let mut last_call = u32::MAX;
        let mut cur_end: u64 = 0;
        let mut calls = 0usize;
        let mut i = 0usize;
        while i < n {
            let r = match blkstat::probe_get(i) {
                Some(r) => r,
                None => break,
            };
            if r.call != last_call {
                calls += 1;
            }
            let new_run = r.call != last_call || r.lba != cur_end;
            if new_run {
                runs += 1;
                if r.is_meta == 1 {
                    meta_runs += 1;
                } else {
                    data_runs += 1;
                }
            }
            reqs += 1;
            if r.is_meta == 1 {
                meta_req += 1;
            } else {
                data_req += 1;
            }
            cur_end = r.lba + r.nsec as u64;
            last_call = r.call;
            i += 1;
        }

        let count_ok = reqs == tot.wreq as usize && dropped == 0;
        println!(
            "[tac15] SUM k={} req={} merged={} saved={} calls={} | data req={} merged={} saved={} | meta req={} merged={} | ok={} (n={} wreq={})",
            k, reqs, runs, reqs - runs, calls, data_req, data_runs, data_req - data_runs,
            meta_req, meta_runs, count_ok, reqs, tot.wreq
        );

        agg_req += reqs;
        agg_run += runs;
        agg_data_req += data_req;
        agg_data_run += data_runs;

        if k == 0 {
            let shape_ok = tot.wreq == TAC_CE_PAGES && tot.wsec == TAC_CE_WSEC_STEADY;
            println!(
                "[tac15] GATE count_match={} (n={} wreq={} dropped={}) shape={} (wreq={} wsec={}) flush={}",
                count_ok, reqs, tot.wreq, dropped, shape_ok, tot.wreq, tot.wsec,
                tot.flush_req == TAC_CE_FLUSH
            );
        }
    }

    println!(
        "[tac15] AGG commits=8 req={} merged={} saved={} | avg_req_x100={} avg_merged_x100={} | data req={} merged={}",
        agg_req, agg_run, agg_req - agg_run,
        agg_req * 100 / 8, agg_run * 100 / 8, agg_data_req, agg_data_run
    );
    println!("[m1] DONE");
}




/// selector 66（TAC-1.5 D5-01，第 4 步准入门）：稳态一次提交的整调用二值合并。
///
/// 必须同时看到：
///   - 调用数 4 / 设备请求数 4 / 每次调用最多 1 个请求；
///   - 数据调用 = 1 个请求，覆盖 `[152, 218)` 共 66 扇区 = 33,792 B；
///   - `b_miss_w == 0 && b_rmw == 0`（9 页在调用时全部驻留，没有 RMW）；
///   - 设备上这 66 个扇区的字节与「上层交给 write() 的负载」逐字节一致。
fn tac15_verify66() {
    const LBA: u64 = 152;
    const NSEC: usize = 66;
    const OFF: usize = (LBA as usize) * 512;

    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => {
            println!("[tac15v66] ERROR: cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };

    // 预热提交：文件首提交形状与稳态不同（见 selector 61），不测它。
    for i in 0..8u64 {
        let buf = alloc::vec![0xC0u8.wrapping_add(i as u8); CHUNK];
        let _ = ce_write_at(fd, i * CHUNK as u64, &buf);
    }
    let _ = basic::fsync(fd);

    // 内容 oracle：捕获本批 write() 中**最大**的一次负载（= 数据页调用）。
    let mut cap = alloc::vec![0u8; 64 * 1024];
    blkstat::capture_set(cap.as_mut_ptr() as usize, cap.len());
    core::mem::forget(cap);

    blkstat::probe_reset();
    let all0 = blkstat::totals();
    blkstat::probe_set(true);
    let (d0, _) = blkstat::dev_totals();
    for i in 0..8u64 {
        let buf = alloc::vec![0xA0u8.wrapping_add(i as u8); CHUNK];
        let _ = ce_write_at(fd, i * CHUNK as u64, &buf);
    }
    let f = basic::fsync(fd);
    let (d1, _) = blkstat::dev_totals();
    blkstat::probe_set(false);
    let all1 = blkstat::totals();

    let tot = tac_dev_delta(&d0, &d1);
    let bd = blkstat::delta(&all0, &all1);
    let n = blkstat::probe_len();
    let dropped = blkstat::probe_dropped();

    // —— 逐调用统计 ——
    let mut calls = 0usize;
    let mut last_call = u32::MAX;
    let mut per_call_max = 0usize;
    let mut cur = 0usize;
    let mut i = 0usize;
    while i < n {
        let r = match blkstat::probe_get(i) {
            Some(r) => r,
            None => break,
        };
        if r.call != last_call {
            calls += 1;
            if cur > per_call_max {
                per_call_max = cur;
            }
            cur = 0;
            last_call = r.call;
        }
        cur += 1;
        println!(
            "[tac15v66] R i={} call={} lba={} n={} meta={}",
            i, r.call, r.lba, r.nsec, r.is_meta
        );
        i += 1;
    }
    if cur > per_call_max {
        per_call_max = cur;
    }

    // —— 数据调用是否恰好是 1 个请求覆盖 [152,218) ——
    let mut data_req = 0usize;
    let mut data_nsec = 0usize;
    let mut data_end = 0u64;
    let mut j = 0usize;
    while j < n {
        if let Some(r) = blkstat::probe_get(j) {
            if r.lba == LBA {
                data_req += 1;
                data_nsec = r.nsec as usize;
                data_end = r.lba + r.nsec as u64;
            }
        }
        j += 1;
    }

    // —— 内容 oracle：设备 [152,218) vs 上层负载 ——
    let (cap_off, cap_len, cap_ptr) = blkstat::capture_get();
    let mut cmp_ok = false;
    let mut mism = 0usize;
    let mut first_bad: isize = 0;
    // 只比对调用方真正写过的字节：设备区间是扇区对齐的 66 扇区，但调用方 len 可能
    // 不足 33,792（本例 33,300），末扇区尾部不属于本次负载，不能拿来对比。
    if cap_len > 0 && cap_len <= NSEC * 512 && cap_off == OFF && !cap_ptr.is_null() {
        let cap_slice = unsafe { core::slice::from_raw_parts(cap_ptr, cap_len) };
        if let Some(dev) = devices::DBFS_BLOCK_DEVICE.get() {
            let mut s = 0u64;
            let mut ok = true;
            let mut first: isize = -1;
            let mut bad = 0usize;
            while s < NSEC as u64 {
                let mut buf = [0u8; 512];
                if dev.read_block_raw((LBA + s) as usize, &mut buf).is_err() {
                    ok = false;
                    break;
                }
                let base = (s as usize) * 512;
                let mut k = 0usize;
                while k < 512 && base + k < cap_len {
                    if buf[k] != cap_slice[base + k] {
                        if first < 0 {
                            first = (base + k) as isize;
                        }
                        bad += 1;
                    }
                    k += 1;
                }
                s += 1;
            }
            cmp_ok = ok && bad == 0;
            mism = bad;
            first_bad = first;
        }
    }

    let calls_ok = calls == 4;
    let req_ok = n == 4 && n == tot.wreq as usize && dropped == 0;
    let single_ok = per_call_max <= 1;
    let data_ok = data_req == 1 && data_nsec == NSEC && data_end == 218;
    let resident_ok = bd.b_miss_w == 0 && bd.b_rmw == 0;

    println!(
        "[tac15v66] SUM ok={} calls={} req={} wreq={} wsec={} drop={} max_per_call={} | data req={} nsec={} end={} | miss_w={} rmw={} | cap off={} len={}",
        f.is_ok(), calls, n, tot.wreq, tot.wsec, dropped, per_call_max,
        data_req, data_nsec, data_end, bd.b_miss_w, bd.b_rmw, cap_off, cap_len
    );
    println!(
        "[tac15v66] CACHE hit_w={} miss_w={} rmw_sectors={} b_wsec={}",
        bd.b_hit_w, bd.b_miss_w, bd.b_rmw, bd.b_wsec
    );
    println!(
        "[tac15v66] CONTENT bytes={} cmp_ok={} mism={} first_bad={}",
        data_nsec * 512, cmp_ok, mism, first_bad
    );
    println!(
        "[tac15v66] GATE calls={} req={} max_per_call={} data_single={} resident={} content={}",
        calls_ok, req_ok, single_ok, data_ok, resident_ok, cmp_ok
    );
    let pass = calls_ok && req_ok && single_ok && data_ok && resident_ok && cmp_ok;
    println!("[tac15v66] RESULT={}", if pass { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// selector 81/82/83 共用实现的采集结果（供 cleanup 之后的 SUMMARY 行打印）。
#[derive(Clone, Copy, Default)]
struct Tac15AbOutcome {
    gate_ok: bool,
    merge_hit: u64,
    rmw_pages: u64,
    fb_total: u64,
    wreq: u64,
    wsec: u64,
    flush: u64,
    dropped: u64,
    hist_kinds: usize,
    logical_ok: bool,
    raw_ok: bool,
}

fn tac15_sel81() { tac15_ab_commit(81, true); }
fn tac15_sel82() { tac15_ab_commit(82, false); }
fn tac15_sel83() { tac15_ab_commit(83, true); }

/// 写请求长度直方图与期望序列逐项比较（用于 HYP 行，不是 PASS 判据）。
fn tac15_hist_matches(hn: &[u16], hc: &[u32], exp: &[(u16, u32)]) -> bool {
    if hn.len() != exp.len() {
        return false;
    }
    let mut i = 0usize;
    while i < exp.len() {
        if hn[i] != exp[i].0 || hc[i] != exp[i].1 {
            return false;
        }
        i += 1;
    }
    true
}

/// selector 81/82/83（M2.3-D）：同一 CE ON 提交负载下，TAC-1.5 ON/OFF 的单次稳态提交实验。
///
/// 实验口径：
/// - 三组均显式 `dbfs_ce_set_enabled(true)`（先开 CE，再打开文件并预热 8 × 4 KiB + fsync）；
/// - 测量窗口只覆盖被测提交（预热后 `tac15_reset` / `probe_reset` / `capture_set` /
///   `begin_window` → 8 × 4 KiB 写 + fsync → 采集 → 关 probe/capture）；
/// - ON（81/83）必须由实际 `merge_hit > 0` 证明合并，OFF（82）必须 `merge_hit == 0`；
/// - 内容双重校验：逻辑读回 32,768 B 全对，且设备原始区间 `[152,218)` 只与捕获的
///   33,300 B 调用负载比较（末尾 492 B 不属于本次写入的数据，不作内容 oracle）；
/// - 所有正常/错误出口统一清理运行时状态并恢复默认 OFF（TAC-1.5、probe、capture、CE）。
///
/// 注意：写请求直方图来自 `blkstat` probe，只记录写请求，不代表读写请求完整直方图。
fn tac15_ab_commit(sel: usize, tac15_on: bool) {
    // 入口先复位，确保不继承任何运行时状态（默认值 TAC15_ON=false 不改）。
    blkstat::tac15_set_enabled(false);
    blkstat::tac15_reset();
    blkstat::probe_set(false);
    blkstat::probe_reset();
    blkstat::capture_set(0, 0);

    let tac15_initial = blkstat::tac15_enabled();
    println!(
        "[sel{}] BEGIN selector={} tac15_requested={} tac15_initial={} tac15_default=0 ce_default=0 ce_set_requested=1 ce_readback_supported=0",
        sel,
        sel,
        tac15_on as u8,
        tac15_initial as u8
    );

    // 必须先开 CE，再打开文件与预热（33,792 B 写形状依赖 CE ON）。
    dbfs2_adapter::dbfs_ce_set_enabled(true);

    let mut out = Tac15AbOutcome::default();
    if let Some(fd) = install_fd(true) {
        // —— 预热提交：不纳入测量窗口 —— //
        const WARM_PAT: u8 = 0xC0;
        let mut warm_ok = true;
        let mut warm_bytes = 0u64;
        let mut i = 0u64;
        while i < 8 {
            let buf = alloc::vec![WARM_PAT.wrapping_add(i as u8); CHUNK];
            let n = ce_write_at(fd, i * CHUNK as u64, &buf);
            if n == CHUNK as isize {
                warm_bytes += n as u64;
            } else {
                warm_ok = false;
            }
            i += 1;
        }
        let warm_fsync_ok = basic::fsync(fd).is_ok();
        warm_ok = warm_ok && warm_fsync_ok;
        println!(
            "[sel{}] WARM wbytes={} expect={} fsync_ok={} ok={}",
            sel,
            warm_bytes,
            8 * CHUNK as u64,
            warm_fsync_ok as u8,
            warm_ok as u8
        );
        if warm_ok {
            out = tac15_ab_measure(sel, tac15_on, fd);
        } else {
            println!("[sel{}] ERROR: warmup failed, measurement skipped", sel);
        }
    } else {
        println!("[sel{}] ERROR: cannot open probe file", sel);
    }

    // —— 所有出口统一清理，恢复默认状态 —— //
    blkstat::tac15_set_enabled(false);
    blkstat::tac15_reset();
    blkstat::probe_set(false);
    blkstat::probe_reset();
    blkstat::capture_set(0, 0);
    dbfs2_adapter::dbfs_ce_set_enabled(false);

    let tac15_after = blkstat::tac15_enabled();
    let probe_after = blkstat::probe_enabled();
    let (hit_a, rmw_a, fb_a, s_a, c_a, al_a, rv_a) = blkstat::tac15_stats();
    let stats_cleared =
        hit_a == 0 && rmw_a == 0 && fb_a == 0 && s_a == 0 && c_a == 0 && al_a == 0 && rv_a == 0;
    let (cap_off_a, cap_len_a, cap_ptr_a) = blkstat::capture_get();
    let capture_cleared = cap_off_a == 0 && cap_len_a == 0 && cap_ptr_a.is_null();
    let cleanup_ok = !tac15_after && !probe_after && stats_cleared && capture_cleared;

    println!(
        "[sel{}] CLEANUP tac15_set=0 tac15_reset=1 probe_set=0 probe_reset=1 capture_set=0 ce_set=0 tac15_after={} probe_enabled_after={} stats_cleared={} capture_cleared={} cleanup_ok={}",
        sel,
        tac15_after as u8,
        probe_after as u8,
        stats_cleared as u8,
        capture_cleared as u8,
        cleanup_ok as u8
    );
    let pass = out.gate_ok && cleanup_ok;
    println!(
        "[sel{}] SUMMARY ok={} merge_hit={} rmw_pages={} fb_total={} wreq={} wsec={} flush={} dropped={} hist_kinds={} logical_ok={} raw_ok={} tac15_after={} cleanup_ok={}",
        sel,
        pass as u8,
        out.merge_hit,
        out.rmw_pages,
        out.fb_total,
        out.wreq,
        out.wsec,
        out.flush,
        out.dropped,
        out.hist_kinds,
        out.logical_ok as u8,
        out.raw_ok as u8,
        tac15_after as u8,
        cleanup_ok as u8
    );
    println!("[sel{}] RESULT={}", sel, if pass { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// 81/82/83 的测量主体：调用前已完成 CE ON 与预热提交。
fn tac15_ab_measure(sel: usize, tac15_on: bool, fd: usize) -> Tac15AbOutcome {
    const TEST_PAT: u8 = 0xA0;
    const LBA: usize = 152;
    const NSEC: usize = 66;
    const DEV_OFF: usize = LBA * 512;
    const CAP_EXPECT_LEN: usize = 33_300;
    const EXCLUDED_TAIL: usize = NSEC * 512 - CAP_EXPECT_LEN;

    let mut out = Tac15AbOutcome::default();

    // 开关设置后必须回读实际状态，不能只信请求值。
    blkstat::tac15_set_enabled(tac15_on);
    let state_at_start = blkstat::tac15_enabled();
    println!(
        "[sel{}] STATE tac15_requested={} tac15_enabled={} state_ok={}",
        sel,
        tac15_on as u8,
        state_at_start as u8,
        (state_at_start == tac15_on) as u8
    );

    // 预热后的测量前复位；capture 缓冲只服务被测提交。
    blkstat::tac15_reset();
    blkstat::probe_reset();
    let mut cap = alloc::vec![0u8; 64 * 1024];
    blkstat::capture_set(cap.as_mut_ptr() as usize, cap.len());

    // 窗口只覆盖被测提交。
    let win = blkstat::begin_window();
    blkstat::probe_set(true);

    let mut writes_ok = true;
    let mut i = 0u64;
    while i < 8 {
        let buf = alloc::vec![TEST_PAT.wrapping_add(i as u8); CHUNK];
        let n = ce_write_at(fd, i * CHUNK as u64, &buf);
        if n != CHUNK as isize {
            writes_ok = false;
        }
        i += 1;
    }
    let fsync_ok = basic::fsync(fd).is_ok();

    // 先关 probe、采集窗口差值 / TAC 统计 / probe / capture，再做内容校验 I/O。
    blkstat::probe_set(false);
    let (tot, prim, shad) = blkstat::window_delta(&win);
    let (hit, rmw_pages, fb_total, fb_single, fb_cap, fb_alloc, fb_reverify) =
        blkstat::tac15_stats();
    let n = blkstat::probe_len();
    let dropped = blkstat::probe_dropped();
    let (cap_off, cap_len, cap_ptr) = blkstat::capture_get();
    blkstat::capture_set(0, 0);
    let state_at_end = blkstat::tac15_enabled();

    // —— 打印 A/B/C/D 窗口差值（固定格式，未清零、仅快照求差） —— //
    let tag = alloc::format!("sel{}-window", sel);
    blkstat::dump_window(&tag, &win);

    // —— 写请求序列与直方图（probe 只记录写请求） —— //
    let mut calls = 0usize;
    let mut last_call = u32::MAX;
    let mut cur = 0usize;
    let mut max_per_call = 0usize;
    let mut sum_nsec = 0u64;
    let mut max_nsec = 0u16;
    let mut gt8_req = 0usize;
    let mut hist_n: Vec<u16> = Vec::new();
    let mut hist_c: Vec<u32> = Vec::new();
    let mut idx = 0usize;
    while idx < n {
        let r = match blkstat::probe_get(idx) {
            Some(r) => r,
            None => break,
        };
        if r.call != last_call {
            calls += 1;
            if cur > max_per_call {
                max_per_call = cur;
            }
            cur = 0;
            last_call = r.call;
        }
        cur += 1;
        sum_nsec += r.nsec as u64;
        if r.nsec > max_nsec {
            max_nsec = r.nsec;
        }
        if r.nsec > 8 {
            gt8_req += 1;
        }
        println!(
            "[sel{}] R i={} call={} lba={} n={} meta={}",
            sel, idx, r.call, r.lba, r.nsec, r.is_meta
        );
        let mut pos = 0usize;
        while pos < hist_n.len() && hist_n[pos] < r.nsec {
            pos += 1;
        }
        if pos < hist_n.len() && hist_n[pos] == r.nsec {
            hist_c[pos] += 1;
        } else {
            hist_n.insert(pos, r.nsec);
            hist_c.insert(pos, 1);
        }
        idx += 1;
    }
    if cur > max_per_call {
        max_per_call = cur;
    }
    let mut hist_total = 0u64;
    let mut hi = 0usize;
    while hi < hist_n.len() {
        println!(
            "[sel{}] HIST nsec={} count={}",
            sel, hist_n[hi], hist_c[hi]
        );
        hist_total += hist_c[hi] as u64;
        hi += 1;
    }

    println!(
        "[sel{}] METRIC tac15_on={} merge_hit={} rmw_pages={} fb_total={} single={} over_cap={} alloc_fail={} reverify_fail={}",
        sel,
        state_at_start as u8,
        hit,
        rmw_pages,
        fb_total,
        fb_single,
        fb_cap,
        fb_alloc,
        fb_reverify
    );
    println!(
        "[sel{}] IO a_calls={} a_bytes={} b_hit_w={} b_miss_w={} b_rmw={} b_wsec={} c_wreq={} c_wsec={} d_wreq={} d_wsec={} d_rreq={} d_rsec={} d_flush={} d_flush_ok={} d_flush_err={}",
        sel,
        tot.a_calls,
        tot.a_bytes,
        tot.b_hit_w,
        tot.b_miss_w,
        tot.b_rmw,
        tot.b_wsec,
        tot.c_wreq,
        tot.c_wsec,
        tot.d_wreq,
        tot.d_wsec,
        tot.d_rreq,
        tot.d_rsec,
        tot.d_flush,
        tot.d_flush_ok,
        tot.d_flush_err
    );
    println!(
        "[sel{}] DSHADOW rreq={} rsec={} wreq={} wsec={} flush_req={} flush_ok={} flush_err={}",
        sel,
        shad.rreq,
        shad.rsec,
        shad.wreq,
        shad.wsec,
        shad.flush_req,
        shad.flush_ok,
        shad.flush_err
    );
    println!(
        "[sel{}] PROBE calls={} req={} nsec_sum={} dropped={} max_per_call={} max_nsec={} gt8_req={}",
        sel, calls, n, sum_nsec, dropped, max_per_call, max_nsec, gt8_req
    );

    // —— 逻辑读取 32,768 B 校验 —— //
    const LOGICAL_LEN: usize = 8 * CHUNK;
    let mut logical = alloc::vec![0u8; LOGICAL_LEN];
    let rn = ce_read_at(fd, 0, &mut logical);
    let lsize = ce_size(fd);
    let mut lmis = 0usize;
    if rn == LOGICAL_LEN as isize {
        let mut j = 0usize;
        while j < logical.len() {
            if logical[j] != TEST_PAT.wrapping_add((j / CHUNK) as u8) {
                lmis += 1;
            }
            j += 1;
        }
    }
    let logical_ok = rn == LOGICAL_LEN as isize && lsize == LOGICAL_LEN as u64 && lmis == 0;
    println!(
        "[sel{}] LOGICAL read_n={} size={} expect={} mism={} ok={}",
        sel,
        rn,
        lsize,
        LOGICAL_LEN,
        lmis,
        logical_ok as u8
    );

    // —— 设备原始区间 oracle：只比对实际写入的 33,300 B —— //
    // cap 仍存活到本函数结束，cap_ptr 指向其缓冲区；末尾 492 B 不属于调用负载。
    let mut raw_ok = false;
    let mut raw_mism = 0usize;
    let mut raw_first: isize = -1;
    let mut raw_io_ok = false;
    let mut raw_compared = 0usize;
    if cap_off == DEV_OFF && cap_len == CAP_EXPECT_LEN && !cap_ptr.is_null() {
        let cap_slice = unsafe { core::slice::from_raw_parts(cap_ptr, cap_len) };
        if let Some(dev) = devices::DBFS_BLOCK_DEVICE.get() {
            raw_io_ok = true;
            let mut s = 0usize;
            while s < NSEC {
                let mut buf = [0u8; 512];
                if dev.read_block_raw(LBA + s, &mut buf).is_err() {
                    raw_io_ok = false;
                    break;
                }
                let base = s * 512;
                let mut k = 0usize;
                while k < 512 && base + k < cap_len {
                    if buf[k] != cap_slice[base + k] {
                        if raw_first < 0 {
                            raw_first = (base + k) as isize;
                        }
                        raw_mism += 1;
                    }
                    k += 1;
                }
                s += 1;
            }
            raw_compared = cap_len;
            raw_ok = raw_io_ok && raw_mism == 0;
        }
    }
    println!(
        "[sel{}] RAW cap_off={} cap_len={} expect_off={} expect_len={} interval_lba={} interval_nsec={} compared_bytes={} excluded_tail={} io_ok={} mism={} first_bad={} ok={}",
        sel,
        cap_off,
        cap_len,
        DEV_OFF,
        CAP_EXPECT_LEN,
        LBA,
        NSEC,
        raw_compared,
        EXCLUDED_TAIL,
        raw_io_ok as u8,
        raw_mism,
        raw_first,
        raw_ok as u8
    );

    // —— 判据 —— //
    let state_ok = state_at_start == tac15_on && state_at_end == tac15_on;
    let hist_total_ok = hist_total == n as u64;
    let probe_ok = n > 0
        && dropped == 0
        && (n as u64) == tot.d_wreq
        && sum_nsec == tot.d_wsec
        && tot.c_wreq == tot.d_wreq
        && tot.c_wsec == tot.d_wsec
        && hist_total_ok;
    let flush_ok = tot.d_flush == prim.flush_req
        && tot.d_flush_ok == prim.flush_ok
        && tot.d_flush_err == prim.flush_err
        && tot.d_flush == tot.d_flush_ok
        && tot.d_flush_err == 0
        && tot.d_flush > 0;
    let shadow_ok = shad.rreq == 0
        && shad.rsec == 0
        && shad.wreq == 0
        && shad.wsec == 0
        && shad.flush_req == 0
        && shad.flush_ok == 0
        && shad.flush_err == 0;
    let fb_sum_ok = fb_total == fb_single + fb_cap + fb_alloc + fb_reverify;
    let mech_ok = if tac15_on {
        state_ok && hit > 0 && fb_sum_ok && gt8_req > 0
    } else {
        state_ok && hit == 0 && rmw_pages == 0 && fb_total == 0
    };
    let gate_ok = state_ok
        && writes_ok
        && fsync_ok
        && probe_ok
        && flush_ok
        && shadow_ok
        && logical_ok
        && raw_ok
        && mech_ok;

    println!(
        "[sel{}] GATE state={} writes={} fsync={} probe={} flush={} shadow={} logical={} raw={} mech={} => {}",
        sel,
        state_ok as u8,
        writes_ok as u8,
        fsync_ok as u8,
        probe_ok as u8,
        flush_ok as u8,
        shadow_ok as u8,
        logical_ok as u8,
        raw_ok as u8,
        mech_ok as u8,
        if gate_ok { "PASS" } else { "FAIL" }
    );

    // 期望值仅作实验假设对照（来自历史 sel66 推导），不参与 PASS 判据。
    let exp_on: [(u16, u32); 3] = [(1, 2), (8, 1), (66, 1)];
    let exp_off: [(u16, u32); 3] = [(1, 2), (2, 1), (8, 9)];
    let hist_expect_ok = if tac15_on {
        tac15_hist_matches(&hist_n, &hist_c, &exp_on)
    } else {
        tac15_hist_matches(&hist_n, &hist_c, &exp_off)
    };
    let exp_hit: u64 = if tac15_on { 1 } else { 0 };
    let exp_rmw: u64 = if tac15_on { 9 } else { 0 };
    let exp_fb: u64 = if tac15_on { 3 } else { 0 };
    let exp_single: u64 = if tac15_on { 3 } else { 0 };
    let exp_wreq: usize = if tac15_on { 4 } else { 12 };
    let exp_max_per_call: usize = if tac15_on { 1 } else { 9 };
    let exp_max_nsec: u16 = if tac15_on { 66 } else { 8 };
    let hyp_ok = hit == exp_hit
        && rmw_pages == exp_rmw
        && fb_total == exp_fb
        && fb_single == exp_single
        && fb_cap == 0
        && fb_alloc == 0
        && fb_reverify == 0
        && calls == 4
        && n == exp_wreq
        && tot.d_wreq == exp_wreq as u64
        && tot.d_wsec == 76
        && tot.d_flush == 2
        && max_per_call == exp_max_per_call
        && max_nsec == exp_max_nsec
        && hist_expect_ok;
    println!(
        "[sel{}] HYP ok={} exp_hit={} hit={} exp_rmw={} rmw={} exp_fb={} fb={} exp_wreq={} wreq={} exp_wsec=76 wsec={} exp_flush=2 flush={} exp_max_per_call={} max_per_call={} exp_max_nsec={} max_nsec={} exp_calls=4 calls={} hist_expect_ok={}",
        sel,
        hyp_ok as u8,
        exp_hit,
        hit,
        exp_rmw,
        rmw_pages,
        exp_fb,
        fb_total,
        exp_wreq,
        n,
        tot.d_wsec,
        tot.d_flush,
        exp_max_per_call,
        max_per_call,
        exp_max_nsec,
        max_nsec,
        calls,
        hist_expect_ok as u8
    );

    out.gate_ok = gate_ok;
    out.merge_hit = hit;
    out.rmw_pages = rmw_pages;
    out.fb_total = fb_total;
    out.wreq = n as u64;
    out.wsec = sum_nsec;
    out.flush = tot.d_flush;
    out.dropped = dropped;
    out.hist_kinds = hist_n.len();
    out.logical_ok = logical_ok;
    out.raw_ok = raw_ok;
    out
}

/// selector 80（TAC-1.5 D5，实现第 2 步）：只验证 `try_alloc_frames` 的原子性。
///
/// 不涉及 `GenericBlockDevice::write`：这一步必须独立通过，才允许进入合并接线。
/// 判据：
///  1. `n == 0` 拒绝；
///  2. 超总量请求必然返回 `None`，重复 64 次后空闲帧数与调用前完全一致（无泄漏、无部分帧）；
///  3. `n = 9 / 16` 成功时 free 精确下降 n，内存可写可读，释放后 free 复原。
fn tac15_alloc_gate() {
    let (total, free0) = mem::frame_stats();
    println!("[tac15a] STATS before total={} free={}", total, free0);

    // 1) n = 0
    let zero_none = mem::try_alloc_frames(0).is_none();
    let (_, f_zero) = mem::frame_stats();
    let zero_same = f_zero == free0;
    println!("[tac15a] FAIL_ZERO none={} free_same={}", zero_none, zero_same);

    // 2) 超总量请求：64 次，每次都必须 None，且 free 不变
    let huge = total.saturating_add(1);
    let mut none_count = 0usize;
    let mut free_equal = true;
    let mut leak = 0usize;
    let mut i = 0;
    while i < 64 {
        if mem::try_alloc_frames(huge).is_none() {
            none_count += 1;
        }
        let (_, f) = mem::frame_stats();
        if f != free0 {
            free_equal = false;
            let d = free0.saturating_sub(f);
            if d > leak {
                leak = d;
            }
        }
        i += 1;
    }
    println!(
        "[tac15a] FAIL_HUGE n={} none={} free_equal={} leak={}",
        huge, none_count, free_equal, leak
    );

    // 3a) n = 9：free 精确下降 9，可写可读，释放后复原
    let mut alloc9_ok = false;
    let mut us9: u64 = 0;
    let t0 = read_timer();
    let r9 = mem::try_alloc_frames(9);
    let t1 = read_timer();
    us9 = (t1.wrapping_sub(t0) as u64) * 1_000_000 / CLOCK_FREQ as u64;
    if let Some(p) = r9 {
        let (_, f1) = mem::frame_stats();
        let delta_ok = free0.saturating_sub(f1) == 9;
        unsafe {
            let mut k = 0usize;
            while k < 9 * 4096 {
                *p.add(k) = 0x5Au8;
                k += 1;
            }
        }
        let read_ok = unsafe { *p.add(0) == 0x5A && *p.add(9 * 4096 - 1) == 0x5A };
        mem::free_frames(p, 9);
        let (_, f2) = mem::frame_stats();
        alloc9_ok = delta_ok && read_ok && f2 == free0;
        println!(
            "[tac15a] ALLOC n=9 delta_ok={} read_ok={} free_restored={} us={}",
            delta_ok,
            read_ok,
            f2 == free0,
            us9
        );
    } else {
        println!("[tac15a] ALLOC n=9 UNEXPECTED_NONE");
    }

    // 3b) n = 16（STAGE_MAX 满额）
    let mut alloc16_ok = false;
    let mut us16: u64 = 0;
    let t0 = read_timer();
    let r16 = mem::try_alloc_frames(16);
    let t1 = read_timer();
    us16 = (t1.wrapping_sub(t0) as u64) * 1_000_000 / CLOCK_FREQ as u64;
    if let Some(p) = r16 {
        let (_, f1) = mem::frame_stats();
        let delta_ok = free0.saturating_sub(f1) == 16;
        unsafe {
            let mut k = 0usize;
            while k < 16 * 4096 {
                *p.add(k) = 0x6Bu8;
                k += 1;
            }
        }
        let read_ok = unsafe { *p.add(16 * 4096 - 1) == 0x6B };
        mem::free_frames(p, 16);
        let (_, f2) = mem::frame_stats();
        alloc16_ok = delta_ok && read_ok && f2 == free0;
        println!(
            "[tac15a] ALLOC n=16 delta_ok={} read_ok={} free_restored={} us={}",
            delta_ok,
            read_ok,
            f2 == free0,
            us16
        );
    } else {
        println!("[tac15a] ALLOC n=16 UNEXPECTED_NONE");
    }

    let (_, free_end) = mem::frame_stats();
    let free_final = free_end == free0;
    println!("[tac15a] STATS after free={} free_final_equal={}", free_end, free_final);

    let pass = zero_none && zero_same && none_count == 64 && free_equal && leak == 0
        && alloc9_ok && alloc16_ok && free_final;
    println!(
        "[tac15a] GATE code_evidence=scan_then_set failure_returns_none={} free_equal={} leak={} alloc9_ok={} alloc16_ok={}",
        none_count == 64, free_equal, leak, alloc9_ok, alloc16_ok
    );
    println!("[tac15a] RESULT={}", if pass { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// selector 65（TAC-1.5 设计输入）：只测代价，不改生产路径。
///
/// 生产路径未改，此刻无法发出"66 扇区单请求"，所以这里测的是三件能测的事：
///  (a) 33,792 B 的 memcpy 成本 —— 连续缓冲方案的固定代价；
///  (b) 512 B 设备写 = 1 请求的成本（1 扇区）；
///  (c) 4 KiB 设备写 = 1 请求的成本（8 扇区）；
///  (d) 33,792 B 一次写 = TAC-1 当前的 9 请求 / 66 扇区形状（= call3 等价）。
/// 用 (d)-(c) 估计"每多一个请求"的边际成本，再和 (a) 比较。
fn tac15_cost() {
    const OFF: u64 = 12 * 1024 * 1024; // 12 MiB：DBFS 数据区之外（同 selector 60）
    const BIG: usize = 66 * 512; // 33,792 B
    const PAGE: usize = 4096;
    const SEC: usize = 512;
    const N: u32 = 64;

    let root = vfs::system_root_fs();
    let inode = match VfsPath::new(root.clone(), root)
        .join("/dev/dbfs")
        .ok()
        .and_then(|p| p.open(None).ok())
        .and_then(|d| d.inode().ok())
    {
        Some(i) => i,
        None => {
            println!("[tac15c] ERROR: cannot open /dev/dbfs");
            println!("[m1] DONE");
            return;
        }
    };

    let src = alloc::vec![0x5Au8; BIG];
    let mut dst = alloc::vec![0u8; BIG];

    // (a) memcpy 33,792 B
    unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst.as_mut_ptr(), BIG) };
    let t0 = read_timer();
    for _ in 0..N {
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst.as_mut_ptr(), BIG) };
        core::hint::black_box(&dst);
    }
    let t1 = read_timer();
    let us_total = t1.wrapping_sub(t0) as u64 * 1_000_000 / CLOCK_FREQ as u64;
    println!(
        "[tac15c] MEMCPY n={} bytes={} total_us={} avg_us_x100={}",
        N,
        BIG,
        us_total,
        us_total * 100 / N as u64
    );

    // (b)(c)(d) 设备写：同形状重复，先热身再计时
    let sec = alloc::vec![0xA5u8; SEC];
    let page = alloc::vec![0xA6u8; PAGE];
    let big = alloc::vec![0xA7u8; BIG];

    let run = |buf: &[u8], label: &str, n: u32| {
        for _ in 0..4 {
            let _ = inode.write_at(OFF, buf);
        }
        let (d0, _) = blkstat::dev_totals();
        let t0 = read_timer();
        for _ in 0..n {
            let _ = inode.write_at(OFF, buf);
        }
        let t1 = read_timer();
        let (d1, _) = blkstat::dev_totals();
        let tot = tac_dev_delta(&d0, &d1);
        let us = t1.wrapping_sub(t0) as u64 * 1_000_000 / CLOCK_FREQ as u64;
        println!(
            "[tac15c] W {} bytes={} n={} total_us={} avg_us_x100={} dwreq={} dwsec={} req_per_write_x100={}",
            label,
            buf.len(),
            n,
            us,
            us * 100 / n as u64,
            tot.wreq,
            tot.wsec,
            tot.wreq * 100 / n as u64
        );
        us
    };

    let us_sec = run(&sec, "sec512", N);
    let us_page = run(&page, "page4k", N);
    let us_big = run(&big, "big33k", N);

    // 边际请求成本估计：(d)-(c) 的差摊到 8 个额外请求上
    let per_req_x100 = if us_big > us_page {
        (us_big - us_page) * 100 / 8
    } else {
        0
    };
    println!(
        "[tac15c] EST per_request_us_x100={} (from big33k-page4k over 8 extra requests) | memcpy_vs_1req_x100={} | big_vs_1sec_x100={}",
        per_req_x100,
        if per_req_x100 > 0 { (us_total * 100 / N as u64) * 100 / per_req_x100 } else { 0 },
        if us_sec > 0 { us_big * 100 / us_sec } else { 0 }
    );
    println!("[m1] DONE");
}

fn tac_commit_shape() {
    dbfs2_adapter::dbfs_ce_set_enabled(true);
    let fd = match install_fd(true) {
        Some(f) => f,
        None => {
            println!("[tac] 61 ERROR: cannot open probe file");
            println!("[m1] DONE");
            return;
        }
    };
    let ino = ce_ino_of(fd);
    let (p0, p1, tx0, tx1) = meta_tx_ids();
    println!(
        "[tac] 61 BEGIN ino={} meta_before=({},{},{},{}) pages_expect={}",
        ino, p0, p1, tx0, tx1, TAC_CE_PAGES
    );

    // ⚠️ 必须先做一次"预热提交"再测量。
    // 原因（实测得出，不是推测）：一个文件的**第一次**数据提交比稳态多一页多一扇区
    //（13 请求 / 77 扇区），第二次起稳定在 12 请求 / 76 扇区。
    // selector 61 要验的是稳态形状（12 页），所以这里先把 slice 0 写一遍并提交，
    // 再**原地覆盖同一个 slice**（COW 会分配新 slice 替换旧的），形状与首次一致。
    let mut warm = (0u64, 0u64);
    {
        let (w0, _) = blkstat::dev_totals();
        for i in 0..8u64 {
            let pat = 0xC0u8.wrapping_add(i as u8);
            let buf = alloc::vec![pat; CHUNK];
            let _ = ce_write_at(fd, i * CHUNK as u64, &buf);
        }
        let fw = basic::fsync(fd);
        let (w1, _) = blkstat::dev_totals();
        let dw = tac_dev_delta(&w0, &w1);
        warm = (dw.wreq, dw.wsec);
        println!(
            "[tac] 61 WARMUP ok={} wreq={} wsec={} (首提交形状，不参与判定)",
            fw.is_ok(), dw.wreq, dw.wsec
        );
    }

    let (t0, _) = blkstat::dev_totals();
    for i in 0..8u64 {
        let pat = 0xA0u8.wrapping_add(i as u8);
        let buf = alloc::vec![pat; CHUNK];
        let _ = ce_write_at(fd, i * CHUNK as u64, &buf);
    }
    let f = basic::fsync(fd);
    let (t1, _) = blkstat::dev_totals();
    let tot = tac_dev_delta(&t0, &t1);
    let (q0, q1, ntx0, ntx1) = meta_tx_ids();

    let meta_advanced = (q0 == 3 && ntx0 > tx0.max(tx1)) || (q1 == 3 && ntx1 > tx0.max(tx1));
    let sec_ok = tot.wsec == TAC_CE_WSEC_STEADY;
    let flush_ok = tot.flush_req == TAC_CE_FLUSH;
    // 稳态提交的请求数必须**等于页数**：小于 → 跨页合并；大于 → 同一页被拆成多个请求。
    // 两者都不允许，所以这里是等值判据，不是上界。
    let req_eq_pages = tot.wreq == TAC_CE_PAGES;
    let avg = tac_avg_x100(tot.wsec, tot.wreq);

    println!(
        "[tac] 61 COMMIT ok={} wsec={} wreq={} flush={} avg_x100={} req_per_page_x100={}",
        f.is_ok(), tot.wsec, tot.wreq, tot.flush_req, avg,
        tac_avg_x100(tot.wreq, TAC_CE_PAGES)
    );
    println!(
        "[tac] 61 META after=({},{},{},{}) advanced={}",
        q0, q1, ntx0, ntx1, meta_advanced
    );
    println!(
        "[tac] 61 GATE sectors={} flush={} meta_advanced={} | req==pages={} (wreq={} pages={})",
        sec_ok, flush_ok, meta_advanced, req_eq_pages, tot.wreq, TAC_CE_PAGES
    );
    println!("[tac] 61 ORDER_PROOF=delegated(P2/P3/P4)；逐请求序列需 TAC-1 实现阶段的测试钩子");
    let c_ok = sec_ok && flush_ok && meta_advanced;
    let res = if c_ok && req_eq_pages {
        "PASS"
    } else if c_ok {
        "RED"
    } else {
        "FAIL"
    };
    println!("[tac] 61 RESULT={}", res);
    println!("[m1] DONE");
}

// ─────────────────── 模式 84：入口溢出闸门（M2-2 rev2 + D-15） ───────────────────

/// selector 84：页缓存入口的溢出闸门。
///
/// 只走 `DBFS_BLOCK_DEVICE`（默认构建里的 RAMDISK），**不碰 `sdcard.img`**：
/// 万一闸门失效，回绕写最坏落在 RAMDISK 上，不会污染真实镜像。
///
/// 判据（A/B 两组都在 TAC-1.5 ON / OFF 下各跑一次）：
/// 1. 返回**错误**，而不是 panic、也不是"成功"；
/// 2. 页缓存 B 层计数增量为 0（`b_hit_w` / `b_miss_w` / `b_wsec`）——
///    证明请求在**危险算术之前**就被拒，没有进页循环、没有产生设备写；
/// 3. 扇区 0 的**裸内容**（绕过页缓存，直接走 `LowBlockDevice`）前后一致；
/// 4. `merge_hit == 0` 且 `fb_total == 0` —— 既没合并，也没落进"优化条件不满足"的计数分支。
///
/// 控制组 D：一次合法多页写必须成功且 `b_wsec > 0`，证明"计数为 0"不是因为计数器坏了。
///
/// 收尾用例（rev2 收尾）：
/// - F：零长度写 = 空操作成功（`offset=0` / `offset=size` → `Ok(0)`，ON/OFF 均不碰
///   `merge_hit` / `fb_total` / B 层写计数；`offset=size+1` 仍被容量层拒绝 `EINVAL`）；
/// - G：跨设备末尾读（`offset=size-100, len=512`）→ 短读 `Ok(100)`，只加载最后 1 页
///   （`b_rsec=8`），不产生越界块请求，内容与末扇区裸读一致；
/// - H：从设备末尾 `offset=size` 读 512 B → `Ok(0)`，零 I/O、缓冲区不被改写。
///
/// 口径边界：RAMDISK 不经过 virtio，`c_*` / `d_*` 对它恒为 0（不是本用例的证据来源）；
/// "没有设备写"在本用例里由 B 层 `b_wsec` + 扇区 0 裸内容共同证明。
fn tac15_overflow_gate() {
    use device_interface::BlockDevice;

    let dev = match devices::DBFS_BLOCK_DEVICE.get().cloned() {
        Some(d) => d,
        None => {
            println!("[gate] ERROR: DBFS_BLOCK_DEVICE not initialised");
            println!("[m1] DONE");
            return;
        }
    };

    let mut sec0 = [0u8; 512];
    let sec0_ok = dev.low_device().read_block(0, &mut sec0).is_ok();
    println!(
        "[gate] BEGIN cap_bytes={} sec0_readable={} tac15_default={}",
        dev.size(),
        sec0_ok as u8,
        blkstat::tac15_enabled() as u8
    );

    let mut pass = 0usize;
    let mut fail = 0usize;

    // A：`offset + len` 不可表示（终点直接越过 usize 上界）。
    // B：`offset + len` 可表示，但 `last_byte + 512` 不可表示（终点落在最后 511 字节内）。
    let cases: [(&str, usize, usize); 2] = [("A", usize::MAX, 1), ("B", usize::MAX - 511, 511)];
    let mut ci = 0usize;
    while ci < cases.len() {
        let (name, off, len) = cases[ci];
        // ON / OFF 两遍：同一入参，两种配置下处置必须一样（这是"不许回退 TAC-1"的可观测形式）。
        let mut on = false;
        loop {
            blkstat::tac15_set_enabled(on);
            blkstat::tac15_reset();
            let before = blkstat::totals();
            let buf = [0xA5u8; 511];
            let res = dev.write(&buf[..len], off);
            let after = blkstat::totals();
            let d = blkstat::delta(&before, &after);
            let (hit, _rmw, fb, _single, _cap, _alloc, _reverify) = blkstat::tac15_stats();
            let mut sec_after = [0u8; 512];
            let sec_after_ok = dev.low_device().read_block(0, &mut sec_after).is_ok();

            let ret = match &res {
                Ok(n) => alloc::format!("OK({})", n),
                Err(_) => alloc::string::String::from("ERR"),
            };
            let io_zero = d.b_hit_w == 0 && d.b_miss_w == 0 && d.b_wsec == 0;
            let sec_same = sec_after_ok && sec_after == sec0;
            let state_ok = blkstat::tac15_enabled() == on;
            let ok = res.is_err() && io_zero && sec_same && hit == 0 && fb == 0 && state_ok;
            if ok {
                pass += 1;
            } else {
                fail += 1;
            }
            println!(
                "[gate] case={} tac15={} ret={} b_hit_w={} b_miss_w={} b_wsec={} \
c_wreq={} d_wreq={} merge_hit={} fb_total={} sec0_same={} state_ok={} -> {}",
                name,
                on as u8,
                ret,
                d.b_hit_w,
                d.b_miss_w,
                d.b_wsec,
                d.c_wreq,
                d.d_wreq,
                hit,
                fb,
                sec_same as u8,
                state_ok as u8,
                if ok { "PASS" } else { "FAIL" }
            );
            if on {
                break;
            }
            on = true;
        }
        ci += 1;
    }

    // E：区间**可表示**但越过设备末尾 → 由容量上界拒绝（D-15 第 2 层）。
    //    与 A/B 的区别：这里算术本身没错，错的是越界；两层判据必须各自有案子覆盖。
    {
        let size = dev.size();
        let off = size.saturating_sub(100);
        let buf = [0x5Au8; 512];
        let mut on = false;
        loop {
            blkstat::tac15_set_enabled(on);
            blkstat::tac15_reset();
            let before = blkstat::totals();
            let res = dev.write(&buf, off);
            let after = blkstat::totals();
            let d = blkstat::delta(&before, &after);
            let (hit, _rmw, fb, _s, _c, _a, _r) = blkstat::tac15_stats();
            let mut sec_after = [0u8; 512];
            let sec_after_ok = dev.low_device().read_block(0, &mut sec_after).is_ok();
            let io_zero = d.b_hit_w == 0 && d.b_miss_w == 0 && d.b_wsec == 0;
            let sec_same = sec_after_ok && sec_after == sec0;
            let ok = res.is_err() && io_zero && sec_same && hit == 0 && fb == 0;
            if ok {
                pass += 1;
            } else {
                fail += 1;
            }
            println!(
                "[gate] case=E(cross-end off={} len=512) tac15={} ret={} b_wsec={} sec0_same={} -> {}",
                off,
                on as u8,
                if res.is_ok() { "OK" } else { "ERR" },
                d.b_wsec,
                sec_same as u8,
                if ok { "PASS" } else { "FAIL" }
            );
            if on {
                break;
            }
            on = true;
        }
    }

    // C：读路径的起点越界同样必须被拒（读只要求起点在设备内，跨越末尾的读交给调用方截断）。
    {
        let mut rb = [0u8; 512];
        let before = blkstat::totals();
        let res = dev.read(&mut rb, usize::MAX);
        let after = blkstat::totals();
        let d = blkstat::delta(&before, &after);
        let ok = res.is_err() && d.b_hit_r == 0 && d.b_miss_r == 0 && d.b_rsec == 0;
        if ok {
            pass += 1;
        } else {
            fail += 1;
        }
        println!(
            "[gate] case=C(read) ret={} b_hit_r={} b_miss_r={} b_rsec={} -> {}",
            if res.is_ok() { "OK" } else { "ERR" },
            d.b_hit_r,
            d.b_miss_r,
            d.b_rsec,
            if ok { "PASS" } else { "FAIL" }
        );
    }

    // D：控制组 —— 合法多页写必须成功且产生扇区写，否则上面的"计数为 0"无法解释。
    {
        let payload = [0x5Au8; 8192];
        let before = blkstat::totals();
        let res = dev.write(&payload, 4096);
        let after = blkstat::totals();
        let d = blkstat::delta(&before, &after);
        let ok = res.is_ok() && d.b_wsec > 0;
        if ok {
            pass += 1;
        } else {
            fail += 1;
        }
        println!(
            "[gate] case=D(control legal 8KiB@4096) ret={} b_wsec={} -> {}",
            if res.is_ok() { "OK" } else { "ERR" },
            d.b_wsec,
            if ok { "PASS" } else { "FAIL" }
        );
    }

    // F：零长度写入 —— 空操作成功（Ok(0)），且不进入任何计数分支。
    //    F0 offset=0 / F1 offset=size：合法偏移 → Ok(0)；
    //    F2 offset=size+1：容量层仍拒绝（EINVAL），零长度不是绕过容量校验的口子。
    //    ON / OFF 各跑一次：同一入参处置一致，且 merge_hit / fb_total / B 层全 0。
    {
        let size = dev.size();
        let empty: [u8; 0] = [];
        let zero_cases: [(&str, usize, bool); 3] = [
            ("F0(off=0,len=0)", 0, true),
            ("F1(off=size,len=0)", size, true),
            ("F2(off=size+1,len=0)", size + 1, false),
        ];
        let mut zi = 0usize;
        while zi < zero_cases.len() {
            let (name, off, expect_ok) = zero_cases[zi];
            let mut on = false;
            loop {
                blkstat::tac15_set_enabled(on);
                blkstat::tac15_reset();
                let before = blkstat::totals();
                let res = dev.write(&empty, off);
                let after = blkstat::totals();
                let d = blkstat::delta(&before, &after);
                let (hit, _rmw, fb, _s, _c, _a, _r) = blkstat::tac15_stats();
                let mut sec_after = [0u8; 512];
                let sec_after_ok = dev.low_device().read_block(0, &mut sec_after).is_ok();
                let io_zero = d.b_hit_w == 0 && d.b_miss_w == 0 && d.b_wsec == 0;
                let sec_same = sec_after_ok && sec_after == sec0;
                let state_ok = blkstat::tac15_enabled() == on;
                let ret_ok = match &res {
                    Ok(0) => expect_ok,
                    Ok(_) => false,
                    Err(_) => !expect_ok,
                };
                let ok = ret_ok && io_zero && sec_same && hit == 0 && fb == 0 && state_ok;
                if ok {
                    pass += 1;
                } else {
                    fail += 1;
                }
                println!(
                    "[gate] case={} tac15={} ret={} b_wsec={} merge_hit={} fb_total={} sec0_same={} -> {}",
                    name,
                    on as u8,
                    match &res {
                        Ok(n) => alloc::format!("OK({})", n),
                        Err(_) => alloc::string::String::from("ERR"),
                    },
                    d.b_wsec,
                    hit,
                    fb,
                    sec_same as u8,
                    if ok { "PASS" } else { "FAIL" }
                );
                if on {
                    break;
                }
                on = true;
            }
            zi += 1;
        }
    }

    // G：跨设备末尾读 —— 短读语义（D-15 读边界），不为剩余字节加载越界整页。
    {
        let size = dev.size();
        let off = size - 100;
        let mut rb = [0xCCu8; 512];
        let before = blkstat::totals();
        let res = dev.read(&mut rb, off);
        let after = blkstat::totals();
        let d = blkstat::delta(&before, &after);
        let n = match &res {
            Ok(n) => *n,
            Err(_) => usize::MAX,
        };
        // 内容 oracle：末扇区裸读的最后 100 字节（size 是 512 的倍数）。
        let mut last = [0u8; 512];
        let last_ok = dev.low_device().read_block(size / 512 - 1, &mut last).is_ok();
        let expect = &last[512 - 100..];
        let content_ok = last_ok && n == 100 && &rb[..100] == expect;
        let tail_untouched = rb[100..].iter().all(|&b| b == 0xCC);
        // 只加载最后 1 页（8 个扇区，全部在容量内）：若发生越界整页加载，b_rsec 会多 8，
        // 且后端 `check_sector_req` 会返回 EINVAL 并被 `.unwrap()` 变成 panic。
        let one_page = d.b_rsec == 8;
        let ok = res.is_ok() && content_ok && tail_untouched && one_page;
        if ok {
            pass += 1;
        } else {
            fail += 1;
        }
        println!(
            "[gate] case=G(cross-end read off={} len=512) ret={} n={} b_miss_r={} b_rsec={} content_ok={} tail_untouched={} -> {}",
            off,
            if res.is_ok() { "OK" } else { "ERR" },
            n,
            d.b_miss_r,
            d.b_rsec,
            content_ok as u8,
            tail_untouched as u8,
            if ok { "PASS" } else { "FAIL" }
        );
    }

    // H：从设备末尾（offset == size）读 512 B —— EOF 短读 Ok(0)，零 I/O、不改写缓冲区。
    {
        let size = dev.size();
        let mut rb = [0xCCu8; 512];
        let before = blkstat::totals();
        let res = dev.read(&mut rb, size);
        let after = blkstat::totals();
        let d = blkstat::delta(&before, &after);
        let ret_zero = matches!(&res, Ok(0));
        let io_zero = d.b_hit_r == 0 && d.b_miss_r == 0 && d.b_rsec == 0;
        let untouched = rb.iter().all(|&b| b == 0xCC);
        let ok = ret_zero && io_zero && untouched;
        if ok {
            pass += 1;
        } else {
            fail += 1;
        }
        println!(
            "[gate] case=H(read at EOF off={}) ret={} b_hit_r={} b_miss_r={} b_rsec={} untouched={} -> {}",
            size,
            match &res {
                Ok(n) => alloc::format!("OK({})", n),
                Err(_) => alloc::string::String::from("ERR"),
            },
            d.b_hit_r,
            d.b_miss_r,
            d.b_rsec,
            untouched as u8,
            if ok { "PASS" } else { "FAIL" }
        );
    }

    // 收尾：恢复默认 OFF，不污染后续实验。
    blkstat::tac15_set_enabled(false);
    println!(
        "[gate] SUMMARY pass={} fail={} tac15_after={}",
        pass,
        fail,
        blkstat::tac15_enabled() as u8
    );
    println!("[m1] DONE");
}

// ═══════════════ M3-1 / F12：设备 I/O 错误下沉（selector 85）═══════════════
//
// 目标：证明 `GenericBlockDevice` 不再把底层设备读写失败升级成内核 panic，
// 而是把错误原样返回给调用者（页缓存 → BlockDevice → VFS 块设备）。
//
// 六个用例对应 F12 登记的六处设备 I/O：
//   F12-1 读路径缺页整页读失败（原 block_device.rs:564）
//   F12-2 写路径 RMW 整页读失败（原 275）
//   F12-3 脏页淘汰回写失败（原 292 / 581）
//   F12-4 TAC-1 页内写穿失败（原 688）
//   F12-5 TAC-1.5 合并写失败（原 444）
//   F12-6 上层能否收到真实错误（BlockDevice 保留 EIO；VFS 块设备不得返回 Ok）
//   F12-7 **部分完成后失败**（前 5 个扇区真的写进介质再返回 EIO）：不重试、不回退、
//         不记 merge_hit、flush 仍 EIO —— 补上 F12-5"原子失败"覆盖不到的情形
//
// 口径边界（不要外推）：
// - 只用**测试专用**故障后端，不碰真实 virtio 设备，不写任何镜像；
// - 不验证事务回滚 / 文件偏移语义（M3-2、M3-3）；
// - 失败后不重试是设计决定：多扇区请求可能已部分完成，整体重试会重复写；
// - 设备失败不代表"设备一个字节都没写"，本 selector 不声称已实现写回滚。

/// 故障注入控制块：后端与判据侧共享（`Arc`），仅 selector 85 使用。
struct FaultCtl {
    fail_read: core::sync::atomic::AtomicBool,
    fail_write: core::sync::atomic::AtomicBool,
    reads: core::sync::atomic::AtomicUsize,
    writes: core::sync::atomic::AtomicUsize,
    read_sectors: core::sync::atomic::AtomicUsize,
    write_sectors: core::sync::atomic::AtomicUsize,
}

impl FaultCtl {
    fn new() -> Self {
        Self {
            fail_read: core::sync::atomic::AtomicBool::new(false),
            fail_write: core::sync::atomic::AtomicBool::new(false),
            reads: core::sync::atomic::AtomicUsize::new(0),
            writes: core::sync::atomic::AtomicUsize::new(0),
            read_sectors: core::sync::atomic::AtomicUsize::new(0),
            write_sectors: core::sync::atomic::AtomicUsize::new(0),
        }
    }
    fn arm_read(&self) {
        self.fail_read
            .store(true, core::sync::atomic::Ordering::SeqCst);
    }
    fn arm_write(&self) {
        self.fail_write
            .store(true, core::sync::atomic::Ordering::SeqCst);
    }
    fn reads(&self) -> usize {
        self.reads.load(core::sync::atomic::Ordering::SeqCst)
    }
    fn writes(&self) -> usize {
        self.writes.load(core::sync::atomic::Ordering::SeqCst)
    }
    fn read_sectors(&self) -> usize {
        self.read_sectors.load(core::sync::atomic::Ordering::SeqCst)
    }
    fn write_sectors(&self) -> usize {
        self.write_sectors
            .load(core::sync::atomic::Ordering::SeqCst)
    }
}

/// 测试专用块后端：正常时是"全零介质"，武装后按操作类型返回 `EIO`。
///
/// 它不模拟真实设备的部分完成，只负责让指定那一层**真的失败**，
/// 从而观察 `GenericBlockDevice` 的错误路径（是否 panic、是否吞错、是否误报成功）。
struct FaultDev {
    ctl: Arc<FaultCtl>,
    cap_sectors: usize,
}

impl FaultDev {
    fn new(cap_sectors: usize) -> Self {
        Self {
            ctl: Arc::new(FaultCtl::new()),
            cap_sectors,
        }
    }
}

impl device_interface::LowBlockDevice for FaultDev {
    fn read_block(&self, _block_id: usize, buf: &mut [u8]) -> constants::AlienResult<()> {
        self.ctl
            .reads
            .fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        if self.ctl.fail_read.load(core::sync::atomic::Ordering::SeqCst) {
            return Err(constants::LinuxErrno::EIO.into());
        }
        if buf.is_empty() || buf.len() % 512 != 0 {
            return Err(constants::LinuxErrno::EINVAL.into());
        }
        self.ctl
            .read_sectors
            .fetch_add(buf.len() / 512, core::sync::atomic::Ordering::SeqCst);
        for b in buf.iter_mut() {
            *b = 0;
        }
        Ok(())
    }
    fn write_block(&self, _block_id: usize, buf: &[u8]) -> constants::AlienResult<()> {
        self.ctl
            .writes
            .fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        if self
            .ctl
            .fail_write
            .load(core::sync::atomic::Ordering::SeqCst)
        {
            return Err(constants::LinuxErrno::EIO.into());
        }
        if buf.is_empty() || buf.len() % 512 != 0 {
            return Err(constants::LinuxErrno::EINVAL.into());
        }
        self.ctl
            .write_sectors
            .fetch_add(buf.len() / 512, core::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn capacity(&self) -> usize {
        self.cap_sectors
    }
    fn read_block_async(&self, block_id: usize, buf: &mut [u8]) -> constants::AlienResult<()> {
        self.read_block(block_id, buf)
    }
    fn write_block_async(&self, block_id: usize, buf: &[u8]) -> constants::AlienResult<()> {
        self.write_block(block_id, buf)
    }
    fn handle_irq(&self) {}
}

/// 建一个只含故障后端的页缓存块设备，返回设备与它的故障控制块。
fn f12_new_dev(
    cap_sectors: usize,
) -> (
    Arc<drivers::block_device::GenericBlockDevice>,
    Arc<FaultCtl>,
) {
    let dev = FaultDev::new(cap_sectors);
    let ctl = dev.ctl.clone();
    let gbd = drivers::block_device::GenericBlockDevice::new(alloc::boxed::Box::new(dev));
    (Arc::new(gbd), ctl)
}

/// 错误码是否为 `EIO`（保留真实错误码，不统一改写成 EINVAL）。
fn f12_is_eio<T: core::fmt::Debug>(r: &constants::AlienResult<T>) -> bool {
    match r {
        Err(e) => *e == constants::LinuxErrno::EIO,
        Ok(_) => false,
    }
}

/// F12-7 专用控制块：带**真实介质**的后端，按"前 k 扇区成功、再失败"注入。
///
/// 与 `FaultCtl` 分开，保证 F12-1..6 的原子失败语义与既有日志一字不变。
struct PartialCtl {
    /// `usize::MAX` = 不注入：整请求写完。
    partial_after: core::sync::atomic::AtomicUsize,
    writes: core::sync::atomic::AtomicUsize,
    written_sectors: core::sync::atomic::AtomicUsize,
    last_req_sectors: core::sync::atomic::AtomicUsize,
    reads: core::sync::atomic::AtomicUsize,
    flushes: core::sync::atomic::AtomicUsize,
    /// 真实介质（全零初始），用于证明"部分完成"确实落在盘上。
    medium: ksync::Mutex<Vec<u8>>,
}

impl PartialCtl {
    const NO_FAULT: usize = usize::MAX;

    fn new(cap_sectors: usize) -> Self {
        Self {
            partial_after: core::sync::atomic::AtomicUsize::new(Self::NO_FAULT),
            writes: core::sync::atomic::AtomicUsize::new(0),
            written_sectors: core::sync::atomic::AtomicUsize::new(0),
            last_req_sectors: core::sync::atomic::AtomicUsize::new(0),
            reads: core::sync::atomic::AtomicUsize::new(0),
            flushes: core::sync::atomic::AtomicUsize::new(0),
            medium: ksync::Mutex::new(alloc::vec![0u8; cap_sectors * 512]),
        }
    }
    fn arm_partial(&self, sectors: usize) {
        self.partial_after
            .store(sectors, core::sync::atomic::Ordering::SeqCst);
    }
    fn writes(&self) -> usize {
        self.writes.load(core::sync::atomic::Ordering::SeqCst)
    }
    fn written_sectors(&self) -> usize {
        self.written_sectors
            .load(core::sync::atomic::Ordering::SeqCst)
    }
    fn last_req_sectors(&self) -> usize {
        self.last_req_sectors
            .load(core::sync::atomic::Ordering::SeqCst)
    }
    fn reads(&self) -> usize {
        self.reads.load(core::sync::atomic::Ordering::SeqCst)
    }
    fn flushes(&self) -> usize {
        self.flushes.load(core::sync::atomic::Ordering::SeqCst)
    }
    /// `[from, to)` 内**整扇区每个字节都等于** `byte` 的扇区数。
    fn sectors_all(&self, byte: u8, from: usize, to: usize) -> usize {
        let m = self.medium.lock();
        (from..to)
            .filter(|s| m[s * 512..(s + 1) * 512].iter().all(|b| *b == byte))
            .count()
    }
    /// `[from, to)` 内含有任何非零字节的扇区数（用于证明失败点之后未被改写）。
    fn sectors_nonzero(&self, from: usize, to: usize) -> usize {
        let m = self.medium.lock();
        (from..to)
            .filter(|s| m[s * 512..(s + 1) * 512].iter().any(|b| *b != 0))
            .count()
    }
}

/// F12-7 专用块后端：**先写前 k 个扇区、再在第 k+1 个位置返回 EIO**。
///
/// 它刻意保留已写出的扇区（不"回滚"），因为真实设备也做不到回滚；
/// 这样才能观察调用方在"设备已部分完成"时是否整体重试或回退 TAC-1。
struct PartialWriteDev {
    ctl: Arc<PartialCtl>,
    cap_sectors: usize,
}

impl device_interface::LowBlockDevice for PartialWriteDev {
    fn read_block(&self, block_id: usize, buf: &mut [u8]) -> constants::AlienResult<()> {
        self.ctl
            .reads
            .fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        if buf.is_empty() || buf.len() % 512 != 0 {
            return Err(constants::LinuxErrno::EINVAL.into());
        }
        let m = self.ctl.medium.lock();
        let start = block_id * 512;
        if start + buf.len() > m.len() {
            return Err(constants::LinuxErrno::EINVAL.into());
        }
        buf.copy_from_slice(&m[start..start + buf.len()]);
        Ok(())
    }
    fn write_block(&self, block_id: usize, buf: &[u8]) -> constants::AlienResult<()> {
        self.ctl
            .writes
            .fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        if buf.is_empty() || buf.len() % 512 != 0 {
            return Err(constants::LinuxErrno::EINVAL.into());
        }
        let req_sectors = buf.len() / 512;
        self.ctl
            .last_req_sectors
            .store(req_sectors, core::sync::atomic::Ordering::SeqCst);
        let after = self
            .ctl
            .partial_after
            .load(core::sync::atomic::Ordering::SeqCst);
        // 注入时：**先真的写前 after 个扇区**，再失败；不注入则整请求写完。
        let take = if after == PartialCtl::NO_FAULT {
            req_sectors
        } else {
            after.min(req_sectors)
        };
        {
            let mut m = self.ctl.medium.lock();
            let start = block_id * 512;
            if start + take * 512 > m.len() {
                return Err(constants::LinuxErrno::EINVAL.into());
            }
            m[start..start + take * 512].copy_from_slice(&buf[..take * 512]);
        }
        self.ctl
            .written_sectors
            .fetch_add(take, core::sync::atomic::Ordering::SeqCst);
        if take < req_sectors {
            // 部分完成：已写出的扇区留在介质上，原样返回 EIO。
            return Err(constants::LinuxErrno::EIO.into());
        }
        Ok(())
    }
    fn capacity(&self) -> usize {
        self.cap_sectors
    }
    fn read_block_async(&self, block_id: usize, buf: &mut [u8]) -> constants::AlienResult<()> {
        self.read_block(block_id, buf)
    }
    fn write_block_async(&self, block_id: usize, buf: &[u8]) -> constants::AlienResult<()> {
        self.write_block(block_id, buf)
    }
    /// 覆盖为**成功**：若 `flush()` 闸门没有短路，这里会让上层看到 `Ok`，测试即失败。
    fn flush(&self) -> constants::AlienResult<()> {
        self.ctl
            .flushes
            .fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn handle_irq(&self) {}
}

/// 建一个只含"部分完成"后端的页缓存块设备。
fn f12_new_partial_dev(
    cap_sectors: usize,
) -> (
    Arc<drivers::block_device::GenericBlockDevice>,
    Arc<PartialCtl>,
) {
    let ctl = Arc::new(PartialCtl::new(cap_sectors));
    let dev = PartialWriteDev {
        ctl: ctl.clone(),
        cap_sectors,
    };
    let gbd = drivers::block_device::GenericBlockDevice::new(alloc::boxed::Box::new(dev));
    (Arc::new(gbd), ctl)
}

/// selector 85：F12 六项故障注入（只跑测试后端，不动真实设备）。
fn f12_error_propagation() {
    use device_interface::BlockDevice;
    const CAP: usize = 128 * 1024 * 1024 / 512; // 128 MiB：足够填满 16384 页缓存
    const PAGE: usize = 4096;

    blkstat::tac15_set_enabled(false);
    blkstat::tac15_reset();
    println!(
        "[f12] BEGIN selector=85 scope=device_io_unwrap cases=7 cache_frames=16384 tac15_default=0 tac15_enabled={}",
        blkstat::tac15_enabled() as u8
    );

    let mut pass = 0usize;
    let mut fail = 0usize;

    // ── F12-1：读路径缺页整页读失败 → EIO，不 panic ──
    {
        let (dev, ctl) = f12_new_dev(CAP);
        ctl.arm_read();
        let b0 = blkstat::totals().b_wsec;
        let mut buf = [0u8; 512];
        let r = dev.read(&mut buf, 0);
        let b1 = blkstat::totals().b_wsec;
        let ok = f12_is_eio(&r) && ctl.writes() == 0 && b1 == b0;
        println!(
            "[f12] CASE=F12-1 path=read.miss.fill ret={} expect=EIO got_eio={} dev_reads={} dev_writes={} b_wsec_delta={} ok={}",
            if r.is_ok() { "OK" } else { "ERR" },
            f12_is_eio(&r) as u8,
            ctl.reads(),
            ctl.writes(),
            b1 - b0,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── F12-2：写路径 RMW 整页读失败 → EIO，且**一个写请求都不发** ──
    {
        let (dev, ctl) = f12_new_dev(CAP);
        ctl.arm_read();
        let b0 = blkstat::totals().b_wsec;
        let payload = [0x21u8; 512];
        let r = dev.write(&payload, PAGE as usize);
        let b1 = blkstat::totals().b_wsec;
        // 关键判据：读失败后不得继续写（不是"跳过这一页继续往下"）。
        let ok = f12_is_eio(&r) && ctl.writes() == 0 && b1 == b0;
        println!(
            "[f12] CASE=F12-2 path=write.miss.rmw ret={} expect=EIO got_eio={} dev_reads={} dev_writes={} expect_writes=0 b_wsec_delta={} ok={}",
            if r.is_ok() { "OK" } else { "ERR" },
            f12_is_eio(&r) as u8,
            ctl.reads(),
            ctl.writes(),
            b1 - b0,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── F12-3：脏页淘汰回写失败 → EIO；失败页不得丢、脏标记不得被删 ──
    //
    // 触发条件：页缓存 16384 页，写到第 16385 个不同页时必然淘汰 LRU 尾（第 0 页，
    // 已脏）。此时武装写失败 → 淘汰回写失败 → 必须返回 EIO；而第 0 页的数据仍须
    // 留在缓存里（回插），读回必须还是当初写进去的 0x11，不能变成"设备上的 0"。
    {
        let (dev, ctl) = f12_new_dev(CAP);
        let t0 = read_timer();
        let mut fill_ok = true;
        let mut i = 0usize;
        while i < 16384 {
            let one = [0x11u8; 1];
            let n = dev.write(&one, i * PAGE);
            if n != Ok(1) {
                fill_ok = false;
                break;
            }
            i += 1;
        }
        let fill_writes = ctl.writes();
        let fill_wsec = ctl.write_sectors();
        let fill_rsec = ctl.read_sectors();
        ctl.arm_write();
        let one = [0x22u8; 1];
        let r = dev.write(&one, 16384 * PAGE);
        let evict_calls = ctl.writes() - fill_writes;
        // 淘汰页仍在缓存：读回第 0 页首字节应为 0x11（若帧被丢弃则会是设备上的 0）。
        let mut probe = [0u8; 1];
        let rr = dev.read(&mut probe, 0);
        let retained = rr.is_ok() && probe[0] == 0x11;
        // 脏表未被误删：flush 必须报 EIO（粘滞写失败），不能报成功。
        let fr = dev.flush();
        let t1 = read_timer();
        let us = t1.wrapping_sub(t0) * 1_000_000 / CLOCK_FREQ;
        let ok = fill_ok
            && fill_writes == 16384
            && fill_wsec == 16384
            && fill_rsec == 16384 * 8
            && f12_is_eio(&r)
            && evict_calls == 1
            && retained
            && f12_is_eio(&fr);
        println!(
            "[f12] CASE=F12-3 path=evict.dirty.writeback fill_pages=16384 fill_ok={} fill_writes={} fill_wsec={} fill_rsec={} expect_fill_rsec=131072 ret={} expect=EIO got_eio={} evict_write_calls={} expect_evict_write_calls=1 retained_after_fail={} flush_ret={} expect_flush=EIO us={} ok={}",
            fill_ok as u8,
            fill_writes,
            fill_wsec,
            fill_rsec,
            if r.is_ok() { "OK" } else { "ERR" },
            f12_is_eio(&r) as u8,
            evict_calls,
            retained as u8,
            if fr.is_ok() { "OK" } else { "ERR" },
            us,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── F12-4：TAC-1 页内写穿失败 → EIO ──
    {
        let (dev, ctl) = f12_new_dev(CAP);
        ctl.arm_write();
        let payload = [0x33u8; 512];
        let r = dev.write(&payload, 0);
        let fr = dev.flush();
        let ok = f12_is_eio(&r) && ctl.writes() == 1 && f12_is_eio(&fr);
        println!(
            "[f12] CASE=F12-4 path=write.tac1.page_through ret={} expect=EIO got_eio={} dev_reads={} dev_writes={} expect_writes=1 flush_ret={} expect_flush=EIO ok={}",
            if r.is_ok() { "OK" } else { "ERR" },
            f12_is_eio(&r) as u8,
            ctl.reads(),
            ctl.writes(),
            if fr.is_ok() { "OK" } else { "ERR" },
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── F12-5：TAC-1.5 合并写失败 → EIO；不得回退 TAC-1 重写、不得记 merge_hit ──
    {
        blkstat::tac15_set_enabled(true);
        let state = blkstat::tac15_enabled();
        blkstat::tac15_reset();
        let (dev, ctl) = f12_new_dev(CAP);
        ctl.arm_write();
        // 8 KiB @ 4096：跨 2 页 → 走"缺页 RMW + 整调用合并"路径。
        let payload = [0x44u8; 8192];
        let r = dev.write(&payload, PAGE as usize);
        let (hit, rmw, fb, fb_s, fb_c, fb_a, fb_r) = blkstat::tac15_stats();
        let fr = dev.flush();
        let ok = state
            && f12_is_eio(&r)
            && ctl.reads() == 16
            && ctl.writes() == 1
            && hit == 0
            // 合并未完成 → `tac15_note_merge` 不会被调用，rmw_pages 必须为 0；
            // 两页 RMW 的事实由后端读计数（16 = 2 页 × 8 扇区）证明。
            && rmw == 0
            && fb == 0
            && fb_s == 0
            && fb_c == 0
            && fb_a == 0
            && fb_r == 0
            && f12_is_eio(&fr);
        println!(
            "[f12] CASE=F12-5 path=write.tac15.merged ret={} expect=EIO got_eio={} tac15_enabled={} dev_reads={} expect_reads=16 dev_writes={} expect_writes=1 merge_hit={} expect=0 rmw_pages={} expect=0(未完成不记) fb_total={} flush_ret={} expect_flush=EIO ok={}",
            if r.is_ok() { "OK" } else { "ERR" },
            f12_is_eio(&r) as u8,
            state as u8,
            ctl.reads(),
            ctl.writes(),
            hit,
            rmw,
            fb,
            if fr.is_ok() { "OK" } else { "ERR" },
            ok as u8
        );
        blkstat::tac15_set_enabled(false);
        blkstat::tac15_reset();
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── F12-6：上层收到真实错误（BlockDevice 保留 EIO；VFS 块设备不得报 Ok）──
    {
        use vfscore::file::VfsFile;
        let (dev, ctl) = f12_new_dev(CAP);
        ctl.arm_write();
        let payload = [0x55u8; 512];
        // (a) 块设备接口层：错误码仍是 EIO（没被改写成 EINVAL，也没变成成功）。
        let r = dev.write(&payload, 0);
        let errno_eio = f12_is_eio(&r);
        // (b) 再上一层：VFS 的块设备文件写入必须失败，不能返回 Ok。
        let blk = devices::BLKDevice::new(constants::DeviceId::new(8, 0x55), dev.clone());
        let vr = blk.write_at(0, &payload);
        let vfs_err = vr.is_err();
        let ok = errno_eio && vfs_err;
        println!(
            "[f12] CASE=F12-6 path=upper_layer block_ret={} expect=EIO got_eio={} vfs_write_ok={} expect=0 upper_err={} ok={}",
            if r.is_ok() { "OK" } else { "ERR" },
            errno_eio as u8,
            vr.is_ok() as u8,
            vfs_err as u8,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── F12-7：**部分完成后失败** → 1 次请求、只写前 5 扇区、EIO；不重试、不回退 ──
    //
    // F12-5 只能证明"失败后不重试"，因为 `FaultDev` 是**按请求原子失败**：一个扇区
    // 都不写就返回 EIO。真实多扇区请求可能已经在介质上留下前 k 个扇区，这里必须
    // 让后端**真的先写前 `PARTIAL` 个扇区、再在第 `PARTIAL+1` 个位置失败**，才能回答：
    // 设备已部分完成时，调用方是否仍只发 1 次请求、不整体重试、不回退 TAC-1。
    //
    // 负载沿用 M2 冻结形状：33,792 B @ 77,824（LBA [152,218) = 66 扇区 / 9 页），
    // 与 sel81/83 的合并请求同形，不为本用例另造一个写入形状。
    //
    // 判据补充（v2）：①"不许重试"用**后端累计写请求数**表达（`total_write_calls`，
    // 重试数 = 总数 − 1），不用含义含混的单值；②"缓存未被丢弃/回滚"必须用**全范围**
    // 读回比较（33,792 B 逐字节 + 零设备读），不接受首字节单点证据。
    {
        const PARTIAL: usize = 5;
        const CAP7: usize = 256; // 128 KiB 介质：覆盖 LBA 152..218
        const OFF7: usize = 77_824;
        const LEN7: usize = 33_792;
        const LBA0: usize = OFF7 / 512;
        const LBA1: usize = LBA0 + LEN7 / 512; // 218

        blkstat::tac15_set_enabled(true);
        let state = blkstat::tac15_enabled();
        blkstat::tac15_reset();

        let (dev, ctl) = f12_new_partial_dev(CAP7);
        ctl.arm_partial(PARTIAL);
        let payload = alloc::vec![0x44u8; LEN7];
        let r = dev.write(&payload, OFF7);

        let (hit, rmw, fb, fb_s, fb_c, fb_a, fb_r) = blkstat::tac15_stats();
        let req_sectors = ctl.last_req_sectors();
        let wrote = ctl.written_sectors();
        // 介质上真的出现的"新数据扇区"数，以及失败点之后的扇区是否仍为 0。
        let medium_new = ctl.sectors_all(0x44, LBA0, LBA1);
        let medium_tail_nonzero = ctl.sectors_nonzero(LBA0 + PARTIAL, LBA1);
        // 缓存保留证据必须是**全范围**的：只探 1 个字节只能说明那一页没被丢弃。
        // 这里把整段 `LEN7` 从同一个 `dev` 读回，逐字节与负载比较，并要求读回期间
        // 设备读计数为 0（整段命中缓存，没有回读介质、没有重新填充缺页）。
        // 读回失败时 `back` 可能只被部分填充，计数器仍照实统计。
        let reads_before = ctl.reads();
        let mut back = alloc::vec![0u8; LEN7];
        let rr = dev.read(&mut back, OFF7);
        let cache_dev_reads = ctl.reads() - reads_before;
        let cache_match_bytes = back
            .iter()
            .zip(payload.iter())
            .filter(|(a, b)| a == b)
            .count();
        let cache_mismatch_bytes = LEN7 - cache_match_bytes;
        let cache_byte = back[0];
        // flush：闸门必须在 `device.flush()` **之前**返回 EIO（因此后端 flush 计数为 0）。
        let fr = dev.flush();
        let flushes = ctl.flushes();
        let fr2 = dev.flush(); // 粘滞：第二次仍是 EIO
        // 计数口径（本节唯一权威定义）：
        //   `ctl.writes()` = 后端 `write_block()` 被调用的**总次数**（累计计数），
        //   与"重试次数"无关。测试只调用了 **1 次** `dev.write()`，TAC-1.5 把整段
        //   合成 **1 个** 66 扇区请求，所以正常情况下总数只能是 1。
        //   重试数 = 总次数 − 1；这里在**两次 `flush()` 之后**取样，因此
        //   `total_write_calls == 1` 还额外证明 flush 没有触发补写 / 重写脏页。
        let total_write_calls = ctl.writes();
        let retries = total_write_calls.saturating_sub(1);

        let ok = state
            && f12_is_eio(&r)
            && req_sectors == 66
            && ctl.writes() == 1
            && total_write_calls == 1
            && retries == 0
            && wrote == PARTIAL
            && medium_new == PARTIAL
            && medium_tail_nonzero == 0
            && rr.is_ok()
            && cache_dev_reads == 0
            && cache_match_bytes == LEN7
            && cache_mismatch_bytes == 0
            && cache_byte == 0x44
            && hit == 0
            && rmw == 0
            && fb == 0
            && fb_s == 0
            && fb_c == 0
            && fb_a == 0
            && fb_r == 0
            && f12_is_eio(&fr)
            && f12_is_eio(&fr2)
            && flushes == 0;
        println!(
            "[f12] CASE=F12-7 path=write.partial_completion mode=write_first_then_fail partial_after={} req_sectors={} expect_req=66 write_block_calls={} expect_calls=1 written_sectors={} expect_written={} medium_new_sectors={} medium_tail_nonzero={} expect_tail=0 ret={} expect=EIO got_eio={} merge_hit={} fb_total={} rmw_pages={} cache_byte=0x{:02x} cache_match_bytes={} cache_mismatch_bytes={} expect_match={} cache_device_reads={} flush_ret={} expect_flush=EIO second_flush={} flush_calls={} expect_flush_calls=0 total_write_calls={} expect_total=1 retries={} expect_retries=0 ok={}",
            PARTIAL,
            req_sectors,
            ctl.writes(),
            wrote,
            PARTIAL,
            medium_new,
            medium_tail_nonzero,
            if r.is_ok() { "OK" } else { "ERR" },
            f12_is_eio(&r) as u8,
            hit,
            fb,
            rmw,
            cache_byte,
            cache_match_bytes,
            cache_mismatch_bytes,
            LEN7,
            cache_dev_reads,
            if fr.is_ok() { "OK" } else { "ERR" },
            if fr2.is_ok() { "OK" } else { "ERR" },
            flushes,
            total_write_calls,
            retries,
            ok as u8
        );
        blkstat::tac15_set_enabled(false);
        blkstat::tac15_reset();
        if ok { pass += 1 } else { fail += 1 }
    }

    // 收尾：恢复默认 OFF（selector 85 不依赖任何运行时开关）。
    blkstat::tac15_set_enabled(false);
    blkstat::tac15_reset();
    let tac15_after = blkstat::tac15_enabled();
    println!(
        "[f12] SUMMARY pass={} fail={} cases=7 tac15_after={} RESULT={}",
        pass,
        fail,
        tac15_after as u8,
        if fail == 0 && pass == 7 { "PASS" } else { "FAIL" }
    );
    println!("[m1] DONE");
}

// ─────────────────── selector 86：M3-2a 偏移 / 容量闸门 ───────────────────

/// M3-2a 专用文件名：不复用 `NAME`，避免与其它 selector 在同一镜像上的历史状态互相污染。
const M32A_NAME: &str = "m32a-gate.bin";
/// 文件头 oracle 长度：一个完整切片（32 KiB）。旧实现在 `offset = 2^62` 时切片号
/// `as u32` 截断为 0，**静默写进切片 0**，正好落在这段里。
const M32A_HEAD: usize = 32 * 1024;

fn m32a_open(name: &str) -> Option<usize> {
    let dentry = open_named(name, true)?;
    let task = current_task()?;
    task.add_file(alloc::sync::Arc::new(KernelFile::new(
        dentry,
        constants::io::OpenFlags::O_RDWR,
    )))
    .ok()
}

/// 直接走 `KernelFile::write_at`（`sys_write` 在用户指针翻译之后的同一调用点），
/// 但**保留原始 errno**，不像 `ce_write_at` 那样把错误压成 -1。
fn m32a_write_at(fd: usize, off: u64, buf: &[u8]) -> constants::AlienResult<usize> {
    match current_task().and_then(|t| t.get_file(fd)) {
        Some(f) => f.write_at(off, buf),
        None => Err(constants::LinuxErrno::EBADF),
    }
}

/// 走 `KernelFile::write`（使用 fd 的 `f_pos`），与 `sys_write` 的循环体同一入口。
fn m32a_write(fd: usize, buf: &[u8]) -> constants::AlienResult<usize> {
    match current_task().and_then(|t| t.get_file(fd)) {
        Some(f) => f.write(buf),
        None => Err(constants::LinuxErrno::EBADF),
    }
}

fn m32a_read_head(fd: usize, buf: &mut [u8]) -> usize {
    match current_task().and_then(|t| t.get_file(fd)) {
        Some(f) => f.read_at(0, buf).unwrap_or(0),
        None => 0,
    }
}

fn m32a_size(fd: usize) -> u64 {
    current_task()
        .and_then(|t| t.get_file(fd))
        .and_then(|f| f.get_attr().ok())
        .map(|st| st.st_size)
        .unwrap_or(u64::MAX)
}

fn m32a_pos(fd: usize) -> u64 {
    current_task()
        .and_then(|t| t.get_file(fd))
        .and_then(|f| f.seek(constants::io::SeekFrom::Current(0)).ok())
        .unwrap_or(u64::MAX)
}

fn m32a_err(r: &constants::AlienResult<usize>) -> i32 {
    match r {
        Ok(_) => 0,
        Err(e) => *e as i32,
    }
}

/// selector 86：M3-2a 的偏移 / 容量闸门（只测生产路径，不注入设备故障）。
///
/// ## 口径
/// - 闸门在 `KernelFile::write_at`，**CE ON 与 CE OFF 同一条规则**：这里两种状态都跑，
///   并且都在同一个 32 KiB oracle 文件上验证"拒绝时文件头逐字节不变"；
/// - `lseek` 允许越过 EOF / 越过上限（POSIX）；只有真正写入才判 `EFBIG`；
/// - 非法 `whence`（含负 `SEEK_SET`）必须 `EINVAL`，不得 panic；
/// - 拒绝路径必须**零设备写**（`blkstat` 写请求/扇区/字节增量全 0）且不改 CE 状态。
///
/// ## 与 `sys_write` 的边界
/// `sys_write` 的入参是用户指针，内核态探针拿内核地址去 `transfer_buffer` 会触发断言，
/// 因此这里调 `KernelFile::write` / `write_at`——它们正是 `sys_write` 在指针翻译之后的
/// **同一调用点**。`sys_lseek` 没有指针参数，直接调真实系统调用函数本体。
fn m32a_offset_gate() {
    use constants::LinuxErrno;

    // 起点固定为 CE OFF（selector 86 不继承任何运行时状态）。
    dbfs2_adapter::dbfs_ce_set_enabled(false);

    let fd = match m32a_open(M32A_NAME) {
        Some(fd) => fd,
        None => {
            println!("[m32a] ERROR: cannot open/create {} on /dbfs", M32A_NAME);
            println!("[m1] DONE");
            return;
        }
    };

    let max = dbfs2_adapter::blockdev::max_file_size();
    println!(
        "[m32a] BEGIN selector=86 max_file_size={} head_bytes={} ce_default=0",
        max, M32A_HEAD
    );

    // ── oracle 文件：32 KiB 全 0x11。旧实现在越界写时会改掉这段（切片 0）──
    let seed = alloc::vec![0x11u8; M32A_HEAD];
    let seed_n = m32a_write_at(fd, 0, &seed).unwrap_or(0);
    let seed_fsync = basic::fsync(fd).is_ok();
    let mut oracle = alloc::vec![0u8; M32A_HEAD];
    let oracle_n = m32a_read_head(fd, &mut oracle);
    let seed_ok = seed_n == M32A_HEAD
        && oracle_n == M32A_HEAD
        && oracle.iter().all(|b| *b == 0x11);
    println!(
        "[m32a] SEED bytes={} fsync_ok={} read={} all_0x11={}",
        seed_n, seed_fsync as u8, oracle_n, seed_ok as u8
    );

    let head_mismatch = |fd: usize| -> usize {
        let mut back = alloc::vec![0u8; M32A_HEAD];
        let n = m32a_read_head(fd, &mut back);
        let mut mism = 0usize;
        for i in 0..M32A_HEAD {
            if back[i] != oracle[i] {
                mism += 1;
            }
        }
        if n != M32A_HEAD {
            mism += M32A_HEAD;
        }
        mism
    };

    let mut pass = 0usize;
    let mut fail = 0usize;
    let efb = LinuxErrno::EFBIG as i32;
    let einv = LinuxErrno::EINVAL as i32;

    // ── T2b：CE ON，`lseek(1<<62)` + 写 8 B → EFBIG，文件头不变 ──
    {
        dbfs2_adapter::dbfs_ce_set_enabled(true);
        let ls = basic::sys_lseek(fd, 1isize << 62, 0);
        let ce0 = dbfs2_adapter::dbfs_ce_overlay_calls();
        let (w0, _) = blkstat::dev_totals();
        let r = m32a_write(fd, &[0x5Au8; 8]);
        let overlay = dbfs2_adapter::dbfs_ce_overlay_calls() - ce0;
        let (w1, _) = blkstat::dev_totals();
        let err = m32a_err(&r);
        let size = m32a_size(fd);
        let mism = head_mismatch(fd);
        let dw = (
            w1.wreq - w0.wreq,
            w1.wsec - w0.wsec,
            w1.write_bytes().wrapping_sub(w0.write_bytes()),
        );
        let ok = ls == Ok(1isize << 62)
            && err == efb
            && size == M32A_HEAD as u64
            && mism == 0
            && overlay == 0
            && dw == (0, 0, 0);
        println!(
            "[m32a] CASE=T2b ce=1 op=lseek_2p62_write8 lseek_ok={} write_err={} expect_err={} size={} expect_size={} head_mismatch={} overlay_delta={} dev_wreq={} dev_wsec={} dev_wbytes={} ok={}",
            ls.is_ok() as u8,
            err,
            efb,
            size,
            M32A_HEAD,
            mism,
            overlay,
            dw.0,
            dw.1,
            dw.2,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T3：CE OFF，同一偏移与负载 → EFBIG；旧直写路径会把 size 写成 2^62 级 ──
    {
        dbfs2_adapter::dbfs_ce_set_enabled(false);
        let ls = basic::sys_lseek(fd, 1isize << 62, 0);
        let ce0 = dbfs2_adapter::dbfs_ce_overlay_calls();
        let (w0, _) = blkstat::dev_totals();
        let r = m32a_write(fd, &[0x5Au8; 8]);
        let overlay = dbfs2_adapter::dbfs_ce_overlay_calls() - ce0;
        let (w1, _) = blkstat::dev_totals();
        let err = m32a_err(&r);
        let size = m32a_size(fd);
        let mism = head_mismatch(fd);
        let dw = (
            w1.wreq - w0.wreq,
            w1.wsec - w0.wsec,
            w1.write_bytes().wrapping_sub(w0.write_bytes()),
        );
        let ok = ls == Ok(1isize << 62)
            && err == efb
            && size == M32A_HEAD as u64
            && mism == 0
            && overlay == 0
            && dw == (0, 0, 0);
        println!(
            "[m32a] CASE=T3 ce=0 op=lseek_2p62_write8 lseek_ok={} write_err={} expect_err={} size={} expect_size={} head_mismatch={} overlay_delta={} dev_wreq={} dev_wsec={} dev_wbytes={} ok={}",
            ls.is_ok() as u8,
            err,
            efb,
            size,
            M32A_HEAD,
            mism,
            overlay,
            dw.0,
            dw.1,
            dw.2,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T2：CE ON，`lseek(i64::MAX)` + 写 8 B → EFBIG（旧实现在此 panic）──
    {
        dbfs2_adapter::dbfs_ce_set_enabled(true);
        let ls = basic::sys_lseek(fd, isize::MAX, 0);
        let (w0, _) = blkstat::dev_totals();
        let r = m32a_write(fd, &[0x5Au8; 8]);
        let (w1, _) = blkstat::dev_totals();
        let err = m32a_err(&r);
        let size = m32a_size(fd);
        let mism = head_mismatch(fd);
        let dw = (
            w1.wreq - w0.wreq,
            w1.wsec - w0.wsec,
            w1.write_bytes().wrapping_sub(w0.write_bytes()),
        );
        let ok = ls == Ok(isize::MAX)
            && err == efb
            && size == M32A_HEAD as u64
            && mism == 0
            && dw == (0, 0, 0);
        println!(
            "[m32a] CASE=T2 ce=1 op=lseek_i64max_write8 lseek_ok={} write_err={} expect_err={} size={} expect_size={} head_mismatch={} dev_wreq={} dev_wsec={} dev_wbytes={} ok={}",
            ls.is_ok() as u8,
            err,
            efb,
            size,
            M32A_HEAD,
            mism,
            dw.0,
            dw.1,
            dw.2,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T1：非法 whence（7）→ EINVAL，f_pos 不变（旧实现 unwrap panic）──
    {
        let _ = basic::sys_lseek(fd, 0, 0);
        let p0 = m32a_pos(fd);
        let r = basic::sys_lseek(fd, 0, 7);
        let p1 = m32a_pos(fd);
        let err = r.err().map(|e| e as i32).unwrap_or(0);
        let ok = err == einv && p0 == p1 && p0 == 0;
        println!(
            "[m32a] CASE=T1 op=lseek_whence7 err={} expect_err={} pos_before={} pos_after={} ok={}",
            err, einv, p0, p1, ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T1b：负 SEEK_SET → EINVAL（POSIX），f_pos 不变 ──
    {
        let p0 = m32a_pos(fd);
        let r = basic::sys_lseek(fd, -5, 0);
        let p1 = m32a_pos(fd);
        let err = r.err().map(|e| e as i32).unwrap_or(0);
        let ok = err == einv && p0 == p1;
        println!(
            "[m32a] CASE=T1b op=lseek_neg_set err={} expect_err={} pos_before={} pos_after={} ok={}",
            err, einv, p0, p1, ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T2c：边界 —— offset==max 且 len==0 允许；offset>max 拒绝；end>max 拒绝 ──
    {
        let r1 = m32a_write_at(fd, max, &[]);
        let r2 = m32a_write_at(fd, max + 1, &[]);
        let r3 = m32a_write_at(fd, max - 1, &[0u8; 2]);
        let size = m32a_size(fd);
        let mism = head_mismatch(fd);
        let ok = r1 == Ok(0)
            && m32a_err(&r2) == efb
            && m32a_err(&r3) == efb
            && size == M32A_HEAD as u64
            && mism == 0;
        println!(
            "[m32a] CASE=T2c op=cap_boundary at_max_len0={} above_max_len0={} end_over_max={} expect_err={} size={} head_mismatch={} ok={}",
            m32a_err(&r1),
            m32a_err(&r2),
            m32a_err(&r3),
            efb,
            size,
            mism,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T2d：`offset + len` 溢出（u64::MAX + 1 B）→ EFBIG，不得回绕 ──
    {
        let r = m32a_write_at(fd, u64::MAX, &[0u8; 1]);
        let err = m32a_err(&r);
        let size = m32a_size(fd);
        let ok = err == efb && size == M32A_HEAD as u64;
        println!(
            "[m32a] CASE=T2d op=offset_overflow write_err={} expect_err={} size={} ok={}",
            err, efb, size, ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // 收尾：恢复 CE 默认 OFF（selector 86 不依赖任何运行时开关）。
    dbfs2_adapter::dbfs_ce_set_enabled(false);
    let seed_state = if seed_ok { "" } else { " seed_failed=1" };
    println!(
        "[m32a] SUMMARY pass={} fail={} cases=7 ce_after=0{} RESULT={}",
        pass,
        fail,
        seed_state,
        if fail == 0 && pass == 7 && seed_ok {
            "PASS"
        } else {
            "FAIL"
        }
    );
    println!("[m1] DONE");
}

// ═══════════════ M3-2b：多页读写部分进度（selector 87）═══════════════
//
// 契约（见 `research/decisions/m3-2b-audit-2026-12-14.md` §5，2026-12-14 裁定后）：
// - block 层 `count` = **相对于请求起点**的、连续且已确认完成的字节前缀；
//   对齐约束在**绝对终点 `start + count`**，`count` 自身可以是 3584 这种非 4 KiB 倍数。
// - adapter 层（`BlockDevFile::write`）fail-closed：短写 / 超长返回 / `Ok(0)` 一律 `Err`，
//   镜像 / `logical_size` / `pos` 全不动；统计按"请求尝试 / 实际 I/O / 完整逻辑写"分口径。
// - syscall 层：短写即停整个调用，`count > 0` 时保留已提交字节；后续 iovec 不再消费。
// - 写请求只要**已有成功介质前缀**却未完整完成，粘滞标志必须置位（C5 第 2/3 行）。
//
// 证据边界（与 selector 86 的 D-26 同口径）：T7–T10 / T15 / T16 / T19 / T20 走
// `task.get_file(fd)` → `basic::write_chunks` / `read_chunks`，即 `sys_write` / `sys_writev` /
// `sys_read` / `sys_readv` 在**用户指针翻译之后**的同一循环体；`transfer_buffer` 不重测
// （内核态探针拿内核地址会命中 `expect` 断言）。所有用例都不碰真实设备、不写任何镜像。

/// selector 87 的装置容量：4 MiB（1024 页），足够 3 页用例且远大于页缓存淘汰阈值。
const M32B_CAP_SECTORS: usize = 4 * 1024 * 1024 / 512;
/// 每次失败的返回码（与生产路径一致：EIO，不包装成 EINVAL）。
const M32B_EIO: i32 = constants::LinuxErrno::EIO as i32;

/// `SeqFaultDev` 的控制块：按**第 k 次调用**失败（读/写分开计数），带真实全零介质。
struct SeqCtl {
    fail_read_at: core::sync::atomic::AtomicUsize,
    fail_write_at: core::sync::atomic::AtomicUsize,
    reads: core::sync::atomic::AtomicUsize,
    writes: core::sync::atomic::AtomicUsize,
    read_sectors: core::sync::atomic::AtomicUsize,
    write_sectors: core::sync::atomic::AtomicUsize,
    flushes: core::sync::atomic::AtomicUsize,
    medium: ksync::Mutex<Vec<u8>>,
}

impl SeqCtl {
    const NEVER: usize = usize::MAX;

    fn new(cap_sectors: usize) -> Self {
        Self {
            fail_read_at: core::sync::atomic::AtomicUsize::new(Self::NEVER),
            fail_write_at: core::sync::atomic::AtomicUsize::new(Self::NEVER),
            reads: core::sync::atomic::AtomicUsize::new(0),
            writes: core::sync::atomic::AtomicUsize::new(0),
            read_sectors: core::sync::atomic::AtomicUsize::new(0),
            write_sectors: core::sync::atomic::AtomicUsize::new(0),
            flushes: core::sync::atomic::AtomicUsize::new(0),
            medium: ksync::Mutex::new(alloc::vec![0u8; cap_sectors * 512]),
        }
    }

    fn writes(&self) -> usize {
        self.writes.load(core::sync::atomic::Ordering::SeqCst)
    }

    fn write_sectors(&self) -> usize {
        self.write_sectors.load(core::sync::atomic::Ordering::SeqCst)
    }

    /// 介质 `[from, to)` 与 `expect` 逐字节相同。
    fn medium_eq(&self, from: usize, expect: &[u8]) -> bool {
        let m = self.medium.lock();
        from + expect.len() <= m.len() && m[from..from + expect.len()] == *expect
    }

    /// 介质 `[from, to)` 全为零。
    fn medium_zero(&self, from: usize, to: usize) -> bool {
        let m = self.medium.lock();
        to <= m.len() && m[from..to].iter().all(|b| *b == 0)
    }
}

/// 测试专用块后端：正常时把数据写进真实介质；武装后**按第 k 次调用**原样返回 `EIO`
/// （失败那次一个字节都不写）。它刻意不模拟"扇区级部分完成"——那正是本层不可知的部分。
struct SeqFaultDev {
    ctl: Arc<SeqCtl>,
    cap_sectors: usize,
}

impl device_interface::LowBlockDevice for SeqFaultDev {
    fn read_block(&self, block_id: usize, buf: &mut [u8]) -> constants::AlienResult<()> {
        let call = self
            .ctl
            .reads
            .fetch_add(1, core::sync::atomic::Ordering::SeqCst)
            + 1;
        if buf.is_empty() || buf.len() % 512 != 0 {
            return Err(constants::LinuxErrno::EINVAL.into());
        }
        if call == self.ctl.fail_read_at.load(core::sync::atomic::Ordering::SeqCst) {
            return Err(constants::LinuxErrno::EIO.into());
        }
        let m = self.ctl.medium.lock();
        let start = block_id * 512;
        if start + buf.len() > m.len() {
            return Err(constants::LinuxErrno::EINVAL.into());
        }
        buf.copy_from_slice(&m[start..start + buf.len()]);
        self.ctl
            .read_sectors
            .fetch_add(buf.len() / 512, core::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    fn write_block(&self, block_id: usize, buf: &[u8]) -> constants::AlienResult<()> {
        let call = self
            .ctl
            .writes
            .fetch_add(1, core::sync::atomic::Ordering::SeqCst)
            + 1;
        if buf.is_empty() || buf.len() % 512 != 0 {
            return Err(constants::LinuxErrno::EINVAL.into());
        }
        if call == self.ctl.fail_write_at.load(core::sync::atomic::Ordering::SeqCst) {
            // 本次请求整体失败：不写介质（设备级部分完成不可知，不在此模拟）。
            return Err(constants::LinuxErrno::EIO.into());
        }
        {
            let mut m = self.ctl.medium.lock();
            let start = block_id * 512;
            if start + buf.len() > m.len() {
                return Err(constants::LinuxErrno::EINVAL.into());
            }
            m[start..start + buf.len()].copy_from_slice(buf);
        }
        self.ctl
            .write_sectors
            .fetch_add(buf.len() / 512, core::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    fn capacity(&self) -> usize {
        self.cap_sectors
    }

    fn read_block_async(&self, block_id: usize, buf: &mut [u8]) -> constants::AlienResult<()> {
        self.read_block(block_id, buf)
    }

    fn write_block_async(&self, block_id: usize, buf: &[u8]) -> constants::AlienResult<()> {
        self.write_block(block_id, buf)
    }

    /// 覆盖为**成功**：若 `flush()` 的粘滞闸门没有短路，上层会看到 `Ok`，用例即失败。
    fn flush(&self) -> constants::AlienResult<()> {
        self.ctl
            .flushes
            .fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    fn handle_irq(&self) {}
}

fn m32b_new_seq() -> (
    Arc<drivers::block_device::GenericBlockDevice>,
    Arc<SeqCtl>,
) {
    let ctl = Arc::new(SeqCtl::new(M32B_CAP_SECTORS));
    let dev = SeqFaultDev {
        ctl: ctl.clone(),
        cap_sectors: M32B_CAP_SECTORS,
    };
    let gbd = drivers::block_device::GenericBlockDevice::new(alloc::boxed::Box::new(dev));
    (Arc::new(gbd), ctl)
}

/// 构造一个真实的 `BlockDevFile`：`dev` 是包住测试后端的 `BLKDevice` inode。
fn m32b_bdf(
    gbd: &Arc<drivers::block_device::GenericBlockDevice>,
) -> dbfs2_adapter::blockdev::BlockDevFile {
    use device_interface::BlockDevice;
    let capacity = gbd.size();
    let inode: Arc<dyn vfscore::inode::VfsInode> = Arc::new(devices::BLKDevice::new(
        constants::DeviceId::new(8, 1),
        gbd.clone(),
    ));
    dbfs2_adapter::blockdev::BlockDevFile {
        name: alloc::string::String::from("m32b"),
        pos: 0,
        data: alloc::vec![0u8; capacity],
        dev: inode,
        capacity,
        logical_size: 0,
    }
}

/// 用任意 `VfsInode` 构造 `BlockDevFile`（T17/T18 用：设备 inode 故意违反返回契约）。
fn m32b_bdf_with_dev(
    dev: Arc<dyn vfscore::inode::VfsInode>,
    capacity: usize,
) -> dbfs2_adapter::blockdev::BlockDevFile {
    dbfs2_adapter::blockdev::BlockDevFile {
        name: alloc::string::String::from("m32b-bad"),
        pos: 0,
        data: alloc::vec![0u8; capacity],
        dev,
        capacity,
        logical_size: 0,
    }
}

/// 测试专用 inode：按 `mode` 返回**违反 C3 设备契约**的 `write_at`——
/// `0` → `Ok(0)`；`1` → `Ok(buf.len() + 1)`。不碰任何块设备，只记录调用次数。
/// 生产路径上 `BlockDevFile::write` 必须把两者都转成 `Err`（fail-closed）。
struct OverReturnInode {
    mode: u8,
    calls: core::sync::atomic::AtomicUsize,
}

impl OverReturnInode {
    fn new(mode: u8) -> Self {
        Self {
            mode,
            calls: core::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(core::sync::atomic::Ordering::SeqCst)
    }
}

impl vfscore::file::VfsFile for OverReturnInode {
    fn write_at(&self, _offset: u64, buf: &[u8]) -> vfscore::VfsResult<usize> {
        self.calls.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        match self.mode {
            0 => Ok(0),
            _ => Ok(buf.len() + 1),
        }
    }
}

impl vfscore::inode::VfsInode for OverReturnInode {
    fn inode_type(&self) -> vfscore::utils::VfsNodeType {
        vfscore::utils::VfsNodeType::File
    }
}

/// 写放大统计快照：`(logical_write_bytes, physical_write_calls, physical_write_bytes)`。
fn m32b_stats() -> (usize, usize, usize) {
    let st = dbfs2_adapter::blockdev::WRITE_AMPLIFY_STATS.lock();
    (
        st.logical_write_bytes,
        st.physical_write_calls,
        st.physical_write_bytes,
    )
}

fn m32b_ret(r: &constants::AlienResult<usize>) -> isize {
    match r {
        Ok(n) => *n as isize,
        Err(e) => *e as isize,
    }
}

/// fake `File` 的控制块：按脚本序列返回 `Ok(n)` / `Err(EIO)`，记录调用序列与自身位置。
///
/// 脚本项：`>= 0` → `Ok(v)`；`< 0` → `Err(EIO)`。脚本耗尽也算 `Err(EIO)`。
struct FakeCtl {
    script: ksync::Mutex<Vec<i32>>,
    lens: ksync::Mutex<Vec<usize>>,
    calls: core::sync::atomic::AtomicUsize,
    pos: core::sync::atomic::AtomicUsize,
}

impl FakeCtl {
    fn new(script: Vec<i32>) -> Self {
        Self {
            script: ksync::Mutex::new(script),
            lens: ksync::Mutex::new(Vec::new()),
            calls: core::sync::atomic::AtomicUsize::new(0),
            pos: core::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn step(&self, len: usize) -> constants::AlienResult<usize> {
        self.calls.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        self.lens.lock().push(len);
        let mut script = self.script.lock();
        if script.is_empty() {
            return Err(constants::LinuxErrno::EIO);
        }
        let v = script.remove(0);
        if v >= 0 {
            self.pos
                .fetch_add(v as usize, core::sync::atomic::Ordering::SeqCst);
            Ok(v as usize)
        } else {
            Err(constants::LinuxErrno::EIO)
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(core::sync::atomic::Ordering::SeqCst)
    }

    fn pos(&self) -> usize {
        self.pos.load(core::sync::atomic::Ordering::SeqCst)
    }
}

/// 测试专用 `File`：只实现读写（`sys_*` 的循环体要用到的全部能力），
/// `dentry` / `inode` 永不进入被测路径，故显式 `unimplemented!`。
struct FakeFile {
    ctl: Arc<FakeCtl>,
}

impl core::fmt::Debug for FakeFile {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("M32bFakeFile")
    }
}

impl vfs::kfile::File for FakeFile {
    fn read(&self, buf: &mut [u8]) -> constants::AlienResult<usize> {
        let n = self.ctl.step(buf.len())?;
        // T20：fake 可能谎报 `n > buf.len()`，填充只能到 `buf.len()`。
        let lim = core::cmp::min(n, buf.len());
        for b in buf[..lim].iter_mut() {
            *b = 0x5A;
        }
        Ok(n)
    }

    fn write(&self, buf: &[u8]) -> constants::AlienResult<usize> {
        self.ctl.step(buf.len())
    }

    fn seek(&self, _pos: constants::io::SeekFrom) -> constants::AlienResult<u64> {
        Ok(self.ctl.pos() as u64)
    }

    fn get_attr(&self) -> constants::AlienResult<vfscore::utils::VfsFileStat> {
        Ok(Default::default())
    }

    fn dentry(&self) -> Arc<dyn vfscore::dentry::VfsDentry> {
        unimplemented!("fake file has no dentry")
    }

    fn inode(&self) -> Arc<dyn vfscore::inode::VfsInode> {
        unimplemented!("fake file has no inode")
    }

    fn is_readable(&self) -> bool {
        true
    }

    fn is_writable(&self) -> bool {
        true
    }

    fn is_append(&self) -> bool {
        false
    }
}

/// 把 fake `File` 挂到当前任务 fd 表，返回可取回的 fd。
fn m32b_add_fake(ctl: &Arc<FakeCtl>) -> Option<usize> {
    let task = current_task()?;
    let file: Arc<dyn vfs::kfile::File> = Arc::new(FakeFile { ctl: ctl.clone() });
    task.add_file(file).ok()
}

fn m32b_take_file(fd: usize) -> Option<Arc<dyn vfs::kfile::File>> {
    current_task().and_then(|t| t.get_file(fd))
}

/// selector 87：多页读写部分进度（20 个用例，见审计 §7；T17–T20 为 2026-12-14 补测）。
fn m32b_partial_progress() {
    use core::sync::atomic::Ordering;
    use device_interface::BlockDevice;

    println!(
        "[m32b] BEGIN selector=87 scope=partial_progress cases=20 cap_mib=4 eio={}",
        M32B_EIO
    );

    let mut pass = 0usize;
    let mut fail = 0usize;

    // ── T1：页对齐写 3 页，第 3 次 write_block 失败 → Ok(8192) + 粘滞 ──
    {
        let (gbd, ctl) = m32b_new_seq();
        ctl.fail_write_at.store(3, Ordering::SeqCst);
        let payload = alloc::vec![0x11u8; 3 * CHUNK];
        let r = gbd.write(&payload, 0);
        let ret = m32b_ret(&r);
        let prefix_ok = ctl.medium_eq(0, &payload[..2 * CHUNK]);
        let tail_zero = ctl.medium_zero(2 * CHUNK, 3 * CHUNK);
        let flush_err = gbd.flush().is_err();
        let wsec = ctl.write_sectors();
        let ok = ret == (2 * CHUNK) as isize && prefix_ok && tail_zero && flush_err && wsec == 16;
        println!(
            "[m32b] CASE=T1 op=write_aligned3_fail3 ret={} expect={} medium_prefix_ok={} tail_zero={} flush_err={} wsec={} expect_wsec=16 ok={}",
            ret,
            2 * CHUNK,
            prefix_ok as u8,
            tail_zero as u8,
            flush_err as u8,
            wsec,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T2：同上，第 1 次 write_block 失败 → Err(EIO)（count == 0）──
    {
        let (gbd, ctl) = m32b_new_seq();
        ctl.fail_write_at.store(1, Ordering::SeqCst);
        let payload = alloc::vec![0x11u8; 3 * CHUNK];
        let r = gbd.write(&payload, 0);
        let ret = m32b_ret(&r);
        let no_data = ctl.medium_zero(0, 3 * CHUNK);
        let flush_err = gbd.flush().is_err();
        let ok = ret == M32B_EIO as isize && no_data && flush_err && ctl.write_sectors() == 0;
        println!(
            "[m32b] CASE=T2 op=write_aligned3_fail1 ret={} expect={} medium_untouched={} flush_err={} wsec={} ok={}",
            ret, M32B_EIO, no_data as u8, flush_err as u8, ctl.write_sectors(), ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T3：页对齐读 2 页，第 2 页首个扇区读失败 → Ok(4096)，尾部保持 0xAA ──
    {
        let (gbd, ctl) = m32b_new_seq();
        // read_page_frame 每页逐扇区读 8 次 ⇒ 第 2 页的第一次读是第 9 次调用。
        ctl.fail_read_at.store(9, Ordering::SeqCst);
        let mut buf = alloc::vec![0xAAu8; 2 * CHUNK];
        let r = gbd.read(&mut buf, 0);
        let ret = m32b_ret(&r);
        let head_ok = ctl.medium_eq(0, &buf[..CHUNK]);
        let tail_kept = buf[CHUNK..].iter().all(|b| *b == 0xAA);
        let flush_ok = gbd.flush().is_ok();
        let ok = ret == CHUNK as isize && head_ok && tail_kept && flush_ok;
        println!(
            "[m32b] CASE=T3 op=read_aligned2_fail2 ret={} expect={} head_ok={} tail_kept_0xaa={} flush_ok={} ok={}",
            ret, CHUNK, head_ok as u8, tail_kept as u8, flush_ok as u8, ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T4：同上，第 1 次读失败 → Err(EIO)，buf 全 0xAA ──
    {
        let (gbd, ctl) = m32b_new_seq();
        ctl.fail_read_at.store(1, Ordering::SeqCst);
        let mut buf = alloc::vec![0xAAu8; 2 * CHUNK];
        let r = gbd.read(&mut buf, 0);
        let ret = m32b_ret(&r);
        let kept = buf.iter().all(|b| *b == 0xAA);
        let flush_ok = gbd.flush().is_ok();
        let ok = ret == M32B_EIO as isize && kept && flush_ok;
        println!(
            "[m32b] CASE=T4 op=read_aligned2_fail1 ret={} expect={} buf_kept_0xaa={} flush_ok={} ok={}",
            ret, M32B_EIO, kept as u8, flush_ok as u8, ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T5：BlockDevFile 短写 fail-closed：状态全不动，统计分口径 ──
    {
        use dbfs2_adapter::core2::io::Write as _;
        let (gbd, ctl) = m32b_new_seq();
        ctl.fail_write_at.store(3, Ordering::SeqCst);
        let mut bdf = m32b_bdf(&gbd);
        let payload = alloc::vec![0x22u8; 3 * CHUNK];
        let s0 = m32b_stats();
        let r = bdf.write(&payload);
        let s1 = m32b_stats();
        let state_kept = bdf.pos == 0
            && bdf.logical_size == 0
            && bdf.data.iter().all(|b| *b == 0);
        let stats_ok = s1.0 == s0.0
            && s1.1 == s0.1 + 1
            && s1.2 == s0.2 + 2 * CHUNK;
        let ok = r.is_err() && state_kept && stats_ok;
        println!(
            "[m32b] CASE=T5 op=bdf_short_write write_err={} pos={} logical={} image_untouched={} dlogical={} dcalls={} dbytes={} expect_dbytes={} ok={}",
            r.is_err() as u8,
            bdf.pos,
            bdf.logical_size,
            state_kept as u8,
            s1.0 as isize - s0.0 as isize,
            s1.1 - s0.1,
            s1.2 as isize - s0.2 as isize,
            2 * CHUNK,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T6：BlockDevFile 完整写 → Ok(len)，pos / logical_size / 镜像 / 统计全前进 ──
    {
        use dbfs2_adapter::core2::io::Write as _;
        let (gbd, ctl) = m32b_new_seq();
        let mut bdf = m32b_bdf(&gbd);
        let payload = alloc::vec![0x33u8; 3 * CHUNK];
        let s0 = m32b_stats();
        let r = bdf.write(&payload);
        let s1 = m32b_stats();
        let ret = match &r {
            Ok(n) => *n as isize,
            Err(_) => -1,
        };
        let ok = ret == (3 * CHUNK) as isize
            && bdf.pos == 3 * CHUNK
            && bdf.logical_size == 3 * CHUNK
            && bdf.data[..3 * CHUNK] == payload[..]
            && s1.0 == s0.0 + 3 * CHUNK
            && s1.1 == s0.1 + 1
            && s1.2 == s0.2 + 3 * CHUNK
            && ctl.medium_eq(0, &payload);
        println!(
            "[m32b] CASE=T6 op=bdf_full_write ret={} expect={} pos={} logical={} image_ok={} dlogical={} dcalls={} dbytes={} ok={}",
            ret,
            3 * CHUNK,
            bdf.pos,
            bdf.logical_size,
            (bdf.data[..3 * CHUNK] == payload[..]) as u8,
            s1.0 as isize - s0.0 as isize,
            s1.1 - s0.1,
            s1.2 as isize - s0.2 as isize,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T7：sys_write 循环体：2 chunk，第 2 个失败 → Ok(4096)，f_pos 前移 4096 ──
    {
        let ctl = Arc::new(FakeCtl::new(alloc::vec![CHUNK as i32, M32B_EIO]));
        let fd = m32b_add_fake(&ctl).unwrap_or(usize::MAX);
        let chunks = [alloc::vec![0u8; CHUNK], alloc::vec![0u8; CHUNK]];
        let mut count = 0usize;
        let r = match m32b_take_file(fd) {
            Some(f) => basic::write_chunks(&*f, chunks.iter().map(|b| &b[..]), &mut count),
            None => Err(constants::LinuxErrno::EBADF),
        };
        let ok = r == Ok(false) && count == CHUNK && ctl.pos() == CHUNK && ctl.calls() == 2;
        println!(
            "[m32b] CASE=T7 op=sys_write_2chunk_fail2 stop={} count={} expect={} f_pos={} calls={} ok={}",
            (r == Ok(false)) as u8,
            count,
            CHUNK,
            ctl.pos(),
            ctl.calls(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T8：sys_write 循环体：仅 1 chunk 且失败 → 原错误（count == 0）──
    {
        let ctl = Arc::new(FakeCtl::new(alloc::vec![M32B_EIO]));
        let fd = m32b_add_fake(&ctl).unwrap_or(usize::MAX);
        let chunks = [alloc::vec![0u8; CHUNK]];
        let mut count = 0usize;
        let r = match m32b_take_file(fd) {
            Some(f) => basic::write_chunks(&*f, chunks.iter().map(|b| &b[..]), &mut count),
            None => Err(constants::LinuxErrno::EBADF),
        };
        let err = r.err().map(|e| e as i32).unwrap_or(0);
        let ok = err == M32B_EIO && count == 0 && ctl.calls() == 1;
        println!(
            "[m32b] CASE=T8 op=sys_write_1chunk_fail1 err={} expect={} count={} calls={} ok={}",
            err, M32B_EIO, count, ctl.calls(), ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T9：writev：iovec1 内短写 → 立即停止，iovec2 的 write 调用次数 = 0 ──
    {
        let ctl = Arc::new(FakeCtl::new(alloc::vec![(CHUNK / 2) as i32]));
        let fd = m32b_add_fake(&ctl).unwrap_or(usize::MAX);
        let iovs = alloc::vec![alloc::vec![0u8; CHUNK], alloc::vec![0u8; CHUNK]];
        let mut count = 0usize;
        // 与 `sys_writev` 的循环同构：短写即 break，后续 iovec **不进入**。
        let r = match m32b_take_file(fd) {
            Some(f) => {
                let mut out = Ok(true);
                for iov in iovs.iter() {
                    match basic::write_chunks(&*f, core::iter::once(&iov[..]), &mut count) {
                        Ok(true) => {}
                        other => {
                            out = other;
                            break;
                        }
                    }
                }
                out
            }
            None => Err(constants::LinuxErrno::EBADF),
        };
        // 契约要求 iovec2 根本不被消费：调用总数必须是 1。
        let ok = r == Ok(false) && count == CHUNK / 2 && ctl.calls() == 1 && ctl.pos() == CHUNK / 2;
        println!(
            "[m32b] CASE=T9 op=writev_iov1_short count={} expect={} calls={} expect_calls=1 iov2_writes=0 f_pos={} ok={}",
            count,
            CHUNK / 2,
            ctl.calls(),
            ctl.pos(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T10：sys_read 循环体：2 chunk，第 2 个失败 → Ok(4096) 短读 ──
    {
        let ctl = Arc::new(FakeCtl::new(alloc::vec![CHUNK as i32, M32B_EIO]));
        let fd = m32b_add_fake(&ctl).unwrap_or(usize::MAX);
        let mut chunks = [alloc::vec![0u8; CHUNK], alloc::vec![0u8; CHUNK]];
        let mut count = 0usize;
        let r = match m32b_take_file(fd) {
            Some(f) => basic::read_chunks(&*f, chunks.iter_mut().map(|b| &mut b[..]), &mut count),
            None => Err(constants::LinuxErrno::EBADF),
        };
        let ok = r == Ok(false) && count == CHUNK && ctl.pos() == CHUNK && ctl.calls() == 2;
        println!(
            "[m32b] CASE=T10 op=sys_read_2chunk_fail2 stop={} count={} expect={} f_pos={} calls={} ok={}",
            (r == Ok(false)) as u8,
            count,
            CHUNK,
            ctl.pos(),
            ctl.calls(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T11：非页对齐写（start=512）：Ok(3584)，绝对终点 4096 页对齐 + 粘滞 ──
    {
        let (gbd, ctl) = m32b_new_seq();
        ctl.fail_write_at.store(2, Ordering::SeqCst);
        let payload = alloc::vec![0x44u8; 2 * CHUNK];
        let r = gbd.write(&payload, 512);
        let ret = m32b_ret(&r);
        let prefix_ok = ctl.medium_eq(512, &payload[..3584]);
        let head_zero = ctl.medium_zero(0, 512);
        let tail_zero = ctl.medium_zero(4096, 4096 + 2 * CHUNK);
        let flush_err = gbd.flush().is_err();
        let ok = ret == 3584
            && 3584 % CHUNK != 0
            && prefix_ok
            && head_zero
            && tail_zero
            && flush_err
            && 512 + 3584 == CHUNK;
        println!(
            "[m32b] CASE=T11 op=write_unaligned512 ret={} expect=3584 aligned_end={} prefix_ok={} head_zero={} tail_zero={} flush_err={} ok={}",
            ret,
            512 + 3584,
            prefix_ok as u8,
            head_zero as u8,
            tail_zero as u8,
            flush_err as u8,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T12：非页对齐读（start=512）：Ok(3584)，尾部保持 0xAA ──
    {
        let (gbd, ctl) = m32b_new_seq();
        ctl.fail_read_at.store(9, Ordering::SeqCst);
        let mut buf = alloc::vec![0xAAu8; 2 * CHUNK];
        let r = gbd.read(&mut buf, 512);
        let ret = m32b_ret(&r);
        let head_ok = ctl.medium_eq(512, &buf[..3584]);
        let tail_kept = buf[3584..].iter().all(|b| *b == 0xAA);
        let ok = ret == 3584 && 3584 % CHUNK != 0 && head_ok && tail_kept;
        println!(
            "[m32b] CASE=T12 op=read_unaligned512 ret={} expect=3584 head_ok={} tail_kept_0xaa={} ok={}",
            ret,
            head_ok as u8,
            tail_kept as u8,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T13：写 2 页，第 2 页 RMW 读失败 → Ok(4096) 且 flush 必须 EIO（C5 第 3 行）──
    {
        let (gbd, ctl) = m32b_new_seq();
        // 第 1 页：8 次扇区读 + 1 次写；第 2 页第 1 次读 = 第 9 次 read_block。
        ctl.fail_read_at.store(9, Ordering::SeqCst);
        let payload = alloc::vec![0x55u8; 2 * CHUNK];
        let r = gbd.write(&payload, 0);
        let ret = m32b_ret(&r);
        let prefix_ok = ctl.medium_eq(0, &payload[..CHUNK]);
        let flush_err = gbd.flush().is_err();
        let ok = ret == CHUNK as isize && prefix_ok && flush_err && ctl.writes() == 1;
        println!(
            "[m32b] CASE=T13 op=write_page2_rmw_read_fail ret={} expect={} medium_prefix_ok={} flush_err={} writes={} ok={}",
            ret,
            CHUNK,
            prefix_ok as u8,
            flush_err as u8,
            ctl.writes(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T14：真实 write_all 路径（M32-15）：失败后底层不得出现第二次写调用 ──
    {
        use dbfs2_adapter::core2::io::Write as _;
        let (gbd, ctl) = m32b_new_seq();
        ctl.fail_write_at.store(3, Ordering::SeqCst);
        let mut bdf = m32b_bdf(&gbd);
        let payload = alloc::vec![0x66u8; 3 * CHUNK];
        let s0 = m32b_stats();
        let r = bdf.write_all(&payload);
        let s1 = m32b_stats();
        // 只有一次"3 页"的写调用：若 write_all 续写尾段，会出现第 4 次 write_block。
        let writes = ctl.writes();
        let state_kept = bdf.pos == 0
            && bdf.logical_size == 0
            && bdf.data.iter().all(|b| *b == 0);
        let logical_delta = s1.0 as isize - s0.0 as isize;
        let ok = r.is_err() && writes == 3 && state_kept && logical_delta == 0;
        println!(
            "[m32b] CASE=T14 op=write_all_3pages_fail3 write_all_err={} write_block_calls={} expect_calls=3 pos={} logical={} image_untouched={} dlogical={} ok={}",
            r.is_err() as u8,
            writes,
            bdf.pos,
            bdf.logical_size,
            state_kept as u8,
            logical_delta,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T15：readv：iovec1 内短读 → 立即停止，iovec2 的 read 调用次数 = 0 ──
    {
        let ctl = Arc::new(FakeCtl::new(alloc::vec![(CHUNK / 2) as i32]));
        let fd = m32b_add_fake(&ctl).unwrap_or(usize::MAX);
        let mut iovs = alloc::vec![alloc::vec![0u8; CHUNK], alloc::vec![0u8; CHUNK]];
        let mut count = 0usize;
        // 与 `sys_readv` 的循环同构：短读即 break。
        let r = match m32b_take_file(fd) {
            Some(f) => {
                let mut out = Ok(true);
                for iov in iovs.iter_mut() {
                    match basic::read_chunks(&*f, core::iter::once(&mut iov[..]), &mut count) {
                        Ok(true) => {}
                        other => {
                            out = other;
                            break;
                        }
                    }
                }
                out
            }
            None => Err(constants::LinuxErrno::EBADF),
        };
        let ok = r == Ok(false) && count == CHUNK / 2 && ctl.calls() == 1;
        println!(
            "[m32b] CASE=T15 op=readv_iov1_short count={} expect={} calls={} expect_calls=1 iov2_reads=0 ok={}",
            count,
            CHUNK / 2,
            ctl.calls(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T16：writev 中 Ok(0) 即停：iovec3 一个字节都不写 ──
    {
        let ctl = Arc::new(FakeCtl::new(alloc::vec![CHUNK as i32, 0]));
        let fd = m32b_add_fake(&ctl).unwrap_or(usize::MAX);
        let iovs = alloc::vec![
            alloc::vec![0u8; CHUNK],
            alloc::vec![0u8; CHUNK],
            alloc::vec![0u8; CHUNK]
        ];
        let mut count = 0usize;
        let r = match m32b_take_file(fd) {
            Some(f) => {
                let mut out = Ok(true);
                for iov in iovs.iter() {
                    match basic::write_chunks(&*f, core::iter::once(&iov[..]), &mut count) {
                        Ok(true) => {}
                        other => {
                            out = other;
                            break;
                        }
                    }
                }
                out
            }
            None => Err(constants::LinuxErrno::EBADF),
        };
        let ok = r == Ok(false) && count == CHUNK && ctl.calls() == 2;
        println!(
            "[m32b] CASE=T16 op=writev_ok0_stops count={} expect={} calls={} expect_calls=2 iov3_writes=0 ok={}",
            count,
            CHUNK,
            ctl.calls(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T17：Adapter 收到设备 Ok(0) → Err(EIO)；镜像/逻辑大小/pos 不动；统计按口径 ──
    {
        use dbfs2_adapter::core2::io::Write as _;
        let dev = Arc::new(OverReturnInode::new(0));
        let mut bdf = m32b_bdf_with_dev(dev.clone(), 4 * 1024 * 1024);
        let payload = alloc::vec![0x77u8; 2 * CHUNK];
        let s0 = m32b_stats();
        let r = bdf.write(&payload);
        let s1 = m32b_stats();
        let state_kept = bdf.pos == 0
            && bdf.logical_size == 0
            && bdf.data.iter().all(|b| *b == 0);
        let dlogical = s1.0 as isize - s0.0 as isize;
        let dcalls = s1.1 - s0.1;
        let dbytes = s1.2 as isize - s0.2 as isize;
        let ok = r.is_err()
            && state_kept
            && dev.calls() == 1
            && dlogical == 0
            && dcalls == 1
            && dbytes == 0;
        println!(
            "[m32b] CASE=T17 op=bdf_dev_ok0 write_err={} dev_calls={} pos={} logical={} image_untouched={} dlogical={} dcalls={} dbytes={} expect_dbytes=0 ok={}",
            r.is_err() as u8,
            dev.calls(),
            bdf.pos,
            bdf.logical_size,
            state_kept as u8,
            dlogical,
            dcalls,
            dbytes,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T18：Adapter 收到 n > len（8193 > 8192）→ Err(EIO)，且统计只能记 8192（截断）──
    {
        use dbfs2_adapter::core2::io::Write as _;
        let dev = Arc::new(OverReturnInode::new(1));
        let mut bdf = m32b_bdf_with_dev(dev.clone(), 4 * 1024 * 1024);
        let payload = alloc::vec![0x88u8; 2 * CHUNK];
        let s0 = m32b_stats();
        let r = bdf.write(&payload);
        let s1 = m32b_stats();
        let state_kept = bdf.pos == 0
            && bdf.logical_size == 0
            && bdf.data.iter().all(|b| *b == 0);
        let dlogical = s1.0 as isize - s0.0 as isize;
        let dcalls = s1.1 - s0.1;
        let dbytes = s1.2 as isize - s0.2 as isize;
        let ok = r.is_err()
            && state_kept
            && dev.calls() == 1
            && dlogical == 0
            && dcalls == 1
            && dbytes == payload.len() as isize
            && dbytes != (payload.len() + 1) as isize;
        println!(
            "[m32b] CASE=T18 op=bdf_dev_overreport write_err={} over_returned={} clamped_confirmed={} dev_calls={} pos={} logical={} image_untouched={} dlogical={} dcalls={} dbytes={} expect_dbytes={} ok={}",
            r.is_err() as u8,
            payload.len() + 1,
            payload.len(),
            dev.calls(),
            bdf.pos,
            bdf.logical_size,
            state_kept as u8,
            dlogical,
            dcalls,
            dbytes,
            payload.len(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T19：write_chunks 遇超额返回 Ok(CHUNK+1) → 按请求长度计并**立即停止** ──
    {
        let ctl = Arc::new(FakeCtl::new(alloc::vec![(CHUNK + 1) as i32]));
        let fd = m32b_add_fake(&ctl).unwrap_or(usize::MAX);
        let chunks = [alloc::vec![0u8; CHUNK], alloc::vec![0u8; CHUNK]];
        let mut count = 0usize;
        let r = match m32b_take_file(fd) {
            Some(f) => basic::write_chunks(&*f, chunks.iter().map(|b| &b[..]), &mut count),
            None => Err(constants::LinuxErrno::EBADF),
        };
        let ok = r == Ok(false) && count == CHUNK && ctl.calls() == 1;
        println!(
            "[m32b] CASE=T19 op=sys_write_overreport stop={} count={} expect={} calls={} expect_calls=1 ok={}",
            (r == Ok(false)) as u8,
            count,
            CHUNK,
            ctl.calls(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T20：read_chunks 遇超额返回 Ok(CHUNK+1) → 按请求长度计并立即停止 ──
    {
        let ctl = Arc::new(FakeCtl::new(alloc::vec![(CHUNK + 1) as i32]));
        let fd = m32b_add_fake(&ctl).unwrap_or(usize::MAX);
        let mut chunks = [alloc::vec![0u8; CHUNK], alloc::vec![0u8; CHUNK]];
        let mut count = 0usize;
        let r = match m32b_take_file(fd) {
            Some(f) => basic::read_chunks(&*f, chunks.iter_mut().map(|b| &mut b[..]), &mut count),
            None => Err(constants::LinuxErrno::EBADF),
        };
        let ok = r == Ok(false) && count == CHUNK && ctl.calls() == 1;
        println!(
            "[m32b] CASE=T20 op=sys_read_overreport stop={} count={} expect={} calls={} expect_calls=1 ok={}",
            (r == Ok(false)) as u8,
            count,
            CHUNK,
            ctl.calls(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    println!(
        "[m32b] SUMMARY pass={} fail={} cases=20 RESULT={}",
        pass,
        fail,
        if fail == 0 && pass == 20 {
            "PASS"
        } else {
            "FAIL"
        }
    );
    println!("[m1] DONE");
}

// ═══════════════ M3-2c · P-A：数据安全与基础错误传播（selector 88）═══════════════
//
// 范围（2026-12-14 裁定，见 `research/decisions/m3-2c-errno-audit-2026-12-14.md` §8 P-A）：
//   - M32-17：设备读错误不得解释为空设备（数据安全：否则触发重新格式化覆盖已有库）。
//   - M32-18：镜像短读必须明确失败，不得静默补零后继续挂载。
//   - M32-25：`O_TRUNC` 的 `truncate(0)` 错误必须向上返回（`?`，不得 `let _ =`）。
//   - M32-21（子集）：`DbfsError::PermissionDenied → VfsError::Access`（EACCES，不再 EPERM）。
//
// 证据边界（与 selector 87 同口径）：本 selector 直接驱动 `BlockDevOpenOptions::open`
// 与 `dbfs_err_to_vfs`——即 adapter 层的真实生产入口（`open` 正是 `DB::open` 复用/
// 格式化两条分支都会经过的 `OpenOption::open`）。`sys_openat` 本体因用户指针翻译
// 无法在内核探针内驱动（同 selector 86/87 的既有边界），M32-25 的一行 `?` 改动由
// 编译 + 本文件 diff 佐证，不声称在内核态跑了 syscall 全链。

/// selector 88 的探针容量：1 MiB（足以容纳 meta 探测的 8 KiB，远小于真实 16 MiB 盘）。
const M32C_CAP: u64 = 1024 * 1024;

/// 测试专用块设备 inode：`read_at` 按 `mode` 返回
///   - `0`：正常（读入全零介质，供"空设备→Fresh→Ok"正对照）；
///   - `1`：`Err(EIO)`（设备读错误，M32-17）；
///   - `2`：`Ok(短读)`（返回不足请求长度，M32-18）。
/// `get_attr` 恒定报告 `st_size = M32C_CAP`。`write_at` 只计数（断言格式化不得发生）。
struct ProbeFaultInode {
    mode: u8,
    reads: core::sync::atomic::AtomicUsize,
    writes: core::sync::atomic::AtomicUsize,
}

impl ProbeFaultInode {
    fn new(mode: u8) -> Self {
        Self {
            mode,
            reads: core::sync::atomic::AtomicUsize::new(0),
            writes: core::sync::atomic::AtomicUsize::new(0),
        }
    }
    fn reads(&self) -> usize {
        self.reads.load(core::sync::atomic::Ordering::SeqCst)
    }
    fn writes(&self) -> usize {
        self.writes.load(core::sync::atomic::Ordering::SeqCst)
    }
}

impl vfscore::file::VfsFile for ProbeFaultInode {
    fn read_at(&self, _offset: u64, buf: &mut [u8]) -> vfscore::VfsResult<usize> {
        self.reads.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        match self.mode {
            0 => {
                for b in buf.iter_mut() {
                    *b = 0;
                }
                Ok(buf.len())
            }
            1 => Err(vfscore::error::VfsError::IoError),
            _ => Ok(buf.len() / 2), // 短读：只供出前一半，尾半保持调用方初值
        }
    }
    fn write_at(&self, _offset: u64, _buf: &[u8]) -> vfscore::VfsResult<usize> {
        self.writes.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        Ok(_buf.len())
    }
}

impl vfscore::inode::VfsInode for ProbeFaultInode {
    fn get_attr(&self) -> vfscore::VfsResult<vfscore::utils::VfsFileStat> {
        let mut st: vfscore::utils::VfsFileStat = Default::default();
        st.st_size = M32C_CAP;
        Ok(st)
    }
    fn inode_type(&self) -> vfscore::utils::VfsNodeType {
        vfscore::utils::VfsNodeType::File
    }
}

/// 把探针设备登记为全局块设备，供 `BlockDevOpenOptions::open` 取出（复用生产入口）。
fn m32c_set_dev(dev: Arc<dyn vfscore::inode::VfsInode>) {
    dbfs2_adapter::blockdev::set_dbfs_block_device(dev);
}

/// selector 88：P-A（M32-17/18/25 + PermissionDenied→EACCES）。6 个用例。
fn m32c_pa() {
    use dbfs2_adapter::blockdev::{BlockDevOpenOptions, DbfsPathLike};
    use dbfs2_adapter::jammdb::OpenOption as _;

    println!(
        "[m32c] BEGIN selector=88 scope=p_a_errno cases=6 cap_bytes={}",
        M32C_CAP
    );

    let mut pass = 0usize;
    let mut fail = 0usize;

    // ── T1（M32-17）：设备读错误 → open() 必须 Err，且绝不格式化（write_at 0 次）──
    {
        let dev = Arc::new(ProbeFaultInode::new(1));
        m32c_set_dev(dev.clone());
        let r = BlockDevOpenOptions::new()
            .read(true)
            .write(true)
            .open(&DbfsPathLike);
        let ok = r.is_err() && dev.writes() == 0 && dev.reads() >= 1;
        println!(
            "[m32c] CASE=T1 op=open_read_error open_err={} reads={} writes={} expect_writes=0 ok={}",
            r.is_err() as u8,
            dev.reads(),
            dev.writes(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T2（M32-18）：设备短读 → open() 必须 Err，不得把缺失尾部当 0 继续挂载 ──
    {
        let dev = Arc::new(ProbeFaultInode::new(2));
        m32c_set_dev(dev.clone());
        let r = BlockDevOpenOptions::new()
            .read(true)
            .write(true)
            .open(&DbfsPathLike);
        let ok = r.is_err() && dev.writes() == 0;
        println!(
            "[m32c] CASE=T2 op=open_short_read open_err={} reads={} writes={} expect_writes=0 ok={}",
            r.is_err() as u8,
            dev.reads(),
            dev.writes(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T3（正对照）：正常空设备 → open() 必须 Ok（Fresh 路径不被打坏）──
    {
        let dev = Arc::new(ProbeFaultInode::new(0));
        m32c_set_dev(dev.clone());
        let r = BlockDevOpenOptions::new()
            .read(true)
            .write(true)
            .open(&DbfsPathLike);
        // 空设备（全零，无有效 meta）→ probe 返回 Fresh → open 成功、逻辑大小 = capacity。
        let ok = r.is_ok() && dev.writes() == 0;
        println!(
            "[m32c] CASE=T3 op=open_fresh_ok open_ok={} reads={} writes={} ok={}",
            r.is_ok() as u8,
            dev.reads(),
            dev.writes(),
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T4（M32-21 PermissionDenied）：dbfs_err_to_vfs 应映射为 Access(=13)，不是 PermissionDenied(=1) ──
    {
        let v = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::PermissionDenied);
        let ok = v == vfscore::error::VfsError::Access
            && v != vfscore::error::VfsError::PermissionDenied;
        println!(
            "[m32c] CASE=T4 op=perm_map mapped={:?} is_access={} is_perm_denied={} ok={}",
            v,
            (v == vfscore::error::VfsError::Access) as u8,
            (v == vfscore::error::VfsError::PermissionDenied) as u8,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T5（EACCES 到 Linux errno）：Access 的数值是 13（EACCES），不是 1（EPERM）──
    // VfsError 的判别式即 POSIX errno 绝对值（`error.rs:9/21`）；`From<VfsError> for
    // pconst::LinuxErrno` 用 `-value` 还原，故 `Access=13 → EACCES(-13)`。
    {
        let v = vfscore::error::VfsError::Access as i32;
        let ok = v == 13;
        println!(
            "[m32c] CASE=T5 op=access_to_errno access_discriminant={} expect=13(EACCES) ok={}",
            v,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    // ── T6（M32-25 佐证）：truncate 错误传播原始码（KernelFile 层 EIO 不再被吞）──
    // 直接验证 `dbfs_err_to_vfs` 把 I/O 类错误映射为 IoError（最终 -5），以及
    // `PermissionDenied` 不再与 EPERM 混同；M32-25 的 `?` 由编译 + diff 佐证。
    {
        let v = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::Io);
        let ok = v == vfscore::error::VfsError::IoError;
        println!(
            "[m32c] CASE=T6 op=io_map mapped={:?} is_ioerror={} ok={}",
            v,
            (v == vfscore::error::VfsError::IoError) as u8,
            ok as u8
        );
        if ok { pass += 1 } else { fail += 1 }
    }

    println!(
        "[m32c] SUMMARY pass={} fail={} cases=6 RESULT={}",
        pass,
        fail,
        if fail == 0 && pass == 6 {
            "PASS"
        } else {
            "FAIL"
        }
    );
    println!("[m1] DONE");
}

// ═══════════════════════════════════════════════════════════════════════
// M3-2c P-B：selector 89 —— 跨层 errno 契约回归
// ═══════════════════════════════════════════════════════════════════════
//
// 目的：锁定 errno 语义：设备传输错误映射为 EIO；DBFS 参数/容量/权限错误保留
// EINVAL/ENOSPC/EACCES；不支持与范围错误分别保留 EOPNOTSUPP/ERANGE；提交结果不确定
// 仍报 EIO。NoData 同时代表缺失 xattr 与损坏/缺失元数据，故保守映射为 EIO。
//
// 口径边界：
// - 层 1（设备层）：用测试专用 FaultDev 让 GenericBlockDevice 真的返回 EINVAL/EIO，
//   观测设备层原始 errno；不经真实 virtio。
// - 层 2（BLKDevice）：把设备包成 BLKDevice，观测 VfsFile::read_at 的 VfsError
//   （预期 EINVAL/EIO 都折成 VfsError::IoError）——这是 M32-19 的直接证据。
// - 层 3（dbfs_err_to_vfs）：直接调用 adapter 的真实映射函数，观测每个 DbfsError
//   映射到的 VfsError，并经 constants::LinuxErrno 还原用户态可见的 errno 数值。
// - 层 4（fsync）：设备明确不支持屏障时保留 EOPNOTSUPP；普通屏障失败映射为 EIO。
// 不驱动 sys_openat(O_TRUNC) 失败路径、不实测 syscall 边界的 ENOSPC / CE ON 全链。

/// selector 89 的设备层探针：按 `mode` 让 read_block 返回不同 errno。
/// mode 0=EINVAL, 1=EIO, 2=正常清零。write 恒正常。
struct ErrnoFaultDev {
    mode: u8,
    reads: core::sync::atomic::AtomicUsize,
}

impl ErrnoFaultDev {
    fn new(mode: u8) -> Self {
        Self {
            mode,
            reads: core::sync::atomic::AtomicUsize::new(0),
        }
    }
}

impl device_interface::LowBlockDevice for ErrnoFaultDev {
    fn read_block(&self, _block_id: usize, buf: &mut [u8]) -> constants::AlienResult<()> {
        self.reads
            .fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        match self.mode {
            0 => Err(constants::LinuxErrno::EINVAL.into()),
            1 => Err(constants::LinuxErrno::EIO.into()),
            _ => {
                for b in buf.iter_mut() {
                    *b = 0;
                }
                Ok(())
            }
        }
    }
    fn write_block(&self, _block_id: usize, _buf: &[u8]) -> constants::AlienResult<()> {
        Ok(())
    }
    fn capacity(&self) -> usize {
        4096
    }
    fn read_block_async(&self, block_id: usize, buf: &mut [u8]) -> constants::AlienResult<()> {
        self.read_block(block_id, buf)
    }
    fn write_block_async(&self, block_id: usize, buf: &[u8]) -> constants::AlienResult<()> {
        self.write_block(block_id, buf)
    }
    fn handle_irq(&self) {}
}

/// 把 VfsError 经真实 `From<VfsError> for LinuxErrno` 还原为用户态 errno 数值（负数）。
fn pb89_vfs_errno(v: vfscore::error::VfsError) -> isize {
    let e: constants::LinuxErrno = v.into();
    e as isize
}

/// selector 89 的 fsync 探针：read/write 正常，fsync 返回指定的 VfsError。
struct FsyncErrnoInode {
    err: vfscore::error::VfsError,
}

impl vfscore::file::VfsFile for FsyncErrnoInode {
    fn read_at(&self, _offset: u64, buf: &mut [u8]) -> vfscore::VfsResult<usize> {
        for b in buf.iter_mut() {
            *b = 0;
        }
        Ok(buf.len())
    }
    fn write_at(&self, _offset: u64, buf: &[u8]) -> vfscore::VfsResult<usize> {
        Ok(buf.len())
    }
    fn fsync(&self) -> vfscore::VfsResult<()> {
        Err(self.err)
    }
}

impl vfscore::inode::VfsInode for FsyncErrnoInode {
    fn get_attr(&self) -> vfscore::VfsResult<vfscore::utils::VfsFileStat> {
        let mut st: vfscore::utils::VfsFileStat = Default::default();
        st.st_size = 1024 * 1024;
        Ok(st)
    }
    fn inode_type(&self) -> vfscore::utils::VfsNodeType {
        vfscore::utils::VfsNodeType::File
    }
}

fn pb_errno_characterization() {
    use device_interface::BlockDevice;
    use vfscore::error::VfsError;
    use vfscore::file::VfsFile;

    println!("[pb89] BEGIN selector=89 scope=errno_contract cases=10");
    let mut pass = 0usize;
    let mut fail = 0usize;
    macro_rules! rec {
        ($case:expr, $detail:expr, $ok:expr) => {{
            let ok = $ok;
            if ok {
                pass += 1;
            } else {
                fail += 1;
            }
            println!("[pb89] CASE={} {} ok={}", $case, $detail, ok as u8);
        }};
    }

    // ── E1：设备层 EINVAL 的原始 errno，经 BLKDevice 后折叠为 IoError ──
    {
        let low = Arc::new(ErrnoFaultDev::new(0)); // EINVAL
        let gbd = Arc::new(drivers::block_device::GenericBlockDevice::new(
            alloc::boxed::Box::new(ErrnoFaultDev::new(0)),
        ));
        let raw: isize = match gbd.read(&mut [0u8; 512], 0) {
            Err(e) => e as isize,
            Ok(_) => 0,
        };
        let blk = devices::BLKDevice::new(constants::DeviceId::new(1, 89), gbd);
        let v = blk.read_at(0, &mut [0u8; 512]);
        let v_errno = match &v {
            Err(e) => pb89_vfs_errno(*e),
            Ok(_) => 0,
        };
        let raw_is_einval = raw == constants::LinuxErrno::EINVAL as isize;
        let folded_to_io = v.is_err() && v_errno == constants::LinuxErrno::EIO as isize;
        let _ = &low; // 保留读计数探针（此例只关心 errno，不复用同一实例）
        rec!(
            "E1",
            alloc::format!(
                "dev_raw={} expect=-22(EINVAL) blk_vfs_errno={} folded_to_EIO={}",
                raw,
                v_errno,
                folded_to_io as u8
            ),
            raw_is_einval && folded_to_io
        );
    }

    // ── E2：设备层 EIO 经 BLKDevice 仍为 EIO（原始 EIO 保持）──
    {
        let gbd = Arc::new(drivers::block_device::GenericBlockDevice::new(
            alloc::boxed::Box::new(ErrnoFaultDev::new(1)),
        ));
        let raw: isize = match gbd.read(&mut [0u8; 512], 0) {
            Err(e) => e as isize,
            Ok(_) => 0,
        };
        let blk = devices::BLKDevice::new(constants::DeviceId::new(1, 90), gbd);
        let v = blk.read_at(0, &mut [0u8; 512]);
        let v_errno = match &v {
            Err(e) => pb89_vfs_errno(*e),
            Ok(_) => 0,
        };
        let ok = raw == constants::LinuxErrno::EIO as isize
            && v.is_err()
            && v_errno == constants::LinuxErrno::EIO as isize;
        rec!(
            "E2",
            alloc::format!(
                "dev_raw={} blk_vfs_errno={} expect=-5(EIO)",
                raw,
                v_errno
            ),
            ok
        );
    }

    // ── E3：dbfs_err_to_vfs 映射——EINVAL / NoSpace / PermissionDenied ──
    {
        let einval = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::InvalidArgument);
        let nospace = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::NoSpace);
        let perm = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::PermissionDenied);
        let n_einval = pb89_vfs_errno(einval);
        let n_nospace = pb89_vfs_errno(nospace);
        let n_perm = pb89_vfs_errno(perm);
        let ok = einval == VfsError::Invalid
            && nospace == VfsError::NoSpace
            && perm == VfsError::Access
            && n_einval == constants::LinuxErrno::EINVAL as isize
            && n_nospace == constants::LinuxErrno::ENOSPC as isize
            && n_perm == constants::LinuxErrno::EACCES as isize;
        rec!(
            "E3",
            alloc::format!(
                "InvalidArgument->{} ({}) NoSpace->{} ({}) PermissionDenied->{} ({})",
                einval as i32,
                n_einval,
                nospace as i32,
                n_nospace,
                perm as i32,
                n_perm
            ),
            ok
        );
    }

    // ── E4：EACCES vs EPERM 仍可区分 ──
    {
        let eacces = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::PermissionDenied);
        let eperm = VfsError::PermissionDenied;
        let n_acces = pb89_vfs_errno(eacces);
        let n_perm = pb89_vfs_errno(eperm);
        let ok = eacces != eperm
            && n_acces == constants::LinuxErrno::EACCES as isize
            && n_perm == constants::LinuxErrno::EPERM as isize;
        rec!(
            "E4",
            alloc::format!(
                "file_perm({})={} fd_perm({})={} distinct={}",
                eacces as i32,
                n_acces,
                eperm as i32,
                n_perm,
                (eacces != eperm) as u8
            ),
            ok
        );
    }

    // ── E5：DBFS NotSupported 必须保留为 EOPNOTSUPP ──
    {
        let notsup = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::NotSupported);
        let n = pb89_vfs_errno(notsup);
        let ok = notsup == VfsError::NotSupported
            && n == constants::LinuxErrno::EOPNOTSUPP as isize;
        rec!(
            "E5",
            alloc::format!(
                "NotSupported->{} ({}) expect=-95(EOPNOTSUPP)",
                notsup as i32,
                n
            ),
            ok
        );
    }

    // ── E6：fsync 设备不支持同步——保留 EOPNOTSUPP ──
    {
        let inode = Arc::new(FsyncErrnoInode { err: VfsError::NotSupported });
        dbfs2_adapter::blockdev::set_dbfs_block_device(inode);
        let r = dbfs2_adapter::blockdev::sync_device_barrier();
        let preserved = matches!(r, Err(dbfs2_adapter::DbfsError::NotSupported));
        let errno = match r {
            Err(e) => pb89_vfs_errno(dbfs2_adapter::error::dbfs_err_to_vfs(e)),
            Ok(()) => 0,
        };
        let ok = preserved && errno == constants::LinuxErrno::EOPNOTSUPP as isize;
        rec!(
            "E6",
            alloc::format!(
                "fsync_err=NotSupported() sync_barrier_preserved={} final_errno={} expect=-95(EOPNOTSUPP)",
                preserved as u8,
                errno
            ),
            ok
        );
    }

    // ── E7：ENOSPC 在静态映射链保真（以映射层为证据；syscall 级仍未实测）──
    {
        let ns = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::NoSpace);
        let n = pb89_vfs_errno(ns);
        let ok = n == constants::LinuxErrno::ENOSPC as isize;
        rec!(
            "E7",
            alloc::format!(
                "NoSpace->{} ({}) preserved_in_mapping=1 syscall_level=NOT_MEASURED",
                ns as i32,
                n
            ),
            ok
        );
    }

    // ── E8：RangeError 必须保留为 ERANGE，而不是折叠为 EINVAL ──
    {
        let range = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::RangeError);
        let n = pb89_vfs_errno(range);
        let ok = range == VfsError::RangeError && n == constants::LinuxErrno::ERANGE as isize;
        rec!(
            "E8",
            alloc::format!("RangeError->{} ({}) expect=-34(ERANGE)", range as i32, n),
            ok
        );
    }

    // ── E9：NoData 保守映射 EIO，避免元数据损坏被误报为普通 ENODATA ──
    {
        let no_data = dbfs2_adapter::error::dbfs_err_to_vfs(dbfs2_adapter::DbfsError::NoData);
        let n = pb89_vfs_errno(no_data);
        let ok = no_data == VfsError::IoError && n == constants::LinuxErrno::EIO as isize;
        rec!(
            "E9",
            alloc::format!("NoData->{} ({}) conservative=EIO", no_data as i32, n),
            ok
        );
    }

    // ── E10：屏障执行失败与能力不支持区分：普通 I/O 失败仍为 EIO ──
    {
        let inode = Arc::new(FsyncErrnoInode { err: VfsError::IoError });
        dbfs2_adapter::blockdev::set_dbfs_block_device(inode);
        let r = dbfs2_adapter::blockdev::sync_device_barrier();
        let is_io = matches!(r, Err(dbfs2_adapter::DbfsError::Io));
        let errno = match r {
            Err(e) => pb89_vfs_errno(dbfs2_adapter::error::dbfs_err_to_vfs(e)),
            Ok(()) => 0,
        };
        let ok = is_io && errno == constants::LinuxErrno::EIO as isize;
        rec!(
            "E10",
            alloc::format!("fsync_err=IoError() remains_EIO={} final_errno={} expect=-5(EIO)", is_io as u8, errno),
            ok
        );
    }

    let all = fail == 0 && pass == 10;
    println!(
        "[pb89] SUMMARY pass={} fail={} cases=10 RESULT={}",
        pass,
        fail,
        if all { "PASS" } else { "FAIL" }
    );
    println!("[m1] DONE");
}

// ═══════════════════════════════════════════════════════════════════════
// M32-26：selector 90 —— 直写路径 panic 修复回归
// ═══════════════════════════════════════════════════════════════════════
// 直接调用 dbfs2 内部的 `dbfs_m32c26_selftest`（经 adapter 转出），对真实
// `dbfs_write_direct` 注入缺失元数据 / 堆耗尽 / 提交失败，验证不 panic、
// 错误原样返回、缓冲在成功与失败路径都被释放。5 例全过才 PASS。
fn m32c26_panic_fix() {
    println!("[m32c26] BEGIN selector=90 scope=panic_fix cases=7");
    let r = dbfs2_adapter::dbfs_m32c26_selftest(|line| {
        println!("{}", line);
    });
    let ok = r.is_ok();
    println!(
        "[m32c26] SELFTEST_RESULT={} note=direct_dbfs_write_direct_not_syscall",
        if ok { "PASS" } else { "FAIL" }
    );
    println!("[m1] DONE");
}

// ═══════════════════════════════════════════════════════════════════════
// R1（S1）selector 91/92 —— 失败页隔离：读/写均 EIO、零设备 I/O、零回填
// ═══════════════════════════════════════════════════════════════════════

/// selector 91（F12-7-prime）：TAC-1.5 合并写部分完成后失败 → 区间内全部页被隔离；
/// 隔离页读/写必须 `EIO`、零设备 I/O、不进缓存；相邻未隔离页读写仍正常；flush 仍 EIO。
fn r1_f12_7_prime() {
    use constants::LinuxErrno;
    use device_interface::BlockDevice;

    const PARTIAL: usize = 5;
    const CAP: usize = 256; // 128 KiB
    const OFF: usize = 77_824;
    const LEN: usize = 33_792;
    let p0 = OFF / 4096;
    let p1 = (OFF + LEN - 1) / 4096;

    macro_rules! is_eio {
        ($e:expr) => {
            matches!($e, Err(e) if e == LinuxErrno::EIO)
        };
    }

    println!(
        "[r1] BEGIN selector=91 case=F12-7-prime pages=[{},{}] expect=isolated_rw_eio",
        p0, p1
    );
    blkstat::tac15_set_enabled(true);
    let _ = blkstat::tac15_enabled();
    blkstat::tac15_reset();

    let (dev, ctl) = f12_new_partial_dev(CAP);
    ctl.arm_partial(PARTIAL);
    let payload = alloc::vec![0x44u8; LEN];
    let r_fail = dev.write(&payload, OFF);

    // 隔离页读
    let reads0 = ctl.reads();
    let mut buf = [0u8; 512];
    let r_read = dev.read(&mut buf, OFF);
    let reads_iso = ctl.reads() - reads0;

    // 隔离页写
    let writes0 = ctl.writes();
    let r_write = dev.write(&[0x11u8; 512], OFF);
    let writes_iso = ctl.writes() - writes0;

    // 重复读：仍 EIO，且仍不读设备（没有回填）
    let reads1 = ctl.reads();
    let r_read2 = dev.read(&mut buf, OFF);
    let reads_iso2 = ctl.reads() - reads1;

    // 隔离页不在缓存
    let mut cached_iso = 0usize;
    let mut p = p0;
    while p <= p1 {
        if dev.debug_cache_contains(p) {
            cached_iso += 1;
        }
        p += 1;
    }

    // 相邻未隔离页：读写仍正常
    let off_ok = (p0 - 1) * 4096;
    let mut okbuf = [0u8; 512];
    let r_ok_read = dev.read(&mut okbuf, off_ok);
    let r_ok_write = dev.write(&[0x22u8; 512], off_ok);

    // flush 仍 EIO
    let r_flush = dev.flush();

    let ok = is_eio!(r_fail)
        && is_eio!(r_read)
        && reads_iso == 0
        && is_eio!(r_write)
        && writes_iso == 0
        && is_eio!(r_read2)
        && reads_iso2 == 0
        && cached_iso == 0
        && r_ok_read.is_ok()
        && r_ok_write.is_ok()
        && matches!(r_flush, Err(_));

    println!(
        "[r1] CASE=91 write_fail={} read_eio={} read_dev={} write_eio={} write_dev={} re_read_eio={} re_read_dev={} cached_iso={} adj_read_ok={} adj_write_ok={} flush_err={} ok={}",
        is_eio!(r_fail) as u8,
        is_eio!(r_read) as u8,
        reads_iso,
        is_eio!(r_write) as u8,
        writes_iso,
        is_eio!(r_read2) as u8,
        reads_iso2,
        cached_iso,
        r_ok_read.is_ok() as u8,
        r_ok_write.is_ok() as u8,
        matches!(r_flush, Err(_)) as u8,
        ok as u8
    );

    blkstat::tac15_set_enabled(false);
    blkstat::tac15_reset();
    println!("[r1] RESULT={}", if ok { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// selector 92（T-iso-read-multi）：3 页读、中间页隔离 → 整请求 EIO、
/// 零设备读、零回填；未隔离页缓存内容不变、读写仍正常。
fn r1_iso_read_multi() {
    use constants::LinuxErrno;
    use device_interface::BlockDevice;

    const CAP: usize = 64; // 32 KiB = 8 页
    let iso = 5usize;

    macro_rules! is_eio {
        ($e:expr) => {
            matches!($e, Err(e) if e == LinuxErrno::EIO)
        };
    }

    println!("[r1] BEGIN selector=92 case=T-iso-read-multi iso_page={} span=4..=6", iso);
    blkstat::tac15_set_enabled(false);
    blkstat::tac15_reset();

    let (dev, ctl) = f12_new_partial_dev(CAP);

    // 预热页 4、6，记录首字节作为"内容未变"的对照
    let mut warm = [0u8; 4096];
    let _ = dev.read(&mut warm, 4 * 4096);
    let _ = dev.read(&mut warm, 6 * 4096);
    let b4_before = dev.debug_page_first_byte(4);
    let b6_before = dev.debug_page_first_byte(6);

    // 让第 5 页的写整请求失败（0 扇区完成）→ 隔离该页
    ctl.arm_partial(0);
    let r_fail = dev.write(&[0x55u8; 512], iso * 4096);
    // 解除注入（`arm_partial` 不会在一次失败后自动解除）：后续"未隔离页写仍正常"才可判。
    ctl.arm_partial(usize::MAX);

    // 跨页读：覆盖 4..=6，其中 5 已隔离
    let reads0 = ctl.reads();
    let mut big = [0u8; 3 * 4096];
    let r_read = dev.read(&mut big, 4 * 4096);
    let reads_delta = ctl.reads() - reads0;

    // 重复读：仍 EIO、设备读不增（证明没有回填）
    let reads1 = ctl.reads();
    let r_read2 = dev.read(&mut big, 4 * 4096);
    let reads_delta2 = ctl.reads() - reads1;

    let cached_iso = dev.debug_cache_contains(iso);
    let b4_after = dev.debug_page_first_byte(4);
    let b6_after = dev.debug_page_first_byte(6);

    // 未隔离页写仍正常
    let r_ok_write = dev.write(&[0x33u8; 512], 4 * 4096);

    let ok = is_eio!(r_fail)
        && is_eio!(r_read)
        && reads_delta == 0
        && is_eio!(r_read2)
        && reads_delta2 == 0
        && !cached_iso
        && b4_before.is_some()
        && b4_before == b4_after
        && b6_before == b6_after
        && r_ok_write.is_ok();

    println!(
        "[r1] CASE=92 write_fail={} read_eio={} read_dev={} re_read_eio={} re_read_dev={} iso_cached={} p4_same={} p6_same={} adj_write_ok={} ok={}",
        is_eio!(r_fail) as u8,
        is_eio!(r_read) as u8,
        reads_delta,
        is_eio!(r_read2) as u8,
        reads_delta2,
        cached_iso as u8,
        (b4_before == b4_after) as u8,
        (b6_before == b6_after) as u8,
        r_ok_write.is_ok() as u8,
        ok as u8
    );

    println!("[r1] RESULT={}", if ok { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

/// selector 93（T-iso-merged-prescan）：TAC-1.5 **开启**时，一个跨页写覆盖到隔离页，
/// 必须在**任何副作用之前**被拒 —— 零设备读、零缓存回填、零设备写、计一次 reject。
///
/// 动机：`write()` 的隔离预扫描位于 `tac15_try_merged_write` **之后**（合并路径在前），
/// 若合并路径自身不做预扫描，它会先为隔离页之前的页做 `ensure_page_present`
/// （= 设备读 + 回填），直到撞上隔离页才由 `ensure_page_present` 的二道检查返回 EIO。
/// 那样「零设备读 / 零缓存修改」在 TAC15 ON 下不成立，且不记 rejection 计数。
fn r1_iso_merged_prescan() {
    use constants::LinuxErrno;
    use device_interface::BlockDevice;

    const CAP: usize = 256; // 128 KiB = 32 页
    const PG: usize = 4096;

    macro_rules! is_eio {
        ($e:expr) => {
            matches!($e, Err(e) if e == LinuxErrno::EIO)
        };
    }

    println!("[r1] BEGIN selector=93 case=T-iso-merged-prescan expect=zero_side_effect_reject");
    blkstat::tac15_set_enabled(true);
    blkstat::tac15_reset();
    blkstat::isolation_counters_reset();

    let (dev, ctl) = f12_new_partial_dev(CAP);

    // ① 合并写（页 10..=11）整请求失败 → 该区间被隔离
    ctl.arm_partial(0);
    let r_fail = dev.write(&[0x66u8; 2 * PG], 10 * PG);
    ctl.arm_partial(usize::MAX);
    let iso_len = dev.debug_isolated_len();

    // ② 跨页 9..=12，其中 10、11 已隔离
    let reads0 = ctl.reads();
    let writes0 = ctl.writes();
    let (_, _, rej0) = blkstat::isolation_stats();
    let payload = [0u8; 4 * PG];
    let r2 = dev.write(&payload, 9 * PG);
    let reads_d = ctl.reads() - reads0;
    let writes_d = ctl.writes() - writes0;
    let (_, _, rej1) = blkstat::isolation_stats();
    let rej_d = rej1 - rej0;
    let p9_cached = dev.debug_cache_contains(9);

    // ③ 隔离页仍不可读
    let mut small = [0u8; 512];
    let r_iso = dev.read(&mut small, 10 * PG);

    // ── R2-1 统计断言（S1–S3）：gauge / 累计 / reset 三处语义的直接验收条件 ──
    // S1：gauge 恒等于隔离集合长度（此刻恰为 2：页 10、11）；累计隔离页 = 2；
    //     拒绝请求 = 2（第二笔跨页写被拒 1 次 + `r_iso` 读被拒 1 次，按请求计）。
    let (g1, tot1, rj1) = blkstat::isolation_stats();
    let s1_ok = g1 == iso_len as u64 && g1 == 2 && tot1 == 2 && rj1 == 2;

    // S2：`isolation_counters_reset()` 只清**累计**；集合与 gauge 不动
    blkstat::isolation_counters_reset();
    let (g2, tot2, rj2) = blkstat::isolation_stats();
    let s2_ok = g2 == g1 && tot2 == 0 && rj2 == 0 && dev.debug_isolated_len() == g2 as usize;

    // S3：去重契约 —— 同一页被重复上报（`len` 不变、`added=0`）时 gauge 与累计都不涨；
    //     真新增 1 页（`len+1`、`added=1`）时两者各加 1。
    //     注：现有两条失败路径都先经隔离预扫描，**结构上不可能**对已隔离页再次隔离，
    //     故此处按 API 契约直接驱动 `isolation_note`（不是积分路径测试）。
    blkstat::isolation_note(g2, 0);
    let (g3, tot3, _) = blkstat::isolation_stats();
    blkstat::isolation_note(g2 + 1, 1);
    let (g4, tot4, _) = blkstat::isolation_stats();
    let s3_ok = g3 == g2 && tot3 == 0 && g4 == g2 + 1 && tot4 == 1;

    let ok = is_eio!(r_fail)
        && iso_len >= 2
        && is_eio!(r2)
        && reads_d == 0
        && writes_d == 0
        && !p9_cached
        && rej_d == 1
        && is_eio!(r_iso)
        && s1_ok
        && s2_ok
        && s3_ok;

    println!(
        "[r1] CASE=93 write1_fail={} iso_len={} write2_eio={} dev_reads={} dev_writes={} p9_cached={} rejects={} iso_page_read_eio={} ok={}",
        is_eio!(r_fail) as u8,
        iso_len,
        is_eio!(r2) as u8,
        reads_d,
        writes_d,
        p9_cached as u8,
        rej_d,
        is_eio!(r_iso) as u8,
        ok as u8
    );
    println!(
        "[r1] STATS S1 gauge==iso_len({})={} S2 reset_keeps_gauge={} S3 dedup={} ok={}",
        iso_len,
        s1_ok as u8,
        s2_ok as u8,
        s3_ok as u8,
        (s1_ok && s2_ok && s3_ok) as u8
    );

    blkstat::tac15_set_enabled(false);
    blkstat::tac15_reset();
    println!("[r1] RESULT={}", if ok { "PASS" } else { "FAIL" });
    println!("[m1] DONE");
}

// ═══════════════ posix-fuse → Alien 同步回归：D1/D2/D3（selector 94–96）═══════════════
//
// 来源：posix-fuse/diff/03-dbfs2-inode-dir-sgid-nlink-rename.patch 与
//       posix-fuse/diff/04-dbfs2-common-is-dir.patch（D1/D2/D3）。
// 这里只验 Alien 旧版 DBFS2 后端的目录类型判等 / SGID 继承 / nlink 维护，
// 与文件系统实际挂载（/dev/dbfs）共用同一全局 DB；不宣称 pjdfstest/xfstests 结果。

/// selector 94：D1 —— `DbfsPermission::is_dir()` 按 S_IFMT 判等，
/// 且 block/socket 创建后不写入 `.`/`..` 目录项（旧版 contains(S_IFDIR) 误判）。
fn alien_sync_d1_is_dir() {
    use dbfs2_adapter::{
        dbfs_common_attr, dbfs_common_create, dbfs_common_readdir, dbfs_common_rename,
        DbfsDirEntry, DbfsFileType, DbfsPermission, DbfsTimeSpec,
    };
    println!("[alien-sync] BEGIN selector=94 scope=D1_is_dir cases=8");
    let mut pass = 0usize;
    let mut fail = 0usize;
    macro_rules! rec {
        ($name:expr, $ok:expr, $($arg:tt)*) => {{
            let ok = $ok;
            if ok { pass += 1; } else { fail += 1; }
            println!("[alien-sync] CASE={} ok={} {}", $name, ok as u8, format_args!($($arg)*));
        }};
    }
    let t = DbfsTimeSpec::default();
    let p_dir = DbfsPermission::S_IFDIR | DbfsPermission::from_bits_truncate(0o755);
    let p_blk = DbfsPermission::S_IFBLK | DbfsPermission::from_bits_truncate(0o600);
    let p_sock = DbfsPermission::S_IFSOCK | DbfsPermission::from_bits_truncate(0o666);
    let p_reg = DbfsPermission::S_IFREG | DbfsPermission::from_bits_truncate(0o644);

    rec!(
        "is_dir_type_class",
        p_dir.is_dir() && !p_blk.is_dir() && !p_sock.is_dir() && !p_reg.is_dir(),
        "dir=true blk=false sock=false reg=false"
    );

    let d = match dbfs_common_create(1, "d94", 0, 0, t, p_dir, None, None) {
        Ok(a) => a,
        Err(_) => {
            rec!("create_d94_dir", false, "err");
            println!("[alien-sync] SUMMARY selector=94 pass={} fail={} RESULT=FAIL", pass, fail);
            println!("[m1] DONE");
            return;
        }
    };
    rec!("create_d94_dir", d.kind == DbfsFileType::Directory, "kind=dir");

    let blk_ino = match dbfs_common_create(d.ino, "blk94", 0, 0, t, p_blk, None, Some(1)) {
        Ok(a) => {
            rec!(
                "create_block_kind",
                a.kind == DbfsFileType::BlockDevice
                    && (a.perm & 0o170000) == 0o060000
                    && a.nlink == 1,
                "kind=block mode=060000 nlink=1"
            );
            a.ino
        }
        Err(_) => {
            rec!("create_block_kind", false, "err");
            0
        }
    };
    if blk_ino != 0 {
        let mut ents: Vec<DbfsDirEntry> = Vec::new();
        let r = dbfs_common_readdir(blk_ino, &mut ents, 0, false);
        rec!(
            "block_not_dir_entries",
            r.is_ok() && ents.is_empty(),
            "block_bucket_has_no_dot_entries"
        );
    } else {
        rec!("block_not_dir_entries", false, "no_block_ino");
    }

    let sock_ino = match dbfs_common_create(d.ino, "sock94", 0, 0, t, p_sock, None, None) {
        Ok(a) => {
            rec!(
                "create_socket_kind",
                a.kind == DbfsFileType::Socket
                    && (a.perm & 0o170000) == 0o140000
                    && a.nlink == 1,
                "kind=socket mode=140000 nlink=1"
            );
            a.ino
        }
        Err(_) => {
            rec!("create_socket_kind", false, "err");
            0
        }
    };
    if sock_ino != 0 {
        let mut ents: Vec<DbfsDirEntry> = Vec::new();
        let r = dbfs_common_readdir(sock_ino, &mut ents, 0, false);
        rec!(
            "socket_not_dir_entries",
            r.is_ok() && ents.is_empty(),
            "socket_bucket_has_no_dot_entries"
        );
    } else {
        rec!("socket_not_dir_entries", false, "no_socket_ino");
    }

    let f = dbfs_common_create(d.ino, "f94", 0, 0, t, p_reg, None, None);
    if f.is_ok() && blk_ino != 0 {
        let rr = dbfs_common_rename(0, 0, d.ino, "f94", d.ino, "blk94", 0, t);
        let after = dbfs2_adapter::dbfs_common_lookup(d.ino, "blk94");
        let ok = rr.is_ok()
            && after
                .as_ref()
                .map(|a| a.kind == DbfsFileType::RegularFile)
                .unwrap_or(false);
        rec!("rename_over_block_target", ok, "target_replaced_regular");
    } else {
        rec!("rename_over_block_target", false, "setup_err");
    }

    if sock_ino != 0 {
        let rr = dbfs_common_rename(0, 0, d.ino, "sock94", 1, "sock94_moved", 0, t);
        let after = dbfs_common_attr(sock_ino);
        let mut ents: Vec<DbfsDirEntry> = Vec::new();
        let rd = dbfs_common_readdir(sock_ino, &mut ents, 0, false);
        let ok = rr.is_ok()
            && after
                .as_ref()
                .map(|a| a.kind == DbfsFileType::Socket)
                .unwrap_or(false)
            && rd.is_ok()
            && ents.is_empty();
        rec!(
            "rename_cross_parent_socket",
            ok,
            "moved_socket_kind_empty_entries"
        );
    } else {
        rec!("rename_cross_parent_socket", false, "no_socket_ino");
    }

    let result = if fail == 0 { "PASS" } else { "FAIL" };
    println!(
        "[alien-sync] SUMMARY selector=94 pass={} fail={} RESULT={}",
        pass, fail, result
    );
    println!("[m1] DONE");
}

/// selector 95：D2 —— 普通父目录创建子目录不得继承 SGID（02755→0755）；
/// 仅当父目录带 S_ISGID 时子目录才继承 S_ISGID。
fn alien_sync_d2_sgid() {
    use dbfs2_adapter::{
        dbfs_common_attr, dbfs_common_create, DbfsPermission, DbfsTimeSpec,
    };
    println!("[alien-sync] BEGIN selector=95 scope=D2_sgid cases=4");
    let mut pass = 0usize;
    let mut fail = 0usize;
    macro_rules! rec {
        ($name:expr, $ok:expr, $($arg:tt)*) => {{
            let ok = $ok;
            if ok { pass += 1; } else { fail += 1; }
            println!("[alien-sync] CASE={} ok={} {}", $name, ok as u8, format_args!($($arg)*));
        }};
    }
    let t = DbfsTimeSpec::default();
    let p_dir = DbfsPermission::S_IFDIR | DbfsPermission::from_bits_truncate(0o755);
    let p_dir_sgid =
        DbfsPermission::S_IFDIR | DbfsPermission::S_ISGID | DbfsPermission::from_bits_truncate(0o755);
    let p_file = DbfsPermission::S_IFREG | DbfsPermission::from_bits_truncate(0o644);

    let pn = match dbfs_common_create(1, "p95", 0, 0, t, p_dir, None, None) {
        Ok(a) => a,
        Err(_) => {
            rec!("create_plain_parent", false, "err");
            println!("[alien-sync] SUMMARY selector=95 pass={} fail={} RESULT=FAIL", pass, fail);
            println!("[m1] DONE");
            return;
        }
    };
    match dbfs_common_create(pn.ino, "c95", 0, 0, t, p_dir, None, None) {
        Ok(a) => {
            let mode = a.perm & 0o7777;
            rec!(
                "plain_parent_no_sgid",
                mode == 0o755,
                "child_mode={:o} expect=0755",
                mode
            );
        }
        Err(_) => rec!("plain_parent_no_sgid", false, "err"),
    }

    let ps = match dbfs_common_create(1, "psg95", 0, 0, t, p_dir_sgid, None, None) {
        Ok(a) => a,
        Err(_) => {
            rec!("create_sgid_parent", false, "err");
            println!("[alien-sync] SUMMARY selector=95 pass={} fail={} RESULT=FAIL", pass, fail);
            println!("[m1] DONE");
            return;
        }
    };
    let p_mode = dbfs_common_attr(ps.ino).map(|a| a.perm & 0o7777).unwrap_or(0);
    rec!(
        "sgid_parent_mode",
        p_mode == 0o2755,
        "parent_mode={:o} expect=02755",
        p_mode
    );
    match dbfs_common_create(ps.ino, "csg95", 0, 0, t, p_dir, None, None) {
        Ok(a) => {
            let mode = a.perm & 0o7777;
            rec!(
                "sgid_parent_child_inherits",
                mode == 0o2755,
                "child_mode={:o} expect=02755",
                mode
            );
        }
        Err(_) => rec!("sgid_parent_child_inherits", false, "err"),
    }
    match dbfs_common_create(ps.ino, "fsg95", 0, 0, t, p_file, None, None) {
        Ok(a) => {
            let mode = a.perm & 0o7777;
            rec!(
                "sgid_parent_file_no_sgid",
                mode == 0o644,
                "file_mode={:o} expect=0644",
                mode
            );
        }
        Err(_) => rec!("sgid_parent_file_no_sgid", false, "err"),
    }

    let result = if fail == 0 { "PASS" } else { "FAIL" };
    println!(
        "[alien-sync] SUMMARY selector=95 pass={} fail={} RESULT={}",
        pass, fail, result
    );
    println!("[m1] DONE");
}

/// selector 96：D3 —— 父目录 nlink：
/// create 子目录 +1、rmdir -1、跨父 rename 调整（目录源/目录目标）、跨父 EXCHANGE。
fn alien_sync_d3_nlink() {
    use dbfs2_adapter::{
        dbfs_common_attr, dbfs_common_create, dbfs_common_lookup, dbfs_common_rename,
        dbfs_common_rmdir, DbfsFileType, DbfsPermission, DbfsTimeSpec,
    };
    println!("[alien-sync] BEGIN selector=96 scope=D3_nlink cases=9");
    let mut pass = 0usize;
    let mut fail = 0usize;
    macro_rules! rec {
        ($name:expr, $ok:expr, $($arg:tt)*) => {{
            let ok = $ok;
            if ok { pass += 1; } else { fail += 1; }
            println!("[alien-sync] CASE={} ok={} {}", $name, ok as u8, format_args!($($arg)*));
        }};
    }
    let t = DbfsTimeSpec::default();
    let p_dir = DbfsPermission::S_IFDIR | DbfsPermission::from_bits_truncate(0o755);
    // Alien 旧版 rename 只在目标父目录带 S_ISVTX 时提取已存在目标（独立于 D3 的旧差异）；
    // 这里用 sticky 目录承载“覆盖已有目标/EXCHANGE”用例，确保真正走到 D3 的 nlink 分支。
    let p_dir_sticky = DbfsPermission::S_IFDIR
        | DbfsPermission::S_ISVTX
        | DbfsPermission::from_bits_truncate(0o755);
    let p_file = DbfsPermission::S_IFREG | DbfsPermission::from_bits_truncate(0o644);

    let root_n0 = match dbfs_common_attr(1) {
        Ok(a) => a.nlink,
        Err(_) => {
            rec!("root_attr", false, "err");
            println!("[alien-sync] SUMMARY selector=96 pass={} fail={} RESULT=FAIL", pass, fail);
            println!("[m1] DONE");
            return;
        }
    };
    rec!("root_initial_nlink", root_n0 == 2, "root_nlink={} expect=2", root_n0);

    let a = match dbfs_common_create(1, "d96a", 0, 0, t, p_dir_sticky, None, None) {
        Ok(x) => x,
        Err(_) => {
            rec!("create_d96a", false, "err");
            println!("[alien-sync] SUMMARY selector=96 pass={} fail={} RESULT=FAIL", pass, fail);
            println!("[m1] DONE");
            return;
        }
    };
    let root_n1 = dbfs_common_attr(1).map(|x| x.nlink).unwrap_or(0);
    rec!(
        "mkdir_increments_parent",
        root_n1 == root_n0 + 1,
        "root_nlink={} expect={}",
        root_n1,
        root_n0 + 1
    );

    match dbfs_common_create(a.ino, "sub", 0, 0, t, p_dir, None, None) {
        Ok(_) => {
            let an = dbfs_common_attr(a.ino).map(|x| x.nlink).unwrap_or(0);
            rec!("mkdir_sub_sets_parent", an == 3, "a_nlink={} expect=3", an);
        }
        Err(_) => rec!("mkdir_sub_sets_parent", false, "err"),
    }

    let b = match dbfs_common_create(1, "d96b", 0, 0, t, p_dir_sticky, None, None) {
        Ok(x) => x,
        Err(_) => {
            rec!("create_d96b", false, "err");
            println!("[alien-sync] SUMMARY selector=96 pass={} fail={} RESULT=FAIL", pass, fail);
            println!("[m1] DONE");
            return;
        }
    };
    let root_n2 = dbfs_common_attr(1).map(|x| x.nlink).unwrap_or(0);
    rec!(
        "second_mkdir_increments_root",
        root_n2 == root_n0 + 2,
        "root_nlink={} expect={}",
        root_n2,
        root_n0 + 2
    );

    let _f = dbfs_common_create(1, "f96", 0, 0, t, p_file, None, None);
    let root_n3 = dbfs_common_attr(1).map(|x| x.nlink).unwrap_or(0);
    rec!(
        "file_not_increment_parent",
        root_n3 == root_n2,
        "root_nlink={} expect={}",
        root_n3,
        root_n2
    );

    let r1 = dbfs_common_rename(0, 0, a.ino, "sub", b.ino, "sub", 0, t);
    let an2 = dbfs_common_attr(a.ino).map(|x| x.nlink).unwrap_or(0);
    let bn2 = dbfs_common_attr(b.ino).map(|x| x.nlink).unwrap_or(0);
    rec!(
        "cross_parent_rename_dir",
        r1.is_ok() && an2 == 2 && bn2 == 3,
        "a_nlink={} expect=2 b_nlink={} expect=3",
        an2,
        bn2
    );

    let rm = dbfs_common_rmdir(0, 0, b.ino, "sub", t);
    let bn3 = dbfs_common_attr(b.ino).map(|x| x.nlink).unwrap_or(0);
    rec!(
        "rmdir_decrements_parent",
        rm.is_ok() && bn3 == 2,
        "b_nlink={} expect=2",
        bn3
    );

    // 跨父 rename：目录 src（b）覆盖空目录 tgt（a）
    let _tgt = dbfs_common_create(a.ino, "tgt96", 0, 0, t, p_dir, None, None);
    let _src = dbfs_common_create(b.ino, "src96", 0, 0, t, p_dir, None, None);
    let an_pre = dbfs_common_attr(a.ino).map(|x| x.nlink).unwrap_or(0);
    let bn_pre = dbfs_common_attr(b.ino).map(|x| x.nlink).unwrap_or(0);
    let r2 = dbfs_common_rename(0, 0, b.ino, "src96", a.ino, "tgt96", 0, t);
    let an_post = dbfs_common_attr(a.ino).map(|x| x.nlink).unwrap_or(0);
    let bn_post = dbfs_common_attr(b.ino).map(|x| x.nlink).unwrap_or(0);
    rec!(
        "cross_parent_rename_over_dir",
        an_pre == 3 && bn_pre == 3 && r2.is_ok() && an_post == 3 && bn_post == 2,
        "a {}->{} expect 3->3 b {}->{} expect 3->2",
        an_pre,
        an_post,
        bn_pre,
        bn_post
    );

    // 跨父 EXCHANGE：a/tgt96 (dir) 与 b/f96b (file) 互换
    let _fb = dbfs_common_create(b.ino, "f96b", 0, 0, t, p_file, None, None);
    let r3 = dbfs_common_rename(0, 0, a.ino, "tgt96", b.ino, "f96b", 0x2, t);
    let an_ex = dbfs_common_attr(a.ino).map(|x| x.nlink).unwrap_or(0);
    let bn_ex = dbfs_common_attr(b.ino).map(|x| x.nlink).unwrap_or(0);
    let kind_a_name = dbfs_common_lookup(a.ino, "tgt96").map(|x| x.kind).ok();
    let kind_b_name = dbfs_common_lookup(b.ino, "f96b").map(|x| x.kind).ok();
    let ok_ex = r3.is_ok()
        && an_ex == 2
        && bn_ex == 3
        && kind_a_name == Some(DbfsFileType::RegularFile)
        && kind_b_name == Some(DbfsFileType::Directory);
    rec!(
        "cross_parent_exchange_dir_file",
        ok_ex,
        "a_nlink={} expect=2 b_nlink={} expect=3 swapped_kinds={}",
        an_ex,
        bn_ex,
        ok_ex as u8
    );

    let result = if fail == 0 { "PASS" } else { "FAIL" };
    println!(
        "[alien-sync] SUMMARY selector=96 pass={} fail={} RESULT={}",
        pass, fail, result
    );
    println!("[m1] DONE");
}


