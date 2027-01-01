#!/usr/bin/env python3
"""Isolated WP2 fixed-window performance workloads and paired summaries."""
import argparse, gzip, json, pathlib, random, re, statistics, subprocess, time, uuid
from run_production_faults import cpio_entry, sha, save, sparse

def initrd(path,elf,c):
    cfg=bytearray(32); cfg[0]=c["k"]; cfg[1]=c["mode"]
    cfg[2:6]=c["p"].to_bytes(4,"big"); cfg[6:8]=c["interval_ms"].to_bytes(2,"big")
    cfg[8:24]=bytes.fromhex(c["uuid"]); cfg[24:26]=c["window_s"].to_bytes(2,"big")
    entries=[(".",b"",0o40755),("tests",b"",0o40755),("init",b"#!/bin/sh\n",0o100755),
             ("tests/init",elf,0o100755),("tests/wp2.cfg",bytes(cfg),0o100644),("TRAILER!!!",b"",0)]
    path.write_bytes(gzip.compress(b"".join(cpio_entry(n,d,m,i+1) for i,(n,d,m) in enumerate(entries)),mtime=0))

def one(a,c,d):
    d.mkdir(); initrd(d/"initrd.gz",a.app.read_bytes(),c)
    for attempt in range(1,9):
        db=d/"db.img"; sh=d/"shadow.img"; sel=d/"selector.img"
        for f in (db,sh):
            with f.open("wb") as h: h.truncate(16*1024*1024)
        sparse(a.selector,sel)
        cmd=["qemu-system-riscv64","-M","virt","-bios","default","-kernel",str(a.kernel),"-nographic",
             "-monitor","none","-serial","stdio","-initrd",str(d/"initrd.gz"),"-append","rdinit=/init",
             "-smp","2","-m","1024M","-drive",f"file={sel},if=none,format=raw,id=x0","-device","virtio-blk-device,drive=x0",
             "-drive",f"file={db},if=none,format=raw,id=x1,cache=directsync","-device","virtio-blk-device,drive=x1",
             "-drive",f"file={sh},if=none,format=raw,id=x2,cache=directsync","-device","virtio-blk-device,drive=x2"]
        save(d/"command.json",cmd); log=d/f"serial-{attempt}.log"
        with log.open("wb") as f:
            proc=subprocess.Popen(cmd,stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT); start=time.monotonic()
            try:
                while time.monotonic()-start < 300+c["window_s"]:
                    data=log.read_bytes()
                    if ((b"WP2 PERF PASS" in data or b"WP2 PERF FAIL" in data) and b"\n" in data[data.find(b"WP2 PERF "):]) or b"panicked at" in data or proc.poll() is not None: break
                    if b"Init task success" not in data and time.monotonic()-start>15: break
                    time.sleep(.15)
            finally:
                if proc.poll() is None: proc.kill()
                proc.wait()
        text=log.read_text(errors="replace")
        if "Init task success" in text or "WP2 PERF PASS" in text: break
        print("BOOT_RETRY",d.name,attempt,flush=True)
    line=re.search(r"WP2 PERF PASS[^\n]*",text)
    batches=[{"commit_us":int(x),"finish_us":int(y)} for x,y in re.findall(r"WP2 BATCH i=\d+ commit_us=(\d+) finish_us=(\d+)",text)]
    vals=dict(re.findall(r"(\w+)=(\d+)",line.group())) if line else {}
    ok=bool(line and "WP2 PERF FAIL" not in text and "panicked at" not in text and len(batches)==int(vals.get("success",-1)))
    if ok:
        vals={k:int(v) for k,v in vals.items()}
        vals["median_commit_us"]=statistics.median(b["commit_us"] for b in batches) if batches else None
        vals["tp_itt"]=vals["success"]/c["window_s"]
        vals["n_tx_main_expected"]=vals["success"]*(1 if c["mode"]==2 else c["k"]) if c["mode"] else None
    result={**c,"pass":ok,"attempts":attempt,"metrics":vals,"batches":batches,"log_sha256":sha(log)}
    save(d/"result.json",result)
    # Successful runs retain raw logs and inputs; runtime disks are disposable.
    if ok:
        for f in (db,sh,sel): f.unlink()
    print(d.name,"PASS" if ok else "FAIL",flush=True)
    return result

def main():
    p=argparse.ArgumentParser()
    for n in ("kernel","app","selector","out"): p.add_argument("--"+n,type=pathlib.Path,required=True)
    p.add_argument("--pilot",action="store_true"); p.add_argument("--window",type=int,default=10)
    a=p.parse_args(); a.out.mkdir(parents=True,exist_ok=False)
    cells=[(9,4096,0,0),(9,4096,0,1),(9,4096,0,2),(1,4096,0,1),(1,4096,0,2)]
    cases=[]
    for k,payload,interval,mode in cells:
        for block in range(1,2 if a.pilot else 11):
            cases.append(dict(k=k,p=payload,interval_ms=interval,mode=mode,block=block,
                              window_s=a.window,uuid=uuid.uuid4().hex))
    # Keep paired modes adjacent, randomize order within each block.
    rng=random.Random(20261231); ordered=[]
    for k in (9,1):
        for block in range(1,2 if a.pilot else 11):
            group=[c for c in cases if c["k"]==k and c["block"]==block]
            rng.shuffle(group); ordered.extend(group)
    manifest={"scope":"E1 fixed-window benchmark","pilot":a.pilot,"kernel":sha(a.kernel),"app":sha(a.app),
              "selector":sha(a.selector),"runner":sha(pathlib.Path(__file__)),"smp":2,
              "qemu":subprocess.check_output(["qemu-system-riscv64","--version"],text=True).splitlines()[0],
              "measurement":"instrumented per-completed-batch adapter counters; tx_count is attempted JammDB writes; write calls are adapter write_at calls",
              "cases":ordered}
    save(a.out/"manifest.json",manifest); results=[]
    for i,c in enumerate(ordered):
        results.append(one(a,c,a.out/f"run-{i+1:03d}"))
    save(a.out/"results.json",{"manifest_sha256":sha(a.out/"manifest.json"),"results":results})
    if not all(r["pass"] for r in results): raise SystemExit(1)
if __name__=="__main__": main()
