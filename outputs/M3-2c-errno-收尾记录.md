# M3-2c errno 收尾记录

日期：2026-12-16  
对象：Alien 内核 DBFS2 errno 传播与用户态 syscall 行为

## 结果

| 检查 | 结果 | 证据 |
|---|---:|---|
| P-B errno 合约 selector 89 | 10/10 PASS | `实验数据/m3-2c-pb-selector89-final.log` |
| P-C `open(O_TRUNC)` syscall | 4/4 PASS：`/dbfs`、`/tests` 普通文件成功清空；目录返回 `-EISDIR` | `实验数据/m3-2c-pc-qemu-final.log` |
| ENOSPC syscall | PASS：1 MiB 持久化 DBFS 镜像写满后返回 `-28`，27 个文件 | `实验数据/m3-2c-enospc-qemu-final.log` |
| 内核编译 | PASS：`make compile FEATURES=qemu,talloc,fat,dbfs_persist`；选择器构建另加 `fsync_test` | 本轮 WSL/QEMU 记录 |

## 修复

- 修正 vendored `pconst` 中 Linux ABI 常量错误：`EPROTONOSUPPORT=-93`、`EOPNOTSUPP=-95`。
- VFS 增加并传播 `NotSupported` 与 `RangeError`；fsync barrier 对 unsupported 保留 `EOPNOTSUPP`，普通 I/O 失败仍为 `EIO`。
- DBFS 块设备容量耗尽使用有类型的 `StorageFull` 错误，映射成 `ENOSPC`；普通块设备错误仍映射成 `EIO`。
- `NoData` 仍保守映射成 `EIO`，因为该变体也用于缺失/损坏元数据，不能无条件视为 `ENODATA`。
- 新增 `/tests/m32c_errno_test` 与 `/tests/m32c_enospc_test` 用户态回归程序。

## 结论范围

本轮覆盖列出的 errno 映射、fsync 错误路径、`O_TRUNC` 文件/目录行为，以及容量耗尽时用户态 write 的返回值。它没有穷举 POSIX errno，也没有验证多操作事务的原子提交/回滚语义或事务中途崩溃一致性。ENOSPC 试验使用 QEMU 1 MiB 镜像，不代表真实介质掉电行为。P-B selector 中 E7 的 syscall 级覆盖由独立 ENOSPC 用户态测试补足。

`*-initial-failure.log` 和 `*-debug-history.log` 是修复过程的原始记录，里面保留了修复前失败结果；应以名称含 `final` 的日志作为最终回归结果。
