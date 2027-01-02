#!/usr/bin/env python3
import argparse,pathlib,uuid
import run_concurrent as base
from run_production_faults import save,sha
p=argparse.ArgumentParser()
for n in ("kernel","app","selector","out"): p.add_argument("--"+n,type=pathlib.Path,required=True)
a=p.parse_args()
a.out.mkdir(parents=True,exist_ok=False)
cases=[dict(k=8,c=c,mode=m,window_s=10,block=i,uuid=uuid.uuid4().hex)
       for i in range(1,6) for c in (4,8) for m in (1,2)]
save(a.out/"manifest.json",dict(scope="Exploratory scheduler exit regression",kernel=sha(a.kernel),
     app=sha(a.app),selector=sha(a.selector),runner=sha(pathlib.Path(__file__)),cases=cases))
results=[base.one(a,c,a.out/f"run-{i:03d}") for i,c in enumerate(cases,1)]
save(a.out/"results.json",dict(results=results))
raise SystemExit(0 if all(r["passed"] for r in results) else 1)
