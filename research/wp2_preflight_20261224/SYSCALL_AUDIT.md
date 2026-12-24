# SYSCALL_AUDIT

Search scope: `source/Alien-main`, Rust source files, current HEAD `ceff99b`.

## Result

No `#[syscall_func(2010)]`, `#[syscall_func(2011)]`, `#[syscall_func(2012)]`, or `#[syscall_func(2013)]` registration was found. No matching production ABI wrapper or user-mode adapter was found by the same-number search.

Existing syscall registration uses the `syscall_func` attribute in `kernel/src/fs` and other kernel modules, but the four WP2 numbers are absent. The existing CE test entry points in `kernel/src/fs/fsync_test.rs` call `dbfs2_adapter::dbfs_ce_commit_group` directly, which is a test adapter path rather than a production syscall.

## Consequence

The requested production ABI is not reachable end to end. A future implementation must specify argument layout, pointer validation, permission checks, error mapping, registration, trap dispatch, and a user-mode smoke test. Until then, the syscall gate is `FAIL`.
