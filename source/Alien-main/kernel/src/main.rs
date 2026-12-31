#![feature(atomic_from_mut)]
#![no_std]
#![no_main]

#[macro_use]
extern crate log;
#[macro_use]
extern crate syscall_table;
#[macro_use]
extern crate platform;
extern crate alloc;
extern crate unwinder;
use alloc::boxed::Box;

pub use syscall_table::*;
mod fs;
mod gui;
mod ipc;
mod mm;
mod net;
mod system;
mod task;
mod time;
mod trap;

use core::{
    hint::spin_loop,
    sync::atomic::{AtomicUsize, Ordering},
};

use platform::platform_machine_info;

use crate::task::DriverTaskImpl;

/// 多核启动标志
static BOOT_STATE: AtomicUsize = AtomicUsize::new(0);

#[no_mangle]
fn main(hart_id: usize) {
    if BOOT_STATE
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        println!("Boot hart {}", hart_id);
        let machine_info = platform_machine_info();
        println!("{:#?}", machine_info);
        mem::init_memory_system(machine_info.memory.end, true);
        interrupt::init_plic(machine_info.plic.start);
        shim::register_task_func(Box::new(DriverTaskImpl));
        devices::init_device();
        vfs::init_filesystem().expect("init filesystem failed");
        trap::init_trap_subsystem();
        arch::allow_access_user_memory();
        task::init_task();
        // register all syscall
        syscall_table::init_init_array!();
        BOOT_STATE.store(2, Ordering::Release);
    } else {
        while BOOT_STATE.load(Ordering::Acquire) != 2 {
            spin_loop();
        }
        mem::init_memory_system(0, false);
        arch::allow_access_user_memory();
        trap::init_trap_subsystem();
        println!("hart {} start", arch::hart_id());
    }
    time::set_next_trigger();
    println!("Begin run task...");
    task::schedule::run_task();
}
