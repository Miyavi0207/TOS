#![no_std]
#![no_main]
use Mstd::{
    fs::{close, open, write, OpenFlags},
    println,
    process::{exit, fork, waitpid},
    syscall::{sys_dbfs_cancel, sys_dbfs_commit, sys_dbfs_status, sys_dbfs_reserve,
              sys_dbfs_provision_uuid},
};

// Test images only. A production deployment must provision a fresh random UUID
// per formatted filesystem from its trusted boot environment.
const TEST_UUID: [u8; 16] = [0x8c,0x51,0x77,0x12,0x31,0xa4,0x45,0x65,0x9a,0x11,0x23,0x44,0x55,0x66,0x77,0x88];

#[no_mangle]
fn main() -> isize {
    let provision = sys_dbfs_provision_uuid(TEST_UUID.as_ptr());
    if provision != 0 { println!("DBFS_V2 FAIL provision={}", provision); return 1; }
    let a = open("/dbfs/wp2_v2_a\0", OpenFlags::O_CREAT | OpenFlags::O_RDWR);
    let b = open("/dbfs/wp2_v2_b\0", OpenFlags::O_CREAT | OpenFlags::O_RDWR);
    if a < 0 || b < 0 { println!("DBFS_V2 FAIL open"); return 1; }
    if write(a as usize, b"alpha") != 5 || write(b as usize, b"bravo") != 5 {
        println!("DBFS_V2 FAIL write"); return 1;
    }
    let fds = [a as u32, a as u32, b as u32];
    let bad_flags = sys_dbfs_commit(fds.as_ptr(), 3, 1);
    let null = sys_dbfs_commit(core::ptr::null(), 1, 0);
    let empty = sys_dbfs_commit(fds.as_ptr(), 0, 0);
    let large = sys_dbfs_commit(fds.as_ptr(), 65, 0);
    let bad_fd = [a as u32, u32::MAX];
    let invalid = sys_dbfs_commit(bad_fd.as_ptr(), 2, 0);
    if bad_flags != -22 || null != -14 || empty != -22 || large != -7 || invalid != -9 {
        println!("DBFS_V2 FAIL errno flags={} null={} empty={} large={} fd={}",
                 bad_flags, null, empty, large, invalid);
        return 1;
    }
    let first = sys_dbfs_reserve(fds.as_ptr(), 3, 0);
    let second = sys_dbfs_reserve(fds.as_ptr(), 3, 0);
    if first <= 0 || second <= 0 || first == second { println!("DBFS_V2 FAIL reserve"); return 1; }
    let child = fork();
    if child == 0 {
        let denied = sys_dbfs_cancel(first as usize);
        exit(if denied == -22 { 0 } else { 1 });
    }
    let mut status = -1;
    if child < 0 || waitpid(child as usize, &mut status) != child || status != 0 {
        println!("DBFS_V2 FAIL owner"); return 1;
    }
    let ticket = sys_dbfs_commit(fds.as_ptr(), 3, 0);
    if ticket <= 0 { println!("DBFS_V2 FAIL commit={}", ticket); return 1; }
    let valid = sys_dbfs_status(ticket as usize, fds.as_ptr(), 3);
    let wrong = sys_dbfs_status(ticket as usize, bad_fd.as_ptr(), 2);
    let cancel_a = sys_dbfs_cancel(first as usize);
    let cancel_b = sys_dbfs_cancel(second as usize);
    let twice = sys_dbfs_cancel(first as usize);
    close(a as usize); close(b as usize);
    if valid != 1 || wrong != -9 || cancel_a != 0 || cancel_b != 0 || twice != -22 {
        println!("DBFS_V2 FAIL status={} wrong={} cancel={}/{} twice={}", valid, wrong, cancel_a, cancel_b, twice);
        return 1;
    }
    println!("DBFS_GROUP_SYSCALL_E2E PASS v2 ticket={} status={} overlap=1 owner=1", ticket, valid);
    0
}
