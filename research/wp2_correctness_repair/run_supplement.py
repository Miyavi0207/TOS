#!/usr/bin/env python3
"""Supplement failed sensitivity blocks without overwriting original evidence."""
import argparse,json,pathlib,uuid
import run_sensitivity_v2 as suite
from run_production_faults import save,sha

def main():
    p=argparse.ArgumentParser()
    for n in ("original","kernel","app","selector","out"): p.add_argument("--"+n,type=pathlib.Path,required=True)
    a=p.parse_args(); a.out.mkdir(parents=True,exist_ok=False)
    old=json.loads((a.original/"results.json").read_text())["results"]
    failed={(r["k"],r["p"],r["interval_ms"],r["block"]) for r in old if not r["pass"] or len(r["batches"])<20 or not all(k in r["metrics"] for k in ("tx_attempts","flush","writes","bytes"))}
    cases=[]
    for k,payload,f,b in sorted(failed):
        for m in (1,2):
            cases.append(suite.case(k,payload,f,m,next(r["window_s"] for r in old if
                (r["k"],r["p"],r["interval_ms"],r["block"])==(k,payload,f,b)),b))
    save(a.out/"manifest.json",dict(scope="Supplementary pairs; original failures retained",
         original=sha(a.original/"results.json"),kernel=sha(a.kernel),app=sha(a.app),
         selector=sha(a.selector),runner=sha(pathlib.Path(__file__)),cases=cases))
    suite.base.initrd=suite.initrd
    results=[suite.base.one(a,c,a.out/f"run-{i+1:03d}") for i,c in enumerate(cases)]
    save(a.out/"results.json",dict(results=results))
    if not all(r["pass"] and len(r["batches"])>=20 for r in results): raise SystemExit(1)
if __name__=="__main__": main()