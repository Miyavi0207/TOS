# Semantics and call graph audit

## Call path
1. `dbfs_ce_commit_group` in `_dbfs2_alien/adapter/src/lib.rs` forwards to `dbfs2::ce::ce_commit_group`.
2. `ce_commit_group` validates enabled/nonzero ticket/nonempty inode list, rejects duplicate inode IDs, validates every inode before mutating slots, freezes each open epoch, and calls `commit_epochs`.
3. `commit_epochs` takes `COMMIT_LOCK`, validates database generation, writes all inode slices/size/space accounting and the ticket record in one JammDB write transaction, then calls `tx.commit()`.
4. Success calls `finish_ok` for every epoch. Failure calls `put_back_failed` for every epoch. Unknown outcome freezes each inode epoch as `CommitOutcomeUnknown`, while deterministic pre-commit failures are retryable.
5. `ce_group_ticket_present` takes `COMMIT_LOCK` and reads the ticket bucket after recovery.

## Contract boundaries
- Group commit is an explicit commit-time durability handoff. The source comment explicitly says it is not transaction isolation and earlier writes may already have been flushed by pressure or other callers.
- It does not expose user-space BEGIN/COMMIT/ABORT, does not bind arbitrary POSIX syscalls into a transaction, and does not establish a read isolation level.
- QEMU durable-shadow tests model persistence at the injected barrier. They do not prove physical power-loss behavior.

## Static concerns to close
- D01 needs a machine-readable contract and negative tests for duplicate/empty/unknown inode/ticket reuse.
- D02 needs pressure-flush interaction tests that show whether a group can lose the intended boundary when pressure commits one member first.
- D03 needs fault injection at PRE, metadata, and COMMIT for groups with 2/4/8/16 inodes and explicit unknown-state checks per inode.
- D04 needs ticket record validation, version/length checking, malformed record handling and ticket namespace ownership.
- D08 needs concurrent group overlap and lock-order tests.
