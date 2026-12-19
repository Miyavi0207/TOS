# D11 SMP concurrency repeat matrix

## Matrix

| Run | QEMU SMP | Verdict | Result A | Result B | Final classes |
|---|---:|---|---:|---:|---|
| smp2_r1 | 2 | PASS | rejected | committed | NEW/NEW/NEW |
| smp2_r2 | 2 | PASS | rejected | committed | NEW/NEW/NEW |
| smp2_r3 | 2 | PASS | rejected | committed | NEW/NEW/NEW |
| smp4_r1 | 4 | PASS | rejected | committed | NEW/NEW/NEW |

Every run reported `ready=2`, `done=2`, `uniform=true`, and `VERDICT=PASS`. The raw serial logs are in `raw/D11-smp-matrix`.

## Interpretation

The overlap conflict outcome is deterministic in this matrix. Both workers reach the concurrent rendezvous. One ticket is rejected and the other is committed. The three participating inodes remain in one visible generation.

## Reproduction

```bash
make compile FEATURES='qemu,talloc,fat,dbfs_selftest,dbfs_persist,fsync_test'
bash tools/run_d11_smp_matrix.sh
```

The script creates fresh DBFS and shadow images for each run. It executes three SMP=2 runs and one SMP=4 run.

## Boundary

This matrix covers one overlap shape and one scheduling order per fresh run. It does not yet vary the winner, use four independent callers, or inject a crash while both commits are in flight.
