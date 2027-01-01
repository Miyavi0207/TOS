#!/usr/bin/env python3
"""Exploratory SMP4 trap-entry regression, separate from preregistered E4."""
import argparse,pathlib,uuid
import run_concurrent as base
from run_production_faults import save,sha

p=argparse.ArgumentParser()
for n in ("kernel","app","selector","out"): p.add_argument("--"+n,type=pathlib.Path,required=True)
a=p.parse_args()
a.out.mkdir(parents=True,exist_ok=False)
cases=[dict(k=8,c=8,mode=2,window_s=10,block=i,uuid=uuid.uuid4().hex) for i in range(1,11)]
save(a.out/"manifest.json",dict(scope="Exploratory SMP4 trap regression, not formal E4",kernel=sha(a.kernel),
     app=sha(a.app),selector=sha(a.selector),runner=sha(pathlib.Path(__file__)),cases=cases))
results=[base.one(a,c,a.out/f"run-{i:03d}") for i,c in enumerate(cases,1)]
save(a.out/"results.json",dict(results=results))
raise SystemExit(0 if all(r["passed"] for r in results) else 1)
