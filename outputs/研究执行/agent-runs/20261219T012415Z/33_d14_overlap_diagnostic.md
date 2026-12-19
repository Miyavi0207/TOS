# D14 overlap diagnostic

## Results

Both runs use fresh images and SMP=2.

| mode | layout | committed | rejected | p50 us | p95 us | c_wreq | d_flush | classes | verdict |
|---|---|---:|---:|---:|---:|---:|---:|---|---|
| CE_GROUP | OVERLAP | 1 | 3 | 16 | 289638 | 166 | 2 | NEW×5 | PASS |
| CE_PER_INODE | OVERLAP | 4 | 0 | 94338 | 255664 | 445 | 10 | NEW×5 | PASS |

The group mode rejects three overlapping tickets and commits one winner. The per-inode baseline completes all four callers because it has no group conflict decision. Both paths leave a uniform final generation.

## Diagnosis boundary

An earlier CE_PER_INODE overlap attempt did not complete under an unstable SMP=4 boot. The SMP=2 diagnostic passes, so the evidence does not support claiming a general CE_PER_INODE deadlock. The remaining issue is SMP=4 startup or scheduling instability and requires a stable four-hart environment for isolation.

Raw logs are stored under `raw/D14-overlap-diagnostic`.
