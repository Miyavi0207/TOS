# WP2 P0/P1 修复状态

日期：2026-12-30  
工作分支：`codex/wp2-write-gate-implementation`

## 已落地的最小修复

1. reservation 在确定性提交后显式释放，在 `CommitOutcomeUnknown` 后保留，直到恢复路径清理。
2. reservation 的重复取消返回 `InvalidArgument`，不再静默伪成功。
3. pressure flush 排除 reservation 成员，避免单 inode 写回拆分组提交候选。
4. `dbfs_common_removexattr` 显式提交删除和 ctime 更新事务。
5. CE syscall 成员数组复制改为逐页检查映射，未映射、溢出和跨页非法地址返回 `EFAULT`，不再直接调用可能断言的用户缓冲区转换。
6. syscall 2012 cancel 通过统一 DBFS 错误映射返回 errno，未知 ticket 现在是 `EINVAL`。
7. 新增 `audit_tx_gate.py`，生成 `tx_gate_audit.tsv`，保守地将无法由静态近邻证明的入口保留为 `UNKNOWN` 或 `FAIL`。

## 已执行验证

| 验证 | 结果 |
|---|---|
| DBFS2 library tests | **7 passed, 0 failed** |
| RISC-V kernel `cargo check --offline --target riscv64gc-unknown-none-elf --features qemu,fat` | **通过** |
| User-mode `tests` app with reserve → commit → validate entry point | **构建通过**，尚未在 QEMU 中运行该程序 |
| QEMU persistent boot smoke | **启动成功并完成 M1 probe**，因 bounded timeout 结束，尚未运行 U-mode E2E |
| 生成静态事务审计 | 30 个 `tx(true)` 记录，结果仍包含 UNKNOWN/FAIL |
| `git diff --check` | 通过，仅有换行格式提示 |

## 当前仍未放行

- 写闸仍是全局计数器和 bounded spin drain，尚未完成任务书要求的可重入持有凭据、准入/排空/冻结点 F 设计。
- 2010/2011/2013 仍使用旧的 `ticket + inode pointer + len` ABI，尚未完成 fd/flags/结构版本化接口的兼容迁移。
- `tx_gate_audit.tsv` 是静态基线，不是动态覆盖证明。生产/初始化/测试/诊断分类和嵌套调用链还需逐项人工复核。
- 尚未运行正式 C4–C7、E1–E6，原因是计划要求先完成 Phase 1 正确性放行。

因此本状态只能标记为 **P0 repair in progress**，不能标成 WP2 PASS 或论文实验完成。
