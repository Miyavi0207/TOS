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
