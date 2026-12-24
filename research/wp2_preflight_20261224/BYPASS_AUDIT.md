# BYPASS_AUDIT

The source has multiple persistence and metadata paths that are not covered by the CE group API.

| Path | Evidence | Risk |
|---|---|---|
| `dbfs_write_direct` | `_dbfs2_alien/dbfs2/src/file.rs:210`; `ce_write` can call it after budget pressure | Direct data writes can bypass a future group admission gate unless explicitly classified or rejected during freeze |
| Metadata writes | `attr.rs`, `inode.rs`, and `link.rs` each open their own `db.tx(true)` | chmod, chown, xattr, link, rename, truncate, fallocate, create, rmdir, and unlink are not members of `ce_commit_group` |
| Copy path | `file.rs:744` opens a write transaction | Two-inode copy semantics are not tied to a reservation or freeze point |
| Pressure writeback | `ce.rs:1599` selects one inode and calls `ce_fsync` | It skips `frozen()` and `committing`, but there is no group reservation membership to exclude |
| syncfs | `ce.rs:1665` loops over inodes | It commits per inode, not as one group publication |
| initialization/control | `extend.rs`, `fs_type.rs`, and `lib.rs` contain write transactions | These are separate lifecycle paths and need explicit scope decisions |

## Verdict

`FAIL`. The current source cannot support a claim that all writes are coordinated by a cross-inode gate. The bypass list must be resolved before correctness experiments.
