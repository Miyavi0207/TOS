# CCF-C full-paper evaluation after D12

## Verdict

The project now has a meaningful concurrency performance result in addition to correctness evidence. Four callers on SMP=4 preserve a uniform five-inode generation, while contention produces a severe p95 tail. This strengthens the paper because the tradeoff is measurable and honest.

## Updated assessment

- Correctness: strong for the tested four-way overlap. All callers returned and no mixed generation appeared.
- Performance: mixed and publication-worthy. The benchmark reports p50 31 microseconds and p95 394,467 microseconds. Group commit reduces device work in earlier tests, but contention can create a large tail.
- Novelty: clear enough for a focused systems contribution centered on ticketed conflict-safe durability, recovery, and measured contention behavior.
- Reproducibility: strong for the tested case. The selector, SMP setting, fresh-image script, and raw log are preserved.

## Remaining CCF-C blockers

1. Repeat D12 at least three times.
2. Add a per-inode concurrent baseline with the same four callers.
3. Explain why one overlapping group waits for hundreds of milliseconds and whether that cost is implementation overhead or an intended serialization point.

## Next step

Run a matched CE_PER_INODE versus CE_GROUP concurrent baseline, keeping the same four callers and payloads. Report throughput, p50, p95, flush count, and rejection count.
