#![no_std]
#![no_main]

use Mstd::{
    fs::{close, fstat, open, write, OpenFlags, Stat},
    println,
    syscall::{sys_dbfs_commit, sys_dbfs_reserve, sys_dbfs_validate},
};

/// Minimal init replacement used only by the QEMU syscall harness. It invokes
/// the production 2010/2011/2013 ABI directly from U-mode.
#[no_mangle]
fn main() -> isize {
    let fd_a = open("/dbfs/wp2_e2e_a\0", OpenFlags::O_CREAT | OpenFlags::O_RDWR);
    let fd_b = open("/dbfs/wp2_e2e_b\0", OpenFlags::O_CREAT | OpenFlags::O_RDWR);
    if fd_a < 0 || fd_b < 0 {
        println!("DBFS_GROUP_SYSCALL_E2E FAIL open fd_a={} fd_b={}", fd_a, fd_b);
        return 1;
    }
    let data_a = b"wp2-e2e-a";
    let data_b = b"wp2-e2e-b";
    let write_a = write(fd_a as usize, data_a);
    let write_b = write(fd_b as usize, data_b);
    let mut stat_a = Stat::default();
    let mut stat_b = Stat::default();
    let stat_rc_a = fstat(fd_a as usize, &mut stat_a);
    let stat_rc_b = fstat(fd_b as usize, &mut stat_b);
    close(fd_a as usize);
    close(fd_b as usize);
    if write_a < 0 || write_b < 0 || stat_rc_a < 0 || stat_rc_b < 0 {
        println!(
            "DBFS_GROUP_SYSCALL_E2E FAIL write_a={} write_b={} fstat_a={} fstat_b={}",
            write_a, write_b, stat_rc_a, stat_rc_b
        );
        return 1;
    }
    let inos = [stat_a.st_ino, stat_b.st_ino];
    let ticket = 0x4450_5346_5353_4d03u64;
    let reserved = sys_dbfs_reserve(ticket, inos.as_ptr(), inos.len());
    let committed = if reserved == 0 {
        sys_dbfs_commit(ticket, inos.as_ptr(), inos.len())
    } else {
        reserved
    };
    let valid = if reserved == 0 {
        sys_dbfs_validate(ticket, inos.as_ptr(), inos.len())
    } else {
        reserved
    };
    if reserved == 0 && committed == 0 && valid == 1 {
        println!(
            "DBFS_GROUP_SYSCALL_E2E PASS reserve={} commit={} validate={}",
            reserved, committed, valid
        );
        return 0;
    }
    println!(
        "DBFS_GROUP_SYSCALL_E2E FAIL reserve={} commit={} validate={}",
        reserved, committed, valid
    );
    1
}
