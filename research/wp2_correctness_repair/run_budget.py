#!/usr/bin/env python3
"""Exploratory E5-S5 budget boundary probes, three independent boots per cell."""
import argparse,gzip,pathlib,re,subprocess,time,uuid
from run_production_faults import blank,cpio_entry,save,sha,sparse
p=argparse.ArgumentParser()
for n in ("kernel","app","selector","out"): p.add_argument("--"+n,type=pathlib.Path,required=True)
a=p.parse_args();a.out.mkdir(parents=True,exist_ok=False)
cases=[]
for k in (16,32,64):
    for ratio in (.25,.5,1.,1.25):
        for mode in ((1,0) if ratio==1.25 else (1,)):
            for rep in range(1,4):
                cases.append(dict(k=k,p=int(8*1024*1024*ratio/k),ratio=ratio,mode=mode,repeat=rep,uuid=uuid.uuid4().hex))
save(a.out/"manifest.json",dict(scope="E5-S5 exploratory; mode 1 group, mode 0 per-inode at 1.25",
     kernel=sha(a.kernel),app=sha(a.app),selector=sha(a.selector),runner=sha(pathlib.Path(__file__)),cases=cases))
results=[]
for i,c in enumerate(cases,1):
    d=a.out/f"run-{i:03d}";d.mkdir()
    cfg=bytearray(32);cfg[0]=c["k"];cfg[1]=c["mode"];cfg[2:6]=c["p"].to_bytes(4,"big");cfg[8:24]=bytes.fromhex(c["uuid"])
    entries=[(".",b"",0o40755),("tests",b"",0o40755),("init",b"#!/bin/sh\n",0o100755),
             ("tests/init",a.app.read_bytes(),0o100755),("tests/wp2.cfg",bytes(cfg),0o100644),("TRAILER!!!",b"",0)]
    (d/"initrd.gz").write_bytes(gzip.compress(b"".join(cpio_entry(n,v,m,j+1) for j,(n,v,m) in enumerate(entries)),mtime=0))
    db=d/"db.img";shadow=d/"shadow.img";sel=d/"selector.img";blank(db,16);blank(shadow,16);sparse(a.selector,sel)
    cmd=["qemu-system-riscv64","-M","virt","-bios","default","-kernel",str(a.kernel),"-nographic",
         "-monitor","none","-serial","stdio","-initrd",str(d/"initrd.gz"),"-append","rdinit=/init","-smp","2","-m","1024M"]
    for j,f in enumerate((sel,db,shadow)):
        cmd+=["-drive",f"file={f},if=none,format=raw,id=x{j}"+(",cache=directsync" if j else ""),
              "-device",f"virtio-blk-device,drive=x{j}"]
    save(d/"command.json",cmd);log=d/"serial.log"
    with log.open("wb") as f:
        proc=subprocess.Popen(cmd,stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT);start=time.monotonic()
        try:
            while time.monotonic()-start<600:
                data=log.read_bytes()
                if re.search(rb"WP2 BUDGET (PASS|FAIL)[^\n]*\n",data) or b"panicked at" in data or proc.poll() is not None:break
                time.sleep(.2)
        finally:
            if proc.poll() is None:proc.kill()
            proc.wait()
    text=log.read_text(errors="replace");line=re.search(r"WP2 BUDGET PASS[^\n]*",text)
    ok=bool(line and "panicked at" not in text)
    result=dict(**c,result="PASS" if ok else "FAIL",metrics=dict(re.findall(r"(\w+)=(-?\d+)",line.group())) if line else {},log_sha256=sha(log))
    save(d/"result.json",result);results.append(result)
    for f in (db,shadow,sel): f.unlink(missing_ok=True)
    print(d.name,result["result"],flush=True)
save(a.out/"results.json",results)
raise SystemExit(0 if all(r["result"]=="PASS" for r in results) else 1)
