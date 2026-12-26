//! Production DBFS2 cross-inode durability ABI.
use alloc::vec;

use constants::{AlienResult, LinuxErrno};
use syscall_table::syscall_func;

use crate::task::current_task;

const MAX_MEMBERS: usize = 64;

fn copy_members(ptr: *const u64, len: usize) -> AlienResult<alloc::vec::Vec<u64>> {
    if ptr.is_null() || len == 0 || len > MAX_MEMBERS {
        return Err(LinuxErrno::EINVAL.into());
    }
    let mut members = vec![0u64; len];
    let task = current_task().ok_or(LinuxErrno::ESRCH)?;
    let mut inner = task.access_inner();
    inner.copy_from_user_buffer(ptr, members.as_mut_ptr(), len);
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
    Ok(if dbfs2_adapter::dbfs_ce_cancel_group(ticket) { 0 } else { -1 })
}

/// Validate the durable decision record for an inode member set.
#[syscall_func(2013)]
pub fn sys_dbfs_validate(ticket: u64, inos: *const u64, len: usize) -> AlienResult<isize> {
    let members = copy_members(inos, len)?;
    dbfs2_adapter::dbfs_ce_group_ticket_validate(ticket, &members)
        .map(|valid| if valid { 1 } else { 0 })
        .map_err(|e| map_dbfs_error(e).into())
}
