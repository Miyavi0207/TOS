#!/usr/bin/env python3
"""E2b pressure controls using the production reservation and commit paths."""
import argparse,pathlib,re,subprocess,time,uuid
from run_production_faults import blank,guest,initrd,save,sha,sparse
CASES=[("A-unreserved",0,"NOOO",0),("B-reserved",1,"OOOO",0),("B-commit",2,"NNNN",1)]
def boot(a,d,mode,ident,ticket,marker,db,sh):
    d.mkdir();initrd(d/"initrd.gz",a.app.read_bytes(),mode,0,0,0,4,0,ident,ticket)
    sparse(a.stage/"selector.img",d/"selector.img")
    cmd=["qemu-system-riscv64","-M","virt","-bios","default","-kernel",str(a.stage/"kernel"),
         "-nographic","-monitor","none","-serial","stdio","-initrd",str(d/"initrd.gz"),
         "-append","rdinit=/init","-smp","2","-m","1024M"]
    for i,f in enumerate((d/"selector.img",db,sh)):
        cmd+=["-drive",f"file={f},if=none,format=raw,id=x{i}"+(",cache=directsync" if i else ""),
              "-device",f"virtio-blk-device,drive=x{i}"]
    save(d/"command.json",cmd);log=d/"serial.log"
    with log.open("wb") as f:
        proc=subprocess.Popen(cmd,stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT)
        start=time.monotonic()
        try:
            while time.monotonic()-start<600:
                data=log.read_bytes();at=data.find(marker.encode())
                if at>=0 and b"\n" in data[at:]:break
                if b"WP2 PRESSURE FAIL" in data or b"!TEST FINISH!" in data or proc.poll() is not None:break
                if b"Init task success" not in data and time.monotonic()-start>20:break
                time.sleep(.15)
        finally:
            if proc.poll() is None:proc.kill()
            proc.wait()
    text=log.read_text(errors="replace")
    if marker not in text or "!TEST FINISH!" in text or "panicked at" in text:raise RuntimeError(f"boot failed: {log}")
    return text
def main():
    p=argparse.ArgumentParser()
    for n in ("stage","app","out"):p.add_argument("--"+n,type=pathlib.Path,required=True)
    p.add_argument("--repeats",type=int,default=10)
    a=p.parse_args();a.timeout=240;a.out.mkdir(parents=True,exist_ok=False)
    save(a.out/"manifest.json",dict(scope="E2b production pressure controls",cases=CASES,repeats=a.repeats,
        kernel=sha(a.stage/"kernel"),app=sha(a.app),runner=sha(pathlib.Path(__file__)),
        selector=sha(a.stage/"selector.img"),model="QEMU durable-shadow"))
    results=[]
    for name,mode,expected,status in CASES:
        for rep in range(1,a.repeats+1):
            d=a.out/f"{name}-r{rep}";d.mkdir();db=d/"db.img";sh=d/"shadow.img"
            blank(db,16);blank(sh,16);ident=uuid.uuid4().bytes;tag=int.from_bytes(ident[:3],"big")>>1
            try:
                if not tag:raise RuntimeError("zero uuid tag")
                seed=guest(a.stage,d/"seed",3,0,0,0,4,0,ident,(tag<<40)|2,db,sh)
                ticket=int(re.search(r"WP2 SEED PASS ticket=(\d+)",seed).group(1))+1
                stopped=boot(a,d/"pressure",mode,ident,ticket,"WP2 PRESSURE STOP",db,sh)
                digest=sha(sh);sparse(sh,db)
                v=boot(a,d/"verify",3,ident,ticket,"WP2 PRESSURE VERIFY",db,sh)
                if f"WP2 PRESSURE VERIFY {expected} status={status}" not in v:raise RuntimeError("oracle mismatch")
                r=dict(case=name,repeat=rep,result="PASS",shadow_sha256=digest,ticket=ticket,
                       stop_log=sha(d/"pressure"/"serial.log"),verify_log=sha(d/"verify"/"serial.log"))
            except Exception as e:
                r=dict(case=name,repeat=rep,result="FAIL",error=str(e),db_sha256=sha(db),shadow_sha256=sha(sh))
            save(d/"result.json",r);results.append(r)
            for f in [db,sh,*d.rglob("*.img")]: f.unlink(missing_ok=True)
            print(name,rep,r["result"],flush=True)
    save(a.out/"results.json",results)
    if any(r["result"]!="PASS" for r in results):raise SystemExit(1)
if __name__=="__main__":main()