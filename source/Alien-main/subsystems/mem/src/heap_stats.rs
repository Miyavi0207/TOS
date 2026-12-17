//! Process-wide global-allocator accounting for controlled experiments.
//!
//! Values count requested layout bytes routed through Alien's global allocator.
//! Explicit frame/page allocations that bypass `GlobalAlloc` are not included.

use core::sync::atomic::{AtomicUsize, Ordering};

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static BASELINE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);
static ALLOC_CALLS: AtomicUsize = AtomicUsize::new(0);
static FREE_CALLS: AtomicUsize = AtomicUsize::new(0);
static FAILED_ALLOCS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug)]
pub struct HeapStats {
    pub live_bytes: usize,
    pub baseline_bytes: usize,
    pub peak_bytes: usize,
    pub alloc_calls: usize,
    pub free_calls: usize,
    pub failed_allocs: usize,
}

#[inline]
pub fn record_alloc(ptr_is_null: bool, requested_bytes: usize) {
    if ptr_is_null {
        FAILED_ALLOCS.fetch_add(1, Ordering::Relaxed);
        return;
    }

    let live = LIVE_BYTES.fetch_add(requested_bytes, Ordering::Relaxed)
        .saturating_add(requested_bytes);
    ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
    let mut peak = PEAK_BYTES.load(Ordering::Relaxed);
    while live > peak {
        match PEAK_BYTES.compare_exchange_weak(peak, live, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(observed) => peak = observed,
        }
    }
}

#[inline]
pub fn record_free(requested_bytes: usize) {
    LIVE_BYTES.fetch_sub(requested_bytes, Ordering::Relaxed);
    FREE_CALLS.fetch_add(1, Ordering::Relaxed);
}

pub fn snapshot() -> HeapStats {
    HeapStats {
        live_bytes: LIVE_BYTES.load(Ordering::Relaxed),
        baseline_bytes: BASELINE_BYTES.load(Ordering::Relaxed),
        peak_bytes: PEAK_BYTES.load(Ordering::Relaxed),
        alloc_calls: ALLOC_CALLS.load(Ordering::Relaxed),
        free_calls: FREE_CALLS.load(Ordering::Relaxed),
        failed_allocs: FAILED_ALLOCS.load(Ordering::Relaxed),
    }
}

/// Start a measurement window. The peak baseline is current outstanding bytes.
/// Existing allocations remain included in `live_bytes` and are not discarded.
pub fn reset_peak_window() {
    let live = LIVE_BYTES.load(Ordering::Relaxed);
    BASELINE_BYTES.store(live, Ordering::Relaxed);
    PEAK_BYTES.store(live, Ordering::Relaxed);
    ALLOC_CALLS.store(0, Ordering::Relaxed);
    FREE_CALLS.store(0, Ordering::Relaxed);
    FAILED_ALLOCS.store(0, Ordering::Relaxed);
}
