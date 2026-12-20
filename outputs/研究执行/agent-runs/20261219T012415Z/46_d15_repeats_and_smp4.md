# D15 重复实验与 SMP4 稳定性

## 阶段计时五次重复

时钟口径已统一为 QEMU OpenSBI 的 10 MHz。每种模式使用五个新 selector、DBFS 和 shadow 镜像。

| 模式 | PASS | commit_us 中位数 | commit_us 均值 | 最小值 | 最大值 | phase_commit tick 中位数 |
|---|---:|---:|---:|---:|---:|---:|
| CE_GROUP | 5/5 | 1,468,400 | 1,458,648 | 1,394,217 | 1,550,405 | 14,673,835 |
| CE_PER_INODE | 5/5 | 1,175,529 | 1,173,508 | 1,097,143 | 1,254,094 | 11,728,644 |

应用事务负载中，CE_GROUP 的 flush 为 2，低层 write request 为 85。CE_PER_INODE 的 flush 为 18，低层 write request 为 108。该负载下 group commit 的设备工作更少，事务完成延迟更高。

## SMP4 三次重复

内核按 `SMP=4` 编译，`config/build.rs` 生成 `CPU_NUM=4`。CE_GROUP 和 CE_PER_INODE 各完成 3/3 PASS。每个运行都观察到 4 个 worker ready、4 个 worker done、4 个 committed、0 个 rejected，8 个文件全部为 NEW。

## 结论

此前 CE_PER_INODE SMP4 的 OpenSBI 停止由构建配置错配造成，复现时内核是 `CPU_NUM=1` 而 QEMU 使用 `-smp 4`。修正构建变量后没有再观察到该启动问题。论文和 artifact 现已把 `SMP` 与 QEMU hart 数一致列为必要步骤。
