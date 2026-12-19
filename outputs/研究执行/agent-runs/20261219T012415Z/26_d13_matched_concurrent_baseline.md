# D13 matched concurrent baseline

## Goal

Compare CE_GROUP with a per-inode fsync baseline under the same four-caller workload. Each caller updates two private files, so the eight-file layout removes conflict rejection from the performance comparison while keeping the rendezvous and scheduler conditions identical.

## Protocol

- QEMU durable-shadow configuration with fresh selector, DBFS, and shadow images for each mode
- Guest SMP=2, four kernel worker tasks
- 8 files, 4 KiB per file, 4 callers, 2 files per caller
- All workers wait at a common start point before the commit phase
- CE_GROUP uses one ticketed group commit per caller
- CE_PER_INODE uses one fsync per file
- Recovery check reads all eight files after completion and rejects mixed or missing generations

## Results

| mode | callers | committed | rejected | latencies in us | p50 us | p95 us | final classes | verdict |
|---|---:|---:|---:|---|---:|---:|---|---|
| CE_GROUP | 4 | 4 | 0 | 164015 / 172552 / 173403 / 287044 | 172977 | 287044 | NEW×8 | PASS |
| CE_PER_INODE | 4 | 4 | 0 | 188299 / 194916 / 197847 / 247829 | 196381 | 247829 | NEW×8 | PASS |

Relative to CE_PER_INODE, CE_GROUP reduced p50 latency by 11.9%. Its p95 was 15.8% higher in this run. The benchmark therefore supports a trade-off claim rather than a universal latency improvement claim.

## Correctness observations

Both modes reached `ready=4` and `done=4`. Every file was readable and classified NEW, with no mixed generation. The result is a concurrency correctness check under two hardware threads, not a physical power-loss test.

## Limitations

The fair comparison uses SMP=2 because repeated SMP=4 boots intermittently stalled after OpenSBI before kernel output. Four worker tasks still execute concurrently through the scheduler, but this result should not be described as a stable four-hardware-thread measurement. Selector 144 from the earlier overlapping layout did not complete, so that observation is retained as a separate implementation limitation and is excluded from this matched comparison. The probe does not collect block-request and flush counters, so its performance conclusion is latency-only.

## Raw evidence

- `raw/D13-concurrent-baseline/ce_group_disjoint.log`
- `raw/D13-concurrent-baseline/ce_per_inode_disjoint.log`
- `source/Alien-main/tools/run_d13_concurrent_baseline.sh`
