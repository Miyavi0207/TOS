//! Production reservation handles. Reservations protect pressure scheduling only.
use alloc::{collections::{BTreeMap, BTreeSet}, vec::Vec};
use spin::Mutex;
use crate::{DbfsError, DbfsResult};

struct Slot { owner: u64, members: Vec<u64> }
struct Table { next: u64, slots: BTreeMap<u64, Slot> }
static TABLE: Mutex<Table> = Mutex::new(Table { next: 1, slots: BTreeMap::new() });

pub(crate) fn reserve(owner: u64, members: &[u64]) -> DbfsResult<u64> {
    if owner == 0 || members.is_empty() || members.len() > 64 {
        return Err(DbfsError::InvalidArgument);
    }
    let mut inos = Vec::from(members);
    inos.sort();
    inos.dedup();
    // The syscall layer has already deduplicated file descriptors.
    for &ino in &inos {
        if crate::ce::is_frozen(ino) { return Err(DbfsError::FsyncBusy); }
    }
    let mut table = TABLE.lock();
    if table.next == 0 || table.next > i64::MAX as u64 { return Err(DbfsError::Io); }
    let handle = table.next;
    table.next = table.next.checked_add(1).ok_or(DbfsError::Io)?;
    table.slots.insert(handle, Slot { owner, members: inos });
    Ok(handle)
}

pub(crate) fn cancel(owner: u64, handle: u64) -> DbfsResult<()> {
    let mut table = TABLE.lock();
    if !matches!(table.slots.get(&handle), Some(slot) if slot.owner == owner) {
        return Err(DbfsError::InvalidArgument);
    }
    table.slots.remove(&handle);
    Ok(())
}

pub(crate) fn release_owner(owner: u64) {
    TABLE.lock().slots.retain(|_, slot| slot.owner != owner);
}

pub(crate) fn members() -> BTreeSet<u64> {
    TABLE.lock().slots.values().flat_map(|s| s.members.iter().copied()).collect()
}
pub(crate) fn is_empty() -> bool { TABLE.lock().slots.is_empty() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_handles_and_owner_lifecycle() {
        let a = reserve(41, &[100, 101]).unwrap();
        let b = reserve(42, &[101, 102]).unwrap();
        assert_ne!(a, b);
        assert!(matches!(cancel(42, a), Err(DbfsError::InvalidArgument)));
        cancel(41, a).unwrap();
        assert!(members().contains(&101));
        assert!(matches!(cancel(41, a), Err(DbfsError::InvalidArgument)));
        release_owner(42);
        assert!(!members().contains(&101));
        assert!(matches!(cancel(42, b), Err(DbfsError::InvalidArgument)));
    }
}
