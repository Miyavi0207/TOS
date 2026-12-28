#![cfg_attr(not(test), no_std)]
#![feature(error_in_core)]
extern crate alloc;

pub mod ce;
pub mod space;
mod write_gate;
mod reservation;
mod dir;
mod file;
mod fs_type;
mod inode;

use alloc::{alloc::alloc, sync::Arc};
use core::{
    alloc::Layout,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicU64, Ordering},
};

use buddy_system_allocator::LockedHeap;
pub use fs_type::DBFS;
// §5-A: 重导出 dbfs_common_* 后端函数与公共类型，供 dbfs2-adapter 跨 crate 调用。
// 这些符号在各自子模块中以 `pub fn` / `pub struct` 定义，但模块本身为私有，
// 因此在此处统一 `pub use` 暴露，adapter 即可 `use dbfs2::dbfs_common_*`。
// (见 dbfs2-adapter/适配分析.md §5-A)
pub use attr::{
    dbfs_common_chmod, dbfs_common_chown, dbfs_common_getxattr, dbfs_common_listxattr,
    dbfs_common_removexattr, dbfs_common_setxattr, dbfs_common_utimens,
};
pub use common::{
    generate_data_key_with_number,
    DbfsAttr, DbfsDirEntry, DbfsError, DbfsFileType, DbfsFsStat, DbfsPermission, DbfsResult,
    DbfsTimeSpec,
};
pub use file::{
    dbfs_common_copy_file_range, dbfs_common_open, dbfs_common_read, dbfs_common_readdir,
    dbfs_common_write, dbfs_write_direct, dbfs_m32c26_selftest,
};
pub use ce::{
    ce_cancel_group, ce_commit_group, ce_fsync, ce_group_ticket_present, ce_group_ticket_validate,
    ce_reserve_group, ce_set_enabled, ce_stats_dump,
    ce_syncfs,
};
pub use space::{free_bytes, inode_alloc};
pub use fs_type::{dbfs_common_root_inode, dbfs_common_statfs, dbfs_common_umount};

// ───────────────────────── M1.2：持久化屏障钩子 ─────────────────────────
// dbfs2 是后端无关的 crate（不知道 Alien 的块设备类型），因此用函数指针注入：
// adapter 在 mount 时把「把块设备易失缓存刷到介质」注册进来。
// 这样 `fsync()` 的调用链是**穿过 DBFS2 本体**的，而不是在 adapter 里旁路掉。
static SYNC_HOOK: spin::Mutex<Option<fn() -> DbfsResult<()>>> = spin::Mutex::new(None);

/// mount 时由 adapter 调用：注册设备级持久化屏障。
pub fn set_sync_hook(f: fn() -> DbfsResult<()>) {
    *SYNC_HOOK.lock() = Some(f);
}

/// DBFS2 侧 `fsync()` / `syncfs()` 的实现体：要求底层把易失写缓存刷到介质。
///
/// ## 为什么这里只刷屏障、不提交事务
/// 当前实现是「一次 POSIX write = 一次 JammDB 提交」，调用本函数时**不存在待提交的写事务**。
/// 「把多次写攒成一个提交周期」是 CE 的工作，不属于 M1。
///
/// ## 为什么未注册时要报错而不是返回成功
/// 未注册意味着持久化链断了。静默 `Ok(())` 正是 M0 审计里"fsync 是空操作"的成因，
/// 那会让"fsync 成功"变成一句无法验证的话。
pub fn dbfs_common_fsync() -> DbfsResult<()> {
    let hook = *SYNC_HOOK.lock();
    match hook {
        Some(f) => f(),
        None => Err(DbfsError::NoSys),
    }
}

/// `fsync(fd)` 的**按 inode** 入口（M2 CE）。
///
/// CE 关闭时退化为原来的设备屏障（M1 行为，逐位不变）；
/// CE 开启时由 `ce::ce_fsync` 提交该 inode 的 epoch —— 提交内部已含
/// PRE / COMMIT 两次 FLUSH，因此**不再追加 SYNC_HOOK**，
/// 把"写 2 + fsync 1 = 3 次 FLUSH"降到 2 次（连续 fsync 第二次为 0 次）。
pub fn dbfs_common_fsync_ino(number: usize) -> DbfsResult<()> {
    if ce::enabled() {
        return ce::ce_fsync(number as u64);
    }
    dbfs_common_fsync()
}

/// 只读查询：全局剩余字节（供 adapter / kernel 实验打印）。
pub fn free_bytes_now() -> DbfsResult<u64> {
    let db = clone_db();
    let tx = db.tx(false)?;
    space::free_bytes(&tx)
}

/// 只读查询：某个 inode 已分配的切片字节数。
pub fn inode_alloc_now(ino: usize) -> DbfsResult<u64> {
    let db = clone_db();
    let tx = db.tx(false)?;
    space::inode_alloc(&tx, ino)
}

/// `syncfs()` 的入口。CE 开启时**逐 inode 提交**（冻结文档 D3：禁止跨 inode 合并）。
pub fn dbfs_common_syncfs() -> DbfsResult<()> {
    if ce::enabled() {
        return ce::ce_syncfs();
    }
    dbfs_common_fsync()
}
pub use inode::{
    dbfs_common_access, dbfs_common_attr, dbfs_common_create, dbfs_common_fallocate,
    dbfs_common_link, dbfs_common_lookup, dbfs_common_rename, dbfs_common_rmdir,
    dbfs_common_truncate,
};
pub use link::{dbfs_common_readlink, dbfs_common_unlink};
use jammdb::DB;
use log::error;

pub mod extend;
mod attr;
mod common;
mod link;

struct SafeDb(DB);

impl Deref for SafeDb {
    type Target = DB;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for SafeDb {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

unsafe impl Sync for SafeDb {}
unsafe impl Send for SafeDb {}

/// 全局 DB 句柄。
///
/// M2.2.4 之前这里是 `spin::Once`，只能初始化一次 —— 但恢复流程需要
/// **丢掉旧镜像、从设备重新打开**，因此改成可替换的锁内槽位。
/// 读取仍是 `clone_db()` 拿 `Arc` 快照，调用方无需改动。
static DB: spin::Mutex<Option<Arc<SafeDb>>> = spin::Mutex::new(None);

/// F1：全局句柄的代际。**只**在 `reopen_dbfs` 持 `COMMIT_LOCK` 时递增。
///
/// 取值必须和 "当前是哪个 DB" 成对读出（`clone_db_gen` 在同一把 DB 锁内完成），
/// 否则会出现"新句柄 + 旧代际"的错配，代际校验就形同虚设。
static DB_GEN: AtomicU64 = AtomicU64::new(0);

/// 当前句柄代际（测试/日志观测用）。
pub fn db_generation() -> u64 {
    DB_GEN.load(Ordering::SeqCst)
}

/// F1：把 "DB 句柄 + 它所属的代际" 一起取出。
///
/// 单取 `clone_db()` 是旧代码的用法（读路径无所谓）；**提交路径必须用这个**，
/// 否则句柄与代际可能来自两次不同的观察。
pub fn clone_db_gen() -> (Arc<SafeDb>, u64) {
    let slot = DB.lock();
    let db = slot.as_ref().expect("dbfs db not initialized").clone();
    let gen = DB_GEN.load(Ordering::SeqCst);
    (db, gen)
}

/// Initialize the global DBFS database（重复调用是 no-op）。
pub fn init_dbfs(db: DB) {
    let mut slot = DB.lock();
    if slot.is_none() {
        *slot = Some(Arc::new(SafeDb(db)));
    }
}

/// 用新打开的句柄替换全局 DB（M2.2.4 恢复专用，F1 收紧）。
///
/// 顺序（用户冻结）：取 `COMMIT_LOCK` → 探活新句柄 → 替换 → `generation += 1` → 放锁。
///
/// 持锁做替换与递增，保证"检查代际 → 真正开始事务"这段区间内不可能换代；
/// 先替换后加锁会让另一个提交者在两者之间拿到旧句柄并通过校验。
/// 代际溢出时**拒绝恢复**，绝不让旧 generation 重新变得有效。
pub fn reopen_dbfs(db: DB) -> DbfsResult<()> {
    let _guard = ce::lock_commit();
    reopen_dbfs_locked(db)
}

/// 同上，但**假定调用方已经持有 `COMMIT_LOCK`**。
///
/// 恢复流程 F2 要"探测 → 判定 → 重开 → 替换"全程持锁；`spin::Mutex` 不可重入，
/// 所以在锁内必须走这个变体，否则同一 hart 上会自锁。
pub fn reopen_dbfs_locked(db: DB) -> DbfsResult<()> {
    // 先做一次只读事务确认句柄可用，再替换：坏句柄绝不能进全局。
    let probe = db.tx(false).map_err(DbfsError::from)?;
    drop(probe);
    let next_gen = DB_GEN
        .load(Ordering::SeqCst)
        .checked_add(1)
        .ok_or(DbfsError::Other)?;
    let mut slot = DB.lock();
    *slot = Some(Arc::new(SafeDb(db)));
    DB_GEN.store(next_gen, Ordering::SeqCst);
    // Reservations are kernel-instance state.  A reopened handle cannot
    // safely inherit owners from the previous instance, so force callers to
    // acquire a fresh reservation before retrying a group commit.
    reservation::reset_after_reopen();
    write_gate::recovered();
    Ok(())
}

/// 用已经打开好的 `DB` 完成全局初始化（super_blk 格式化 + cache + 注册全局）。
///
/// 与具体后端解耦：调用方负责用任意 JammDB 后端（内存 `memfile` 或块设备 `blockdev`）
/// 打开 `DB`，再交给本函数做 DBFS2 专属的格式化与注册。这样 adapter 既能用内存后端
/// （`init_dbfs_mem`），也能用 Alien 块设备后端（adapter 内 `blockdev` 模块）复用同一套逻辑。
///
/// 步骤（等价 fuse 路径 init_dbfs_fuse）：
/// 1. 仅当 super_blk 缺失时格式化（continue_number=1/magic/blk_size/disk_size，幂等）；
/// 2. init_cache()：dbfs_common_write 的局部写/新建 slice 分支会从私有 BUDDY_ALLOCATOR
///    分配，未初始化会 panic；adapter 不走 rvfs_old dbfs_get_super_blk（那才是原
///    init_cache 触发点），故显式 init；
/// 3. init_dbfs(db) 写全局 Once。
///
/// 重复调用安全：init_dbfs 走 spin::Once::call_once（no-op on re-call）。
pub fn init_dbfs_with(db: DB) -> DbfsResult<()> {
    // 等价 fuse::mkfs::init_db：仅当 super_blk 缺失时才格式化（幂等）。
    let tx = db.tx(true).map_err(DbfsError::from)?;
    if tx.get_bucket("super_blk".as_bytes()).is_err() {
        let bucket = tx.create_bucket("super_blk".as_bytes()).unwrap();
        bucket.put("continue_number", 1usize.to_be_bytes()).unwrap();
        bucket.put("magic", 1111u32.to_be_bytes()).unwrap();
        bucket
            .put("blk_size", (SLICE_SIZE as u32).to_be_bytes())
            .unwrap();
        bucket
            .put("disk_size", (16u64 * 1024 * 1024).to_be_bytes())
            .unwrap(); // 16MB
        tx.commit().map_err(DbfsError::from)?;
    } else {
        drop(tx); // 无写路径，仅查询；不 commit 只读 tx

        // D2b: 复用**已存在**的库时，重建 inode 分配器的进度。
        //
        // `DBFS_INODE_NUMBER` 是 RAM-only 的 `AtomicUsize`，没有任何持久化字段，
        // 因此跨 boot 重启后会退回静态初值 1；若不处理，重启后首次 create 会
        // `create_bucket(1)` 撞上 root bucket 而失败（D2b）。
        //
        // 这里不引入新的持久化状态，而是从**已持久化的 inode bucket 名**反推：
        // `next = max(现存 inode 号) + 1`（见 `inode::dbfs_recover_inode_number`）。
        //
        // 顺序硬约束：必须在 `init_dbfs(db)` 发布全局 DB **之前**完成，这样
        // 后续 `dbfs_common_create` 的 `fetch_add` 从一个不与现存 inode 冲突的
        // 号开始；同时空库仍得到 1，满足首次创建 root 时的 `assert_eq!(old, 1)`。
        let next = inode::dbfs_recover_inode_number(&db)?;
        inode::DBFS_INODE_NUMBER.store(next, core::sync::atomic::Ordering::SeqCst);
    }

    init_cache(); // 见上文第 2 点：write 的 BUDDY_ALLOCATOR 前置
    init_dbfs(db);
    // M2.0 冻结文档 §2：切片对齐关系必须在运行期复核一次（JammDB 页 4 KiB，切片 32 KiB）。
    ce::assert_geometry();
    Ok(())
}

/// 在 no_std 环境下用 JammDB 自带的内存后端初始化全局 DB（adapter 的 mount 入口之一）。
///
/// 后端 = `jammdb::memfile::MemoryFile`（堆上 alloc/realloc 缓冲）+ `FakeMap`
/// （无真实 mmap，按页号裸指针索引）。不依赖宿主文件系统 / 块设备 / virtio-blk，
/// 满足「内核内只需完成 mount → root → create → write → read」的最小目标。
///
/// 仅当用户态/无块设备环境（如宿主 harness 测试）使用；接 Alien 内核时请改用
/// adapter 内的块设备后端（见 adapter::blockdev + DbfsFs::mount）。
pub fn init_dbfs_mem(name: &str) -> DbfsResult<()> {
    let db = DB::open::<jammdb::memfile::FileOpenOptions, _>(
        Arc::new(jammdb::memfile::FakeMap),
        name,
    )
    .map_err(DbfsError::from)?;

    init_dbfs_with(db)
}

/// DBFS2 事务语义自检（演示 / 验收用，可整体删除）。
///
/// DBFS2 的**每一个文件操作**（create / write / unlink / rename / truncate / chmod ...）
/// 在底层都被实现为一个 JammDB 事务：`db.tx(true)` → 操作 → `tx.commit()`。
/// 这是单个 DBFS 内部操作的事务边界，不意味着多个 syscall 组成的应用操作整体原子。
/// 本自检只覆盖 drop 回滚和新事务的提交可见性；跨重启持久性由外部 crash matrix 判定。
///
/// 本函数用 DBFS2 依赖的**同一套事务原语**，在独立 bucket `tx_demo` 上完整走一遍：
///   1. 写事务内写入 `k=v_rollback`，事务内部立即可见；
///   2. **不 commit，直接丢弃该事务**（回滚）—— 之后任何事务都读不到；
///   3. 再开写事务写入 `k=v_commit` 并 **commit** —— 之后新事务可见；
/// 持久化屏障和掉电后恢复结论以实际后端能力及单独 crash matrix 为准。
///
/// no_std 环境无法 `println!`，每一步结论通过 `log` 回调交给调用方打印。
pub fn dbfs_tx_selftest<F>(mut log: F) -> DbfsResult<()>
where
    F: FnMut(&str),
{
    let db = clone_db();
    let bname = "tx_demo".as_bytes();
    let key = "demo_key".as_bytes();

    // ---- step1：写事务内写入，事务内部可见 ----
    let in_tx_visible = {
        let tx = db.tx(true).map_err(DbfsError::from)?;
        let v = {
            let bucket = tx.get_or_create_bucket(bname).map_err(DbfsError::from)?;
            bucket
                .put(key, "v_rollback".as_bytes())
                .map_err(DbfsError::from)?;
            bucket
                .get(key)
                .map(|d| d.kv().value() == "v_rollback".as_bytes())
                .unwrap_or(false)
        };
        drop(tx); // 故意不 commit：丢弃即回滚
        v
    };
    log("step1: begin write-tx, put k=v_rollback, read INSIDE tx -> v_rollback");
    if !in_tx_visible {
        log("step1: ERROR - write invisible inside its own tx");
        return Err(DbfsError::Io);
    }

    // ---- step2：未提交即丢弃 ⇒ 回滚，对外不可见（原子性）----
    {
        let tx = db.tx(false).map_err(DbfsError::from)?;
        let visible = match tx.get_bucket(bname) {
            Ok(b) => b
                .get(key)
                .map(|d| d.kv().value() == "v_rollback".as_bytes())
                .unwrap_or(false),
            Err(_) => false,
        };
        drop(tx);
        if visible {
            log("step2: FAIL - rollback did not discard the write");
            return Err(DbfsError::Io);
        }
        log("step2: tx dropped WITHOUT commit -> k is NOT visible  [Atomicity OK]");
    }

    // ---- step3：写入并提交（持久化）----
    {
        let tx = db.tx(true).map_err(DbfsError::from)?;
        {
            let bucket = tx.get_or_create_bucket(bname).map_err(DbfsError::from)?;
            bucket
                .put(key, "v_commit".as_bytes())
                .map_err(DbfsError::from)?;
        }
        tx.commit().map_err(DbfsError::from)?;
        log("step3: begin write-tx, put k=v_commit, then tx.commit()");
    }

    // ---- step4：提交后新事务可见（持久性）----
    {
        let tx = db.tx(false).map_err(DbfsError::from)?;
        let committed = match tx.get_bucket(bname) {
            Ok(b) => b
                .get(key)
                .map(|d| d.kv().value() == "v_commit".as_bytes())
                .unwrap_or(false),
            Err(_) => false,
        };
        drop(tx);
        if !committed {
            log("step4: FAIL - committed value not visible to a new tx");
            return Err(DbfsError::Io);
        }
        log("step4: after commit, a NEW tx reads k=v_commit  [Commit visibility OK]");
    }

    log("tx selftest PASS: drop rolls back; committed value is visible to a new transaction");
    Ok(())
}

/// M3-3 follow-up: a single JammDB transaction updates two large values. The
/// callback runs after both puts but before commit, allowing a guest crash at
/// the exact uncommitted point. `old` seeds the committed baseline; `new`
/// publishes both values together.
const TX_MATRIX_BUCKET: &[u8] = b"tx_crash_matrix";
const TX_MATRIX_VALUE_BYTES: usize = 8192;

pub fn dbfs_tx_matrix_seed_old() -> DbfsResult<()> {
    tx_matrix_write(0x10, 0x20, || {})
}

pub fn dbfs_tx_matrix_commit_new() -> DbfsResult<()> {
    tx_matrix_write(0xA1, 0xB2, || {})
}

pub fn dbfs_tx_matrix_uncommitted<F: FnOnce()>(before_commit: F) -> DbfsResult<()> {
    tx_matrix_write(0xA1, 0xB2, before_commit)
}

fn tx_matrix_write<F: FnOnce()>(a: u8, b: u8, before_commit: F) -> DbfsResult<()> {
    let db = clone_db();
    let tx = db.tx(true).map_err(DbfsError::from)?;
    {
        let bucket = tx
            .get_or_create_bucket(TX_MATRIX_BUCKET)
            .map_err(DbfsError::from)?;
        let value_a = alloc::vec![a; TX_MATRIX_VALUE_BYTES];
        let value_b = alloc::vec![b; TX_MATRIX_VALUE_BYTES];
        bucket
            .put(&b"record_a"[..], value_a)
            .map_err(DbfsError::from)?;
        bucket
            .put(&b"record_b"[..], value_b)
            .map_err(DbfsError::from)?;
    }
    before_commit();
    tx.commit().map_err(DbfsError::from)
}

/// Returns 0=both old, 1=both new, 2=mixed or malformed, 3=missing/read error.
pub fn dbfs_tx_matrix_state() -> u8 {
    let db = clone_db();
    let tx = match db.tx(false) {
        Ok(tx) => tx,
        Err(_) => return 3,
    };
    let bucket = match tx.get_bucket(TX_MATRIX_BUCKET) {
        Ok(bucket) => bucket,
        Err(_) => return 3,
    };
    let read = |key: &[u8]| -> Option<u8> {
        let data = bucket.get(key)?;
        let value = data.kv().value();
        if value.len() != TX_MATRIX_VALUE_BYTES || value.iter().any(|v| *v != value[0]) {
            return None;
        }
        Some(value[0])
    };
    match (read(b"record_a"), read(b"record_b")) {
        (Some(0x10), Some(0x20)) => 0,
        (Some(0xA1), Some(0xB2)) => 1,
        (Some(_), Some(_)) => 2,
        _ => 3,
    }
}

fn clone_db() -> Arc<SafeDb> {
    DB.lock()
        .as_ref()
        .expect("dbfs db not initialized")
        .clone()
}

#[macro_export]
macro_rules! u32 {
    ($x:expr) => {
        u32::from_be_bytes($x.try_into().unwrap())
    };
}

#[macro_export]
macro_rules! u16 {
    ($x:expr) => {
        u16::from_be_bytes($x.try_into().unwrap())
    };
}

#[macro_export]
macro_rules! usize {
    ($x:expr) => {
        usize::from_be_bytes($x.try_into().unwrap())
    };
}
#[macro_export]
macro_rules! u64 {
    ($x:expr) => {
        u64::from_be_bytes($x.try_into().unwrap())
    };
}

#[macro_export]
macro_rules! dbfs_time_spec {
    ($x:expr) => {
        crate::common::DbfsTimeSpec::from($x)
    };
}

#[cfg(feature = "sli512")]
pub const SLICE_SIZE: usize = 512;

#[cfg(feature = "sli1k")]
pub const SLICE_SIZE: usize = 1024;

#[cfg(feature = "sli4k")]
pub const SLICE_SIZE: usize = 4096;

#[cfg(feature = "sli8k")]
pub const SLICE_SIZE: usize = 8192;

#[cfg(feature = "sli32k")]
pub const SLICE_SIZE: usize = 8192 * 2 * 2;

static BUDDY_ALLOCATOR: LockedHeap<32> = LockedHeap::empty();
const MAX_BUF_SIZE: usize = 8 * 1024 * 1024; // 8MB

pub const BUCKET_DATA_SIZE: usize = 128 * 1024 * 1024; // 512

fn init_cache() {
    error!("alloc {}MB for cache", 8);
    unsafe {
        let ptr = alloc(Layout::from_size_align_unchecked(MAX_BUF_SIZE, 8));
        BUDDY_ALLOCATOR.lock().init(ptr as usize, MAX_BUF_SIZE);
    };
    error!("alloc ok");
}

fn copy_data(src: *const u8, dest: *mut u8, len: usize) {
    if src as usize % 16 == 0 && dest as usize % 16 == 0 && len % 16 == 0 {
        unsafe {
            (dest as *mut u128).copy_from_nonoverlapping(src as *const u128, len / 16);
        }
    } else if src as usize % 8 == 0 && dest as usize % 8 == 0 && len % 8 == 0 {
        unsafe {
            (dest as *mut u64).copy_from_nonoverlapping(src as *const u64, len / 8);
        }
    } else if src as usize % 4 == 0 && dest as usize % 4 == 0 && len % 4 == 0 {
        unsafe {
            (dest as *mut u32).copy_from_nonoverlapping(src as *const u32, len / 4);
        }
    } else if src as usize % 2 == 0 && dest as usize % 2 == 0 && len % 2 == 0 {
        unsafe {
            (dest as *mut u16).copy_from_nonoverlapping(src as *const u16, len / 2);
        }
    } else {
        unsafe {
            dest.copy_from_nonoverlapping(src, len);
        }
    }
}
