#!/usr/bin/env python3
"""E6-A4 paired timing-on / timing-off kernel builds."""
import argparse,pathlib,random,uuid
import run_perf_v2 as base
from run_production_faults import save,sha
p=argparse.ArgumentParser()
for n in ("kernel_on","kernel_off","app","selector","out"):p.add_argument("--"+n,type=pathlib.Path,required=True)
a=p.parse_args();a.out.mkdir(parents=True,exist_ok=False)
rng=random.Random(20261231);cases=[]
for block in range(1,11):
    v=["on","off"];rng.shuffle(v)
    for variant in v:cases.append(dict(k=8,p=4096,interval_ms=0,mode=2,window_s=30,block=block,variant=variant,uuid=uuid.uuid4().hex))
save(a.out/"manifest.json",dict(scope="E6 A4 phase timing only",kernel_on=sha(a.kernel_on),kernel_off=sha(a.kernel_off),
     app=sha(a.app),selector=sha(a.selector),runner=sha(pathlib.Path(__file__)),cases=cases))
results=[]
for i,c in enumerate(cases,1):
    a.kernel=a.kernel_on if c["variant"]=="on" else a.kernel_off
    results.append(base.one(a,c,a.out/f"run-{i:03d}"))
save(a.out/"results.json",dict(results=results))
raise SystemExit(0 if all(r["pass"] and len(r["batches"])>=20 for r in results) else 1)
