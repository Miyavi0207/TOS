# Autonomous research execution status

This directory records the execution of `Codex-Research-Autonomous-Execution-Plan(1).md`.

## Current run

- `agent-runs/20261219T012415Z/00_environment.md` through `07_d05_group_matrix.md`
- D04 ticket validation selector 114 passed in the isolated QEMU source copy.
- D05 expanded cross-inode matrix passed for 4, 8 and 16 inode groups at data and commit metadata barriers, 6/6 cells.

## Evidence boundary

- Results use the QEMU durable-shadow model.
- Each expanded matrix cell currently has one run.
- Physical power loss, torn-sector repetition, application-level transactions, concurrency isolation, fair group-vs-per-inode benchmarking and FUSE3/pjdfstest compatibility remain open.

The run directory preserves raw serial logs and pre-restore hashes. Historical experiment directories were not overwritten.

## WP2 baseline

The [WP2 baseline audit](WP2-基线审计-20261224/WP2_BASELINE_AUDIT.md) records the current implementation gap. The kernel release build passed, while initramfs/QEMU startup is blocked by the missing BusyBox configuration and riscv64-linux-musl-gcc. No C4-C7 fault injection was run because the Fault Manifest remains blocked until configuration freeze.
