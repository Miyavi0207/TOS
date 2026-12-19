# D07 fair CE_PER_INODE versus CE_GROUP benchmark

The same fresh-image workload wrote one 4 KiB value to each of eight independent DBFS files. `CE_PER_INODE` called fsync on each file. `CE_GROUP` wrote all eight epochs and published one explicit group ticket. Each mode ran three cold QEMU boots.

| mode | mean write bytes | mean write requests | mean sectors | mean flushes | mean latency | pass |
|---|---:|---:|---:|---:|---:|---:|
| CE_PER_INODE | 319,488 B | 104 | 624 | 16 | 1,265,496 us | 3/3 |
| CE_GROUP | 276,992 B | 77 | 541 | 2 | 1,108,818 us | 3/3 |

Relative to `CE_PER_INODE`, `CE_GROUP` reduced write bytes by **13.3%**, write requests by **26.0%**, flushes by **87.5%**, and mean measured latency by **12.38%**. All six runs passed write, commit and readback checks.

This is a fair microbenchmark for the explicit group handoff. It does not yet represent a user-level application transaction, concurrency, or a physical storage device. The current counter reports `commits=8` in both modes because the CE statistic is per epoch. The device flush and request counters are the primary group-boundary measurements here.
