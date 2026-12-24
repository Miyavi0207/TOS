# LOCK_GRAPH

This is a source-backed preflight graph, not a proof that the graph is safe.

## Observed locks

| Lock | Type | Source | Observed purpose |
|---|---|---|---|
| `SLICES` | `spin::Mutex<BTreeMap<u64, InodeState>>` | `_dbfs2_alien/dbfs2/src/ce.rs:508` | inode epoch state, pressure victim selection, write buffering |
| `COMMIT_LOCK` | `spin::Mutex<()>` | `_dbfs2_alien/dbfs2/src/ce.rs:511` | serialize CE commit and recovery probes |
| `HOOK` | `spin::Mutex<Option<fn(...)>>` | `_dbfs2_alien/dbfs2/src/ce.rs:556` | test hook registration |
| database internal lock(s) | JammDB internals | `_dbfs2_alien/vendor/jammdb-patched` | transaction and page persistence |

## Observed orderings

- `ce_write` takes `SLICES` in `try_buffer` and releases it before the commit path.
- `ce_commit_group` takes `SLICES` to validate and move all selected open epochs, releases it, then `commit_epochs` takes `COMMIT_LOCK` before `db.tx(true)`.
- `ce_group_ticket_present` and `ce_group_ticket_validate` take `COMMIT_LOCK` before opening a read transaction.
- Recovery comments state a `COMMIT_LOCK -> DB` order. The comments do not cover all VFS, metadata, device, or callback paths.
- The source contains no active-writer gate or wait/notify object, so there is no complete lock graph for admission draining yet.

## Risk findings

1. `spin::Mutex` is used around state snapshots. The preflight does not establish whether any newly proposed gate would hold a spin lock across a blocking JammDB or device operation.
2. Metadata write transactions in `attr.rs`, `inode.rs`, `link.rs`, and `file.rs` are not visibly coordinated with `COMMIT_LOCK` or a group reservation.
3. `ce_syncfs` loops over `ce_fsync` per inode, so it does not supply a group-level barrier.
4. The lock graph is incomplete until every VFS entry, direct data path, pressure path, and recovery callback is annotated.

## Gate

Lock-safety review is `FAIL` for implementation approval. The minimum next artifact is a call-chain review that proves no writer-drain wait holds a lock needed by the writers it waits for.
