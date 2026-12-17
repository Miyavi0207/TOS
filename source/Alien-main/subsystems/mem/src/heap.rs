use buddy_system_allocator::LockedHeap;
use config::FRAME_SIZE;
use log::trace;

use crate::{frame::alloc_frames, free_frames};

pub struct HeapAllocator {
    allocator: ksync::Mutex<LockedHeap<32>>,
}

unsafe impl core::alloc::GlobalAlloc for HeapAllocator {
    unsafe fn alloc(&self, layout: core::alloc::Layout) -> *mut u8 {
        let ptr = if layout.size() >= 5 * 1024 * 1024 {
            let need_page = (layout.size() + FRAME_SIZE - 1) / FRAME_SIZE;
            trace!("alloc big page: {:#x}", layout.size());
            alloc_frames(need_page)
        } else {
            self.allocator.lock().alloc(layout)
        };
        crate::heap_stats::record_alloc(ptr.is_null(), layout.size());
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: core::alloc::Layout) {
        if layout.size() >= 5 * 1024 * 1024 {
            let need_page = (layout.size() + FRAME_SIZE - 1) / FRAME_SIZE;
            trace!("free big page: {:#x}", layout.size());
            free_frames(ptr, need_page);
        } else {
            self.allocator.lock().dealloc(ptr, layout);
        }
        crate::heap_stats::record_free(layout.size());
    }
}

impl HeapAllocator {
    pub const fn new() -> Self {
        Self {
            allocator: ksync::Mutex::new(LockedHeap::<32>::new()),
        }
    }
    pub fn init(&self, heap: &mut [u8]) {
        unsafe {
            self.allocator
                .lock()
                .lock()
                .init(heap.as_mut_ptr() as usize, heap.len())
        }
        println!("Kernel Heap size: {:#x}MB", heap.len() / 1024 / 1024);
    }
}
