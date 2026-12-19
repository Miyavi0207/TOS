# CCF-C full-paper evaluation after the D13 repeat matrix

## Verdict

The evidence is stronger for a CCF-C full-paper submission because the matched baseline now has three fresh-image runs per mode and stable device-level counters. The central result is a measured systems trade-off. CE_GROUP halves flush count and lowers device write traffic, while its p95 latency is higher in the repeated matrix.

## Evidence strength

- Correctness is strong for this workload. Six runs pass, all workers complete, and all eight files remain uniformly NEW.
- Device efficiency is reproducible. CE_GROUP consistently uses 664 low-level write requests and 8 flushes, compared with 712 requests and 16 flushes for CE_PER_INODE.
- Latency evidence is mixed in a useful way. The p50 median improves by only 1.8%, while the p95 median increases by 26.0%. This identifies the serialization cost that must be discussed in the paper.
- Reproducibility is improved by three runs per mode, fresh images, raw logs, and a script that records the complete counter tuple.

## Current CCF-C assessment

The project is a credible CCF-C full-paper candidate with a focused contribution on ticketed crash-safe multi-file persistence. The evidence is sufficient for a draft results section and a defensible systems claim. It is not enough to claim broad superiority over filesystems or physical storage systems.

## Remaining blockers

1. Repeat the overlap case and explain the CE_PER_INODE noncompletion.
2. Stabilize or bound the SMP=4 startup issue.
3. Add an external filesystem baseline such as FAT32 or a host filesystem with the same workload.
4. Add physical-device or fault-injection evidence beyond the QEMU durable shadow.
5. Report confidence intervals or a larger run count for the tail latency result.

The repeat matrix had one discarded CE_PER_INODE startup interruption after OpenSBI. It was rerun successfully and is recorded as an environment limitation.
