# Submission readiness package

## Scope of the paper claim

The defensible contribution is a database-backed durability handoff for DBFS2 inode epochs. A group ticket, frozen epochs, one JammDB commit, and conservative recovery state connect file data, inode metadata, space accounting, and a durable commit decision.

## Claim and evidence matrix

| claim | evidence | status | wording allowed |
|---|---|---|---|
| Multi-inode durable group commit | D04, D05, D10, D11, D12, D13 | supported | group durability handoff |
| Uniform post-crash generation | D10 application markers and D11/D12 readback | supported in QEMU model | no mixed generation in tested cases |
| Ticket validation and duplicate rejection | selector 114 and D08 | supported for tested inputs | validated ticket contract |
| Device-work reduction | D07, D09, D13 repeat matrix | supported | fewer requests and flushes |
| Tail-latency cost | D12 and D13 repeat matrix | supported | explicit contention trade-off |
| General ACID transactions | no read isolation or namespace transaction proof | unsupported | do not claim general ACID |
| Physical power-loss safety | no physical-device run | unsupported | QEMU durable-shadow model only |
| Superiority to Linux filesystems | no matched Linux ext4/XFS/FAT32 run | unsupported | do not claim external superiority |
| Stable SMP=4 evaluation | CE_GROUP is stable but CE_PER_INODE stops after OpenSBI | partial | use SMP=2 for matched baseline and disclose limit |

## Performance evidence

The internal FAT32-versus-DBFS M5-30 matrix has 30 cold starts and reports latency, IOPS, scaling, sequential bandwidth, and heap peak. The D13 matrix now has five fresh-image runs per mode with four scheduled callers, eight files, block request counters, sector counters, and flush counters. A WSL ext4 and NTFS reference baseline adds 40 per-file fsync samples per backend. These experiments are complementary. M5 is an internal backend trend comparison. D13 is the transaction-path comparison. The WSL runs are reference data and are not presented as a matched Linux filesystem comparison.

## Reviewer-facing limitations

The fault model is QEMU durable-shadow. A first CE_PER_INODE repeat attempt stopped after OpenSBI and was rerun. The five completed CE_PER_INODE rows are all PASS. A later SMP=2 overlap diagnostic passed for both CE_PER_INODE and CE_GROUP. The remaining instability is concentrated in SMP=4 CE_PER_INODE startup and is retained as a limitation rather than hidden from the paper. WSL cannot open the device-mapper driver, so dm-flakey and physical power-loss evidence remain future work.

## CCF-C assessment

The project is ready for an internal CCF-C full-paper draft and has a credible systems contribution. The implementation and evidence package support a focused claim about crash-safe group durability and writeback coalescing. Acceptance is not assured because external filesystem comparison, physical-device validation, and stronger SMP stability are absent.

## Recommended paper structure

1. Motivation from application marker consistency and excessive persistence barriers.
2. DBFS2 design with epoch freeze, ticket validation, and one JammDB commit.
3. Recovery model and explicit QEMU durable-shadow fault boundary.
4. Correctness matrix for data barrier, metadata barrier, overlap, and ticket reuse.
5. D13 matched baseline with latency and device counters.
6. M5-30 backend trend comparison.
7. Limitations and nonclaims.
