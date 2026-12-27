# M33 durable-shadow regression result

Date: 2026-12-27

Kernel: `source/Alien-main/kernel-qemu`, built with `qemu,talloc,fat,dbfs_persist,fsync_test`

## Results

| Category | Result |
|---|---:|
| CE-ON power-cut cases | 5/5 PASS |
| CE recovery selectors | 8/8 PASS |
| Two-key transaction atomicity | 5/5 PASS |
| Group commit durable ticket | 1/1 PASS |
| Cross-inode crash cases | 2/2 PASS |
| **Total** | **21/21 PASS** |

Power-cut outcomes were OLD, OLD, OLD, OLD, NEW for the five CE cases. The two-key transaction cases restored OLD_PAIR before commit and NEW_PAIR after commit. The cross-inode data-barrier case restored `a=OLD, b=OLD, ticket=false`. The cross-inode commit-barrier case restored `a=NEW, b=NEW, ticket=true`.

The first matrix wrapper stopped during QEMU cleanup after the cross-inode data-barrier oracle had already reported PASS. The final cross-inode commit-barrier case was rerun with a D-drive-only cleanup wrapper and independently reported PASS. No log contains `panic`, `assertion failed`, `VERDICT=FAIL`, or `RESULT=FAIL`.

## Scope boundary

This is the executable M33 durable-shadow regression matrix. It is evidence for the CE and cross-inode prototype behavior. It is not a formal C4-C7 or E1-E6 production result because the attached Fault Manifest still requires configuration, geometry, offsets, layout, and hashes to be frozen before those experiments are promoted.

Artifacts:

- `D:/Codex/outputs/m33-r2-summary.log`
- `D:/Codex/outputs/m33-cross-commit-focused.log`
- `D:/Codex/outputs/m33-crash-matrix-20261226-r2/logs/`
- `D:/Codex/qemu-shell2.log`
