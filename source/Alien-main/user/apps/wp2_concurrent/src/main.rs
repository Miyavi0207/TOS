#![no_std]
#![no_main]
extern crate alloc;
use alloc::{format,vec,vec::Vec};
use Mstd::{fs::{open,close,read,write,seek,OpenFlags},println,process::{fork,waitpid},
    time::{TimeVal,sleep},syscall::{sys_dbfs_commit,sys_dbfs_provision_uuid,sys_wp2_mode,sys_wp2_fsync,sys_write}};
fn now()->usize {let t=TimeVal::now(); t.tv_sec*1_000_000+t.tv_usec}
fn fail(s:&str,n:isize)->isize {println!("WP2 CONCURRENT FAIL {} {}",s,n);1}
fn path(s:&str,i:usize)->alloc::string::String {format!("/dbfs/wpc_{}_{}\0",s,i)}
fn ready(i:usize)->bool {
 let f=open(&path("ready",i),OpenFlags::O_CREAT|OpenFlags::O_RDWR);
 if f<0 {return false;} close(f as usize); true
}
fn await_start()->Option<usize> {
 for _ in 0..15000 {
  let f=open("/dbfs/wpc_start\0",OpenFlags::O_RDONLY);
  if f>=0 {
   let mut b=[0u8;8]; let n=read(f as usize,&mut b);close(f as usize);
   if n==8 {return Some(u64::from_be_bytes(b) as usize);}
  }
  sleep(20);
 }
 None
}
fn worker(id:usize,k:usize,mode:usize,seconds:usize,bg:bool)->isize {
 let mut fds:Vec<u32>=Vec::new();
 let old=vec![0x11u8;4096]; let a=vec![0x55u8;4096]; let b=vec![0xaau8;4096];
 for j in 0..if bg {1} else {k} {
  let name=path("data",id*64+j);
  let f=open(&name,OpenFlags::O_CREAT|OpenFlags::O_RDWR);
  if f<0 || write(f as usize,&old)!=4096 || sys_wp2_fsync(f as usize)!=0 {return fail("setup",id as isize);}
  fds.push(f as u32);
 }
 if !ready(id) {return fail("ready",id as isize);}
 let start=match await_start(){Some(t)=>t,None=>return fail("start",id as isize)};
 while now()<start {sleep(1);}
 let end=start+seconds*1_000_000;
 let mut lat:Vec<usize>=Vec::new(); let mut rejected=0usize; let mut seq=0usize;
 let mut last=0x11u8;
 while now()<end {
  let data=if seq%2==0 {&a} else {&b};
  for &f in &fds {
   if seek(f as usize,0,0)!=0 {return fail("seek",id as isize);}
   let mut pos=0;
   while pos<data.len() {
    let r=write(f as usize,&data[pos..]);
    if r>0 {pos+=r as usize;continue;}
    if r != -16 && r != -11 {return fail("write",r);}
    if now()>end+60_000_000 {return fail("write_timeout",r);}
    sleep(1);
   }
  }
  let t=now();
  if mode==2 && !bg {
   loop {
    let r=sys_dbfs_commit(fds.as_ptr(),fds.len(),0);
    if r>0 {break;}
    if r != -16 && r != -11 {return fail("group",r);}
    rejected+=1;
    if now()>end+60_000_000 {return fail("group_timeout",r);}
    sleep(1);
   }
  } else {
   for &f in &fds {
    loop {
     let r=sys_wp2_fsync(f as usize);
     if r==0 {break;}
     if r != -16 && r != -11 {return fail("fsync",r);}
     rejected+=1;
     if now()>end+60_000_000 {return fail("fsync_timeout",r);}
     sleep(1);
    }
   }
  }
  let done=now(); last=if seq%2==0 {0x55} else {0xaa}; seq+=1;
  if done<=end {lat.push(done-t);}
  if bg && now()<end {sleep(50);}
 }
 let mut buf=vec![0u8;4096];
 for &f in &fds {
  if seek(f as usize,0,0)!=0 || read(f as usize,&mut buf)!=4096 || buf.iter().any(|&x|x!=last) {return fail("verify",id as isize);}
  close(f as usize);
 }
 // Each process stores its own results after the timed window. Only the
 // parent prints to the serial console, avoiding interleaved format writes.
 let f=open(&path("result",id),OpenFlags::O_RDWR);
 if f<0 {return fail("result_open",id as isize);}
 let header=[bg as usize,lat.len(),rejected,seq];
 let hb=unsafe {core::slice::from_raw_parts(header.as_ptr() as *const u8,core::mem::size_of_val(&header))};
 let lb=unsafe {core::slice::from_raw_parts(lat.as_ptr() as *const u8,lat.len()*core::mem::size_of::<usize>())};
 for bytes in [hb,lb] {
  let mut pos=0;
  while pos<bytes.len() {
   let r=write(f as usize,&bytes[pos..]);
   if r>0 {pos+=r as usize;continue;}
   if r != -16 && r != -11 {return fail("result_write",r);}
   if now()>end+120_000_000 {return fail("result_timeout",r);}
   sleep(1);
  }
 }
 close(f as usize);
 0
}
#[no_mangle]
fn main()->isize {
 let fd=open("/tests/wp2.cfg\0",OpenFlags::O_RDONLY); let mut cfg=[0u8;32];
 if fd<0 || read(fd as usize,&mut cfg)!=32 {return fail("config",fd);} close(fd as usize);
 let k=cfg[0] as usize; let mode=cfg[1] as usize; let c=cfg[2] as usize;
 let seconds=u16::from_be_bytes([cfg[24],cfg[25]]) as usize;
 if k==0 || k>8 || c==0 || c>8 || mode<1 || mode>2 || seconds==0 {return fail("params",0);}
 if sys_dbfs_provision_uuid(cfg[8..24].as_ptr())!=0 || sys_wp2_mode(1)!=0 {return fail("mode",0);}
 for id in 0..=c {
  let f=open(&path("result",id),OpenFlags::O_CREAT|OpenFlags::O_RDWR);
  if f<0 {return fail("result_prepare",f);} close(f as usize);
 }
 let mut pids:Vec<usize>=Vec::new();
 for id in 0..=c {
  let pid=fork();
  if pid<0 {return fail("fork",pid);}
  if pid==0 {return worker(id,k,mode,seconds,id==c);}
  pids.push(pid as usize);
 }
 for id in 0..=c {
  let mut found=false;
  for _ in 0..15000 {
   let f=open(&path("ready",id),OpenFlags::O_RDONLY);
   if f>=0 {close(f as usize);found=true;break;}
   sleep(20);
  }
  if !found {return fail("ready_timeout",id as isize);}
 }
 let f=open("/dbfs/wpc_start\0",OpenFlags::O_CREAT|OpenFlags::O_RDWR);
 let start=(now()+2_000_000) as u64;
 if f<0 || write(f as usize,&start.to_be_bytes())!=8 {return fail("publish",f);}
 close(f as usize);
 for pid in pids {
  let mut code=0; let r=waitpid(pid,&mut code);
  if r<0 || code!=0 {return fail("child",code as isize);}
 }
 for id in 0..=c {
  let f=open(&path("result",id),OpenFlags::O_RDONLY);
  let mut header=[0usize;4];
  let hb=unsafe {core::slice::from_raw_parts_mut(header.as_mut_ptr() as *mut u8,core::mem::size_of_val(&header))};
  if f<0 || read(f as usize,hb)!=hb.len() as isize {return fail("result_header",id as isize);}
  let mut lat=vec![0usize;header[1]];
  let lb=unsafe {core::slice::from_raw_parts_mut(lat.as_mut_ptr() as *mut u8,lat.len()*core::mem::size_of::<usize>())};
  if read(f as usize,lb)!=lb.len() as isize {return fail("result_read",id as isize);}
  close(f as usize);
  for (i,v) in lat.iter().enumerate() {
   let line=format!("WP2 CWLAT id={} i={} us={}\n",id,i,v);
   sys_write(1,line.as_ptr(),line.len());
  }
  println!("WP2 CWORK id={} bg={} success={} rejected={} total={}",id,header[0],header[1],header[2],header[3]);
 }
 println!("WP2 CONCURRENT PASS k={} c={} mode={} window_s={}",k,c,mode,seconds);
 0
}