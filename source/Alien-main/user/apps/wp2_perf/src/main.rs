#![no_std]
#![no_main]
extern crate alloc;
use alloc::{format, vec, vec::Vec};
use Mstd::{fs::{open,close,read,write,seek,OpenFlags},println,time::{TimeVal,sleep},
    syscall::{sys_dbfs_commit,sys_dbfs_provision_uuid,sys_wp2_stats,sys_wp2_mode,sys_wp2_fsync,sys_dbfs_reserve,sys_dbfs_cancel,sys_wp2_no_ticket}};
fn now()->usize { let t=TimeVal::now(); t.tv_sec*1_000_000+t.tv_usec }
fn bad(s:&str,n:isize)->isize { println!("WP2 PERF FAIL {} {}",s,n); 1 }
fn counters()->[isize;4] { [sys_wp2_stats(5),sys_wp2_stats(6),sys_wp2_stats(7),sys_wp2_stats(8)] }
#[no_mangle]
fn main()->isize {
    let fd=open("/tests/wp2.cfg\0",OpenFlags::O_RDONLY);
    let mut cfg=[0u8;32];
    if fd<0 || read(fd as usize,&mut cfg)!=32 {return bad("config",fd);}
    close(fd as usize);
    let k=cfg[0] as usize; let mode=cfg[1] as usize;
    let p=u32::from_be_bytes(cfg[2..6].try_into().unwrap()) as usize;
    let interval=u16::from_be_bytes(cfg[6..8].try_into().unwrap()) as usize;
    let seconds=u16::from_be_bytes(cfg[24..26].try_into().unwrap()) as usize;
    let calibration=cfg[26]==1; let reserve_cycle=cfg[27]==1;
    if sys_wp2_no_ticket((cfg[28]==1) as usize)!=0 {return bad("ticket_mode",0);}
    if k==0 || k>64 || mode>2 || p==0 || p>131072 || seconds==0 {return bad("parameters",0);}
    if sys_dbfs_provision_uuid(cfg[8..24].as_ptr())!=0 || sys_wp2_mode(if mode==0 {0} else {1})!=0 {return bad("mode",0);}
    let old=vec![0x11u8;p]; let a=vec![0x55u8;p]; let b=vec![0xaau8;p];
    let mut fds:Vec<u32>=Vec::new();
    for i in 0..k {
        let path=format!("/dbfs/perf_{}\0",i);
        let f=open(&path,OpenFlags::O_CREAT|OpenFlags::O_RDWR);
        if f<0 || write(f as usize,&old)!=p as isize || sys_wp2_fsync(f as usize)!=0 {return bad("setup",f);}
        fds.push(f as u32);
    }
    let before=counters(); let mut completed_counts=before;
    let start=now(); let deadline=start+seconds*1_000_000;
    let mut lat:Vec<(usize,usize)>=Vec::new();
    let mut calls=0usize; let mut tail=0usize; let mut batches=0usize;
    let mut last=0x11u8;
    while if calibration { batches<3 } else { now()<deadline } {
        let data=if batches%2==0 {&a} else {&b};
        for &f in &fds {
            if seek(f as usize,0,0)!=0 || write(f as usize,data)!=p as isize {return bad("write",f as isize);}
        }
        let cs=now();
        if reserve_cycle {
            let h=sys_dbfs_reserve(fds.as_ptr(),k,0);
            if h<=0 {return bad("reserve",h);}
            let r=sys_dbfs_cancel(h as usize);
            if r!=0 {return bad("cancel",r);}
        }
        if mode==2 {
            let ticket=sys_dbfs_commit(fds.as_ptr(),k,0); calls+=1;
            if ticket<=0 {return bad("group",ticket);}
        } else {
            for &f in &fds {
                let r=sys_wp2_fsync(f as usize); calls+=1;
                if r!=0 {return bad("fsync",r);}
            }
        }
        let end=now(); last=if batches%2==0 {0x55} else {0xaa}; batches+=1;
        if end<=deadline || calibration { lat.push((end-cs,end-start)); completed_counts=counters(); } else { tail+=1; }
        if interval>0 && now()<deadline {sleep(interval);}
    }
    let end=now(); let after=completed_counts;
    let mut buf=vec![0u8;p];
    for &f in &fds {
        if seek(f as usize,0,0)!=0 || read(f as usize,&mut buf)!=p as isize || buf.iter().any(|&v|v!=last) {
            return bad("verify",f as isize);
        }
        close(f as usize);
    }
    for (i,(us,at)) in lat.iter().enumerate() {println!("WP2 BATCH i={} commit_us={} finish_us={}",i,us,at);}
    println!("WP2 PERF PASS k={} mode={} p={} interval_ms={} window_s={} success={} calls={} tail={} elapsed_us={} writes={} bytes={} flush={} tx_attempts={}",
        k,mode,p,interval,seconds,lat.len(),calls,tail,end-start,
        after[0]-before[0],after[1]-before[1],after[2]-before[2],after[3]-before[3]);
    0
}
