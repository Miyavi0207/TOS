//! In-memory group reservation table.
//! Tickets identify groups. The kernel assigns each reservation a task owner.
//! Owner zero denotes trusted kernel-internal callers.
use alloc::{collections::BTreeMap, vec::Vec};
use spin::Mutex;

use crate::{DbfsError, DbfsResult};

static UNCERTAIN: Mutex<alloc::collections::BTreeSet<u64>> = Mutex::new(alloc::collections::BTreeSet::new());
struct Reservation { owner: u64, members: Vec<u64> }
static TABLE: Mutex<BTreeMap<u64, Reservation>> = Mutex::new(BTreeMap::new());

/// Drop all volatile reservations after a DB handle replacement or a fresh
/// mount.  Reservation ownership is deliberately not reconstructed from the
/// durable commit-decision bucket because an in-flight reservation has no
/// durable meaning until its group commit succeeds.  Callers must re-reserve
/// before retrying a group operation after recovery.
#[cfg(test)]
pub(crate) fn reset_after_reopen() {
    TABLE.lock().clear();
    UNCERTAIN.lock().clear();
}

pub(crate) struct Guard {
    ticket: u64,
    release: bool,
}

fn normalized(ticket: u64, inos: &[u64]) -> DbfsResult<Vec<u64>> {
    if ticket == 0 || inos.is_empty() || inos.len() > 64 {
        return Err(DbfsError::InvalidArgument);
    }
    let mut members = Vec::from(inos);
    members.sort();
    members.dedup();
    if members.len() != inos.len() { return Err(DbfsError::InvalidArgument); }
    Ok(members)
}

pub(crate) fn begin(ticket: u64, inos: &[u64], owner: u64) -> DbfsResult<Guard> {
    let members = normalized(ticket, inos)?;
    let mut table = TABLE.lock();
    if let Some(existing) = table.get(&ticket) {
        if existing.owner != owner { return Err(DbfsError::AccessError); }
        if existing.members == members {
            return Ok(Guard { ticket, release: false });
        }
        return Err(DbfsError::InvalidArgument);
    }
    if table.values().any(|old| old.members.iter().any(|ino| members.binary_search(ino).is_ok())) {
        return Err(DbfsError::FsyncBusy);
    }
    table.insert(ticket, Reservation { owner, members });
    Ok(Guard { ticket, release: true })
}

pub(crate) fn reserve(ticket: u64, inos: &[u64], owner: u64) -> DbfsResult<()> {
    let guard = begin(ticket, inos, owner)?;
    core::mem::forget(guard);
    Ok(())
}

/// Finish a reservation that was consumed by a group commit.
///
/// A deterministic commit result releases the volatile reservation. An
/// unknown result deliberately keeps it in the table so a recovery path can
/// decide it explicitly instead of allowing another group to overlap it.
pub(crate) fn finish_commit(
    ticket: u64,
    inos: &[u64],
    outcome_unknown: bool,
) -> DbfsResult<()> {
    let members = normalized(ticket, inos)?;
    let mut table = TABLE.lock();
    // Recovery may have already discarded volatile reservations while the
    // durable commit was completing. Cleanup is therefore idempotent for a
    // missing ticket. A present ticket still has to match exactly.
    let Some(existing) = table.get(&ticket) else {
        return Ok(());
    };
    if existing.members != members {
        return Err(DbfsError::InvalidArgument);
    }
    if outcome_unknown {
        UNCERTAIN.lock().insert(ticket);
    } else {
        table.remove(&ticket);
    }
    Ok(())
}

/// Release uncertain reservations after all members are resolved.
pub(crate) fn release_unknown() {
    let mut table = TABLE.lock();
    let mut uncertain = UNCERTAIN.lock();
    for ticket in uncertain.iter() { table.remove(ticket); }
    uncertain.clear();
}

pub(crate) fn cancel_result(ticket: u64, owner: u64) -> DbfsResult<()> {
    let mut table = TABLE.lock();
    if let Some(entry) = table.get(&ticket) {
        if entry.owner != owner { return Err(DbfsError::AccessError); }
        table.remove(&ticket);
        Ok(())
    } else {
        Err(DbfsError::InvalidArgument)
    }
}

/// Release only this task’s volatile reservations. Unknown commits survive exit.
pub(crate) fn release_owner(owner: u64) {
    if owner == 0 { return; }
    let mut table = TABLE.lock();
    let uncertain = UNCERTAIN.lock();
    table.retain(|ticket, entry| entry.owner != owner || uncertain.contains(ticket));
}

pub(crate) fn reserved_members() -> alloc::collections::BTreeSet<u64> {
    let mut members: alloc::collections::BTreeSet<u64> = TABLE.lock().values().flat_map(|members| members.members.iter().copied()).collect();
    members.extend(crate::reservation_v2::members());
    members
}

pub(crate) fn contains_inode(ino: u64) -> bool {
    TABLE.lock().values().any(|members| members.members.binary_search(&ino).is_ok())
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.release { TABLE.lock().remove(&self.ticket); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The production table is intentionally global. Serialize these tests so
    // one test's recovery reset cannot erase another test's reservation.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn overlap_and_cleanup_are_enforced() {
        let _serial = TEST_LOCK.lock();
        let first = begin(10, &[2, 1], 0).expect("first reservation");
        assert!(matches!(begin(11, &[1, 3], 0), Err(DbfsError::FsyncBusy)));
        drop(first);
        let second = begin(11, &[1, 3], 0).expect("released inode can be reserved");
        drop(second);
    }

    #[test]
    fn restart_releases_volatile_reservations() {
        let _serial = TEST_LOCK.lock();
        reserve(12, &[7, 8], 0).expect("reservation");
        assert!(matches!(begin(13, &[8], 0), Err(DbfsError::FsyncBusy)));
        reset_after_reopen();
        let guard = begin(13, &[8], 0).expect("reopened DB accepts a fresh reservation");
        drop(guard);
    }

    #[test]
    fn deterministic_commit_releases_reservation() {
        let _serial = TEST_LOCK.lock();
        reserve(20, &[9, 10], 0).expect("reservation");
        finish_commit(20, &[10, 9], false).expect("commit cleanup");
        let guard = begin(21, &[9, 10], 0).expect("members are reusable after commit");
        drop(guard);
    }

    #[test]
    fn unknown_commit_keeps_reservation_until_recovery() {
        let _serial = TEST_LOCK.lock();
        reserve(22, &[11], 0).expect("reservation");
        finish_commit(22, &[11], true).expect("unknown result recorded");
        assert!(matches!(begin(23, &[11], 0), Err(DbfsError::FsyncBusy)));
        reset_after_reopen();
        let guard = begin(24, &[11], 0).expect("recovery may explicitly clear volatile state");
        drop(guard);
    }

    #[test]
    fn second_cancel_is_an_error() {
        let _serial = TEST_LOCK.lock();
        reserve(25, &[12], 0).expect("reservation");
        assert!(cancel_result(25, 0).is_ok());
        assert!(matches!(cancel_result(25, 0), Err(DbfsError::InvalidArgument)));
    }
    #[test]
    fn recovered_unknown_keeps_unrelated_reservation() {
        let _serial = TEST_LOCK.lock();
        reserve(30, &[100, 101], 0).unwrap();
        reserve(31, &[102], 0).unwrap();
        finish_commit(30, &[100, 101], true).unwrap();
        release_unknown();
        assert!(!contains_inode(100));
        assert!(contains_inode(102));
        cancel_result(31, 0).unwrap();
    }

    #[test]
    fn task_exit_releases_only_owned_volatile_reservations() {
        let _serial = TEST_LOCK.lock();
        reserve(1001, &[201], 71).unwrap();
        reserve(1002, &[202], 72).unwrap();
        reserve(1003, &[203], 71).unwrap();
        assert!(matches!(begin(1001, &[201], 72), Err(DbfsError::AccessError)));
        assert!(matches!(cancel_result(1001, 72), Err(DbfsError::AccessError)));
        finish_commit(1003, &[203], true).unwrap();
        release_owner(71);
        assert!(!contains_inode(201));
        assert!(contains_inode(202));
        assert!(contains_inode(203));
        release_unknown();
        assert!(!contains_inode(203));
        assert!(contains_inode(202));
        cancel_result(1002, 72).unwrap();
    }

}
