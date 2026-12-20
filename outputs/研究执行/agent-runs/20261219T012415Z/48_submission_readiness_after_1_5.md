# Submission readiness after tasks 1-5

## Improvements completed

- QEMU timer frequency corrected to 10 MHz and stage timing repeated five times per mode.
- CE_PER_INODE SMP4 startup issue diagnosed as `SMP` and `CPU_NUM` build mismatch.
- Correct `SMP=4` builds pass three CE_GROUP and three CE_PER_INODE stability runs.
- External reference script now supports multiple roots and JSON output.
- ext4 and NTFS reference samples were refreshed with 40 samples per root.
- Transaction semantic and compatibility boundaries are documented.
- Full paper draft and artifact appendix are included in `paper/`.

## Current claim status

The defensible paper claim is a database-backed group durability handoff for DBFS2 inode epochs. The implementation freezes epochs, commits file data, inode metadata, space accounting and a durable ticket together, and exposes recovery-decidable OLD/NEW outcomes.

The current evidence supports this claim in the QEMU durable-shadow model. It does not support general ACID isolation, physical power-loss safety or superiority over Linux filesystems.

## Remaining reviewer risks

1. Physical power-loss or dm-flakey evidence is still unavailable.
2. Linux XFS and FAT32 mounted comparisons are blocked by the current WSL mount environment.
3. pjdfstest has permission-related failures and FUSE3 integration is incomplete.
4. SMP8 and larger-scale workload data are absent.

The core CCF-C full-paper package is now internally coherent. The remaining gaps affect external validity and breadth more than the core group durability mechanism.
