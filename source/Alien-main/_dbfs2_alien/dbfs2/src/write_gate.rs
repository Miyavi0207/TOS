//! Global write admission. Admission never waits while holding a filesystem lock.
//! A closing caller drains admitted writers with a bounded wait and can retry.
use core::sync::atomic::{AtomicUsize, Ordering};
use alloc::vec::Vec;
use spin::Mutex;

use crate::{DbfsError, DbfsResult};

const CLOSED: usize = 1 << (usize::BITS - 1);
const UNKNOWN: usize = 1 << (usize::BITS - 2);
const COUNT: usize = UNKNOWN - 1;
const DRAIN_LIMIT: usize = 100_000;
static STATE: AtomicUsize = AtomicUsize::new(0);
static FREEZE_SEQ: AtomicUsize = AtomicUsize::new(0);
static UNKNOWN_MEMBERS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// An admitted operation. Nested helpers borrow this token and never re-enter.
pub(crate) struct Writer { _private: () }

pub(crate) fn enter() -> DbfsResult<Writer> {
    let mut state = STATE.load(Ordering::Acquire);
    loop {
        if state & UNKNOWN != 0 { return Err(DbfsError::CommitOutcomeUnknown); }
        if state & CLOSED != 0 || state & COUNT == COUNT { return Err(DbfsError::FsyncBusy); }
        match STATE.compare_exchange_weak(state, state + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Ok(Writer { _private: () }),
            Err(next) => state = next,
        }
    }
}

pub(crate) fn enter_str() -> Result<Writer, &'static str> {
    enter().map_err(|_| "write admission closed")
}

impl Drop for Writer {
    fn drop(&mut self) { STATE.fetch_sub(1, Ordering::Release); }
}

pub struct Closure { unknown: bool, freeze: usize }

impl Closure {
    pub(crate) fn mark_unknown(&mut self, members: &[u64]) {
        let mut unknown = UNKNOWN_MEMBERS.lock();
        for &ino in members {
            if !unknown.contains(&ino) { unknown.push(ino); }
        }
        self.unknown = true;
    }

    pub(crate) fn freeze_id(&self) -> usize { self.freeze }
}

pub(crate) fn close() -> DbfsResult<Closure> { close_inner(false) }

/// Acquire before the commit lock during recovery.
pub fn recovery_close() -> DbfsResult<Closure> { close_inner(true) }

fn close_inner(recovery: bool) -> DbfsResult<Closure> {
    let mut state = STATE.load(Ordering::Acquire);
    loop {
        if !recovery && state & UNKNOWN != 0 { return Err(DbfsError::CommitOutcomeUnknown); }
        if state & CLOSED != 0 { return Err(DbfsError::FsyncBusy); }
        match STATE.compare_exchange_weak(state, state | CLOSED, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(next) => state = next,
        }
    }
    for _ in 0..DRAIN_LIMIT {
        if STATE.load(Ordering::Acquire) & COUNT == 0 {
            // The successful zero-count observation is the freeze point F.
            let freeze = FREEZE_SEQ.fetch_add(1, Ordering::AcqRel) + 1;
            return Ok(Closure { unknown: false, freeze });
        }
        core::hint::spin_loop();
    }
    // Drop reopens admission. No filesystem locks are held by this function.
    STATE.fetch_and(!CLOSED, Ordering::Release);
    Err(DbfsError::FsyncBusy)
}

impl Drop for Closure {
    fn drop(&mut self) {
        if self.unknown {
            STATE.fetch_or(UNKNOWN, Ordering::AcqRel);
        }
        STATE.fetch_and(!CLOSED, Ordering::Release);
    }
}

/// Resolve only the verified member.
pub(crate) fn recovered_member(ino: u64) -> bool {
    let mut members = UNKNOWN_MEMBERS.lock();
    members.retain(|member| *member != ino);
    if members.is_empty() {
        STATE.fetch_and(!UNKNOWN, Ordering::Release);
        true
    } else { false }
}

#[cfg(test)]
mod tests {
    use super::*;

    // STATE is intentionally process-global. Serialize unit tests so one
    // test's CLOSED/UNKNOWN transition cannot race another test's admission.
    static TEST_LOCK: spin::Mutex<()> = spin::Mutex::new(());

    #[test]
    fn admission_and_closure_lifecycle() {
        let _serial = TEST_LOCK.lock();
        let writer = enter().expect("open gate accepts writer");
        assert!(STATE.load(Ordering::Acquire) & COUNT != 0);
        drop(writer);
        assert_eq!(STATE.load(Ordering::Acquire) & COUNT, 0);
        let closure = close().expect("gate closes without active writer");
        assert!(matches!(enter(), Err(DbfsError::FsyncBusy)));
        drop(closure);
        assert!(enter().is_ok());
        let writer = enter().expect("second writer is admitted");
        drop(writer);
    }

    #[test]
    fn close_is_bounded_and_unknown_blocks_until_recovery() {
        let _serial = TEST_LOCK.lock();
        let writer = enter().expect("writer admitted before drain");
        assert!(matches!(close(), Err(DbfsError::FsyncBusy)));
        // A timed-out close must reopen admission and must not strand the
        // active writer count.
        drop(writer);
        assert!(enter().is_ok());
        let writer = enter().expect("writer admitted after timeout");
        drop(writer);

        let mut closure = close().expect("second close");
        closure.mark_unknown(&[42, 43]);
        assert!(closure.freeze_id() > 0);
        drop(closure);
        assert!(matches!(enter(), Err(DbfsError::CommitOutcomeUnknown)));
        let recovery = recovery_close().expect("recovery can close an unknown gate");
        assert!(matches!(enter(), Err(DbfsError::CommitOutcomeUnknown)));
        assert!(!recovered_member(42));
        assert!(matches!(enter(), Err(DbfsError::CommitOutcomeUnknown)));
        assert!(recovered_member(43));
        assert!(matches!(enter(), Err(DbfsError::FsyncBusy)));
        drop(recovery);
        let writer = enter().expect("recovery clears unknown state");
        drop(writer);
    }
    #[test]
    fn concurrent_admission_and_freeze() {
        use std::sync::{Arc, Barrier};
        use std::thread;
        let _serial = TEST_LOCK.lock();
        let start = Arc::new(Barrier::new(5));
        let mut workers = alloc::vec::Vec::new();
        for _ in 0..4 {
            let start = start.clone();
            workers.push(thread::spawn(move || {
                start.wait();
                for _ in 0..3000 {
                    if let Ok(writer) = enter() {
                        // Nested work borrows the existing admission.
                        let nested = &writer;
                        core::hint::black_box(nested);
                        drop(writer);
                    }
                }
            }));
        }
        start.wait();
        let mut freezes = 0;
        for _ in 0..3000 {
            if let Ok(guard) = close() {
                assert_eq!(STATE.load(Ordering::Acquire) & COUNT, 0);
                assert!(matches!(enter(), Err(DbfsError::FsyncBusy)));
                assert!(guard.freeze_id() > 0);
                freezes += 1;
                drop(guard);
            }
        }
        for worker in workers { worker.join().unwrap(); }
        assert!(freezes > 0);
        assert_eq!(STATE.load(Ordering::Acquire), 0);
    }

}

pub(crate) fn unknown_matches(inos: &[u64]) -> bool {
    let members = UNKNOWN_MEMBERS.lock();
    !members.is_empty() && members.len() == inos.len()
        && inos.iter().all(|ino| members.contains(ino))
        && inos.iter().enumerate().all(|(i, ino)| !inos[..i].contains(ino))
}
