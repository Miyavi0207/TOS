#!/usr/bin/env python3
"""Isolated WP2 QEMU fault/errno runner. Never kills processes it did not start."""
import argparse, hashlib, json, os, pathlib, re, shutil, subprocess, time

CASES = [
 ("C4-DATA-KEEP-1SEC",161,162,"OLD","keep",1),
 ("C4-DATA-KEEP-4SEC",163,164,"OLD","keep",4),
 ("C5-TEAR-16",147,148,"OLD","tear",16),
 ("C5-TEAR-64",149,150,"OLD","tear",64),
 ("C5-TEAR-96",151,152,"OLD","tear",96),
 ("C5-TEAR-256",153,154,"NEW","tear",256),
 ("C6-META-KEEP-1SEC",155,156,"NEW","keep",1),
 ("C7-DATA-PRE-FLUSH-STOP",157,158,"OLD","pre",0),
 ("C7-META-PRE-FLUSH-STOP",159,160,"OLD","pre",0),
]
def sha(p):
 h=hashlib.sha256()
 with open(p,"rb") as f:
  for b in iter(lambda:f.read(1024*1024),b""): h.update(b)
 return h.hexdigest()
def dump(p,obj):
 p.write_text(json.dumps(obj,indent=2,ensure_ascii=False)+"\n")
def blank(p,size):
 with open(p,"xb") as f: f.truncate(size*1024*1024)
def selector(p,n):
 blank(p,n)
 subprocess.run(["mkfs.vfat","-I","-F","32",str(p)],check=True,stdout=subprocess.DEVNULL)
def guest(a,folder,sel,db,shadow,marker,label,smp=1):
 log=folder/(label+".log")
 cmd=["qemu-system-riscv64","-M","virt","-bios","default",
      "-drive",f"file={sel},if=none,format=raw,id=x0","-device","virtio-blk-device,drive=x0",
      "-kernel",str(a.kernel),"-nographic","-monitor","none",
      "-drive",f"file={db},if=none,format=raw,id=x1,cache=directsync","-device","virtio-blk-device,drive=x1",
      "-drive",f"file={shadow},if=none,format=raw,id=x2,cache=directsync","-device","virtio-blk-device,drive=x2",
      "-initrd",str(a.initrd),"-append","rdinit=/init","-smp",str(smp),"-m","1024M","-serial","stdio"]
 with open(log,"wb") as out:
  p=subprocess.Popen(cmd,stdout=out,stderr=subprocess.STDOUT)
  end=time.monotonic()+a.timeout
  found=False
  try:
   while time.monotonic()<end:
    try: data=log.read_bytes()
    except OSError as e:
     if e.errno not in (11, 61): raise
     time.sleep(.1); continue
    at=data.find(marker.encode())
    if at >= 0 and b"\n" in data[at:]:
     found=True; break
    if p.poll() is not None: break
    time.sleep(.1)
  finally:
   if p.poll() is None:
    p.kill()
   p.wait()
 text=log.read_text(errors="replace")
 if not found: raise RuntimeError(f"{label}: marker missing; see {log}")
 if re.search(r"panicked at|KERNEL PANIC|VERDICT=FAIL|RESULT=FAIL",text,re.I):
  raise RuntimeError(f"{label}: failure marker; see {log}")
 return text
def run_case(a,name,cr,vr,expected,kind,value,rep):
 d=a.out/f"{name}-r{rep}"; d.mkdir()
 db=d/"dbfs.img"; sh=d/"shadow.img"; sel=d/"crash-selector.img"
 blank(db,16); blank(sh,16); selector(sel,cr)
 crash=guest(a,d,sel,db,sh,"[crash] FAULT_INJECT","crash")
 arm=re.search(r"\[ce-group-n\] ARM[^\n]*old_seed=true",crash)
 fault=re.search(r"\[crash\] FAULT_INJECT[^\n]*",crash)
 if not arm or not fault: raise RuntimeError(f"{name}: missing seed or fault")
 line=fault.group()
 if kind=="pre":
  if "PRE_FLUSH" not in line: raise RuntimeError(f"{name}: expected pre-flush")
 elif kind=="tear":
  if f"tear_bytes={value} " not in line: raise RuntimeError(f"{name}: wrong tear")
 elif f"this_flush_sectors={value} " not in line: raise RuntimeError(f"{name}: wrong keep")
 lba=re.search(r"first_pending_lba=(\d+)",line)
 if kind!="pre" and not lba: raise RuntimeError(f"{name}: missing LBA")
 if name.startswith("C4") and int(lba.group(1))<16: raise RuntimeError(f"{name}: unexpected data LBA")
 dump(d/"before-restore.json",{"dbfs_sha256":sha(db),"shadow_sha256":sha(sh),"fault":line})
 shutil.copyfile(sh,db)
 vsel=d/"verify-selector.img"; selector(vsel,vr)
 verify=guest(a,d,vsel,db,sh,"[ce-group-n] VERIFY","verify")
 m=re.search(r"\[ce-group-n\] VERIFY n=4[^\n]*classes=([A-Z/]+) ticket_valid=(true|false) expect=(OLD|NEW) VERDICT=(PASS|FAIL)",verify)
 if not m or m.group(1)!="/".join([expected]*4) or m.group(2)!=str(expected=="NEW").lower() or m.group(3)!=expected or m.group(4)!="PASS":
  raise RuntimeError(f"{name}: oracle mismatch")
 result={"case":name,"repeat":rep,"oracle":m.group(0),"result":"PASS"}
 dump(d/"hashes.json",{p.name:sha(p) for p in [db,sh,sel,vsel,d/"crash.log",d/"verify.log"]})
 print(name,rep,"PASS",flush=True)
 return result
def run(a):
 a.out.mkdir(parents=True,exist_ok=False)
 dump(a.out/"inputs.json",{"kernel_sha256":sha(a.kernel),"initrd_sha256":sha(a.initrd),
  "runner_sha256":sha(pathlib.Path(__file__)),"qemu_version":subprocess.check_output(["qemu-system-riscv64","--version"],text=True).splitlines()[0],
  "repeats":a.repeats,"scope":a.scope,"fault_model":"QEMU durable-shadow","smp":1})
 results=[]
 cases=CASES[:1] if a.scope=="smoke" else CASES
 from concurrent.futures import ThreadPoolExecutor, as_completed
 tasks=[(a,*case,rep) for case in cases for rep in range(1,a.repeats+1)]
 with ThreadPoolExecutor(max_workers=a.jobs) as pool:
  futures=[pool.submit(run_case,*task) for task in tasks]
  for future in as_completed(futures): results.append(future.result())

 for rep in range(1,a.repeats+1):
  d=a.out/f"E1-E6-r{rep}"; d.mkdir()
  db=d/"dbfs.img"; sh=d/"shadow.img"; sel=d/"selector.img"
  blank(db,16); blank(sh,16); selector(sel,89)
  text=guest(a,d,sel,db,sh,"[pb89] SUMMARY","errno")
  for n in range(1,7):
   if not re.search(rf"\[pb89\] CASE=E{n}\b[^\n]*\bok=1\b",text): raise RuntimeError(f"E{n} failed")
  if "SUMMARY pass=10 fail=0 cases=10 RESULT=PASS" not in text: raise RuntimeError("errno summary failed")
  dump(d/"hashes.json",{p.name:sha(p) for p in [db,sh,sel,d/"errno.log"]})
  for n in range(1,7): results.append({"case":f"E{n}","repeat":rep,"result":"PASS"})
  print("E1-E6",rep,"PASS",flush=True)
 dump(a.out/"results.json",results)
if __name__=="__main__":
 p=argparse.ArgumentParser()
 p.add_argument("--kernel",type=pathlib.Path,required=True)
 p.add_argument("--initrd",type=pathlib.Path,required=True)
 p.add_argument("--out",type=pathlib.Path,required=True)
 p.add_argument("--scope",choices=["smoke","full"],default="smoke")
 p.add_argument("--repeats",type=int,default=1)
 p.add_argument("--timeout",type=int,default=90)
 p.add_argument("--jobs",type=int,default=1)
 a=p.parse_args()
 if a.jobs<1: p.error("jobs must be positive")
 if a.repeats<1: p.error("repeats must be positive")
 run(a)
