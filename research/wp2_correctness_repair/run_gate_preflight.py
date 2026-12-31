#!/usr/bin/env python3
"""Correctness qualification; failed logical assertions are never retried."""
import argparse, pathlib, re, types
from run_formal_matrix import blank, selector, guest, dump, sha
p=argparse.ArgumentParser()
p.add_argument("--stage",type=pathlib.Path,required=True)
a=p.parse_args()
out=a.stage/"gate-preflight"; out.mkdir(exist_ok=False)
args=types.SimpleNamespace(kernel=a.stage/"kernel",initrd=a.stage/"initrd.gz",timeout=30)
results=[]
for sel,smp,tag in [(137,1,"[d08]"),(142,2,"[d11]"),(145,4,"[d12]"),(146,4,"[d12]")]:
 for attempt in range(1,4):
  d=out/f"selector-{sel}-a{attempt}"; d.mkdir()
  db=d/"dbfs.img"; sh=d/"shadow.img"; se=d/"selector.img"
  blank(db,16); blank(sh,16); selector(se,sel)
  try: text=guest(args,d,se,db,sh,"[m1] DONE","probe",smp)
  except RuntimeError:
   text=(d/"probe.log").read_text(errors="replace")
   if "kthread_init start" not in text and attempt<3: continue
   raise
  line=next((x for x in text.splitlines() if tag in x and "VERDICT=" in x),None)
  if not line or "VERDICT=PASS" not in line: raise RuntimeError(f"{sel} failed: {line}")
  results.append({"selector":sel,"smp":smp,"attempt":attempt,"oracle":line,"log_sha256":sha(d/"probe.log")})
  print(sel,smp,"PASS",flush=True); break
dump(out/"results.json",results)
