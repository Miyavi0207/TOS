# WP2 写闸与跨 inode 提交交付包

本包对应任务书中的 P0、P1 和 P2 最小机制阶段。WP1 保持关闭。当前分支为 `codex/wp2-write-gate-implementation`。

阅读顺序从 `BASELINE.md`、`WRITE_GATE_DESIGN.md`、`IMPLEMENTATION_REPORT.md` 开始，再查看测试与构建结果。

结论为 CONDITIONAL GO。WRITE_GATE 最小机制、reservation、跨 inode 组提交、QEMU 启动、用户态 syscall smoke、M33 durable-shadow 回归和 4/8/16 inode 三次重复矩阵已经完成。M33 回归为 21/21 PASS，重复矩阵为 18/18 PASS，用户态 smoke 通过。正式 C4–C7、E1–E6 故障矩阵仍未冻结和执行，`config_manifest_v1_3_draft.json` 明确保持 provisional，不能把工程矩阵升级为正式论文实验。

## WP5 更新

`WP5_C5_C7_RESULTS_20261228.md` 记录了 C5、C6、C7 的三次重复矩阵，结果为 21/21 PASS。`config_manifest_v1_3_wp5_verified.json` 只冻结已经验证的 C5–C7 范围，C4 和 E1–E6 仍保持 provisional。63 个原始日志位于 `wp5-c5-c7-logs-20261228/`。
