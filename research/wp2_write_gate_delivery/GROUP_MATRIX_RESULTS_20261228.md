# 4/8/16 inode durable-shadow 重复矩阵

- 运行目录：`D:\\Codex\\outputs\\group-crash-matrix-n-20261228`
- 运行脚本：`source/Alien-main/tools/run_group_crash_matrix_n.sh`（仅去除 CRLF 后执行，源码脚本未改写）
- 重复次数：每个 cell 3 次独立冷启动
- cell：`GROUP{4,8,16}_{DATA,META}`
- 模型：QEMU durable-shadow，SMP=1，16 MiB DBFS 镜像，数据屏障期预期全 OLD，提交元数据屏障期预期全 NEW

## 结果

| 组大小 | 数据屏障 | 元数据屏障 | 合计 |
|---:|---:|---:|---:|
| 4 | 3/3 OLD | 3/3 NEW | 6/6 |
| 8 | 3/3 OLD | 3/3 NEW | 6/6 |
| 16 | 3/3 OLD | 3/3 NEW | 6/6 |
| **合计** | **9/9** | **9/9** | **18/18 PASS** |

每个恢复日志均报告成员状态全 OLD 或全 NEW，`ticket_valid` 与预期一致，未观察到 MIXED、panic 或恢复判卷失败。每次崩溃运行均保存了 crash log、verify log 和恢复前主盘/shadow SHA256。原始日志已随本文件复制到 `outputs/研究执行/WP2-GROUP-MATRIX-20261228/logs/`。

## 证据边界

这是工程回归矩阵，证明当前 group commit 原型在已覆盖的 4/8/16 inode、两个故障屏障和 durable-shadow 模型下重复可复现。它不等同于正式 C4–C7/E1–E6 实验，也不覆盖物理掉电、扇区撕裂、真实设备、完整 Linux/FUSE3 兼容性或一般 ACID 隔离。
