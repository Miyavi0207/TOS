# D13 SMP=4 stability audit

## Results

| path | attempts | completed | outcome |
|---|---:|---:|---|
| CE_GROUP disjoint selector 145 | 3 | 3 | PASS, all four workers complete, all eight files NEW |
| CE_PER_INODE disjoint selector 146 | 1 | 0 | stopped after OpenSBI with no kernel output |

The three CE_GROUP logs report p50 values 200983, 202565, and 193170 us. All three have `ready=4`, `done=4`, and `VERDICT=PASS`.

## Boundary

The environment can run the four-hart CE_GROUP workload repeatedly. The matched CE_PER_INODE baseline remains on SMP=2 because its SMP=4 boot did not reach the kernel probe. This is an evaluation-environment limitation and a reproducible signal that should be investigated before presenting four-hart per-inode performance.

## Raw evidence

- `raw/D13-SMP4-stability/smp4_r1.log`
- `raw/D13-SMP4-stability/smp4_r2.log`
- `raw/D13-SMP4-stability/smp4_r3.log`
- `raw/D13-SMP4-stability/per_inode.log`
- `raw/D13-SMP4-stability/run_d13_smp4_stability.sh`
