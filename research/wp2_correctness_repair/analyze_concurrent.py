#!/usr/bin/env python3
"""Summarize SMP4 run validity and paired metrics, preserving failures."""
import argparse,json,math,pathlib,statistics
from analyze_perf import ratio_ci,quantile
def main():
    p=argparse.ArgumentParser();p.add_argument("directory",type=pathlib.Path);a=p.parse_args()
    rows=[];cells={}
    for f in sorted(a.directory.glob("run-*/result.json")):
        r=json.loads(f.read_text());c=r["c"];n=max(50,math.ceil(200/c))
        w={int(k):v for k,v in r.get("workers",{}).items()}
        l=r.get("latencies",{});valid=r["passed"] and all(w.get(i,{}).get("success",0)>=n for i in range(c))
        log=sorted(f.parent.glob("serial-*.log"))[-1].read_text(errors="replace")
        reason=None
        if not valid:
            if any(x in log for x in ("!TEST FINISH!","kernel_trap_vector","panicked at","unhandled trap")):reason="kernel_exception"
            elif "WP2 CONCURRENT FAIL" in log:reason="guest_failure"
            elif not r["passed"]:reason="capture_or_timeout"
            else:reason="minimum_batches"
        row=dict(run=f.parent.name,k=r["k"],c=c,mode=r["mode"],block=r["block"],valid=valid,reason=reason)
        if valid:
            vals=[v for i in range(c) for v in l.get(str(i),[])]
            bg=l.get(str(c),[])
            row.update(median_commit_us=statistics.median(vals),tp_itt=sum(w[i]["success"] for i in range(c))/r["window_s"],
                       background_median_us=statistics.median(bg) if bg else None,
                       rejected=sum(v["rejected"] for v in w.values()))
        rows.append(row);cells.setdefault((r["k"],c),{}).setdefault(r["block"],{})[r["mode"]]=row
    out=[]
    for (k,c),blocks in sorted(cells.items()):
        pairs=[(b[1],b[2]) for b in blocks.values() if all(m in b and b[m]["valid"] for m in (1,2))]
        out.append(dict(k=k,c=c,started=sum(len(b) for b in blocks.values()),
                        valid=sum(v["valid"] for b in blocks.values() for v in b.values()),
                        complete_pairs=len(pairs),planned_pairs=10,
                        conditional_ratios={key:ratio_ci(pairs,key) for key in ("median_commit_us","tp_itt","background_median_us")} if pairs else {}))
    report=dict(scope="SMP4 E4/E5-S4; ratios conditional on valid pairs only",
        limitations=["Kernel exceptions and incomplete runs block correctness acceptance.",
                     "No lock-wait timing or device counters collected in this workload.",
                     "Fixed 30s windows; background task shares the same window."],cells=out,runs=rows)
    (a.directory/"analysis.json").write_text(json.dumps(report,indent=2)+"\n")
if __name__=="__main__":main()