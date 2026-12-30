//! Global write admission. Admission never waits while holding a filesystem lock.
//! A closing caller drains admitted writers with a bounded wait and can retry.
use core::sync::atomic::{AtomicUsize, Ordering};

use crate::{DbfsError, DbfsResult};

const CLOSED: usize = 1 << (usize::BITS - 1);
const UNKNOWN: usize = 1 << (usize::BITS - 2);
const COUNT: usize = UNKNOWN - 1;
const DRAIN_LIMIT: usize = 100_000;
static STATE: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct Writer;

pub(crate) fn enter() -> DbfsResult<Writer> {
    let mut state = STATE.load(Ordering::Acquire);
    loop {
        if state & UNKNOWN != 0 { return Err(DbfsError::CommitOutcomeUnknown); }
        if state & CLOSED != 0 || state & COUNT == COUNT { return Err(DbfsError::FsyncBusy); }
        match STATE.compare_exchange_weak(state, state + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Ok(Writer),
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

pub(crate) struct Closure { unknown: bool }

impl Closure {
    pub(crate) fn mark_unknown(&mut self) { self.unknown = true; }
}

pub(crate) fn close() -> DbfsResult<Closure> {
    let mut state = STATE.load(Ordering::Acquire);
    loop {
        if state & UNKNOWN != 0 { return Err(DbfsError::CommitOutcomeUnknown); }
        if state & CLOSED != 0 { return Err(DbfsError::FsyncBusy); }
        match STATE.compare_exchange_weak(state, state | CLOSED, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(next) => state = next,
        }
    }
    let closure = Closure { unknown: false };
    for _ in 0..DRAIN_LIMIT {
        if STATE.load(Ordering::Acquire) & COUNT == 0 { return Ok(closure); }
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

/// Called only after the recovery path has installed a verified database handle.
pub(crate) fn recovered() { STATE.fetch_and(!UNKNOWN, Ordering::Release); }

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
        closure.mark_unknown();
        drop(closure);
        assert!(matches!(enter(), Err(DbfsError::CommitOutcomeUnknown)));
        recovered();
        let writer = enter().expect("recovery clears unknown state");
        drop(writer);
    }
}
