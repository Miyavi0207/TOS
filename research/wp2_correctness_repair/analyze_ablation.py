#!/usr/bin/env python3
"""Paired exploratory E6 A1/A2 analysis; no inference about untested ablations."""
import argparse,json,pathlib,statistics
from analyze_perf import ratio_ci
p=argparse.ArgumentParser()
p.add_argument("directory",type=pathlib.Path)
p.add_argument("output",type=pathlib.Path)
a=p.parse_args()
rows=json.loads((a.directory/"results.json").read_text())["results"]
blocks={}; invalid=[]
for r in rows:
    m=dict(r["metrics"])
    if not r["pass"] or m.get("success",0)<20 or m.get("tx_attempts")!=m.get("n_tx_main_expected"):
        invalid.append(dict(block=r["block"],variant=r["variant"]));continue
    for key in ("flush","writes","bytes","tx_attempts"):
        m[key+"_per_batch"]=m[key]/m["success"]
    blocks.setdefault(r["block"],{})[r["variant"]]=m
keys=("median_commit_us","tp_itt","flush_per_batch","writes_per_batch","bytes_per_batch","tx_attempts_per_batch")
out={}
for variant in ("no_ticket","reserve_cancel"):
    pairs=[(b["full"],b[variant]) for b in blocks.values() if "full" in b and variant in b]
    out[variant]=dict(paired_blocks=len(pairs),variant_over_full={k:ratio_ci(pairs,k) for k in keys})
report=dict(scope="E6 A1/A2 only; variant/full ratios within randomized blocks",invalid=invalid,comparisons=out,
    limitations=["No-ticket returns a synthetic success token and lacks the durable decision record.",
    "Reserve-cancel adds a separate reservation cycle; it does not isolate all reservation costs.",
    "Writes count adapter calls; transaction counts are attempts. QEMU durable-shadow is not physical power loss.",
    "A3 and other ablations remain untested. Bootstrap intervals resample the ten blocks."])
a.output.parent.mkdir(parents=True,exist_ok=True)
a.output.write_text(json.dumps(report,indent=2)+"\n")
