# Initial experiment plan

## Phase 1 semantics
- Define CE group commit as atomic durability publication of listed open epochs plus one decision ticket.
- Explicitly exclude isolation, user transaction grouping, namespace atomicity and physical power-loss guarantees.
- Add negative tests for input validation and ticket reuse.

## Phase 2 failure matrix
- Inode counts 2, 4, 8, 16.
- Fault sites data PRE, metadata, commit and pre-flush.
- At least 5 repeats per cell, preserving raw logs and shadow hashes.
- Verify all inodes and ticket agree on OLD or NEW, with no MIXED.

## Phase 3 performance
- Compare CE_PER_INODE and CE_GROUP using equal logical workload, equal image reset, equal repetitions and device counters.
- Report bytes, sectors, requests, flushes, latency, throughput and heap peak.

## Phase 4 concurrency
- Overlapping groups, duplicate members, ticket reuse, pressure flush race and recovery lock contention.

## Phase 5 application workload
- Multi-file logical transaction marker with commit record and recovery oracle.

## Phase 6 paper package
- Claim-evidence matrix, limitations, related work, reproduction guide and readiness assessment.
