# CCF-C full-paper evaluation after D13

## Verdict

The evidence now supports a focused CCF-C full-paper claim about crash-safe, ticketed multi-file durability with measured contention and an explicit baseline. The result is not yet a complete systems evaluation because the matched latency experiment is one run per mode, uses SMP=2, and does not include device-level request counters.

## Updated assessment

- Correctness is strong for the tested path. CE_GROUP and CE_PER_INODE both complete four scheduled callers and leave all eight files in a uniform NEW generation.
- Performance is publishable as a trade-off. CE_GROUP improves p50 by 11.9% on the disjoint workload, while its p95 is 15.8% higher. The earlier overlap result also shows a severe contention tail of about 394 ms.
- Novelty is best framed as a system-level durability protocol that carries a transaction ticket from the application marker through conflict checking, grouped persistence, and crash recovery. The evidence supports this narrower claim.
- Reproducibility is good for the current scope. Fresh-image scripts, selectors, raw logs, and exact guest configuration are preserved.

## Remaining CCF-C gaps

1. Repeat D13 at least three times per mode and report confidence intervals or min/median/max.
2. Add block request and flush counters to the matched concurrent probe.
3. Investigate and either fix or formally bound the overlapping CE_PER_INODE noncompletion.
4. Repeat the fair workload on stable SMP=4 or explain why the supported evaluation target is SMP=2.
5. Add an external workload or filesystem baseline before making broad performance claims.

## Current publication assessment

With the present evidence, the project is a plausible CCF-C full-paper candidate in the systems or storage area. Acceptance is not assured. The main risks are the one-run baseline, the SMP=4 startup instability, and the absence of physical-device or external filesystem validation.
