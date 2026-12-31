#!/usr/bin/env python3
"""Freeze and replay the scoped legacy regression. This is not the v1.3.2 protocol."""
import argparse, hashlib, json, pathlib, subprocess, sys

def sha(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for block in iter(lambda: f.read(1048576), b""): h.update(block)
    return h.hexdigest()

def canonical(obj):
    return hashlib.sha256(json.dumps(obj, sort_keys=True, separators=(",", ":")).encode()).hexdigest()

def read(p): return json.loads(p.read_text(encoding="utf-8-sig"))
def write(p, obj): p.write_text(json.dumps(obj, indent=2, sort_keys=True) + "\n", encoding="utf-8")

def main():
    p = argparse.ArgumentParser()
    p.add_argument("action", choices=["freeze", "run"])
    p.add_argument("--stage", type=pathlib.Path, required=True)
    p.add_argument("--manifest", type=pathlib.Path, required=True)
    p.add_argument("--out", type=pathlib.Path)
    p.add_argument("--repeats", type=int, default=3)
    p.add_argument("--jobs", type=int, default=3)
    a = p.parse_args()
    runner = pathlib.Path(__file__).with_name("run_formal_matrix.py")
    inputs = {"kernel": sha(a.stage/"kernel"), "initrd": sha(a.stage/"initrd.gz"),
              "runner": sha(runner), "wrapper": sha(pathlib.Path(__file__)),
              "qemu": subprocess.check_output(["qemu-system-riscv64", "--version"], text=True).splitlines()[0]}
    if a.action == "freeze":
        import runpy
        cases = runpy.run_path(str(runner))["CASES"]
        qi = read(a.stage/"qualification"/"inputs.json")
        if qi["kernel_sha256"] != inputs["kernel"] or qi["initrd_sha256"] != inputs["initrd"] or qi["qemu_version"] != inputs["qemu"]:
            raise SystemExit("Qualification inputs do not match")
        if qi["runner_sha256"] != sha(a.stage/"qualification-runner.py"):
            raise SystemExit("Qualification runner changed")
        qual = read(a.stage/"qualification"/"results.json")
        passed = {r["case"] for r in qual if r["result"] == "PASS"}
        if not all(c[0] in passed for c in cases):
            raise SystemExit("qualification incomplete")
        configs = []
        for name, crash, verify, expected, kind, value in cases:
            c = {"id": name, "crash_selector": crash, "verify_selector": verify,
                 "expected": expected, "kind": kind, "value": value,
                 "members": 4, "smp": 1, "model": "QEMU durable-shadow"}
            configs.append({"config": c, "config_sha256": canonical(c)})
        obj = {"scope": "legacy kernel-internal k=4 regression only",
               "formal_v1_3_2_ready": False, "inputs": inputs, "configs": configs,
               "qualification_results_sha256": sha(a.stage/"qualification"/"results.json"),
               "errno_suite": "pb89; not paper E1-E6"}
        write(a.manifest, obj)
        print("Frozen scoped manifest", sha(a.manifest))
        return
    m = read(a.manifest)
    if m["inputs"] != inputs: raise SystemExit("Input hashes or QEMU version changed")
    if any(canonical(x["config"]) != x["config_sha256"] for x in m["configs"]):
        raise SystemExit("Configuration hash mismatch")
    if a.out is None or a.repeats < 1 or a.jobs < 1: raise SystemExit("Invalid run options")
    if sha(a.stage/"qualification"/"results.json") != m["qualification_results_sha256"]:
        raise SystemExit("Qualification results changed")
    command = [sys.executable, str(runner), "--kernel", str(a.stage/"kernel"),
               "--initrd", str(a.stage/"initrd.gz"), "--out", str(a.out),
               "--scope", "full", "--repeats", str(a.repeats), "--jobs", str(a.jobs)]
    subprocess.run(command, check=True)
    write(a.out/"scope-and-provenance.json", {"scope": m["scope"],
          "formal_v1_3_2_ready": False, "manifest_sha256": sha(a.manifest),
          "repeats": a.repeats, "jobs": a.jobs,
          "warning": "E1-E6 names in runner output denote pb89 errno cases only."})
if __name__ == "__main__": main()


