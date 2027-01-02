#!/usr/bin/env python3
"""E3b same-boot group recovery, isolated QEMU durable-shadow runs."""
import argparse,pathlib,re,subprocess,time,uuid
from run_production_faults import blank,guest,initrd,save,sha,sparse

p=argparse.ArgumentParser()
for n in ("stage","out"): p.add_argument("--"+n,type=pathlib.Path,required=True)
p.add_argument("--repeats",type=int,default=3)
a=p.parse_args();a.out.mkdir(parents=True,exist_ok=False)
cases=[(site,model,k,r) for site,model in ((1,2),(1,1),(2,0),(2,1))
       for k in (2,4,8) for r in range(1,a.repeats+1)]
save(a.out/"manifest.json",dict(scope="E3b data-only group recovery; injected JammDB errors",
     kernel=sha(a.stage/"kernel"),app=sha(a.stage/"wp2_fault_e2e"),selector=sha(a.stage/"selector.img"),
     runner=sha(pathlib.Path(__file__)),cases=cases))
results=[]
for site,model,k,rep in cases:
    d=a.out/f"s{site}-m{model}-k{k}-r{rep}";d.mkdir()
    ident=uuid.uuid4().bytes; tag=int.from_bytes(ident[:3],"big")>>1
    db=d/"db.img"; sh=d/"shadow.img";blank(db,16);blank(sh,16)
    try:
        seed=guest(a.stage,d/"seed",3,0,0,0,k,0,ident,tag<<40|2,db,sh)
        ticket=int(re.search(r"WP2 SEED PASS ticket=(\d+)",seed).group(1))+1
        initrd(d/"initrd.gz",(a.stage/"wp2_fault_e2e").read_bytes(),9,site,model,0,k,0,ident,ticket)
        sparse(a.stage/"selector.img",d/"selector.img")
        cmd=["qemu-system-riscv64","-M","virt","-bios","default","-kernel",str(a.stage/"kernel"),
             "-nographic","-monitor","none","-serial","stdio","-initrd",str(d/"initrd.gz"),
             "-append","rdinit=/init","-smp","2","-m","1024M"]
        for i,f in enumerate((d/"selector.img",db,sh)):
            cmd+=["-drive",f"file={f},if=none,format=raw,id=x{i}"+(",cache=directsync" if i else ""),
                  "-device",f"virtio-blk-device,drive=x{i}"]
        save(d/"command.json",cmd)
        log=d/"serial.log"
        with log.open("wb") as f:
            proc=subprocess.Popen(cmd,stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT)
            start=time.monotonic()
            try:
                while time.monotonic()-start<240:
                    data=log.read_bytes()
                    if re.search(rb"WP2 UNKNOWN (PASS|FAIL)[^\n]*\n",data) or b"panicked at" in data or proc.poll() is not None: break
                    time.sleep(.2)
            finally:
                if proc.poll() is None: proc.kill()
                proc.wait()
        txt=log.read_text(errors="replace")
        match=re.search(r"WP2 UNKNOWN PASS[^\n]*",txt)
        if not match or "panicked at" in txt: raise RuntimeError("guest failed")
        result=dict(site=site,model=model,k=k,repeat=rep,result="PASS",verdict=match.group(),log_sha256=sha(log))
    except Exception as exc:
        result=dict(site=site,model=model,k=k,repeat=rep,result="FAIL",error=str(exc))
    save(d/"result.json",result);results.append(result)
    for f in (db,sh,d/"selector.img",d/"seed"/"selector.img"): f.unlink(missing_ok=True)
    print(d.name,result["result"],flush=True)
save(a.out/"results.json",results)
raise SystemExit(0 if all(r["result"]=="PASS" for r in results) else 1)
