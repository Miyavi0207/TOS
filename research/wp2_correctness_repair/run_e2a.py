#!/usr/bin/env python3
"""E2a production ABI cold-boot matrix. All failures and startup retries are retained."""
import argparse, gzip, hashlib, json, pathlib, random, re, shutil, subprocess, time, uuid
from run_production_faults import cpio_entry, sha, save, canonical, sparse

def initrd(path,elf,k,mode,ident):
    cfg=bytearray(32); cfg[0]=k; cfg[1]=mode; cfg[8:24]=ident
    entries=[(".",b"",0o40755),("tests",b"",0o40755),("init",b"#!/bin/sh\n",0o100755),
             ("tests/init",elf,0o100755),("tests/wp2.cfg",bytes(cfg),0o100644),("TRAILER!!!",b"",0)]
    path.write_bytes(gzip.compress(b"".join(cpio_entry(n,d,m,i+1) for i,(n,d,m) in enumerate(entries)),mtime=0))

def main():
    p=argparse.ArgumentParser()
    for name in ("kernel","app","selector","out"): p.add_argument("--"+name,type=pathlib.Path,required=True)
    p.add_argument("--pilot",action="store_true"); a=p.parse_args()
    a.out.mkdir(parents=True,exist_ok=False)
    cases=[{"k":k,"mode":m,"repeat":r,"uuid":uuid.uuid4().hex} for k in (1,2,4,8,16,64)
           for m in range(3) for r in range(1,4)]
    random.Random(20261231).shuffle(cases)
    if a.pilot: cases=[next(c for c in cases if c["k"]==2 and c["mode"]==0)]
    manifest={"scope":"E2a production syscall, readback and counter checks","pilot":a.pilot,
              "kernel":sha(a.kernel),"app":sha(a.app),"selector":sha(a.selector),"runner":sha(pathlib.Path(__file__)),
              "qemu":subprocess.check_output(["qemu-system-riscv64","--version"],text=True).splitlines()[0],
              "smp":2,"cases":cases}
    save(a.out/"manifest.json",manifest); results=[]
    for c in cases:
        d=a.out/f"k{c['k']}-m{c['mode']}-r{c['repeat']}"; d.mkdir()
        initrd(d/"initrd.gz",a.app.read_bytes(),c["k"],c["mode"],bytes.fromhex(c["uuid"]))
        for attempt in range(1,9):
            db=d/"db.img"; sh=d/"shadow.img"
            for f in (db,sh):
                with f.open("wb") as h: h.truncate(16*1024*1024)
            sparse(a.selector,d/"selector.img")
            log=d/f"serial-{attempt}.log"
            cmd=["qemu-system-riscv64","-M","virt","-bios","default","-kernel",str(a.kernel),"-nographic","-monitor","none",
                 "-serial","stdio","-initrd",str(d/"initrd.gz"),"-append","rdinit=/init","-smp","2","-m","1024M",
                 "-drive",f"file={d/'selector.img'},if=none,format=raw,id=x0","-device","virtio-blk-device,drive=x0",
                 "-drive",f"file={db},if=none,format=raw,id=x1,cache=directsync","-device","virtio-blk-device,drive=x1",
                 "-drive",f"file={sh},if=none,format=raw,id=x2,cache=directsync","-device","virtio-blk-device,drive=x2"]
            save(d/"command.json",cmd)
            with log.open("wb") as f:
                proc=subprocess.Popen(cmd,stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT)
                start=time.monotonic()
                try:
                    while time.monotonic()-start<240:
                        b=log.read_bytes()
                        if b"WP2 E2 PASS" in b or b"WP2 E2 FAIL" in b or b"panicked at" in b or proc.poll() is not None: break
                        if b"Init task success" not in b and time.monotonic()-start>15: break
                        time.sleep(.15)
                finally:
                    if proc.poll() is None: proc.kill()
                    proc.wait()
            text=log.read_text(errors="replace")
            if "Init task success" not in text and "WP2 E2 PASS" not in text:
                print("BOOT_RETRY",d.name,attempt,flush=True); continue
            break
        match=re.search(r"WP2 E2 PASS[^\n]*",text)
        ok=bool(match and "WP2 E2 FAIL" not in text and "panicked at" not in text)
        result={**c,"pass":ok,"attempts":attempt,"log_sha256":sha(log),"verdict":match.group() if match else "FAIL"}
        save(d/"result.json",result); results.append(result)
        print(d.name,"PASS" if ok else "FAIL",flush=True)
    save(a.out/"results.json",{"manifest_sha256":sha(a.out/"manifest.json"),"results":results})
    if not all(r["pass"] for r in results): raise SystemExit(1)
if __name__=="__main__": main()
