#![no_std]
#![no_main]
extern crate alloc;
use alloc::{format, vec::Vec};
use Mstd::{fs::{open, close, read, write, seek, OpenFlags}, println,
    syscall::{sys_dbfs_commit, sys_dbfs_status, sys_dbfs_provision_uuid, sys_wp2_stats}};

fn stat(n: usize) -> isize { sys_wp2_stats(n) }
fn fail(label: &str, value: isize) -> isize {
    println!("WP2 E2 FAIL {} value={}", label, value); 1
}
fn open_file(i: usize) -> isize {
    let path = format!("/dbfs/e2_{}\0", i);
    open(&path, OpenFlags::O_CREAT | OpenFlags::O_RDWR)
}
fn verify(fd: usize, len: usize, split: usize, tail: u8) -> bool {
    if seek(fd, 0, 0) != 0 { return false; }
    let mut buf = [0u8; 4096];
    let mut pos = 0;
    while pos < len {
        let n = core::cmp::min(buf.len(), len-pos);
        if read(fd, &mut buf[..n]) != n as isize { return false; }
        for j in 0..n { if buf[j] != if pos+j < split { 0x11 } else { tail } { return false; } }
        pos += n;
    }
    let mut extra = [0u8; 1];
    read(fd, &mut extra) == 0
}
#[no_mangle]
fn main() -> isize {
    let cfgfd = open("/tests/wp2.cfg\0", OpenFlags::O_RDONLY);
    let mut cfg = [0u8; 32];
    if cfgfd < 0 || read(cfgfd as usize, &mut cfg) != 32 { return fail("config", cfgfd); }
    close(cfgfd as usize);
    let k=cfg[0] as usize; let mode=cfg[1] as usize;
    if k == 0 || k > 64 || mode > 2 { return fail("parameters", k as isize); }
    let p=sys_dbfs_provision_uuid(cfg[8..24].as_ptr());
    if p != 0 { return fail("uuid",p); }
    let mut fds: Vec<u32> = Vec::new();
    let old=[0x11u8;4096]; let new=[0xa5u8;4096];
    let base_len=if mode==1 { 31*1024 } else { 4096 };
    for i in 0..=k {
        let fd=open_file(i); if fd<0 { return fail("open",fd); }
        let mut left=base_len;
        while left>0 {
            let n=core::cmp::min(left,old.len());
            if write(fd as usize,&old[..n]) != n as isize { return fail("seed_write",i as isize); }
            left-=n;
        }
        fds.push(fd as u32);
    }
    let non=sys_dbfs_commit(fds[k..].as_ptr(),1,0);
    let seed=sys_dbfs_commit(fds.as_ptr(),k,0);
    if non<=0 || seed != non+1 { return fail("seed_commit",seed); }
    for &fd in &fds[..k] {
        let off=if mode==1 { base_len } else { 0 };
        if seek(fd as usize,off as isize,0) != off as isize { return fail("seek",fd as isize); }
        if mode==2 {
            for _ in 0..4 {
                if write(fd as usize,&new[..1024]) != 1024 { return fail("multi_write",fd as isize); }
            }
        } else if write(fd as usize,&new) != 4096 { return fail("modify",fd as isize); }
    }
    let before=(stat(0),stat(1),stat(2));
    let bad=[fds[0],u32::MAX];
    let mut checks=0;
    for (label,got,want) in [
        ("flags",sys_dbfs_commit(fds.as_ptr(),k,1),-22),
        ("null",sys_dbfs_commit(core::ptr::null(),1,0),-14),
        ("empty",sys_dbfs_commit(fds.as_ptr(),0,0),-22),
        ("large",sys_dbfs_commit(fds.as_ptr(),65,0),-7),
        ("closed",sys_dbfs_commit(bad.as_ptr(),2,0),-9),
        ("zero_ticket",sys_dbfs_status(0,fds.as_ptr(),k),-22),
        ("large_ticket",sys_dbfs_status(usize::MAX,fds.as_ptr(),k),-22),
        ("absent",sys_dbfs_status((seed+1) as usize,fds.as_ptr(),k),0),
        ("mismatch",sys_dbfs_status(seed as usize,fds[k..].as_ptr(),1),-22),
    ] {
        if got != want { return fail(label,got); }
        checks+=1;
        println!("WP2 E2 NEG k={} mode={} case={} result={}",k,mode,label,got);
    }
    let dir=open("/dbfs\0",OpenFlags::O_RDONLY | OpenFlags::O_DIRECTORY);
    let other=open("/tests/wp2.cfg\0",OpenFlags::O_RDONLY);
    if dir<0 || other<0 { return fail("negative_fixture",dir); }
    for (label,fd) in [("directory",dir),("non_dbfs",other)] {
        let pair=[fds[0],fd as u32];
        let got=sys_dbfs_commit(pair.as_ptr(),2,0);
        if got != -22 { return fail(label,got); }
        checks+=1; println!("WP2 E2 NEG k={} mode={} case={} result={}",k,mode,label,got);
    }
    close(dir as usize); close(other as usize);
    let after=(stat(0),stat(1),stat(2));
    if before != after { return fail("negative_counters",after.2); }
    let mut duplicate: Vec<u32>=Vec::new();
    if k<64 { duplicate.push(fds[0]); }
    duplicate.extend_from_slice(&fds[..k]);
    let ticket=sys_dbfs_commit(duplicate.as_ptr(),duplicate.len(),0);
    if ticket!=seed+1 { return fail("ticket",ticket); }
    let status=sys_dbfs_status(ticket as usize,fds.as_ptr(),k);
    if status!=1 { return fail("status",status); }
    for &fd in &fds[..k] {
        let ok=if mode==1 { verify(fd as usize,base_len+4096,base_len,0xa5) }
            else { verify(fd as usize,4096,0,0xa5) };
        if !ok { return fail("member_readback",fd as isize); }
    }
    if !verify(fds[k] as usize,base_len,base_len,0x11) { return fail("nonmember",0); }
    for &fd in &fds { close(fd as usize); }
    let double=stat(0); let dirty=stat(1);
    if double!=0 || dirty!=0 { return fail("accounting",dirty); }
    println!("WP2 E2 PASS k={} mode={} checks={} ticket={} double={} dirty={}",k,mode,checks,ticket,double,dirty);
    0
}
