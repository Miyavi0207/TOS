#!/usr/bin/env python3
"""Paired block analysis of fixed-window WP2 measurements."""
import argparse, json, pathlib, random, statistics

def load(p): return json.loads(p.read_text())
def quantile(xs, q):
    xs=sorted(xs)
    pos=(len(xs)-1)*q
    i=int(pos)
    return xs[i]+(xs[min(i+1,len(xs)-1)]-xs[i])*(pos-i)
def ratio_ci(pairs, key, seed=2701, n=10000):
    # Resample whole paired blocks; ratio of medians is the estimand.
    if not pairs: return None
    ratios=[y[key]/x[key] for x,y in pairs if x[key]!=0]
    if len(ratios)!=len(pairs): return None
    rng=random.Random(seed); samples=[]
    for _ in range(n):
        samples.append(statistics.median(ratios[rng.randrange(len(ratios))] for i in ratios))
    return dict(ratio=statistics.median(ratios),
                ci95=[quantile(samples,.025),quantile(samples,.975)],
                median_paired_difference=statistics.median(y[key]-x[key] for x,y in pairs))

def main():
    p=argparse.ArgumentParser()
    p.add_argument("directory",type=pathlib.Path)
    a=p.parse_args(); data=load(a.directory/"results.json")["results"]
    groups={}; invalid=[]
    for r in data:
        label=(r["k"],r["p"],r["interval_ms"],r["window_s"])
        m=r.get("metrics",{})
        if not r["pass"] or m.get("success",0)<20:
            invalid.append(dict(case=label,block=r["block"],mode=r["mode"],reason="failed or fewer than 20 completed batches")); continue
        m=dict(m)
        m["flush_per_batch"]=m["flush"]/m["success"]
        m["bytes_per_batch"]=m["bytes"]/m["success"]
        m["writes_per_batch"]=m["writes"]/m["success"]
        m["tx_per_batch"]=m["tx_attempts"]/m["success"]
        expected=m.get("n_tx_main_expected")
        if expected is not None and m["tx_attempts"]!=expected:
            invalid.append(dict(case=label,block=r["block"],mode=r["mode"],reason="transaction count differs from main-path expectation",observed=m["tx_attempts"],expected=expected))
        groups.setdefault(label,{}).setdefault(r["block"],{})[r["mode"]]=m
    out=[]
    keys=["median_commit_us","tp_itt","flush","flush_per_batch","writes","writes_per_batch","bytes","bytes_per_batch","tx_attempts","tx_per_batch"]
    for label,blocks in sorted(groups.items()):
        modes=sorted(set(m for block in blocks.values() for m in block))
        summaries={}
        for mode in modes:
            ms=[v[mode] for v in blocks.values() if mode in v]
            summaries[str(mode)]={k:dict(median=statistics.median(x[k] for x in ms),iqr=[quantile([x[k] for x in ms],.25),quantile([x[k] for x in ms],.75)]) for k in keys}
            summaries[str(mode)]["n"]=len(ms)
        pairs=[(b[1],b[2]) for b in blocks.values() if 1 in b and 2 in b]
        out.append(dict(k=label[0],p=label[1],interval_ms=label[2],window_s=label[3],
                        modes=summaries,paired_blocks=len(pairs),
                        group_over_per_inode={k:ratio_ci(pairs,k) for k in keys} if pairs else {}))
    report=dict(scope="Instrumented fixed-window measurements; mode 0 OFF, 1 PER_INODE, 2 GROUP.",
                limitations=["Write counts are adapter write_at calls, not virtio request counts.",
                             "JammDB counter counts attempted write transactions.",
                             "Bootstrap resamples paired cold-boot blocks, 10000 draws.",
                             "Only completed batches contribute to counters; throughput uses planned window."],
                invalid=invalid,cells=out)
    (a.directory/"analysis.json").write_text(json.dumps(report,indent=2)+"\n")
if __name__=="__main__": main()