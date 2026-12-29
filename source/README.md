# Alien / DBFS2 源码快照

这部分补充了实验数据之外的可复现代码。快照来自当前工作树 `Alien-main`，包含 Alien 内核、DBFS2、用户程序、测试脚本和构建配置。

## 目录对应关系

- `kernel/` 是 Alien 内核代码，M3 崩溃选择器在 `kernel/src/fs/fsync_test.rs`。
- `_dbfs2_alien/dbfs2/` 是 DBFS2 核心实现，跨 inode group commit 在 `src/ce.rs`。
- `_dbfs2_alien/adapter/` 是内核到 DBFS2 的适配入口。
- `user/apps/dbfs_perf/` 是 M5 性能程序。
- `tools/run_m33_crash_matrix.sh` 是 M3 崩溃矩阵脚本。
- `tools/run_tos_bench_repeated.sh` 是无 sudo 的重复性能脚本，支持传入 `FEATURES=...` 做 CE 构建消融。
- `tools/run_tos_bench_warm.sh` 是同一 QEMU 会话内的 cold/warm 阶段脚本。
- `tools/run_ce_ablation.sh` 是 TAC-1 CE OFF/ON 提交形状重复脚本。
- `tests/` 保留测试源码和配置。

## M3 关键代码

`ce_commit_group(ticket, inos)` 将多个 inode 的 epoch、空间账目和 `ce_group_commits_v1/<ticket>` 决策记录放进同一笔 JammDB transaction。selector 108–109 验证持久 ticket，selector 110–113 验证跨 inode 数据屏障和提交屏障恢复结果。

`kernel` 的 `ce_default_on` feature 在用户态 workload 启动前打开 CE，用于 `dbfs_perf` 的端到端 OFF/ON 对照。该开关只用于实验构建，默认关闭。

## 快照范围

已排除构建目录、QEMU 磁盘镜像、内核二进制、busybox 源码副本、测试二进制和大体积图片。源码快照约 5.6 MiB，607 个文件。完整实验输出仍在仓库的 `outputs/实验数据/`。

## M4 说明

当前源码快照原本没有 DBFS2 到 Linux FUSE3 的用户态适配程序。仓库现已补充独立适配层，位于 `research/wp2_write_gate_delivery/m4-fuse3-adapter/`。M4 的 pjdfstest 工具、环境记录和已知失败范围仍见 `outputs/实验数据/M4/`。
