# WP2 Callsite and Lock Audit Baseline

日期：2026-12-30  
源码基线：`4e232d9360890a15d4c1a86d787485e92b0e9351`

## 写事务静态盘点

以下清单来自当前源码中 `tx(true)` 的重新检索。注释、examples、vendor 和生产代码必须在后续正式审计表中进一步分类。当前结果不是验收表。

| 文件 | 行号 | 初步类别 | 说明 |
|---|---:|---|---|
| `dbfs2/src/attr.rs` | 23, 117, 159, 215, 251 | production | xattr、chmod、chown、utimens 等属性写路径 |
| `dbfs2/src/ce.rs` | 1037 | production | commit_epochs 事务 |
| `dbfs2/src/extend.rs` | 22, 126, 200 | production/compat | execute_operate、try_execute 和 execute 入口 |
| `dbfs2/src/file.rs` | 211, 301, 749 | production/test-sensitive | write_direct、fsync 相关写入、copy_file_range |
| `dbfs2/src/fs_type.rs` | 50, 187, 293 | init/production | 初始化和文件系统元数据写入 |
| `dbfs2/src/inode.rs` | 167, 357, 368, 471, 623, 796, 865, 928, 1098, 1167 | production/test-sensitive | create、setattr、removeattr、rename、truncate、rmdir、fallocate 等 |
| `dbfs2/src/lib.rs` | 230, 310, 350, 404 | init/production/test | 初始化、恢复和测试矩阵路径 |
| `dbfs2/src/link.rs` | 33 | production | unlink/link 路径 |

当前静态结果显示，不能把所有 `tx(true)` 统一视为测试，也不能只检查直接调用 `write_gate::enter()` 的函数。后续 `tx_gate_audit.tsv` 必须记录函数名、调用链、gate 位置、生产/测试分类和验证方法。

## 当前写闸调用点

- 属性路径：`attr.rs:21,115,140,179,234`
- CE 路径：`ce.rs:689,1278,1727`，组提交使用 `ce.rs:1148` 的 `close()`
- extend 路径：`extend.rs:19,124,198`
- 文件路径：`file.rs:203,731`
- 文件系统类型路径：`fs_type.rs:48,166,291`
- inode 路径：`inode.rs:151,355,366,447,619,774,863,926,982`
- link 路径：`link.rs:31`
- recovery：`lib.rs:210` 调用 `write_gate::recovered()`

## 锁和生命周期风险

1. `write_gate::enter()` 只做全局原子计数，不能提供任务书要求的可重入持有凭据。
2. `write_gate::close()` 设置 `CLOSED` 后进行自旋排空，已准入写者的嵌套调用可能被误拒。
3. `write_gate::recovered()` 是全局清除 UNKNOWN 的接口，当前没有成员级 unknown 集合。
4. `reservation::reset_after_reopen()` 清空整个 reservation 表，尚未按受影响成员和裁决结果区分清理。
5. `ce_commit_group` 在提交入口、reservation 和 close 之间的锁序尚未形成可机器检查的证明。
6. 需要逐条补充 `WRITE_GATE -> DB.file/SLICES/HANDLES/device` 的锁序和禁止在叶锁内进行 DB/I/O/调度的约束。

## 需要补充的正式审计

- 所有 `db.tx(true)` 的生产/初始化/测试/诊断分类
- 所有元数据写入口的 `deny_if_frozen` 覆盖情况
- recovery/reopen 写路径是否持有 gate
- pressure flush 是否排除 reserved、frozen、unresolved、committing
- 组提交、cancel、reopen、UNKNOWN 的并发状态转换
