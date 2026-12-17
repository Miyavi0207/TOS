#![no_main]
#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use Mstd::{
    fs::{close, open, read, unlinkat, write, OpenFlags},
    println,
};

const AT_FDCWD: isize = -100;
const EISDIR: isize = 21;

fn run_path(base: &str) -> bool {
    let mut file = String::from(base);
    file.push_str("/m32c-errno-pc");
    file.push('\0');

    // P-C1: normal sys_openat(O_TRUNC) succeeds and really empties the file.
    let fd = open(
        file.as_str(),
        OpenFlags::O_CREAT | OpenFlags::O_RDWR | OpenFlags::O_TRUNC,
    );
    if fd < 0 {
        println!("[m32c-pc] path={} case=setup result=FAIL ret={}", base, fd);
        return false;
    }
    let wrote = write(fd as usize, b"before-truncate");
    let closed = close(fd as usize);
    let trunc_fd = open(file.as_str(), OpenFlags::O_RDWR | OpenFlags::O_TRUNC);
    let mut buf = [0u8; 32];
    let read_len = if trunc_fd >= 0 {
        let n = read(trunc_fd as usize, &mut buf);
        let _ = close(trunc_fd as usize);
        n
    } else {
        trunc_fd
    };
    let success_ok = wrote == 15 && closed == 0 && trunc_fd >= 0 && read_len == 0;
    println!(
        "[m32c-pc] path={} case=O_TRUNC_success write={} close={} open={} read_after={} result={}",
        base,
        wrote,
        closed,
        trunc_fd,
        read_len,
        if success_ok { "PASS" } else { "FAIL" }
    );

    // P-C2: the same production syscall path must return -EISDIR for a directory.
    let mut dir = String::from(base);
    dir.push('\0');
    let dir_ret = open(dir.as_str(), OpenFlags::O_RDWR | OpenFlags::O_TRUNC);
    let dir_ok = dir_ret == -EISDIR;
    println!(
        "[m32c-pc] path={} case=O_TRUNC_directory ret={} expect={} result={}",
        base,
        dir_ret,
        -EISDIR,
        if dir_ok { "PASS" } else { "FAIL" }
    );

    let _ = unlinkat(AT_FDCWD, file.as_str(), 0);
    success_ok && dir_ok
}

#[no_mangle]
fn main(_argc: usize, _argv: Vec<String>) -> isize {
    let dbfs_ok = run_path("/dbfs");
    let tests_ok = run_path("/tests");
    let all = dbfs_ok && tests_ok;
    println!(
        "[m32c-pc] SUMMARY dbfs={} tests={} result={}",
        if dbfs_ok { "PASS" } else { "FAIL" },
        if tests_ok { "PASS" } else { "FAIL" },
        if all { "PASS" } else { "FAIL" }
    );
    if all { 0 } else { -1 }
}
