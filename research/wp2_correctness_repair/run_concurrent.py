#!/usr/bin/env python3
"""E4 four-vCPU paired workloads. Calibration is separate from formal runs."""
import argparse,gzip,json,math,pathlib,random,re,subprocess,time,uuid
from run_production_faults import cpio_entry,save,sha,sparse

CELLS=[(8,c) for c in (1,2,4,8)]+[(k,c) for k in (1,2,4) for c in (1,4)]
def initrd(path,elf,c):
    cfg=bytearray(32); cfg[:3]=bytes((c["k"],c["mode"],c["c"]))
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
        cmd=["qemu-system-riscv64","-M","virt","-bios","default","-kernel",str(a.kernel),
             "-nographic","-monitor","none","-serial","stdio","-initrd",str(d/"initrd.gz"),
             "-append","rdinit=/init","-smp","4","-m","1024M"]
        for i,f in enumerate((sel,db)):
            cmd+=["-drive",f"file={f},if=none,format=raw,id=x{i}"+(",cache=directsync" if i else ""),
                  "-device",f"virtio-blk-device,drive=x{i}"]
        save(d/"command.json",cmd); log=d/f"serial-{attempt}.log"
        with log.open("wb") as f:
            proc=subprocess.Popen(cmd,stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT)
            start=time.monotonic()
            try:
                while time.monotonic()-start<600+c["window_s"]:
                    data=log.read_bytes()
                    if (b"WP2 CONCURRENT PASS" in data and b"\n" in data[data.find(b"WP2 CONCURRENT PASS"):]) or b"WP2 CONCURRENT FAIL" in data or b"panicked at" in data or b"!TEST FINISH!" in data or proc.poll() is not None: break
                    if b"Init task success" not in data and time.monotonic()-start>20: break
                    time.sleep(.2)
            finally:
                if proc.poll() is None: proc.kill()
                proc.wait()
        text=log.read_text(errors="replace")
        if "Init task success" in text or "WP2 CONCURRENT PASS" in text: break
        print("BOOT_RETRY",d.name,attempt,flush=True)
    workers={int(i):dict(bg=int(b),success=int(s),rejected=int(r),total=int(t))
             for i,b,s,r,t in re.findall(r"WP2 CWORK id=(\d+) bg=(\d+) success=(\d+) rejected=(\d+) total=(\d+)",text)}
    lat={}
    for i,j,v in re.findall(r"WP2 CWLAT id=(\d+) i=(\d+) us=(\d+)",text):
        lat.setdefault(i,[]).append(int(v))
    ok=("WP2 CONCURRENT PASS" in text and "panicked at" not in text and
        "WP2 CONCURRENT FAIL" not in text and "!TEST FINISH!" not in text and "unhandled trap" not in text and "kernel_trap_vector" not in text and len(workers)==c["c"]+1 and
        all(len(lat.get(str(i),[]))==w["success"] for i,w in workers.items()))
    result=dict(**c,passed=ok,workers=workers,latencies=lat,log_sha256=sha(log),attempts=attempt)
    if not ok: result["disk_sha256"]={f.name:sha(f) for f in (db,sh,sel)}
    save(d/"result.json",result)
    for f in (db,sh,sel): f.unlink(missing_ok=True)
    print(d.name,"PASS" if ok else "FAIL",flush=True)
    return result
def main():
    p=argparse.ArgumentParser()
    for n in ("kernel","app","selector","out"): p.add_argument("--"+n,type=pathlib.Path,required=True)
    p.add_argument("--calibrate",action="store_true");p.add_argument("--windows",type=pathlib.Path)
    a=p.parse_args();a.out.mkdir(parents=True,exist_ok=False)
    def case(k,c,m,w,b): return dict(k=k,c=c,mode=m,window_s=w,block=b,uuid=uuid.uuid4().hex)
    if a.calibrate:
        windows={}
        for k,c in CELLS:
            durations=[]
            for m in (1,2):
                r=one(a,case(k,c,m,10,0),a.out/f"cal-{k}-{c}-{m}")
                if not r["passed"]: raise RuntimeError("calibration failed")
                n=min(r["workers"][i]["success"] for i in range(c))
                if n<1: raise RuntimeError("no completed worker batches")
                durations.append(10*max(50,math.ceil(200/c))/n)
            windows[f"{k},{c}"]=max(10,math.ceil(2*max(durations)/10)*10)
        save(a.out/"windows.json",windows);return
    if not a.windows: p.error("--windows required")
    windows=json.loads(a.windows.read_text()); rng=random.Random(20261231); cases=[]
    for k,c in CELLS:
        for block in range(1,11):
            modes=[1,2];rng.shuffle(modes)
            cases.extend(case(k,c,m,windows[f"{k},{c}"],block) for m in modes)
    save(a.out/"manifest.json",dict(scope="E4 and E5-S4, SMP4",kernel=sha(a.kernel),app=sha(a.app),
                                   selector=sha(a.selector),runner=sha(pathlib.Path(__file__)),windows_sha256=sha(a.windows),cases=cases))
    results=[one(a,c,a.out/f"run-{i+1:03d}") for i,c in enumerate(cases)]
    save(a.out/"results.json",dict(results=results))
    if not all(r["passed"] and all(r["workers"].get(i,{}).get("success",0)>=max(50,math.ceil(200/r["c"])) for i in range(r["c"])) for r in results): raise SystemExit(1)
if __name__=="__main__": main()