# WP2 写闸与跨 inode 提交交付包

本包对应任务书中的 P0、P1 和 P2 最小机制阶段。WP1 保持关闭。当前分支为 `codex/wp2-write-gate-implementation`。

阅读顺序从 `BASELINE.md`、`WRITE_GATE_DESIGN.md`、`IMPLEMENTATION_REPORT.md` 开始，再查看测试与构建结果。

结论为 CONDITIONAL GO。WRITE_GATE 最小机制、reservation、跨 inode 组提交、QEMU 启动、用户态 syscall smoke、M33 durable-shadow 回归和 4/8/16 inode 三次重复矩阵已经完成。M33 回归为 21/21 PASS，重复矩阵为 18/18 PASS，用户态 smoke 通过。WP5 的 C4–C7 已完成三次重复故障矩阵，C4 为 6/6 PASS，C5–C7 为 21/21 PASS。E1–E6 已完成三次 QEMU 正式运行，共 18/18 case-runs PASS。10 个正式配置的 Fault Manifest 已完成 oracle 与 SHA256 复核并冻结。该冻结只覆盖故障清单，不能替代论文其余性能和第三方兼容性实验。

## WP5 更新

`C4_DATA_KEEP_RESULTS_20261229.md` 记录了 C4 两组 keep 配置的三次重复矩阵，结果为 6/6 PASS。`WP5_C5_C7_RESULTS_20261228.md` 记录了 C5、C6、C7 的三次重复矩阵，结果为 21/21 PASS。`E1_E6_RESULTS_20261229.md` 记录了 E1–E6 的三次 QEMU 正式运行，结果为 18/18 case-runs PASS。`config_manifest_v1_3_wp5_verified.json` 是当前冻结清单，`config_frozen=true`。C4 的 18 个原始日志位于 `c4-data-keep-logs-20261228/`，C5–C7 的 63 个原始日志位于 `wp5-c5-c7-logs-20261228/`，E1–E6 的 6 个证据文件位于 `e1-e6-errno-logs-20261229/`。

`FINAL_MANIFEST_FREEZE_20261229.md` 记录了 oracle、失败模式和配置哈希的最终复核结果。清单 SHA256 记录在 `config_manifest_v1_3_final_frozen.sha256`。
