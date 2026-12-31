//! Production DBFS2 cross-inode durability ABI.
use alloc::vec;
use core::{cmp::min, mem::size_of, ptr};

use config::FRAME_SIZE;
use constants::{AlienResult, LinuxErrno};
use page_table::{addr::VirtAddr, pte::MappingFlags};
use syscall_table::syscall_func;

use crate::task::current_task;

const MAX_MEMBERS: usize = 64;

fn copy_members(ptr: *const u64, len: usize) -> AlienResult<alloc::vec::Vec<u64>> {
    if ptr.is_null() || len == 0 || len > MAX_MEMBERS {
        return Err(LinuxErrno::EINVAL.into());
    }
    let size = len
        .checked_mul(size_of::<u64>())
        .ok_or(LinuxErrno::EFAULT)?;
    let start = ptr as usize;
    let end = start.checked_add(size).ok_or(LinuxErrno::EFAULT)?;
    let mut members = vec![0u64; len];
    let task = current_task().ok_or(LinuxErrno::ESRCH)?;
    let inner = task.access_inner();
    let mut cursor = start;
    let mut copied = 0usize;
    while cursor < end {
        let page_offset = cursor & (FRAME_SIZE - 1);
        let chunk = min(FRAME_SIZE - page_offset, end - cursor);
        let (physical, flags, _) = inner
            .address_space
            .lock()
            .query(VirtAddr::from(cursor))
            .map_err(|_| LinuxErrno::EFAULT)?;
        if !flags.contains(MappingFlags::V) {
            return Err(LinuxErrno::EFAULT.into());
        }
        unsafe {
            ptr::copy_nonoverlapping(
                // `query(VirtAddr::from(cursor))` already returns the
                // physical address corresponding to `cursor`. Adding the
                // virtual page offset again would read the wrong bytes.
                physical.as_usize() as *const u8,
                (members.as_mut_ptr() as *mut u8).add(copied),
                chunk,
            );
        }
        cursor += chunk;
        copied += chunk;
    }
    Ok(members)
}

fn map_dbfs_error(err: dbfs2_adapter::DbfsError) -> LinuxErrno {
    match err {
        dbfs2_adapter::DbfsError::InvalidArgument => LinuxErrno::EINVAL,
        dbfs2_adapter::DbfsError::FsyncBusy => LinuxErrno::EBUSY,
        dbfs2_adapter::DbfsError::CommitOutcomeUnknown => LinuxErrno::EIO,
        dbfs2_adapter::DbfsError::NoSpace => LinuxErrno::ENOSPC,
        _ => LinuxErrno::EIO,
    }
}

/// Reserve an inode member set. The ticket is the owner token.
#[syscall_func(2010)]
pub fn sys_dbfs_reserve(ticket: u64, inos: *const u64, len: usize) -> AlienResult<isize> {
    let members = copy_members(inos, len)?;
    dbfs2_adapter::dbfs_ce_reserve_group(ticket, &members)
        .map(|_| 0)
        .map_err(|e| map_dbfs_error(e).into())
}

/// Close admission, drain active writers, freeze members, and publish one group commit.
#[syscall_func(2011)]
pub fn sys_dbfs_commit(ticket: u64, inos: *const u64, len: usize) -> AlienResult<isize> {
    let members = copy_members(inos, len)?;
    dbfs2_adapter::dbfs_ce_commit_group(ticket, &members)
        .map(|_| 0)
        .map_err(|e| map_dbfs_error(e).into())
}

/// Cancel an unused reservation.
#[syscall_func(2012)]
pub fn sys_dbfs_cancel(ticket: u64) -> AlienResult<isize> {
    dbfs2_adapter::dbfs_ce_cancel_group_result(ticket)
        .map(|_| 0)
        .map_err(|e| map_dbfs_error(e).into())
}

/// Validate the durable decision record for an inode member set.
#[syscall_func(2013)]
pub fn sys_dbfs_validate(ticket: u64, inos: *const u64, len: usize) -> AlienResult<isize> {
    let members = copy_members(inos, len)?;
    dbfs2_adapter::dbfs_ce_group_ticket_validate(ticket, &members)
        .map(|valid| if valid { 1 } else { 0 })
        .map_err(|e| map_dbfs_error(e).into())
}
