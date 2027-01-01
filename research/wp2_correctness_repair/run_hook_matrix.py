#!/usr/bin/env python3
"""Production group-path C1/C2/C3/C8/C9, durable-shadow reboot oracle."""
import argparse,pathlib,re,subprocess,time,uuid
from run_production_faults import blank,guest,initrd,save,sha,sparse

CASES=[("C1",7,1,"OLD"),("C2",4,2,"OLD"),("C3",5,6,"OLD"),
       ("C8",6,7,"NEW"),("C9",8,8,"NEW")]
def stop_guest(a,d,mode,k,ident,ticket,db,sh):
    d.mkdir(); initrd(d/"initrd.gz",(a.stage/"wp2_fault_e2e").read_bytes(),
                      mode,0,0,0,k,0,ident,ticket)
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
        p=subprocess.Popen(cmd,stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT)
        start=time.monotonic()
        try:
            while time.monotonic()-start<240:
                data=log.read_bytes()
                pos=data.find(b"[wp2-hook] STOP")
                if pos>=0 and b"\n" in data[pos:]: break
                if b"WP2 FAIL" in data or b"panicked at" in data or p.poll() is not None: break
                if b"Init task success" not in data and time.monotonic()-start>20: break
                time.sleep(.1)
        finally:
            if p.poll() is None: p.kill()
            p.wait()
    text=log.read_text(errors="replace")
    if "[wp2-hook] STOP" not in text or "panicked at" in text: raise RuntimeError(f"stop not reached: {log}")
    return text
def main():
    p=argparse.ArgumentParser()
    for n in ("stage","out"): p.add_argument("--"+n,type=pathlib.Path,required=True)
    a=p.parse_args();a.timeout=240;a.out.mkdir(parents=True,exist_ok=False)
    manifest=dict(scope="E3a group hooks",kernel=sha(a.stage/"kernel"),app=sha(a.stage/"wp2_fault_e2e"),
                  selector=sha(a.stage/"selector.img"),runner=sha(pathlib.Path(__file__)),cases=CASES,
                  repeats=3,k=8,model="QEMU durable-shadow")
    save(a.out/"manifest.json",manifest); results=[]
    for name,mode,point,oracle in CASES:
        for rep in range(1,4):
            d=a.out/f"{name}-r{rep}";d.mkdir()
            ident=uuid.uuid4().bytes; tag=int.from_bytes(ident[:3],"big")>>1
            if not tag: raise RuntimeError("zero uuid tag")
            target=(tag<<40)|2
            db=d/"db.img";sh=d/"shadow.img";blank(db,16);blank(sh,16)
            seed=guest(a.stage,d/"seed",3,0,0,0,8,0,ident,target,db,sh)
            m=re.search(r"WP2 SEED PASS ticket=(\d+)",seed)
            if not m: raise RuntimeError("seed ticket missing")
            target=int(m.group(1))+1
            crash=stop_guest(a,d/"stop",mode,8,ident,target,db,sh)
            if f"[wp2-hook] STOP point={point}" not in crash: raise RuntimeError("wrong stop point")
            digest=sha(sh);sparse(sh,db)
            verify=guest(a.stage,d/"verify",1,0,0,0,8,int(oracle=="NEW"),ident,target,db,sh)
            if "WP2 VERIFY PASS" not in verify: raise RuntimeError("oracle failed")
            r=dict(case=name,repeat=rep,oracle=oracle,target=target,shadow_sha256=digest,
                   stop_log_sha256=sha(d/"stop"/"serial.log"),verify_log_sha256=sha(d/"verify"/"serial.log"),result="PASS")
            save(d/"result.json",r);results.append(r)
            for f in (db,sh,d/"stop"/"selector.img",d/"seed"/"selector.img",d/"verify"/"selector.img"):
                f.unlink(missing_ok=True)
            print(name,rep,"PASS",flush=True)
    save(a.out/"results.json",results)
if __name__=="__main__": main()