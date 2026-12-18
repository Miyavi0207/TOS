# CE ON/OFF commit-shape ablation

Three isolated QEMU runs were completed for each existing TAC-1 selector. CE OFF performs eight 4 KiB writes with eight independent commits. CE ON performs the same eight writes as one buffered commit.

| mode | workload | n | write bytes | sectors | requests | flushes | avg_x100 |
|---|---|---:|---:|---:|---:|---:|---:|
| CE_OFF | 8_commits_total | 3 | 311808 | 609 | 97 | 16 | 627 |
| CE_ON | 1_commit_total | 3 | 39424 | 77 | 13 | 2 | 592 |

Relative to the eight-commit CE OFF case, CE ON reduces device bytes by 87.4%, requests by 86.6%, and flushes by 87.5% in this fixed TAC workload.

This is a commit-shape mechanism ablation, not a full dbfs_perf throughput comparison. It uses the existing TAC-1 selectors and QEMU durable-shadow environment.

