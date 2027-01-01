#!/usr/bin/env python3
"""E5 single-caller S1-S3. Calibrate independently, then freeze before measurement."""
import argparse, gzip, math, pathlib, random, statistics, uuid
import run_perf_v2 as base
from run_production_faults import cpio_entry, save, sha

CELLS=[(k,4096,0) for k in (1,2,4,8,16,32,64)]
CELLS += [(8,p,0) for p in (32768,131072)]
CELLS += [(8,4096,f) for f in (100,1000)]

def initrd(path,elf,c):
    cfg=bytearray(32); cfg[0]=c["k"]; cfg[1]=c["mode"]
    cfg[2:6]=c["p"].to_bytes(4,"big"); cfg[6:8]=c["interval_ms"].to_bytes(2,"big")
    cfg[8:24]=bytes.fromhex(c["uuid"]); cfg[24:26]=c["window_s"].to_bytes(2,"big")
    cfg[26]=int(c.get("calibration",False))
    entries=[(".",b"",0o40755),("tests",b"",0o40755),("init",b"#!/bin/sh\n",0o100755),
             ("tests/init",elf,0o100755),("tests/wp2.cfg",bytes(cfg),0o100644),("TRAILER!!!",b"",0)]
    path.write_bytes(gzip.compress(b"".join(cpio_entry(n,d,m,i+1) for i,(n,d,m) in enumerate(entries)),mtime=0))

def case(k,p,f,mode,window,block,cal=False):
    return dict(k=k,p=p,interval_ms=f,mode=mode,window_s=window,block=block,
                uuid=uuid.uuid4().hex,calibration=cal)

def main():
    p=argparse.ArgumentParser()
    for n in ("kernel","app","selector","out"): p.add_argument("--"+n,type=pathlib.Path,required=True)
    p.add_argument("--calibrate",action="store_true")
    p.add_argument("--windows",type=pathlib.Path)
    a=p.parse_args(); a.out.mkdir(parents=True,exist_ok=False)
    base.initrd=initrd
    if a.calibrate:
        windows={}
        for k,payload,f in CELLS:
            durations=[]
            for mode in (1,2):
                c=case(k,payload,f,mode,1,0,True)
                r=base.one(a,c,a.out/f"cal-{k}-{payload}-{f}-{mode}")
                if not r["pass"] or len(r["batches"])!=3: raise RuntimeError("calibration failed")
                durations.append(r["batches"][-1]["finish_us"]/1e6)
            # Three observed batches estimate 20-batch duration; include spacing.
            duration=max(durations)*20/3 + f/1000*2
            windows[f"{k},{payload},{f}"]=max(10,math.ceil(2*duration/10)*10)
        save(a.out/"windows.json",windows); return
    if not a.windows: p.error("--windows required for formal runs")
    import json
    windows=json.loads(a.windows.read_text())
    cases=[]; rng=random.Random(20261231)
    for k,payload,f in CELLS:
        w=windows[f"{k},{payload},{f}"]
        for block in range(1,11):
            modes=[1,2]; rng.shuffle(modes)
            cases.extend(case(k,payload,f,m,w,block) for m in modes)
    save(a.out/"manifest.json",dict(scope="E5 S1-S3, c=1",kernel=sha(a.kernel),app=sha(a.app),
        selector=sha(a.selector),runner=sha(pathlib.Path(__file__)),windows_sha256=sha(a.windows),cases=cases))
    results=[]
    for i,c in enumerate(cases): results.append(base.one(a,c,a.out/f"run-{i+1:03d}"))
    save(a.out/"results.json",dict(results=results,manifest_sha256=sha(a.out/"manifest.json")))
    if not all(r["pass"] and len(r["batches"])>=20 for r in results): raise SystemExit(1)
if __name__=="__main__": main()