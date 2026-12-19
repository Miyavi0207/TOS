# Phase 0-2 execution result

## Completed
- Phase 0 environment/protection/evidence audit reports created.
- D04 ticket validation patch compiled successfully in WSL with `qemu,talloc,fat,dbfs_persist,fsync_test`.
- Selector 114 passed in QEMU and raw serial log is preserved.
- D05 selectors for 4/8/16 inode groups compiled and six crash cells passed.
- GitHub push completed at commit `ea1e461` on public `main`.

## Remaining plan items
- Repeat each crash cell and add torn-sector injection.
- Complete pressure-flush interaction and overlapping-group concurrency tests.
- Run fair CE_PER_INODE versus CE_GROUP benchmark with application-level workload.
- Finish FUSE3/pjdfstest environment, related-work matrix, claim-evidence matrix and final readiness report.

All current crash claims are bounded to the QEMU durable-shadow model.
