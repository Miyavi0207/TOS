# D11 SMP concurrent overlap probe

## Goal

Run two independent kernel tasks on QEMU SMP=2. Worker A updates inodes 0 and 1 with ticket `0xD11_0002`. Worker B updates overlapping inodes 0 and 2 with ticket `0xD11_0003`. Both workers write before a shared rendezvous and enter `dbfs_ce_commit_group` concurrently.

## Result

The guest reports `SMP: 2` and the D11 selector passes.

```text
[d11] seed=true spawn_a=true spawn_b=true workers_run_concurrently=true
[d11] worker=0 READY setup_ok=true
[d11] worker=1 READY setup_ok=true
[d11] smp_expected=2 seed=true ready=2 done=2 result_a=2 result_b=1 classes=NEW/NEW/NEW uniform=true VERDICT=PASS
```

Both workers reached the barrier and returned. One overlapping commit was rejected while the other committed. The final readback of all three inodes was uniform NEW, with no mixed generation.

## Reproduction

```bash
make compile FEATURES='qemu,talloc,fat,dbfs_selftest,dbfs_persist,fsync_test'
bash tools/run_d11_smp_overlap.sh
```

The script creates fresh images and starts QEMU with `SMP=2`. The raw serial log is in `raw/D11-smp-overlap/d11.log`.

## Boundary

This is one fresh-image SMP=2 run. It does not yet cover SMP=4, repeated scheduling permutations, or a concurrent crash injection. The result also demonstrates a conflict outcome, so the paper must describe the commit API's rejection behavior under overlap.
