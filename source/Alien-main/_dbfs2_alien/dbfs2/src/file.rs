use alloc::{format, string::ToString, sync::Arc, vec, vec::Vec};
use core::{
    alloc::Layout,
    cmp::{max, min},
    ptr::NonNull,
};

use jammdb::Data;
use log::{error, trace, warn};
use rvfs_old::{
    dentry::{Dirent64, DirentType},
    file::{File, FileOps},
    StrResult,
};

use crate::{
    clone_db,
    common::{
        generate_data_key_with_number, get_readdir_table, pop_readdir_table, push_readdir_table,
        DbfsDirEntry, DbfsError, DbfsFileType, DbfsPermission, DbfsResult, DbfsTimeSpec,
        ReadDirInfo,
    },
    ce,
    copy_data,
    inode::{checkout_access, dbfs_common_attr},
    u16, usize, BUDDY_ALLOCATOR, SLICE_SIZE,
};

pub const DBFS_DIR_FILE_OPS: FileOps = {
    let mut ops = FileOps::empty();
    ops.readdir = dbfs_readdir;
    ops.open = |_| Ok(());
    ops
};
pub const DBFS_FILE_FILE_OPS: FileOps = {
    let mut ops = FileOps::empty();
    ops.write = dbfs_file_write;
    ops.read = dbfs_file_read;
    ops.open = |_| Ok(());
    ops
};
pub const DBFS_SYMLINK_FILE_OPS: FileOps = {
    let mut ops = FileOps::empty();
    ops.open = |_| Ok(());
    ops
};

fn dbfs_file_write(file: Arc<File>, buf: &[u8], offset: u64) -> StrResult<usize> {
    warn!(
        "dbfs_file_write ino: {}, offset: {}, buf.len: {}, slice_size:{}",
        file.f_dentry.access_inner().d_inode.number,
        offset,
        buf.len(),
        SLICE_SIZE
    );
    let dentry = file.f_dentry.clone();
    let inode = dentry.access_inner().d_inode.clone();
    let numer = inode.number;
    dbfs_common_write(numer, buf, offset).map_err(|_| "dbfs_common_write error")
}
fn dbfs_file_read(file: Arc<File>, buf: &mut [u8], offset: u64) -> StrResult<usize> {
    let dentry = file.f_dentry.clone();
    let inode = dentry.access_inner().d_inode.clone();
    let numer = inode.number;
    dbfs_common_read(numer, buf, offset).map_err(|_| "dbfs_common_read error")
}

/// the file data in dbfs is stored as a set of key-value pairs
/// * data1: \[u8;SLICE_SIZE]
/// * data2: \[u8;SLICE_SIZE]
/// * ....
/// * datai: \[u8;SLICE_SIZE]
pub fn dbfs_common_read(number: usize, buf: &mut [u8], offset: u64) -> DbfsResult<usize> {
    // M2.0 步骤 2：重写为**显式的跨切片循环**。
    //
    // 旧实现（保留在 git 之外的历史里）用 `range(start_key..end_key)` 迭代 kv，
    // 再靠 `end_num = (offset+len)/SLICE_SIZE + 1` 猜切片范围，边界与空洞都要靠
    // 额外分支补；键解析还依赖 `b':'` 分割。这里改成按字节区间逐切片推进：
    //   * 每个切片只做一次 DB 读取（整切片值，32 KiB），再叠加 CE 的脏子块；
    //   * 空洞（kv 缺失）按全零处理；
    //   * EOF 由 `size` 截断，不依赖键是否存在。
    //
    // 叠加层顺序（冻结文档 C1）：Open（最新）→ Committing → DB。
    let db = clone_db();
    let tx = db.tx(false)?;
    let bucket = tx.get_bucket(number.to_be_bytes())?;
    let size_db = bucket
        .get_kv("size")
        .map(|kv| usize::from_be_bytes(kv.value().try_into().unwrap()))
        .ok_or(DbfsError::NoData)?;

    // C3：截断直接生效，扩展取 max(db, pending)；两者都由 `effective_size` 统一。
    let size = if ce::enabled() {
        ce::effective_size(number as u64, size_db as u64) as usize
    } else {
        size_db
    };

    if offset >= size as u64 {
        return Ok(0);
    }
    let want = min(buf.len(), size - offset as usize);
    if want == 0 {
        return Ok(0);
    }

    // 复用一个整切片缓冲，避免每个切片都分配（也避免 32 KiB 栈数组）。
    let mut slice = vec![0u8; SLICE_SIZE];
    let mut copied = 0usize;
    let mut cur = offset;

    while copied < want {
        let si = (cur / SLICE_SIZE as u64) as u32;
        let slice_start = si as u64 * SLICE_SIZE as u64;
        let in_slice = (cur - slice_start) as usize;
        let n = min(want - copied, SLICE_SIZE - in_slice);

        let mask = if ce::enabled() {
            ce::slice_mask(number as u64, si)
        } else {
            0
        };
        let fully_dirty = mask == 0xFF;

        // 只有存在"非脏子块"时才需要读 DB；整切片全脏时省掉整次读。
        if !fully_dirty {
            slice[..].fill(0);
            if let Some(kv) = bucket.get_kv(generate_data_key_with_number(si)) {
                let v = kv.value();
                let l = min(v.len(), SLICE_SIZE);
                slice[..l].copy_from_slice(&v[..l]);
            }
            if ce::enabled() && mask != 0 {
                ce::overlay_slice(number as u64, si, &mut slice);
            }
        } else {
            ce::overlay_slice(number as u64, si, &mut slice);
        }

        buf[copied..copied + n].copy_from_slice(&slice[in_slice..in_slice + n]);
        copied += n;
        cur += n as u64;
    }

    Ok(copied)
}
/// `write(2)` 入口：CE 开启时先进 inode 级脏切片缓存，未开启时走 M1 直写路径。
///
/// 注意：CE 路径**不提交事务**，返回成功只代表"数据进了缓存，后续 read 可见"；
/// 持久化边界是 `fsync()`（冻结文档 D1/D2）。
pub fn dbfs_common_write(number: usize, buf: &[u8], offset: u64) -> DbfsResult<usize> {
    let writer = crate::write_gate::enter()?;
    dbfs_common_write_admitted(number, buf, offset, &writer)
}

pub(crate) fn dbfs_common_write_admitted(number: usize, buf: &[u8], offset: u64, writer: &crate::write_gate::Writer) -> DbfsResult<usize> {
    if ce::enabled() {
        return ce::ce_write_admitted(number as u64, buf, offset, writer);
    }
    dbfs_write_direct_admitted(number, buf, offset, writer)
}

/// M32-26：直写路径临时切片缓冲的 RAII 守卫。
///
/// `dbfs_write_direct` 在跨切片直写时从私有 buddy 堆借出若干 `SLICE_SIZE` 缓冲。
/// 原实现只在 `tx.commit()?` 成功之后手动 `dealloc`；任何提前 `?`
/// （`bucket.put` / `settle` / `commit` 失败）都会跳过释放并累积泄漏，最终把
/// `alloc().unwrap()` 推到 OOM panic。守卫保证**所有**退出路径都释放这些缓冲，
/// 且把分配失败转为普通的 `DbfsError::NoSpace`，不再 panic。
struct SliceAllocGuard {
    ptrs: Vec<NonNull<u8>>,
}

impl SliceAllocGuard {
    fn new() -> Self {
        Self { ptrs: Vec::new() }
    }
    /// 分配一块 SLICE_SIZE 缓冲并纳入守卫；堆耗尽时返回 `NoSpace`（不 panic）。
    fn alloc_tracked(&mut self) -> DbfsResult<NonNull<u8>> {
        let p = unsafe {
            BUDDY_ALLOCATOR
                .lock()
                .alloc(Layout::from_size_align_unchecked(SLICE_SIZE, 8))
        }
        .map_err(|_| DbfsError::NoSpace)?;
        self.ptrs.push(p);
        Ok(p)
    }
}

impl Drop for SliceAllocGuard {
    fn drop(&mut self) {
        let layout = unsafe { Layout::from_size_align_unchecked(SLICE_SIZE, 8) };
        for p in self.ptrs.drain(..) {
            BUDDY_ALLOCATOR.lock().dealloc(p, layout);
        }
    }
}

/// we need think about how to write data to dbfs
/// * data1: \[u8;SLICE_SIZE]
/// * data2: \[u8;SLICE_SIZE]
/// * ....
/// * datai: \[u8;SLICE_SIZE]
/// the i should be u32, because we can store 2^32 * SLICE_SIZE bytes in dbfs, == 2048 GB
/// u32 == 4 bytes, 0x00000000 - 0xffffffff
pub fn dbfs_write_direct(number: usize, buf: &[u8], offset: u64) -> DbfsResult<usize> {
    let writer = crate::write_gate::enter()?;
    dbfs_write_direct_admitted(number, buf, offset, &writer)
}

pub(crate) fn dbfs_write_direct_admitted(number: usize, buf: &[u8], offset: u64, _writer: &crate::write_gate::Writer) -> DbfsResult<usize> {
    crate::ce::deny_if_frozen(number)?;
    if crate::reservation::contains_inode(number as u64) { return Err(DbfsError::FsyncBusy); }
    warn!(
        "dbfs_common_write ino: {}, offset: {}, buf.len: {}",
        number,
        offset,
        buf.len()
    );
    let db = clone_db();
    let tx = db.tx(true)?;
    let bucket = tx.get_bucket(number.to_be_bytes())?;
    // M32-26: 缺失 size 键与读路径 dbfs_common_read [file.rs:87-90] 同语义——
    // 它是可预期的异常状态（不完整/损坏的镜像），返回 NoData 而不是 panic。
    // 关键：绝不把它当成 size=0 的正常空文件；上层只会把它映射为 IoError→EIO。
    let size_kv = bucket.get_kv("size").ok_or(DbfsError::NoData)?;
    let size = usize!(size_kv.value());
    let o_offset = offset;
    let mut num = offset / SLICE_SIZE as u64;
    let mut offset = offset % SLICE_SIZE as u64;
    let mut count = 0;

    // M32-26: RAII 守卫接管所有临时切片的生命周期；成功与任何提前 `?` 都释放。
    let mut guard = SliceAllocGuard::new();
    loop {
        let key = generate_data_key_with_number(num as u32);
        let len = min(buf.len() - count, SLICE_SIZE - offset as usize);
        let data = if len == SLICE_SIZE && offset == 0 {
            unsafe { buf.as_ptr().add(count) }
        } else {
            let kv = bucket.get_kv(key.as_slice());
            if kv.is_none() {
                // M32-26: 分配失败返回 NoSpace，不再 unwrap panic；缓冲由 guard 统一释放。
                let ptr = guard.alloc_tracked()?.as_ptr();
                unsafe {
                    copy_data(buf.as_ptr().add(count), ptr.add(offset as usize), len);
                }
                ptr as *const u8
            } else {
                let value = kv.as_ref().unwrap().value();
                // M32-26: 同上，第二个分配点同样不再 panic。
                let ptr = guard.alloc_tracked()?.as_ptr();
                unsafe {
                    copy_data(value.as_ptr(), ptr, offset as usize);
                    copy_data(buf.as_ptr().add(count), ptr.add(offset as usize), len);
                    copy_data(
                        value.as_ptr().add(offset as usize + len),
                        ptr.add(offset as usize + len),
                        SLICE_SIZE - offset as usize - len,
                    );
                }
                ptr as *const u8
            }
        };

        let data = unsafe { core::slice::from_raw_parts(data, SLICE_SIZE) };

        bucket.put(key, data)?;
        count += len;
        offset = (offset + len as u64) % SLICE_SIZE as u64;
        num += 1;
        if count == buf.len() {
            break;
        }
    }

    let new_size = max(size, (o_offset as usize + count) as usize);
    if new_size > size {
        bucket.put("size", new_size.to_be_bytes())?;
    }
    // 空间记账：直接写路径此前**完全不记账**（写 32 KiB 免费），这里按实际切片数结算。
    crate::space::settle(&tx, number)?;
    tx.commit()?;
    // M32-26: 不再在此手动 dealloc；SliceAllocGuard::drop 已在成功与所有提前
    // 返回路径上统一释放 ptrs（含 put/put-size/settle/commit 失败），消除泄漏→OOM→panic。
    Ok(count)
}

/// M32-26 回归自检（no_std 下用回调打印；经 adapter 转出给 kernel selector 90）。
///
/// 覆盖：正常 size 元数据、size 元数据缺失、allocator 分配失败、
/// 分配成功后提交失败（RAII 释放）、正常写入结果回归（T1–T5，原始 5 例）；
/// P-C 补测追加 T6（首块成功后次块分配失败 → 已分配块释放）与
/// T7（连续 300 次提交失败后堆不退化），共 7 例。
/// 说明：本函数直接调用 `dbfs_write_direct` 本体，不经 syscall 边界；
///       这是对"函数不再 panic、错误原样返回、缓冲被释放"的**直接**证据。
pub fn dbfs_m32c26_selftest<F>(mut log: F) -> DbfsResult<()>
where
    F: FnMut(&str),
{
    use alloc::format;
    // 选一个不会与真实 inode 冲突的测试编号段（高位固定）“M326”→ 0x4D333236_0000_0000
    const BASE: usize = 0x4D33_3236_0000_0000;
    let db = crate::clone_db();
    let layout = unsafe { Layout::from_size_align_unchecked(SLICE_SIZE, 8) };

    // 构造测试 bucket：with_size=false 时刻意**只**放一个非 size 的占位键，
    // 确保 bucket 本身存在但缺 "size" 键（模拟不完整元数据），避免"bucket 缺失"
    // 与"size 键缺失"两种 NoData 混为一谈。
    fn setup(db: &crate::SafeDb, ino: usize, with_size: bool) -> DbfsResult<()> {
        let tx = db.tx(true)?;
        let bucket = tx.get_or_create_bucket(ino.to_be_bytes())?;
        if with_size {
            bucket.put("size", 0usize.to_be_bytes())?;
        } else {
            bucket.put("present", 1u8.to_be_bytes())?;
        }
        tx.commit()?;
        Ok(())
    }

    let mut pass = 0usize;
    let mut fail = 0usize;
    macro_rules! record {
        ($name:expr, $detail:expr, $ok:expr $(,)?) => {{
            let ok = $ok;
            if ok {
                pass += 1;
            } else {
                fail += 1;
            }
            log(&format!("[m32c26] CASE={} {} ok={}", $name, $detail, ok as u8));
        }};
    }

    // ── T1：正常 size 元数据 → 正常写入；且分配在成功后归零（RAII 生效）──
    {
        let ino = BASE + 1;
        setup(&db, ino, true)?;
        let before = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let r = dbfs_write_direct(ino, &[0xA5u8; 100], 0);
        let after = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let ok = matches!(r, Ok(100)) && after == before;
        record!(
            "T1",
            &format!(
                "normal_write ret={} alloc_before={} alloc_after={} no_leak={}",
                match r {
                    Ok(n) => n as isize,
                    Err(_) => -1,
                },
                before,
                after,
                (after == before) as u8
            ),
            ok,
        );
    }

    // ── T2：size 元数据缺失 → 返回 NoData，绝不 panic；且**一次分配都不做** ──
    // 判据含分配计数：size 键在 alloc 之前读取，缺失即返回，堆必须完全不动。
    {
        let ino = BASE + 2;
        setup(&db, ino, false)?;
        let before = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let r = dbfs_write_direct(ino, &[0xA5u8; 100], 0);
        let after = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let ok = matches!(r, Err(DbfsError::NoData)) && after == before;
        record!(
            "T2",
            &format!(
                "missing_size err_no_panic={} is_no_data={} alloc_before={} alloc_after={} no_alloc={}",
                r.is_err() as u8,
                matches!(r, Err(DbfsError::NoData)) as u8,
                before,
                after,
                (after == before) as u8
            ),
            ok,
        );
    }

    // ── T3：allocator 分配失败 → 返回 NoSpace，绝不 panic ──
    // 先把私有堆耗尽（保留 NonNull 以便事后归还），再触发需要分配的部分切片写。
    {
        let ino = BASE + 3;
        setup(&db, ino, true)?;
        let mut held: Vec<NonNull<u8>> = Vec::new();
        loop {
            match BUDDY_ALLOCATOR.lock().alloc(layout) {
                Ok(p) => held.push(p),
                Err(_) => break,
            }
        }
        let held_n = held.len();
        let held_user = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let r = dbfs_write_direct(ino, &[0xA5u8; 100], 0);
        let after = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let ok = matches!(r, Err(DbfsError::NoSpace)) && after == held_user;
        log(&format!(
            "[m32c26] CASE=T3 allocator_exhausted held_blocks={} err_no_panic={} is_no_space={} alloc_held={} alloc_after={} no_leak={} ok={}",
            held_n,
            r.is_err() as u8,
            matches!(r, Err(DbfsError::NoSpace)) as u8,
            held_user,
            after,
            (after == held_user) as u8,
            ok as u8
        ));
        if ok {
            pass += 1;
        } else {
            fail += 1;
        }
        // 归还借出的块，恢复堆状态供后续用例。
        for p in held.drain(..) {
            unsafe { BUDDY_ALLOCATOR.lock().dealloc(p, layout) };
        }
    }

    // ── T4：分配成功后提交失败 → 缓冲必须被释放（RAII 清理路径）──
    {
        let ino = BASE + 4;
        setup(&db, ino, true)?;
        let before = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        jammdb::failinj::arm(jammdb::failinj::Site::Pre, jammdb::failinj::Model::Before);
        let r = dbfs_write_direct(ino, &[0xA5u8; 100], 0);
        jammdb::failinj::disarm();
        let after = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let ok = r.is_err() && after == before;
        record!(
            "T4",
            &format!(
                "commit_failure err={} alloc_before={} alloc_after={} no_leak={}",
                r.is_err() as u8,
                before,
                after,
                (after == before) as u8
            ),
            ok,
        );
    }

    // ── T5：正常写入结果回归（内容可读回、字节一致）──
    {
        let ino = BASE + 5;
        setup(&db, ino, true)?;
        let pat = [0x5Cu8; 100];
        let r = dbfs_write_direct(ino, &pat, 0);
        let mut rb = [0u8; 100];
        let n = dbfs_common_read(ino, &mut rb, 0).unwrap_or(0);
        let same = rb == pat;
        let ok = matches!(r, Ok(100)) && n == 100 && same;
        record!(
            "T5",
            &format!(
                "write_readback ret={} read_n={} bytes_same={}",
                match r {
                    Ok(x) => x as isize,
                    Err(_) => -1,
                },
                n,
                same as u8
            ),
            ok,
        );
    }

    // ── T6：首块分配成功、次块分配失败 → 已分配块必须由守卫释放（P-C 补测）──
    // 构造：T3 已实测堆容量 = 255 块，此处先压到只剩 1 块。
    // 相位 A（控制）：同状态下做"只需 1 次分配"的写 ⇒ 必须成功，用来证明这 1 块确实可分配
    //   （否则相位 B 的 NoSpace 无法区分"首块就失败"与"首块成功、次块失败"）。
    // 相位 B（目标）：写 33000 B、offset=100 ⇒ 两个切片各需一次分配（首片走 kv 已存在的
    //   RMW 分支，次片走 kv 缺失分支，两个分配点都被覆盖）；第二次必然 Err(()) ⇒ NoSpace，
    //   此时守卫内已有一块，必须被 drop 释放。
    {
        let ino = BASE + 6;
        setup(&db, ino, true)?;
        let mut held: Vec<NonNull<u8>> = Vec::new();
        loop {
            match BUDDY_ALLOCATOR.lock().alloc(layout) {
                Ok(p) => held.push(p),
                Err(_) => break,
            }
        }
        // 归还 1 块：保证"第一次 alloc 成功、第二次 alloc 失败"
        if let Some(last) = held.pop() {
            unsafe { BUDDY_ALLOCATOR.lock().dealloc(last, layout) };
        }
        let held_user = BUDDY_ALLOCATOR.lock().stats_alloc_user();

        // 相位 A：1 次分配的写必须成功且不泄漏
        let ra = dbfs_write_direct(ino, &[0x5Au8; 100], 100);
        let after_a = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let control_ok = matches!(ra, Ok(100)) && after_a == held_user;

        // 相位 B：2 次分配的写必须停在 NoSpace，且已分配块被释放
        let rb = dbfs_write_direct(ino, &[0xA5u8; 33000], 100);
        let after_b = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let partial_no_leak = matches!(rb, Err(DbfsError::NoSpace)) && after_b == held_user;

        let ok = control_ok && partial_no_leak;
        record!(
            "T6",
            &format!(
                "partial_alloc_fail control_ret={} control_no_leak={} is_no_space={} alloc_held={} alloc_after={} no_leak={}",
                match ra {
                    Ok(n) => n as isize,
                    Err(_) => -1,
                },
                (after_a == held_user) as u8,
                matches!(rb, Err(DbfsError::NoSpace)) as u8,
                held_user,
                after_b,
                (after_b == held_user) as u8
            ),
            ok,
        );
        for p in held.drain(..) {
            unsafe { BUDDY_ALLOCATOR.lock().dealloc(p, layout) };
        }
    }

    // ── T7：连续 300 次提交失败后堆不退化（"错误→泄漏→OOM→panic"链已断）──
    // 每次失败都分配 1 块并应释放；若仍泄漏，300 × 32 KiB = 9.6 MiB > 8 MiB 堆，
    // 必然在循环内出现 NoSpace/panic。判据：全程 Err、堆字节数不变、随后仍能正常写。
    {
        let ino = BASE + 7;
        setup(&db, ino, true)?;
        let before = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let mut all_err = true;
        for _ in 0..300 {
            jammdb::failinj::arm(jammdb::failinj::Site::Pre, jammdb::failinj::Model::Before);
            let r = dbfs_write_direct(ino, &[0x11u8; 100], 0);
            jammdb::failinj::disarm();
            if !r.is_err() {
                all_err = false;
            }
        }
        let after = BUDDY_ALLOCATOR.lock().stats_alloc_user();
        let r2 = dbfs_write_direct(ino, &[0x22u8; 100], 0);
        let ok = all_err && after == before && matches!(r2, Ok(100));
        record!(
            "T7",
            &format!(
                "repeat_failure_300 all_err={} alloc_before={} alloc_after={} no_leak={} still_writable={}",
                all_err as u8,
                before,
                after,
                (after == before) as u8,
                matches!(r2, Ok(100)) as u8
            ),
            ok,
        );
    }

    let all_ok = fail == 0 && pass == 7;
    log(&format!(
        "[m32c26] SUMMARY pass={} fail={} cases=7 RESULT={}",
        pass,
        fail,
        if all_ok { "PASS" } else { "FAIL" }
    ));
    if all_ok {
        Ok(())
    } else {
        Err(DbfsError::Io)
    }
}

fn dbfs_readdir(file: Arc<File>, dirents: &mut [u8]) -> StrResult<usize> {
    let dentry = file.f_dentry.clone();
    let inode = dentry.access_inner().d_inode.clone();
    let numer = inode.number;
    let db = clone_db();
    let tx = db.tx(false).unwrap();
    let bucket = tx.get_bucket(numer.to_be_bytes()).unwrap();

    let res: usize = if dirents.is_empty() {
        bucket
            .kv_pairs()
            .map(|x| {
                if x.key().starts_with("data:".as_bytes()) {
                    let key = x.key();
                    let str = core::str::from_utf8(key).unwrap();
                    let name = str.rsplitn(2, ':').collect::<Vec<&str>>();
                    let fake_dirent = Dirent64::new(name[0], 1, 0, DirentType::empty());
                    fake_dirent.len()
                } else {
                    0
                }
            })
            .sum()
    } else {
        pop_readdir_table(numer);
        let mut count = 0;
        let buf_len = dirents.len();
        let mut ptr = dirents.as_mut_ptr();
        let mut offset = 0;
        loop {
            let mut entries = vec![DbfsDirEntry::default(); 16]; // we read 16 entries at a time
            let res = dbfs_common_readdir(numer as usize, &mut entries, offset as u64, false);
            if res.is_err() {
                return Err("dbfs_common_readdir error");
            }
            let res = res.unwrap();
            if res == 0 {
                trace!("There is no entry in the directory.");
                return Ok(count);
            }
            for i in 0..res {
                let x = &entries[i];
                let dirent = Dirent64::new(&x.name, x.ino, x.offset as i64, x.kind.into());
                offset = x.offset as i64 + 1;
                if count + dirent.len() <= buf_len {
                    let dirent_ptr = unsafe { &mut *(ptr as *mut Dirent64) };
                    *dirent_ptr = dirent;
                    let name_ptr = dirent_ptr.name.as_mut_ptr();
                    unsafe {
                        let mut name = x.name.clone();
                        name.push('\0');
                        let len = name.len();
                        name_ptr.copy_from(name.as_ptr(), len);
                        ptr = ptr.add(dirent_ptr.len());
                    }
                    count += dirent_ptr.len();
                } else {
                    return Ok(count); // return
                }
            }
            if res < 16 {
                break;
            }
            let x = &entries[res - 1];
            push_readdir_table(numer, ReadDirInfo::new(x.offset as usize, x.name.clone()));
        }
        count
    };
    Ok(res)
}

pub fn dbfs_common_readdir(
    ino: usize,
    buf: &mut Vec<DbfsDirEntry>,
    offset: u64,
    is_readdir_plus: bool,
) -> DbfsResult<usize> {
    let db = clone_db();
    let tx = db.tx(false)?;
    let bucket = tx.get_bucket(ino.to_be_bytes())?;
    buf.clear();
    let mut count = 0;

    // `buf` is cleared above, so its length is zero here. Use the reserved
    // capacity as the page limit. Using `len()` made every readdir call return
    // the first entry only and could make FUSE clients loop forever.
    let buf_len = buf.capacity();

    let mut cursor = bucket.cursor();
    let readdir_info = get_readdir_table(ino);
    if readdir_info.is_some() {
        let info = readdir_info.unwrap();
        let name = info.key;
        let save_offset = info.offset;
        assert_eq!(offset, (save_offset as u64 + 1));
        let key = format!("data:{}", name);
        let res = cursor.seek(key);
        assert_eq!(res, true);
        let val = cursor.next();
        assert!(val.is_some());
    }
    let mut offset = offset;
    cursor.for_each(|x| {
        if let Data::KeyValue(kv) = x {
            let key = kv.key();
            if key.starts_with(b"data:") {
                let key = key.splitn(2, |x| *x == b':').collect::<Vec<&[u8]>>();
                let name = key[1];
                let name = core::str::from_utf8(name).unwrap();
                let value = kv.value();
                let ino = core::str::from_utf8(value).unwrap();
                let inode_number = ino.parse::<usize>().unwrap();
                let mut entry = DbfsDirEntry::default();
                entry.name = name.to_string();
                entry.ino = inode_number as u64;
                entry.offset = offset;

                offset += 1;
                if !is_readdir_plus {
                    let inode = tx.get_bucket(inode_number.to_be_bytes()).unwrap();
                    let mode = inode.get_kv("mode").unwrap();
                    let mode = u16!(mode.value());
                    let perm = DbfsPermission::from_bits_truncate(mode);
                    entry.kind = DbfsFileType::from(perm);
                } else {
                    let attr = dbfs_common_attr(inode_number).unwrap();
                    entry.kind = attr.kind;
                    entry.attr = Some(attr);
                }

                buf.push(entry);
                count += 1;

                if buf.len() == buf_len {
                    return;
                }
            } else {
                return;
            }
        }
    });
    error!(
        "dbfs_common_readdir: offset: {}, count: {}, buf:{:?}",
        offset,
        count,
        &buf[0..count]
    );
    Ok(count)
}

pub fn dbfs_common_open(ino: usize, uid: u32, gid: u32, access_mask: u16) -> Result<(), DbfsError> {
    let attr = dbfs_common_attr(ino as usize).map_err(|_| DbfsError::NotFound)?;
    let bool = checkout_access(attr.uid, attr.gid, attr.perm, uid, gid, access_mask);
    if bool {
        Ok(())
    } else {
        Err(DbfsError::AccessError)
    }
}

pub fn dbfs_common_copy_file_range(
    _uid: u32,
    _gid: u32,
    src: usize,
    offset_src: usize,
    dest: usize,
    offset_dest: usize,
    len: usize,
    ctime: DbfsTimeSpec,
) -> DbfsResult<usize> {
    let writer = crate::write_gate::enter()?;
    crate::ce::deny_if_frozen(dest)?;
    // now we ignore the uid and gid
    let db = clone_db();
    let src_size = {
        let tx = db.tx(false)?;
        let bucket = tx.get_bucket(src.to_be_bytes())?;
        let size = bucket.get_kv("size").unwrap();
        let size = usize!(size.value());
        size
    };
    let read_size = min(src_size.saturating_sub(offset_src), len);
    let mut buf = vec![0; read_size];
    let read_size = { dbfs_common_read(src, &mut buf, offset_src as u64)? };

    let write_size = dbfs_common_write_admitted(dest, &buf[..read_size], offset_dest as u64, &writer)?;

    // update dest ctime/mtime
    {
        let tx = db.tx(true)?;
        let bucket = tx.get_bucket(dest.to_be_bytes())?;
        bucket.put("ctime", ctime.to_be_bytes())?;
        bucket.put("mtime", ctime.to_be_bytes())?;
        tx.commit()?;
    }
    Ok(write_size)
}
