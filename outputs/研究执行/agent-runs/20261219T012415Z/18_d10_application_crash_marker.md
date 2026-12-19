# D10 application crash-marker recovery

## Goal

The D09 logical transaction updates eight data files and one commit-marker file. D10 injects a crash at the data barrier and at the metadata commit barrier, then restores the durable shadow image and boots an independent verifier.

## Matrix

| Case | Crash selector | Verify selector | Expected state | Result |
|---|---:|---:|---|---|
| data barrier | 138 | 139 | all nine members OLD, no valid NEW ticket | PASS |
| metadata commit barrier | 140 | 141 | all nine members NEW, valid group ticket | PASS |

## Observed verifier output

- `APP_DATA`: `classes=OLD/OLD/OLD/OLD/OLD/OLD/OLD/OLD/OLD marker=true ticket_valid=false expect=OLD VERDICT=PASS`
- `APP_META`: `classes=NEW/NEW/NEW/NEW/NEW/NEW/NEW/NEW/NEW marker=true ticket_valid=true expect=NEW VERDICT=PASS`

The marker is included in the same nine-inode group. There is no mixed generation in either recovery result.

## Reproduction

Run from `source/Alien-main` after building with `fsync_test` and `dbfs_persist` enabled.

```bash
make compile FEATURES='qemu,talloc,fat,dbfs_selftest,dbfs_persist,fsync_test'
bash tools/run_d10_application_crash_marker.sh
```

Raw QEMU logs and pre-restore hashes are in `raw/D10-application-crash-marker`.

## Boundary

This is a QEMU durable-shadow experiment. It models a crash by restoring the shadow disk and does not establish behavior on a physical power-loss device. The guest used one hart, so it also does not establish concurrent multi-hart isolation.
