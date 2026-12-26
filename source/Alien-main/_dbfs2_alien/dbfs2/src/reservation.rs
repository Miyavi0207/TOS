//! In-memory group reservation table.
//! The caller-provided ticket is the reservation owner token for this kernel
//! instance. Durable ownership is represented by the committed ticket record.
use alloc::{collections::BTreeMap, vec::Vec};
use spin::Mutex;

use crate::{DbfsError, DbfsResult};

static TABLE: Mutex<BTreeMap<u64, Vec<u64>>> = Mutex::new(BTreeMap::new());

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

pub(crate) fn cancel(ticket: u64) -> bool { TABLE.lock().remove(&ticket).is_some() }

impl Drop for Guard {
    fn drop(&mut self) {
        if self.release { TABLE.lock().remove(&self.ticket); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_and_cleanup_are_enforced() {
        let first = begin(10, &[2, 1]).expect("first reservation");
        assert!(matches!(begin(11, &[1, 3]), Err(DbfsError::FsyncBusy)));
        drop(first);
        let second = begin(11, &[1, 3]).expect("released inode can be reserved");
        drop(second);
    }
}
