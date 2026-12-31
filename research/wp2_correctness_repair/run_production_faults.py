#!/usr/bin/env python3
"""Calibrate, freeze and run WP2 production-ABI durable-shadow cases."""
import argparse, concurrent.futures, gzip, hashlib, json, os, pathlib, re, shutil, struct, subprocess, time, uuid
from inspect_shadow_meta import inspect

def sha(p):
    h=hashlib.sha256()
    with open(p,"rb") as f:
        for b in iter(lambda:f.read(1048576),b""): h.update(b)
    return h.hexdigest()
def canonical(obj):
    return hashlib.sha256(json.dumps(obj,sort_keys=True,separators=(",",":")).encode()).hexdigest()
def save(p,obj): p.write_text(json.dumps(obj,indent=2,sort_keys=True)+"\n")
def load(p): return json.loads(p.read_text())
def sparse(src,dst):
    subprocess.run(["cp","--sparse=always",str(src),str(dst)],check=True)
def blank(p,n):
    with p.open("xb") as f: f.truncate(n*1048576)
def cpio_entry(name,data,mode,ino):
    nb=name.encode()+b"\0"
    fields=[ino,mode,0,0,1,0,len(data),0,0,0,0,len(nb),0]
    header=b"070701"+b"".join(f"{v:08x}".encode() for v in fields)
    out=header+nb
    out+=bytes((-len(out))%4)
    out+=data
    return out+bytes((-len(out))%4)
def initrd(path,elf,mode,site,op,value,k,expected,ident,ticket):
    cfg=bytearray(32)
    cfg[0:3]=bytes([mode,site,op]); cfg[3:5]=value.to_bytes(2,"big")
    cfg[5:7]=bytes([k,expected]); cfg[8:24]=ident; cfg[24:32]=ticket.to_bytes(8,"big")
    entries=[(".",b"",0o40755),("tests",b"",0o40755),
             ("init",b"#!/bin/sh\n",0o100755),("tests/init",elf,0o100755),
             ("tests/wp2.cfg",bytes(cfg),0o100644),("TRAILER!!!",b"",0)]
    data=b"".join(cpio_entry(n,d,m,i+1) for i,(n,d,m) in enumerate(entries))
    path.write_bytes(gzip.compress(data,mtime=0))
def _guest_once(stage,folder,mode,site,op,value,k,expected,ident,ticket,db,shadow):
    folder.mkdir(parents=True,exist_ok=False)
    initrd(folder/"initrd.gz",(stage/"wp2_fault_e2e").read_bytes(),mode,site,op,value,k,expected,ident,ticket)
    sparse(stage/"selector.img",folder/"selector.img")
    cmd=["qemu-system-riscv64","-M","virt","-bios","default","-kernel",str(stage/"kernel"),
         "-nographic","-monitor","none","-serial","stdio","-initrd",str(folder/"initrd.gz"),
         "-append","rdinit=/init","-smp","2","-m","1024M",
         "-drive",f"file={folder/'selector.img'},if=none,format=raw,id=x0","-device","virtio-blk-device,drive=x0",
         "-drive",f"file={db},if=none,format=raw,id=x1,cache=directsync","-device","virtio-blk-device,drive=x1",
         "-drive",f"file={shadow},if=none,format=raw,id=x2,cache=directsync","-device","virtio-blk-device,drive=x2"]
    save(folder/"command.json",cmd)
    marker={0:b"[crash] FAULT_INJECT",1:b"WP2 VERIFY PASS",2:b"WP2 CLEAN PASS",3:b"WP2 SEED PASS"}[mode]
    log=folder/"serial.log"
    with log.open("wb") as f:
        proc=subprocess.Popen(cmd,stdin=subprocess.DEVNULL,stdout=f,stderr=subprocess.STDOUT)
        try:
            started=time.monotonic(); deadline=started+240
            while time.monotonic()<deadline:
                try: data=log.read_bytes()
                except OSError as e:
                    if e.errno in (11,61): time.sleep(.1); continue
                    raise
                pos=data.find(marker)
                if pos>=0 and b"\n" in data[pos:]: break
                if b"Init task success" not in data and time.monotonic()-started > 15: break
                if proc.poll() is not None or b"WP2 FAIL" in data or b"panicked at" in data: break
                time.sleep(.2)
        finally:
            if proc.poll() is None: proc.kill()
            proc.wait()
    text=log.read_text(errors="replace")
    if marker.decode() not in text and "Init task success" not in text:
        raise BootFailure("startup failed: "+str(log))
    if marker.decode() not in text or "WP2 FAIL" in text or "WP2 VERIFY FAIL" in text or "panicked at" in text:
        raise RuntimeError("guest failed: "+str(log))
    return text
class BootFailure(RuntimeError): pass

def guest(stage,folder,mode,site,op,value,k,expected,ident,ticket,db,shadow):
    # Only retry failures before the guest reports Init task success. Restore
    # both disks before retrying and retain every failed startup log.
    dbbase=db.with_suffix(".bootbase"); shbase=shadow.with_suffix(".bootbase")
    sparse(db,dbbase); sparse(shadow,shbase)
    try:
        for attempt in range(1,9):
            try:
                return _guest_once(stage,folder,mode,site,op,value,k,expected,ident,ticket,db,shadow)
            except BootFailure:
                folder.rename(folder.with_name(folder.name+f"-bootfail-{attempt}"))
                if attempt == 8: raise
                sparse(dbbase,db); sparse(shbase,shadow)
                print(f"BOOT_RETRY {folder} attempt={attempt}",flush=True)
    finally:
        dbbase.unlink(missing_ok=True); shbase.unlink(missing_ok=True)
def layout(page):
    a=struct.unpack_from("<III",page,32); b=struct.unpack_from("<QQQQQQ",page,48)
    valid=page[8]==3 and hashlib.sha3_256(struct.pack(">IIIQQQQQQ",*a,*b)).digest()==page[96:128]
    return {"valid":valid,"tx_id":b[5],"root":b[1],"page_size":b[0]}
def prove(before,after,log):
    old=before.read_bytes()[:8192]; new=after.read_bytes()[:8192]
    tail=log.split("WP2 BEFORE_COMMIT",1)
    if len(tail)!=2: raise ValueError("missing commit marker")
    bars=[{"sectors":int(n),"lba":int(l)} for n,l in re.findall(r"\[crash\] bar seq=\d+ sectors=(\d+) first_pending_lba=(\d+)",tail[1])]
    meta=[b for b in bars if b["sectors"]>0 and b["lba"]<16]
    data=[b for b in bars if b["sectors"]>0 and b["lba"]>=16]
    if not meta or not data: raise ValueError("missing data/meta barrier trace")
    lba=meta[-1]["lba"]
    if lba not in (0,8): raise ValueError("meta first sector is not page-aligned")
    slot=lba//8; off=slot*4096
    old_pages=[layout(old[i:i+4096]) for i in (0,4096)]
    new_pages=[layout(new[i:i+4096]) for i in (0,4096)]
    old_root=max(p["tx_id"] for p in old_pages if p["valid"])
    new_root=max(p["tx_id"] for p in new_pages if p["valid"])
    if not new_pages[slot]["valid"] or new_pages[slot]["tx_id"]!=new_root or new_root<=old_root:
        raise ValueError("target meta is not the newest valid root")
    torn={}
    for n in (16,64,96,256,512):
        pages=bytearray(old)
        pages[off:off+n]=new[off:off+n]
        probes=[layout(pages[i:i+4096]) for i in (0,4096)]
        winner=max(p["tx_id"] for p in probes if p["valid"])
        torn[str(n)]={"target_valid":probes[slot]["valid"],"selected":"NEW" if winner==new_root else "OLD"}
    return {"target_slot":slot,"first_meta_lba":lba,"data_barriers":data,"meta_barriers":meta,
            "before_pages":old_pages,"after_pages":new_pages,"simulated_prefix":torn,
            "meta_offset":off,"critical_hash_offset_in_page":96,"page_bytes":4096,"sector_bytes":512}
def freeze(a):
    stage=a.stage; work=stage/"calibration"; work.mkdir(exist_ok=False)
    blank(stage/"selector.img",128)
    subprocess.run(["mkfs.vfat","-I","-F","32",str(stage/"selector.img")],check=True)
    proofs={}; seeds={}
    for k in (2,4,8,16):
        d=work/f"k{k}"; d.mkdir()
        ident=uuid.uuid4().bytes
        while int.from_bytes(ident[:3],"big")>>1==0: ident=uuid.uuid4().bytes
        tag=int.from_bytes(ident[:3],"big")>>1; ticket=(tag<<40)|2
        db=d/"seed-db.img"; sh=d/"seed-shadow.img"; blank(db,16); blank(sh,16)
        guest(stage,d/"seed-boot",3,0,0,0,k,0,ident,ticket,db,sh)
        sparse(sh,db)
        seed_hash=sha(sh)
        clean_db=d/"clean-db.img"; clean_sh=d/"clean-shadow.img"
        sparse(sh,clean_db); sparse(sh,clean_sh)
        log=guest(stage,d/"clean-boot",2,0,0,0,k,0,ident,ticket,clean_db,clean_sh)
        proof=prove(sh,clean_sh,log)
        proof.update({"seed_sha256":seed_hash,"clean_sha256":sha(clean_sh),
                      "trace_sha256":sha(d/"clean-boot"/"serial.log")})
        proofs[str(k)]=proof
        seeds[k]={"uuid":ident.hex(),"ticket":ticket,"path":str(sh.relative_to(stage)),"sha256":seed_hash}
    save(work/"layout-proof.json",proofs)
    specs=[("C4-DATA-KEEP-1SEC",1,1,1,"OLD",(2,4,8,16),3),
           ("C4-DATA-KEEP-4SEC",1,1,4,"OLD",(2,4,8,16),3),
           ("C5-TEAR-16",2,2,16,"OLD",(8,),10),
           ("C5-TEAR-64",2,2,64,"OLD",(8,),10),
           ("C5-TEAR-96",2,2,96,"OLD",(8,),10),
           ("C5-TEAR-256",2,2,256,"NEW",(8,),10),
           ("C6-META-KEEP-1SEC",2,1,1,"NEW",(2,4,8,16),3),
           ("C7-META-PRE-FLUSH-STOP",2,3,0,"OLD",(2,4,8,16),3)]
    configs=[]
    for name,site,op,value,expected,ks,n in specs:
        for k in ks:
            proof=proofs[str(k)]
            if site==1 and proof["data_barriers"][-1]["sectors"]<value:
                raise ValueError("insufficient pending data sectors")
            if site==2 and op in (1,2):
                prefix=str(value if op==2 else 512)
                if proof["simulated_prefix"][prefix]["selected"]!=expected:
                    raise ValueError(f"oracle not proved: {name} k={k}")
            c={"config_id":name,"schema_version":"v1.3","k":k,"smp":2,
               "site":site,"operation":op,"value":value,"expected_oracle":expected,
               "expected_status":int(expected=="NEW"),"repeats":n if k!=8 else max(n,10) if name.startswith(("C6","C7")) else n,
               "coverage_role":"historical_reproduction" if value==256 else "targeted_tear" if op==2 else "stop_before_flush" if op==3 else "barrier_keep",
               "seed":seeds[k],"meta_layout_verification_sha256":sha(work/"layout-proof.json"),
               "oracle_status":"frozen"}
            configs.append({"config":c,"config_sha256":canonical(c)})
    inputs={"kernel":sha(stage/"kernel"),"app":sha(stage/"wp2_fault_e2e"),
            "selector":sha(stage/"selector.img"),"runner":sha(pathlib.Path(__file__)),
            "qemu":subprocess.check_output(["qemu-system-riscv64","--version"],text=True).splitlines()[0]}
    save(stage/"fault-manifest.json",{"scope":"production syscall C4-C7 durable-shadow",
         "inputs":inputs,"configs":configs,"proof_sha256":sha(work/"layout-proof.json")})
    print("FROZEN",sha(stage/"fault-manifest.json"),flush=True)
def run(a):
    stage=a.stage; manifest=load(stage/"fault-manifest.json")
    actual={"kernel":sha(stage/"kernel"),"app":sha(stage/"wp2_fault_e2e"),
            "selector":sha(stage/"selector.img"),"runner":sha(pathlib.Path(__file__)),
            "qemu":subprocess.check_output(["qemu-system-riscv64","--version"],text=True).splitlines()[0]}
    if actual!=manifest["inputs"]: raise ValueError("input hashes changed")
    if sha(stage/"calibration"/"layout-proof.json")!=manifest["proof_sha256"]: raise ValueError("proof changed")
    out=stage/"formal"; out.mkdir(exist_ok=False)
    tasks=[]
    for entry in manifest["configs"]:
        c=entry["config"]
        if canonical(c)!=entry["config_sha256"] or c["oracle_status"]!="frozen": raise ValueError("unfrozen config")
        if sha(stage/c["seed"]["path"])!=c["seed"]["sha256"]: raise ValueError("seed changed")
        for rep in range(1,c["repeats"]+1): tasks.append((c,entry["config_sha256"],rep))
    def one(item):
        c,h,rep=item; k=c["k"]; seed=c["seed"]; ident=bytes.fromhex(seed["uuid"]); ticket=seed["ticket"]
        d=out/f"{c['config_id']}-k{k}-r{rep}"; d.mkdir()
        db=d/"db.img"; sh=d/"shadow.img"
        sparse(stage/seed["path"],db); sparse(stage/seed["path"],sh)
        log=guest(stage,d/"crash",0,c["site"],c["operation"],c["value"],k,c["expected_status"],ident,ticket,db,sh)
        fault=re.search(r"\[crash\] FAULT_INJECT[^\n]*",log).group()
        lba=int(re.search(r"first_pending_lba=(\d+)",fault).group(1)) if c["operation"]!=3 else None
        if lba is not None and ((c["site"]==1 and lba<16) or (c["site"]==2 and lba!=load(stage/"calibration"/"layout-proof.json")[str(k)]["first_meta_lba"])):
            raise ValueError("fault target mismatch "+str(d))
        if c["operation"]==2 and f"tear_bytes={c['value']} " not in fault: raise ValueError("wrong tear")
        if c["operation"]==1 and f"this_flush_sectors={c['value']} " not in fault: raise ValueError("wrong keep")
        if c["operation"]==3 and "PRE_FLUSH" not in fault: raise ValueError("wrong preflush")
        shadow_hash=sha(sh); sparse(sh,db)
        verify=guest(stage,d/"verify",1,0,0,0,k,c["expected_status"],ident,ticket,db,sh)
        result={"config_id":c["config_id"],"config_sha256":h,"config_oracle_status":"frozen",
                "k":k,"repeat":rep,"fault":fault,"shadow_at_crash_sha256":shadow_hash,
                "verify_log_sha256":sha(d/"verify"/"serial.log"),"result":"PASS"}
        save(d/"result.json",result); print(d.name,"PASS",flush=True); return result
    results=[]; errors=[]
    with concurrent.futures.ThreadPoolExecutor(max_workers=a.jobs) as pool:
        futures={pool.submit(one,t):t for t in tasks}
        for f in concurrent.futures.as_completed(futures):
            try: results.append(f.result())
            except Exception as e: errors.append(str(e)); print("FAIL",e,flush=True)
    save(out/"results.json",{"manifest_sha256":sha(stage/"fault-manifest.json"),"results":results,"errors":errors})
    if errors: raise SystemExit(1)
if __name__=="__main__":
    p=argparse.ArgumentParser(); p.add_argument("action",choices=["freeze","run"])
    p.add_argument("--stage",type=pathlib.Path,required=True);p.add_argument("--jobs",type=int,default=2)
    a=p.parse_args()
    if a.jobs<1: p.error("jobs must be positive")
    (freeze if a.action=="freeze" else run)(a)
