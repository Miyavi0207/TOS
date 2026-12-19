# D12 four-caller contention benchmark

## Setup

Four independent kernel tasks run on QEMU SMP=4. Caller `i` updates inode 0 and inode `i+1`, so all four groups overlap at inode 0. Each caller uses a distinct ticket. The five files are seeded OLD before the concurrent phase.

## Result

```text
[d12] workers=4 ready=4 done=4 committed=1 rejected=3
[d12] lat_us=1/2/60/394467 p50_us=31 p95_us=394467
[d12] classes=NEW/NEW/NEW/NEW/NEW uniform=true VERDICT=PASS
```

All four callers reached the rendezvous and returned. One group committed and three were rejected. The final five-inode readback was uniformly NEW.

## Interpretation

The safety invariant held under four-way overlap. The latency distribution is highly skewed. The median is small while the p95 is dominated by one serialized commit waiting roughly 394 ms. This is a contention cost that must be reported in the paper.

## Reproduction

```bash
make compile FEATURES='qemu,talloc,fat,dbfs_selftest,dbfs_persist,fsync_test'
bash tools/run_d12_contention.sh
```

The script creates fresh images and runs selector 143 with QEMU `SMP=4`.

## Boundary

This is one four-caller run. It does not yet repeat the benchmark or compare against a per-inode baseline under the same concurrent workload. The crash model remains QEMU durable-shadow.
