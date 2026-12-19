# Preliminary TOS readiness

## Current assessment

The project now has a reproducible cross-inode durability handoff prototype, ticket payload validation, pressure-flush evidence, and a 4/8/16 inode QEMU durable-shadow crash matrix. The strongest defensible contribution is a DBFS2/JammDB cross-inode durability handoff coupled with CE epoch writeback coalescing and a recovery-decidable group ticket.

This is a research-progress assessment, not a submission-ready verdict. The current evidence does not support claims of full ACID transactions, POSIX multi-syscall atomicity, linearizability, physical power-loss safety, or general FUSE3 compatibility.

## Blocking evidence

1. Repeat the expanded crash cells and add torn-sector injection.
2. Test group commit against pressure flush and overlapping groups.
3. Run a fair CE_PER_INODE versus CE_GROUP application workload with equal reset, repetitions and device counters.
4. Add application-level recovery markers and a concurrency/isolation matrix.
5. Complete related work and limitation tables with direct comparisons.
