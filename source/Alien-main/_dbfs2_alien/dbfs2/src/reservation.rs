//! In-memory group reservation table.
//! The caller-provided ticket is the reservation owner token for this kernel
//! instance. Durable ownership is represented by the committed ticket record.
use alloc::{collections::BTreeMap, vec::Vec};
use spin::Mutex;

use crate::{DbfsError, DbfsResult};

static TABLE: Mutex<BTreeMap<u64, Vec<u64>>> = Mutex::new(BTreeMap::new());

/// Drop all volatile reservations after a DB handle replacement or a fresh
/// mount.  Reservation ownership is deliberately not reconstructed from the
/// durable commit-decision bucket because an in-flight reservation has no
/// durable meaning until its group commit succeeds.  Callers must re-reserve
/// before retrying a group operation after recovery.
pub(crate) fn reset_after_reopen() {
    TABLE.lock().clear();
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

pub(crate) fn begin(ticket: u64, inos: &[u64]) -> DbfsResult<Guard> {
    let members = normalized(ticket, inos)?;
    let mut table = TABLE.lock();
    if let Some(existing) = table.get(&ticket) {
        if existing == &members {
            return Ok(Guard { ticket, release: false });
        }
        return Err(DbfsError::InvalidArgument);
    }
    if table.values().any(|old| old.iter().any(|ino| members.binary_search(ino).is_ok())) {
        return Err(DbfsError::FsyncBusy);
    }
    table.insert(ticket, members);
    Ok(Guard { ticket, release: true })
}

pub(crate) fn reserve(ticket: u64, inos: &[u64]) -> DbfsResult<()> {
    let guard = begin(ticket, inos)?;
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
    if existing != &members {
        return Err(DbfsError::InvalidArgument);
    }
    if !outcome_unknown {
        table.remove(&ticket);
    }
    Ok(())
}

pub(crate) fn cancel_result(ticket: u64) -> DbfsResult<()> {
    if TABLE.lock().remove(&ticket).is_some() {
        Ok(())
    } else {
        Err(DbfsError::InvalidArgument)
    }
}

pub(crate) fn cancel(ticket: u64) -> bool { cancel_result(ticket).is_ok() }

pub(crate) fn contains_inode(ino: u64) -> bool {
    TABLE.lock().values().any(|members| members.binary_search(&ino).is_ok())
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
        let first = begin(10, &[2, 1]).expect("first reservation");
        assert!(matches!(begin(11, &[1, 3]), Err(DbfsError::FsyncBusy)));
        drop(first);
        let second = begin(11, &[1, 3]).expect("released inode can be reserved");
        drop(second);
    }

    #[test]
    fn restart_releases_volatile_reservations() {
        let _serial = TEST_LOCK.lock();
        reserve(12, &[7, 8]).expect("reservation");
        assert!(matches!(begin(13, &[8]), Err(DbfsError::FsyncBusy)));
        reset_after_reopen();
        let guard = begin(13, &[8]).expect("reopened DB accepts a fresh reservation");
        drop(guard);
    }

    #[test]
    fn deterministic_commit_releases_reservation() {
        let _serial = TEST_LOCK.lock();
        reserve(20, &[9, 10]).expect("reservation");
        finish_commit(20, &[10, 9], false).expect("commit cleanup");
        let guard = begin(21, &[9, 10]).expect("members are reusable after commit");
        drop(guard);
    }

    #[test]
    fn unknown_commit_keeps_reservation_until_recovery() {
        let _serial = TEST_LOCK.lock();
        reserve(22, &[11]).expect("reservation");
        finish_commit(22, &[11], true).expect("unknown result recorded");
        assert!(matches!(begin(23, &[11]), Err(DbfsError::FsyncBusy)));
        reset_after_reopen();
        let guard = begin(24, &[11]).expect("recovery may explicitly clear volatile state");
        drop(guard);
    }

    #[test]
    fn second_cancel_is_an_error() {
        let _serial = TEST_LOCK.lock();
        reserve(25, &[12]).expect("reservation");
        assert!(cancel_result(25).is_ok());
        assert!(matches!(cancel_result(25), Err(DbfsError::InvalidArgument)));
    }
}
