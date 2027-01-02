//! Production DBFS2 group durability ABI.
use alloc::{collections::BTreeSet, sync::Arc, vec, vec::Vec};
use core::{cmp::min, ptr};
use config::FRAME_SIZE;
use constants::{AlienResult, LinuxErrno};
use page_table::{addr::VirtAddr, pte::MappingFlags};
use syscall_table::syscall_func;
use vfscore::utils::VfsNodeType;
use crate::task::current_task;

fn copy_user(address: usize, size: usize) -> AlienResult<Vec<u8>> {
    if address == 0 { return Err(LinuxErrno::EFAULT.into()); }
    let end = address.checked_add(size).ok_or(LinuxErrno::EFAULT)?;
    if end > (1usize << 38) { return Err(LinuxErrno::EFAULT.into()); }
    let task = current_task().ok_or(LinuxErrno::ESRCH)?;
    let inner = task.access_inner();
    let mut out = vec![0u8; size];
    let mut cursor = address;
    while cursor < end {
        let chunk = min(FRAME_SIZE - (cursor & (FRAME_SIZE - 1)), end - cursor);
        let (physical, flags, _) = inner.address_space.lock().query(VirtAddr::from(cursor))
            .map_err(|_| LinuxErrno::EFAULT)?;
        if !flags.contains(MappingFlags::V | MappingFlags::U | MappingFlags::R) {
            return Err(LinuxErrno::EFAULT.into());
        }
        unsafe {
            ptr::copy_nonoverlapping(physical.as_usize() as *const u8,
                out.as_mut_ptr().add(cursor - address), chunk);
        }
        cursor += chunk;
    }
    Ok(out)
}

fn members(fds: *const u32, count: usize, allow_empty: bool) -> AlienResult<Vec<u64>> {
    if count == 0 {
        return if allow_empty { Ok(Vec::new()) } else { Err(LinuxErrno::EINVAL.into()) };
    }
    if count > 64 { return Err(LinuxErrno::E2BIG.into()); }
    let bytes = copy_user(fds as usize, count * 4)?;
    let task = current_task().ok_or(LinuxErrno::ESRCH)?;
    let mut inos = BTreeSet::new();
    let mut sb: Option<Arc<dyn vfscore::superblock::VfsSuperBlock>> = None;
    for fd in bytes.chunks_exact(4) {
        let fd = u32::from_ne_bytes(fd.try_into().unwrap()) as usize;
        let file = task.get_file(fd).ok_or(LinuxErrno::EBADF)?;
        let inode = file.inode();
        let dbfs = inode.clone().downcast_arc::<dbfs2_adapter::inode::DbfsInode>()
            .map_err(|_| LinuxErrno::EINVAL)?;
        if inode.inode_type() != VfsNodeType::File { return Err(LinuxErrno::EINVAL.into()); }
        let current = inode.get_super_block().map_err(|_| LinuxErrno::EINVAL)?;
        if let Some(ref first) = sb {
            if !Arc::ptr_eq(first, &current) { return Err(LinuxErrno::EXDEV.into()); }
        } else { sb = Some(current); }
        inos.insert(dbfs.ino as u64);
    }
    Ok(inos.into_iter().collect())
}

fn map_error(err: dbfs2_adapter::DbfsError) -> LinuxErrno {
    match err {
        dbfs2_adapter::DbfsError::InvalidArgument => LinuxErrno::EINVAL,
        dbfs2_adapter::DbfsError::AccessError => LinuxErrno::EACCES,
        dbfs2_adapter::DbfsError::FsyncBusy => LinuxErrno::EBUSY,
        dbfs2_adapter::DbfsError::NoSpace => LinuxErrno::ENOSPC,
        dbfs2_adapter::DbfsError::NotSupported => LinuxErrno::EOPNOTSUPP,
        _ => LinuxErrno::EIO,
    }
}
fn enabled() -> AlienResult<()> {
    if !dbfs2_adapter::dbfs_ce_enabled() { return Err(LinuxErrno::EOPNOTSUPP.into()); }
    Ok(())
}
fn owner() -> AlienResult<u64> {
    Ok(current_task().ok_or(LinuxErrno::ESRCH)?.get_pid() as u64)
}

#[syscall_func(2010)]
pub fn sys_dbfs_group_commit(fds: *const u32, count: usize, flags: usize) -> AlienResult<isize> {
    enabled()?;
    if flags != 0 { return Err(LinuxErrno::EINVAL.into()); }
    let inos = members(fds, count, false)?;
    #[cfg(feature = "wp2_fault_test")]
    if WP2_NO_TICKET.load(core::sync::atomic::Ordering::SeqCst) {
        return dbfs2_adapter::dbfs_ce_test_no_ticket(&inos)
            .map(|_| 1).map_err(|e| map_error(e).into());
    }
    dbfs2_adapter::dbfs_ce_commit_v2(&inos).map(|t| t as isize).map_err(|e| map_error(e).into())
}

#[syscall_func(2011)]
pub fn sys_dbfs_group_status(ticket: usize, fds: *const u32, count: usize) -> AlienResult<isize> {
    enabled()?;
    if ticket == 0 || ticket > i64::MAX as usize { return Err(LinuxErrno::EINVAL.into()); }
    let inos = members(fds, count, true)?;
    dbfs2_adapter::dbfs_ce_status_v2(ticket as u64, if count == 0 { None } else { Some(&inos) })
        .map(|v| v as isize).map_err(|e| map_error(e).into())
}

#[syscall_func(2012)]
pub fn sys_dbfs_group_reserve(fds: *const u32, count: usize, flags: usize) -> AlienResult<isize> {
    enabled()?;
    if flags != 0 { return Err(LinuxErrno::EINVAL.into()); }
    let inos = members(fds, count, false)?;
    dbfs2_adapter::dbfs_ce_reserve_v2(owner()?, &inos).map(|h| h as isize).map_err(|e| map_error(e).into())
}

#[syscall_func(2013)]
pub fn sys_dbfs_group_cancel(handle: usize) -> AlienResult<isize> {
    enabled()?;
    dbfs2_adapter::dbfs_ce_cancel_v2(owner()?, handle as u64).map(|_| 0).map_err(|e| map_error(e).into())
}

/// One-time identity provisioning for this single-user OS. Supply a fresh
/// random UUID from the trusted boot environment for each newly formatted DB.
/// No disk write occurs here. It is persisted with the first group commit.
#[syscall_func(2014)]
pub fn sys_dbfs_provision_uuid(uuid: *const u8) -> AlienResult<isize> {
    enabled()?;
    let bytes = copy_user(uuid as usize, 16)?;
    let id: [u8; 16] = bytes.as_slice().try_into().map_err(|_| LinuxErrno::EFAULT)?;
    dbfs2_adapter::dbfs_ce_provision_uuid(id).map(|_| 0).map_err(|e| map_error(e).into())
}
#[cfg(feature = "wp2_fault_test")]
#[syscall_func(2015)]
pub fn sys_dbfs_test_fault(site: usize, operation: usize, value: usize) -> AlienResult<isize> {
    use drivers::crash::Site;
    let site = match site { 1 => Site::Data, 2 => Site::Meta, _ => return Err(LinuxErrno::EINVAL.into()) };
    match operation {
        1 if value > 0 && value <= 8 => drivers::crash::arm_site(site, value),
        2 if value > 0 && value < 512 => drivers::crash::arm_site_torn_bytes(site, value),
        3 => drivers::crash::arm_site_before_flush(site),
        _ => return Err(LinuxErrno::EINVAL.into()),
    }
    Ok(0)
}


/// Read-only counters for the WP2 experiment build.
#[cfg(feature = "wp2_fault_test")]
#[syscall_func(2016)]
pub fn sys_wp2_stats(selector: usize) -> AlienResult<isize> {
    use core::sync::atomic::Ordering::SeqCst;
    let s=dbfs2_adapter::dbfs_ce_stats();
    let n=match selector { 0=>s.double_commit, 1=>s.dirty_bytes as u64, 2=>s.commits,
        3=>s.pressure, 4=>s.high_watermark as u64, 5..=8=>dbfs2_adapter::wp2_device_counter(selector-5) as u64, _=>return Err(LinuxErrno::EINVAL.into()) };
    Ok(n as isize)
}
/// Test builds may select CE_OFF before preparing an isolated benchmark image.
#[cfg(feature = "wp2_fault_test")]
#[syscall_func(2017)]
pub fn sys_wp2_mode(mode: usize) -> AlienResult<isize> {
    if mode > 1 { return Err(LinuxErrno::EINVAL.into()); }
    dbfs2_adapter::dbfs_ce_set_enabled(mode == 1);
    Ok(0)
}
#[cfg(feature = "wp2_fault_test")]
static WP2_STOP_POINT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "wp2_fault_test")]
fn wp2_stop_hook(point: u8, ino: u64, seq: u64) {
    if WP2_STOP_POINT.load(core::sync::atomic::Ordering::SeqCst) == point as usize {
        println!("[wp2-hook] STOP point={} ino={} seq={}", point, ino, seq);
        loop { core::hint::spin_loop(); }
    }
}
#[cfg(feature = "wp2_fault_test")]
#[syscall_func(2018)]
pub fn sys_wp2_stop_at(point: usize) -> AlienResult<isize> {
    if !matches!(point, 0 | 2 | 6 | 7) { return Err(LinuxErrno::EINVAL.into()); }
    WP2_STOP_POINT.store(point, core::sync::atomic::Ordering::SeqCst);
    dbfs2_adapter::dbfs_ce_set_hook(if point == 0 { None } else { Some(wp2_stop_hook) });
    Ok(0)
}
#[cfg(feature = "wp2_fault_test")]
static WP2_NO_TICKET: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "wp2_fault_test")]
#[syscall_func(2019)]
pub fn sys_wp2_no_ticket(enabled: usize) -> AlienResult<isize> {
    if enabled > 1 { return Err(LinuxErrno::EINVAL.into()); }
    WP2_NO_TICKET.store(enabled == 1, core::sync::atomic::Ordering::SeqCst);
    Ok(0)
}
#[cfg(feature = "wp2_fault_test")]
#[syscall_func(2020)]
pub fn sys_wp2_arm_unknown(site: usize, model: usize) -> AlienResult<isize> {
    if site > 2 || model > 2 || !dbfs2_adapter::dbfs_ce_arm_failure(site as u8, model as u8) {
        return Err(LinuxErrno::EINVAL.into());
    }
    Ok(0)
}

#[cfg(feature = "wp2_fault_test")]
#[syscall_func(2021)]
pub fn sys_wp2_recover_group(fds: *const u32, count: usize, allow: usize) -> AlienResult<isize> {
    if allow > 1 { return Err(LinuxErrno::EINVAL.into()); }
    let inos = members(fds, count, false)?;
    Ok(dbfs2_adapter::dbfs_recover_group(&inos, allow == 1) as isize)
}
