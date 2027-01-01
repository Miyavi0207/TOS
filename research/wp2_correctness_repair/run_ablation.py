#!/usr/bin/env python3
"""E6 A1/A2 performance pairs. Separate test-only switches, fixed window."""
import argparse,gzip,pathlib,random,uuid
import run_perf_v2 as base
from run_production_faults import cpio_entry,save,sha

def initrd(path,elf,c):
    cfg=bytearray(32);cfg[0]=8;cfg[1]=2
    cfg[2:6]=(4096).to_bytes(4,"big");cfg[8:24]=bytes.fromhex(c["uuid"])
    cfg[24:26]=c["window_s"].to_bytes(2,"big")
    cfg[27]=int(c["variant"]=="reserve_cancel");cfg[28]=int(c["variant"]=="no_ticket")
    entries=[(".",b"",0o40755),("tests",b"",0o40755),("init",b"#!/bin/sh\n",0o100755),
             ("tests/init",elf,0o100755),("tests/wp2.cfg",bytes(cfg),0o100644),("TRAILER!!!",b"",0)]
    path.write_bytes(gzip.compress(b"".join(cpio_entry(n,d,m,i+1) for i,(n,d,m) in enumerate(entries)),mtime=0))
def main():
    p=argparse.ArgumentParser()
    for n in ("kernel","app","selector","out"):p.add_argument("--"+n,type=pathlib.Path,required=True)
    a=p.parse_args();a.out.mkdir(parents=True,exist_ok=False)
    cases=[];rng=random.Random(20261231)
    for block in range(1,11):
        variants=["full","no_ticket","reserve_cancel"];rng.shuffle(variants)
        for variant in variants:
            cases.append(dict(k=8,p=4096,interval_ms=0,mode=2,window_s=30,block=block,
                              variant=variant,uuid=uuid.uuid4().hex))
    save(a.out/"manifest.json",dict(scope="E6 A1/A2 performance; no_ticket returns success token, not a durable ticket",
         kernel=sha(a.kernel),app=sha(a.app),selector=sha(a.selector),runner=sha(pathlib.Path(__file__)),cases=cases))
    base.initrd=initrd
    results=[base.one(a,c,a.out/f"run-{i+1:03d}") for i,c in enumerate(cases)]
    save(a.out/"results.json",dict(results=results))
    if not all(r["pass"] and len(r["batches"])>=20 and "tx_attempts" in r["metrics"] for r in results):
        raise SystemExit(1)
if __name__=="__main__":main()