#![no_std]
#![no_main]

use Mstd::{
    println,
    process::{exec, exit},
};

/// Minimal init replacement used only by the QEMU syscall harness. It starts
/// the already-built tests binary with the explicit reserve/commit/validate
/// selector and returns its status to the kernel.
#[no_mangle]
fn main() -> isize {
    let path = "/tests/group_e2e\0";
    let arg0 = "group_e2e\0";
    let arg1 = "dbfs_group_syscall_e2e\0";
    let args = [arg0.as_ptr(), arg1.as_ptr(), core::ptr::null()];
    let env = [core::ptr::null()];
    let status = exec(path, &args, &env);
    println!("DBFS_GROUP_E2E runner exec failed status={}", status);
    exit(127)
}
