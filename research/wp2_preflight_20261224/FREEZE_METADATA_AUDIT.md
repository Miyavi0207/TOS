# FREEZE_METADATA_AUDIT

## Existing CE freeze behavior

`ce.rs:498-505` marks an inode frozen only when an epoch has `CommitOutcomeUnknown`. `ce_write` checks this condition before buffering (`ce.rs:693-697`) and `try_buffer` checks it again under `SLICES` (`ce.rs:741-746`). `flush_oldest` skips unknown and committing states (`ce.rs:1600-1607`).

This is an unknown-outcome safety rule for one inode. It is not a group freeze point. `ce_commit_group` moves open epochs under `SLICES` (`ce.rs:1144-1165`) but does not close ordinary writer admission, drain active writers, or register a protected member set for pressure writeback.

## Metadata coverage

The following production entry points open independent write transactions and have no visible group-freeze check:

- `dbfs_common_setxattr`, `dbfs_common_removexattr`, `dbfs_common_chmod`, `dbfs_common_chown`, `dbfs_common_utimens`
- `dbfs_common_link`, `dbfs_setattr`, `dbfs_removeattr`, `dbfs_rename`, `dbfs_common_create`
- `dbfs_common_truncate`, `dbfs_common_rmdir`, `dbfs_common_fallocate`, `dbfs_common_unlink`
- `dbfs_common_copy_file_range`

## Verdict

`FAIL`. A group commit can be interleaved with metadata operations unless the future gate covers or explicitly excludes each operation. The test-only unknown freeze must not be described as a general metadata freeze.
