#!/usr/bin/env python3
"""Analyze paired E5 S1-S3 blocks with predeclared multiplicity adjustment."""
import argparse,json,pathlib,random,statistics
from analyze_perf import quantile
ANCHORS={(2,4096,0),(8,4096,0),(32,4096,0),(8,131072,0),(8,4096,1000)}
def estimate(pairs,key,alpha):
    ratios=[g[key]/p[key] for p,g in pairs if p.get(key,0)>0]
    if len(ratios)!=len(pairs) or not ratios: return None
    rng=random.Random(20261231)
    samples=[statistics.median(ratios[rng.randrange(len(ratios))] for _ in ratios) for _ in range(10000)]
    return dict(median=statistics.median(ratios),ci=[quantile(samples,alpha/2),quantile(samples,1-alpha/2)])
def main():
    p=argparse.ArgumentParser();p.add_argument("directory",type=pathlib.Path);a=p.parse_args()
    raw=json.loads((a.directory/"results.json").read_text())["results"]
    cells={};fail=[]
    for r in raw:
        k=(r["k"],r["p"],r["interval_ms"]);m=r.get("metrics",{})
        if not r["pass"] or m.get("success",0)<20 or not all(k in m for k in ("tx_attempts","n_tx_main_expected","flush","writes","bytes","median_commit_us","tp_itt")):
            fail.append(dict(cell=k,block=r["block"],mode=r["mode"],reason="protocol failure or insufficient batches"));continue
        if m["tx_attempts"]!=m["n_tx_main_expected"]:
            fail.append(dict(cell=k,block=r["block"],mode=r["mode"],reason="transaction count mismatch"));continue
        cells.setdefault(k,{}).setdefault(r["block"],{})[r["mode"]]=m
    out=[]
    for k,blocks in sorted(cells.items()):
        pairs=[(b[1],b[2]) for b in blocks.values() if 1 in b and 2 in b]
        anchor=k in ANCHORS;alpha=.05/18 if anchor else .05
        metrics={key:estimate(pairs,key,alpha) for key in ("flush","median_commit_us","tp_itt","writes","bytes")}
        # Only classify complete pairs. Failure-rate attribution and device requests require additional evidence.
        out.append(dict(cell=k,anchor=anchor,alpha=alpha,paired_blocks=len(pairs),metrics=metrics,
                        complete_pairs=len(pairs)==10))
    report=dict(scope="E5 S1-S3 only; S4 requires E4, S5 not included",
        notes=["Ratios are medians of within-block ratios. Paired bootstrap uses 10000 draws.",
               "Five of six planned anchor cells covered. No confirmatory H5 classification is made.",
               "Writes are adapter calls, not virtio requests. Failure attribution requires review."],
        protocol_failures=fail,cells=out)
    (a.directory/"analysis.json").write_text(json.dumps(report,indent=2)+"\n")
if __name__=="__main__": main()