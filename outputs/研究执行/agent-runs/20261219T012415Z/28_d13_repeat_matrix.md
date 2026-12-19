# D13 repeated matched baseline matrix

## Protocol

Three fresh-image runs per mode. The workload is the disjoint eight-file, four-caller workload on QEMU SMP=2. The probe now captures low-level write requests, write sectors, flush requests, and successful flushes before the final readback.

## Per-run results

| mode | run | p50 us | p95 us | c_wreq | c_wsec | d_wreq | d_wsec | d_flush | verdict |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| CE_GROUP | 1 | 194561 | 324790 | 664 | 1152 | 88 | 576 | 8 | PASS |
| CE_GROUP | 2 | 197673 | 870740 | 664 | 1152 | 88 | 576 | 8 | PASS |
| CE_GROUP | 3 | 179218 | 301680 | 664 | 1152 | 88 | 576 | 8 | PASS |
| CE_PER_INODE | 1 | 202233 | 264652 | 712 | 1232 | 96 | 616 | 16 | PASS |
| CE_PER_INODE | 2 | 194293 | 251994 | 712 | 1232 | 96 | 616 | 16 | PASS |
| CE_PER_INODE | 3 | 198130 | 257759 | 712 | 1232 | 96 | 616 | 16 | PASS |

## Summary

- CE_GROUP p50 median: 194561 us, range 179218–197673 us
- CE_PER_INODE p50 median: 198130 us, range 194293–202233 us
- CE_GROUP p50 median improvement: 1.8%
- CE_GROUP p95 median: 324790 us
- CE_PER_INODE p95 median: 257759 us
- CE_GROUP p95 median increase: 26.0%
- CE_GROUP reduced low-level write requests by 6.7%
- CE_GROUP reduced low-level write sectors by 6.5%
- CE_GROUP reduced device write requests by 8.3%
- CE_GROUP reduced device write sectors by 6.5%
- CE_GROUP reduced flush requests by 50%

Every run reached four ready workers and four completed workers. All eight files were NEW and all verdicts were PASS. The device counters are stable across the three runs, while latency has a much wider tail in CE_GROUP, especially in run 2.

## Interpretation

The result supports a device-work reduction claim and a tail-latency trade-off claim. It does not support a blanket latency improvement claim. CE_GROUP coalesces persistence barriers, while the serialized group commit path can produce a long tail under concurrent callers.

## Scope limits

This is a QEMU durable-shadow experiment on SMP=2. It uses four scheduled kernel workers and two hardware threads. The result does not establish behavior on a physical storage device or on a stable SMP=4 boot.

One initial CE_PER_INODE run stopped after OpenSBI before kernel output. It was terminated by its exact image path and rerun. The three rows reported above are the three completed PASS runs. The startup interruption is an environment-stability limitation and is not counted as a transaction failure.
