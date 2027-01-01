#![no_std]
#![no_main]
extern crate alloc;
use alloc::{format,vec::Vec};
use Mstd::{fs::{open,close,read,write,OpenFlags},println,
 syscall::{sys_dbfs_commit,sys_dbfs_status,sys_dbfs_reserve,sys_dbfs_cancel,
          sys_dbfs_provision_uuid,sys_wp2_stats}};
fn fail(s:&str,n:isize)->isize {println!("WP2 PRESSURE FAIL {} {}",s,n);1}
fn stop()->! {loop {core::hint::spin_loop();}}
fn put(fd:usize,b:&[u8])->bool {
 let mut p=0;
 while p<b.len() {let n=write(fd,&b[p..]); if n<=0 {return false;} p+=n as usize;} true
}
#[no_mangle]
fn main()->isize {
 let cf=open("/tests/wp2.cfg\0",OpenFlags::O_RDONLY);let mut cfg=[0u8;32];
 if cf<0 || read(cf as usize,&mut cfg)!=32 {return fail("config",cf);} close(cf as usize);
 let mode=cfg[0]; let ticket=u64::from_be_bytes(cfg[24..32].try_into().unwrap()) as usize;
 if sys_dbfs_provision_uuid(cfg[8..24].as_ptr())!=0 {return fail("uuid",0);}
 let mut fds:Vec<u32>=Vec::new();
 for i in 0..4 {
  let path=format!("/dbfs/wp2_fault_{}\0",i);let f=open(&path,OpenFlags::O_RDWR);
  if f<0 {return fail("open",f);} fds.push(f as u32);
 }
 if mode==3 {
  let mut classes=[b'?';4];let mut buf=[0u8;4096];
  for (i,&f) in fds.iter().enumerate() {
   if read(f as usize,&mut buf)!=4096 {return fail("read",i as isize);}
   classes[i]=if buf.iter().all(|&x|x==0x11) {b'O'} else if buf.iter().all(|&x|x==0xa5) {b'N'} else {b'X'};
  }
  let status=sys_dbfs_status(ticket,fds.as_ptr(),4);
  println!("WP2 PRESSURE VERIFY {}{}{}{} status={}",classes[0] as char,classes[1] as char,classes[2] as char,classes[3] as char,status);
  return if classes.contains(&b'X') || status<0 {1} else {0};
 }
 let out=open("/dbfs/wp2_pressure_out\0",OpenFlags::O_CREAT|OpenFlags::O_RDWR);
 if out<0 {return fail("outsider",out);}
 let h=if mode==1 || mode==2 {sys_dbfs_reserve(fds.as_ptr(),4,0)} else {0};
 if h<0 || ((mode==1 || mode==2) && h==0) {return fail("reserve",h);}
 let data=[0xa5u8;4096];
 for &f in &fds {if !put(f as usize,&data) {return fail("modify",f as isize);}}
 let before=sys_wp2_stats(3);let block=[0x77u8;4096];let mut bytes=0usize;
 let mut pressure_result=0isize;
 while sys_wp2_stats(3)==before && bytes<10*1024*1024 {
  let r=write(out as usize,&block);
  if r>0 {bytes+=r as usize;continue;}
  pressure_result=r;
  if sys_wp2_stats(3)>before {break;}
  return fail("pressure_write",r);
 }
 let after=sys_wp2_stats(3);
 if after<=before {return fail("pressure_not_hit",bytes as isize);}
 if mode==2 {
  let t=sys_dbfs_commit(fds.as_ptr(),4,0);
  if t!=ticket as isize {return fail("commit",t);}
 }
 println!("WP2 PRESSURE STOP mode={} before={} after={} bytes={} handle={} write_result={}",mode,before,after,bytes,h,pressure_result);
 stop()
}