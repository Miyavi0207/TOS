#![no_std]
#![no_main]
extern crate alloc;
use alloc::{format,vec,vec::Vec};
use Mstd::{fs::{open,close,read,write,seek,OpenFlags},println,
 syscall::{sys_dbfs_commit,sys_dbfs_provision_uuid,sys_wp2_stats,sys_wp2_fsync}};

fn fail(s:&str)->isize { println!("WP2 BUDGET FAIL {}",s); 1 }
#[no_mangle]
fn main()->isize {
 let cf=open("/tests/wp2.cfg\0",OpenFlags::O_RDONLY); let mut cfg=[0u8;32];
 if cf<0 || read(cf as usize,&mut cfg)!=32 {return fail("config");}
 close(cf as usize);
 let k=cfg[0] as usize; let mode=cfg[1]; let p=u32::from_be_bytes(cfg[2..6].try_into().unwrap()) as usize;
 if k==0 || k>64 || p==0 || p>655360 || mode>1 {return fail("parameters");}
 if sys_dbfs_provision_uuid(cfg[8..24].as_ptr())!=0 {return fail("uuid");}
 let old=vec![0x11u8;4096]; let data=vec![0xa5u8;p]; let mut fds:Vec<usize>=Vec::new();
 for i in 0..k {
  let f=open(&format!("/dbfs/budget_{}\0",i),OpenFlags::O_CREAT|OpenFlags::O_RDWR);
  if f<0 || write(f as usize,&old)!=4096 || sys_wp2_fsync(f as usize)!=0 {return fail("setup");}
  fds.push(f as usize);
 }
 let before=sys_wp2_stats(3);let mut lengths:Vec<usize>=Vec::new();let mut rejects=0usize;
 for &f in &fds {
  if seek(f,0,0)!=0 {return fail("seek");}
  let mut n=0;
  while n<p {
   let w=write(f,&data[n..]);
   if w<=0 {rejects+=1;break;}
   n+=w as usize;
  }
  lengths.push(n);
 }
 let mut group=0isize;
 if mode==1 {
  let members:Vec<u32>=fds.iter().map(|&f|f as u32).collect();
  group=sys_dbfs_commit(members.as_ptr(),k,0);
  if group<=0 { for &f in &fds {if sys_wp2_fsync(f)!=0 {return fail("fallback");}} }
 } else {
  for &f in &fds {if sys_wp2_fsync(f)!=0 {return fail("fsync");}}
 }
 let mut buf=vec![0u8;p];
 for (&f,&n) in fds.iter().zip(lengths.iter()) {
  if seek(f,0,0)!=0 {return fail("verify_seek");}
  let mut pos=0;
  while pos<n {
   let r=read(f,&mut buf[pos..n]);
   if r<=0 {return fail("verify_read");} pos+=r as usize;
  }
  if buf[..n].iter().any(|&v|v!=0xa5) {return fail("verify_data");}
  close(f);
 }
 let bytes:usize=lengths.iter().sum();
 println!("WP2 BUDGET PASS k={} p={} mode={} bytes={} rejects={} group={} pressure={} peak={}",
  k,p,mode,bytes,rejects,group,sys_wp2_stats(3)-before,sys_wp2_stats(4));
 0
}
