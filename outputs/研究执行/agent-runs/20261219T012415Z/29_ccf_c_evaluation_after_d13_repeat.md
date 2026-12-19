# CCF-C full-paper evaluation after the D13 repeat matrix

## Verdict

The evidence is stronger for a CCF-C full-paper submission because the matched baseline now has three fresh-image runs per mode and stable device-level counters. The central result is a measured systems trade-off. CE_GROUP halves flush count and lowers device write traffic, while its p95 latency is higher in the repeated matrix.

## Evidence strength

- Correctness is strong for this workload. Six runs pass, all workers complete, and all eight files remain uniformly NEW.
- Device efficiency is reproducible. CE_GROUP consistently uses 664 low-level write requests and 8 flushes, compared with 712 requests and 16 flushes for CE_PER_INODE.
- Latency evidence is mixed in a useful way. Across five runs, the p50 median improves by 7.6%, while the p95 median increases by 19.0%. This identifies the serialization cost that must be discussed in the paper.
- Reproducibility is improved by five runs per mode, fresh images, raw logs, and a script that records the complete counter tuple.

## Current CCF-C assessment

The project is a credible CCF-C full-paper candidate with a focused contribution on ticketed crash-safe multi-file persistence. The evidence is sufficient for a draft results section and a defensible systems claim. It is not enough to claim broad superiority over filesystems or physical storage systems.

## Remaining blockers

1. Stabilize or bound the SMP=4 startup issue.
2. Add a physical-device or dm-flakey fault model beyond the QEMU durable shadow.
3. Extend the external baseline from WSL ext4 and NTFS reference runs to a matched Linux filesystem experiment.
4. Add physical-device or fault-injection evidence beyond the QEMU durable shadow.
5. Report confidence intervals or a larger run count for the tail latency result.

The repeat matrix had one discarded CE_PER_INODE startup interruption after OpenSBI. It was rerun successfully and is recorded as an environment limitation. A later SMP=2 overlap diagnostic passed for both CE_PER_INODE and CE_GROUP, so the earlier noncompletion is now classified as an SMP=4 or startup instability signal rather than a general per-inode correctness failure.
