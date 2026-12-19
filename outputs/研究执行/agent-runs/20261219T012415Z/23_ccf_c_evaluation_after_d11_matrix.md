# CCF-C full-paper evaluation after D11 repeat matrix

## Verdict

The concurrency gap is now substantially reduced. Four fresh-image runs across SMP=2 and SMP=4 all preserve a uniform generation under overlapping commit competition. This is enough to support a focused CCF-C systems-paper claim about conflict-safe cross-inode durability, subject to the remaining fault-model limitations.

## Updated assessment

- Correctness: strong for the tested overlap shape. The two-task rendezvous completed in all four runs. One ticket was rejected and one committed every time. No mixed generation appeared.
- Performance: partial-risk. The concurrency test establishes safety behavior but does not measure lock wait time or throughput under contention. The D09 latency tradeoff remains.
- Novelty: clearer. The contribution combines ticket validation, conflict rejection, cross-inode recovery, and an application marker invariant.
- Reproducibility: strong for this matrix. Fresh images, SMP settings, scripts, and four raw logs are preserved.

## Remaining CCF-C blockers

1. Add a four-caller stress case with more overlap shapes.
2. Measure contention latency and throughput under SMP=2 and SMP=4.
3. Keep QEMU durable-shadow and absence of physical power-loss testing explicit.

## Next step

Add the four-caller contention benchmark and collect p50, p95, commit rejection count, and final-generation consistency.
