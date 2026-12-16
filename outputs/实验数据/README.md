# 本轮 Alien / DBFS2 QEMU 数据

## 运行环境

- WSL2 Ubuntu，QEMU 10.2.1，Rust 1.80.0 nightly（项目锁定 nightly-2024-05-01）。
- Guest：RISC-V QEMU virt，1 vCPU，1 GiB。
- `make run BUILD_C_APPS=n BUILD_MUSL_APPS=n`；`/tests` 是 72 MiB FAT32 virtio 镜像，默认 `/dbfs` 是 RAMDISK。
- 小样本顺序读写 4 KiB、64 KiB，3 次重复；随机读写各 100 次，文件预分配在计时外。
- 持久化用 `DBFS_PERSIST=y` 和第二块 virtio 磁盘 `cache=directsync`。

## 主要结果

- DBFS2 内核自检 PASS。
- 所有顺序读校验通过。
- FAT32 `/tests`：4 KiB / 64 KiB 顺序写 0.04 / 0.04 MB/s，顺序读 1.85 / 5.90 MB/s；随机写 / 读 333 / 2,042 IOPS；采样窗 heap 峰值增量 36,944 B。
- DBFS2 RAMDISK `/dbfs`：4 KiB / 64 KiB 顺序写 0.83 / 1.09 MB/s，顺序读 2.77 / 3.18 MB/s；随机写 / 读 1,444 / 3,562 IOPS；采样窗 heap 峰值增量 576,766 B。
- 持久性：写入 8×1 KiB 后正常退出重启，8/8 逐字节相符；在 `CRASH_WRITE,DONE` 后强杀 QEMU 再重启，8/8 相符。

## 解释边界

性能测量为 QEMU 单核、短 workload；FAT32 在 virtio 磁盘镜像，DBFS2 在内存 RAMDISK，二者介质不同，数字只能用于检查测试链路和探索差异。GlobalAlloc 峰值按请求布局字节记账，不含绕开 GlobalAlloc 的 frame/page 分配等。持久性检查只覆盖已确认提交后的退出/强杀；未在事务中途注入崩溃，因此没有得到崩溃一致性结论。`directsync` 不代表宿主机物理掉电。

完整串口日志：[`benchmark.serial.log`](benchmark.serial.log)；机器可读指标：[`metrics.txt`](metrics.txt)；环境：[`metadata.txt`](metadata.txt)。持久化原始记录分别在 `persistence_graceful_*` 和 `persistence_hard_*`。

## M3-2c errno 回归（2026-12-16）

最终回归日志：`m3-2c-pb-selector89-final.log`（errno 合约 10/10 PASS）、`m3-2c-enospc-qemu-final.log`（1 MiB 持久盘写满后 syscall 返回 -28 ENOSPC）、`m3-2c-pc-qemu-final.log`（普通文件 O_TRUNC 与目录 EISDIR）。修复过程的首次失败和迭代记录以 `*-initial-failure.log`、`*-debug-history.log` 命名，最终结果以 `*-final.log` 为准。

此回归验证 errno 传播和所列 syscall 行为，不等价于多操作事务原子性或崩溃一致性测试。详细说明见 [`../M3-2c-errno-收尾记录.md`](../M3-2c-errno-收尾记录.md)。

## M3-3 事务语义与崩溃矩阵（2026-12-16 更新）

本轮已完成一轮隔离镜像验证：DBFS transaction selftest 中 drop 回滚和 commit 后新 transaction 可见均由 guest 打印 PASS；CE-ON 硬故障模型矩阵 5/5 PASS，恢复 oracle 依次为 `OLD, OLD, OLD, OLD, NEW`；CE outcome-unknown selectors 36–41、43 加 42 重启核对共 8/8 PASS。详见 [`M3-3-事务语义与崩溃矩阵.md`](M3-3-事务语义与崩溃矩阵.md) 与同目录串口日志、哈希。

这次结果把上一版本中“事务中途故障注入仍未验证”的状态更新为“QEMU durable-shadow 故障模型下的有限 crash matrix 已验证”。shadow 仅在设备 flush 后吸收写入；它不是物理掉电模型。每个崩溃点只跑一轮，真实设备复测、统计重复，以及多 syscall 用户事务原子性仍未证实。drop/commit selftest 只证明单 transaction 的放弃回滚和提交可见性，不能据此扩张成一般 ACID 或跨重启原子性主张。M4 Linux VM/FUSE3/pjdfstest 与 M5 规范化性能对照仍未完成，TOS 投稿结论仍是需要明确原创贡献并完成更强评估。
