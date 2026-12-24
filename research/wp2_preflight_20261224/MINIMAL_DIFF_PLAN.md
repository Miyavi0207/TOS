# MINIMAL_DIFF_PLAN

This plan is deliberately source-neutral. It is the smallest implementation sequence after preflight approval.

1. Add an admission guard abstraction in the DBFS2 layer with `enter_write` and a drop-safe release token. Do not hold a spin lock across JammDB or device I/O.
2. Route all ordinary data and metadata write transaction creation through that guard, including `dbfs_write_direct` and copy/rename/link paths. Keep initialization and test-only transactions explicitly classified.
3. Add reservation state with owner, handle generation, inode set, overlap policy, byte budget, cancellation, and cleanup.
4. Add a group admission operation that closes new members, drains active writers, snapshots all member epochs, and defines the freeze point.
5. Make pressure selection skip all reserved/frozen members and verify the same rule in every pressure callback.
6. Add production syscall registration only after the kernel ABI and user-mode adapter are specified and tested.
7. Add non-fault regression tests for admission races, metadata interleavings, overlap, cancellation, and budget limits.
8. Re-run the build and start-up gates before any formal E1-E6 or C4-C7 run.

Acceptance for each step must include source location, raw log, code hash, and a focused oracle. The preflight package itself contains no production source patch.
