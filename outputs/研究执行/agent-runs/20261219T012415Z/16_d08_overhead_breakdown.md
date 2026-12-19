# D08 group commit overhead breakdown

The D09 application workload was instrumented with separate write and commit timers.

| mode | total us | write phase us | commit phase us |
|---|---:|---:|---:|
| CE_OFF | 768,937 | 761,475 | 7,462 |
| CE_PER_INODE | 773,009 | 954 | 772,055 |
| CE_GROUP | 1,155,332 | 1,336 | 1,153,995 |

The application latency difference comes from the commit phase. The group transaction currently takes about 1.15 s in this run, compared with about 0.77 s for nine per-inode fsyncs. This points to JammDB transaction size, metadata construction or commit-path CPU overhead. Device counters still favor CE_GROUP.
