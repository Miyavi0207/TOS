#!/usr/bin/env python3
"""Matched four-caller per-file fsync baseline on WSL ext4 or mounted NTFS."""
import argparse, json, multiprocessing as mp, os, shutil, statistics, time

CHUNK = b"A" * 4096

def worker(root, round_id, worker_id, barrier, queue):
    names = [os.path.join(root, f"r{round_id}-w{worker_id}-f{j}") for j in range(2)]
    fds = []
    try:
        for name in names:
            fd = os.open(name, os.O_CREAT | os.O_TRUNC | os.O_RDWR, 0o644)
            fds.append(fd)
            os.write(fd, CHUNK)
        barrier.wait()
        t0 = time.perf_counter_ns()
        for fd in fds:
            os.fsync(fd)
        t1 = time.perf_counter_ns()
        queue.put((t1 - t0) / 1000.0)
    finally:
        for fd in fds:
            os.close(fd)
        for name in names:
            try:
                os.unlink(name)
            except FileNotFoundError:
                pass

def run(root, rounds):
    os.makedirs(root, exist_ok=True)
    values = []
    for r in range(rounds):
        barrier = mp.Barrier(4)
        queue = mp.Queue()
        procs = [mp.Process(target=worker, args=(root, r, w, barrier, queue)) for w in range(4)]
        for proc in procs:
            proc.start()
        for proc in procs:
            proc.join()
        vals = [queue.get() for _ in range(4)]
        values.extend(vals)
    ordered = sorted(values)
    p50 = statistics.median(ordered)
    p95 = ordered[max(0, int(len(ordered) * 0.95) - 1)]
    return {"root": root, "rounds": rounds, "samples": len(values),
            "p50_us": p50, "p95_us": p95, "mean_us": statistics.mean(values),
            "min_us": min(values), "max_us": max(values)}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", action="append", required=True,
                    help="filesystem root to test, repeat for multiple mounted filesystems")
    ap.add_argument("--label", action="append", default=[],
                    help="optional label aligned with --root")
    ap.add_argument("--rounds", type=int, default=10)
    args = ap.parse_args()
    rows = []
    for index, root in enumerate(args.root):
        row = run(root, args.rounds)
        if index < len(args.label):
            row["label"] = args.label[index]
        rows.append(row)
    print(json.dumps(rows[0] if len(rows) == 1 else rows, sort_keys=True))

if __name__ == "__main__":
    mp.set_start_method("fork")
    main()
