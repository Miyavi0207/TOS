# WP2 写闸与跨 inode 提交交付包

本包对应任务书中的 P0、P1 和 P2 最小机制阶段。WP1 保持关闭。当前分支为 `codex/wp2-write-gate-implementation`。

阅读顺序从 `BASELINE.md`、`WRITE_GATE_DESIGN.md`、`IMPLEMENTATION_REPORT.md` 开始，再查看测试与构建结果。

结论为 CONDITIONAL GO。WRITE_GATE 最小机制、reservation、跨 inode 组提交、QEMU 启动、用户态 syscall smoke 和 M33 durable-shadow 回归已经完成。M33 回归为 21/21 PASS，用户态 smoke 通过，原始日志位于 `outputs/研究执行/WP2-M33-20261227/`。正式 C4–C7、E1–E6 故障矩阵尚未冻结和执行，`extend.rs` 的通用 `execute` API 仍保留人工复核项。
