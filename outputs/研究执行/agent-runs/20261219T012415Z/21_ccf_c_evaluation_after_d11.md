# CCF-C full-paper evaluation after D11

## Verdict

The concurrency evidence has moved from an open gap to a measured partial result. The project now demonstrates that two kernel tasks can enter overlapping group commit on SMP=2 without producing mixed generations. The current evidence supports a CCF-C full-paper submission after one more concurrency expansion and a careful limitations section.

## Updated assessment

- Correctness: stronger. D11 reaches a real two-task SMP rendezvous. One overlapping ticket is rejected and the other commits. All three inodes read back as NEW.
- Performance: unchanged partial-risk. Group commit still reduces device flush work, while D09 shows higher application commit latency.
- Novelty: defensible as a ticketed cross-inode durability protocol with conflict handling and crash recovery. A claim of general OS-wide transactions remains too broad.
- Reproducibility: near-ready. D11 has a fresh-image script, source selector, build feature list, and raw serial log.

## Remaining CCF-C blockers

1. Repeat D11 across multiple runs and add an SMP=4 case.
2. Record the exact rejection class for the losing overlapping ticket.
3. Keep QEMU durable-shadow and single-device limitations explicit.

## Next step

Run D11 at least three times on SMP=2, then try SMP=4. Use the resulting rejection rate and final-generation checks in the concurrency evaluation table.
