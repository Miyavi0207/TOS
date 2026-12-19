# Tail-latency analysis

## Observation

The five-run disjoint matrix shows a p50 median reduction from 195891 us to 181096 us with CE_GROUP. The p95 median rises from 253386 us to 301680 us. In the application workload, CE_GROUP also reduces flushes by 92.59% while increasing end-to-end latency by 36.95%.

## Mechanism-level explanation

The source call graph identifies three contributors.

1. `ce_commit_group` validates every inode while holding the shared `SLICES` state and then serializes the database commit through `COMMIT_LOCK`.
2. `commit_epochs` writes data slices, inode metadata, space accounting, and the group ticket in one JammDB write transaction. The transaction reaches the PRE, metadata, and COMMIT persistence sequence as one critical path.
3. Competing callers wait for the same commit path. This lowers the number of flushes and device requests, while the slowest caller includes lock wait plus the full transaction and device barrier cost.

The measured result supports a trade-off explanation. CE_GROUP improves device work and median latency in the matched disjoint workload. It can increase tail latency when callers contend for the serialized group commit path. The paper should report both effects and avoid claiming a universal latency improvement.

## Validation plan for a later revision

Add timestamps around validation, `COMMIT_LOCK`, JammDB transaction construction, `tx.commit`, and `finish_ok`. That would separate lock wait from device barrier time in the p95 tail.
