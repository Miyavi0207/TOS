#!/usr/bin/env python3
"""Boot the production ABI E2E test on isolated images."""
import argparse, pathlib, subprocess, time

p = argparse.ArgumentParser()
p.add_argument("--stage", type=pathlib.Path, required=True)
a = p.parse_args()
out = a.stage / "smoke-v2"
out.mkdir(exist_ok=False)
sel, db = out/"selector.img", out/"db.img"
with sel.open("xb") as f: f.truncate(128 * 1024 * 1024)
with db.open("xb") as f: f.truncate(16 * 1024 * 1024)
subprocess.run(["mkfs.vfat","-I","-F","32",str(sel)],check=True)
cmd = ["qemu-system-riscv64","-M","virt","-bios","default","-kernel",str(a.stage/"kernel"),
       "-nographic","-monitor","none","-serial","stdio","-initrd",str(a.stage/"initrd.gz"),
       "-append","rdinit=/init","-smp","1","-m","1024M",
       "-drive",f"file={sel},if=none,format=raw,id=x0","-device","virtio-blk-device,drive=x0",
       "-drive",f"file={db},if=none,format=raw,id=x1,cache=directsync","-device","virtio-blk-device,drive=x1"]
log=out/"serial.log"
with log.open("wb") as f:
    proc=subprocess.Popen(cmd,stdout=f,stderr=subprocess.STDOUT)
    try:
        deadline=time.monotonic()+180
        while time.monotonic()<deadline and proc.poll() is None:
            data=log.read_bytes()
            if b"DBFS_GROUP_SYSCALL_E2E PASS v2" in data or b"DBFS_V2 FAIL" in data or b"panicked at" in data: break
            time.sleep(.25)
    finally:
        if proc.poll() is None: proc.kill()
        proc.wait()
text=log.read_text(errors="replace")
if "DBFS_GROUP_SYSCALL_E2E PASS v2" not in text or "DBFS_V2 FAIL" in text or "panicked at" in text:
    raise SystemExit("FAIL; inspect "+str(log))
print("PASS",log)
