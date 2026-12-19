# Ablation table

## Application workload ablation

| mode | write bytes | write requests | sectors | flushes | latency us | interpretation |
|---|---:|---:|---:|---:|---:|---|
| CE_OFF | 354816 | 108 | 693 | 27 | 852399 | direct per-file persistence |
| CE_PER_INODE | 354816 | 108 | 693 | 18 | 853070 | epoch buffering without group ticket |
| CE_GROUP | 310784 | 85 | 607 | 2 | 1167377 | ticketed group durability handoff |

CE_GROUP reduces bytes by 12.41%, requests by 21.30%, sectors by 12.41%, and flushes by 92.59% relative to CE_OFF. It increases end-to-end application latency by about 36.95% in this workload.

## Concurrent disjoint ablation

| mode | low-level write requests | device write requests | flushes | p50 median over five runs | p95 median over five runs |
|---|---:|---:|---:|---:|---:|
| CE_PER_INODE | 712 | 96 | 16 | 195891 us | 253386 us |
| CE_GROUP | 664 | 88 | 8 | 181096 us | 301680 us |

This separates device-work savings from application latency. The group path saves barriers and requests while retaining a higher tail under concurrency.
