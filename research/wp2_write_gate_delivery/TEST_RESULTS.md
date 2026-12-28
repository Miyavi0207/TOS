# 测试结果

| 检查 | 结果 |
|---|---|
| `cargo test -p dbfs2 --lib` | PASS，新增写闸与 reservation 单元测试通过 |
| `cargo check -p dbfs2 --lib` | PASS |
| `make compile FEATURES=qemu,talloc,fat,dbfs_persist,fsync_test` | PASS，测试内核和 initramfs 已重建 |
| kernel syscall ABI 重编译 | PASS，2010–2013 ABI 已随测试内核编译 |
| DBFS2 QEMU selftest | PASS，启动、virtio block、挂载和 `DBFS2 selftest PASS` 均出现 |
| QEMU shell gate | PASS，`Init process is running` 和 `Alien OS Shell` 出现，无 panic/assertion |
| user-mode syscall smoke | PASS，`/tests/tests dbfs_group_syscall` 返回 `DBFS_GROUP_SYSCALL_SMOKE PASS`，覆盖 2010–2013 reserve/cancel/validate |
| M33 durable-shadow regression | PASS，21/21，详见 `outputs/研究执行/WP2-M33-20261227/M33_RESULTS.md` |
| 4/8/16 inode 重复矩阵 | PASS，18/18（每个组大小与屏障 cell 重复 3 次），详见 `GROUP_MATRIX_RESULTS_20261228.md` 和 `group-matrix-logs-20261228/` |
| 正式 C4–C7、E1–E6 | NOT RUN，仍需冻结并批准 Fault Manifest/oracle |
