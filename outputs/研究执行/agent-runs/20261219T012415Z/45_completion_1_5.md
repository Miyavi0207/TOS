# 收尾任务 1-5 完成状态

## 1. 统一计时和五次重复

QEMU OpenSBI 报告 `aclint-mtimer @ 10000000Hz`。qemu 平台配置已从 12.5 MHz 修正为 10 MHz，因此 `read_timer`、`rdtime` 和微秒换算使用同一频率。

D09 应用事务在五个新镜像上重复，结果全部 PASS。

| 模式 | commit_us 中位数 | commit_us 均值 | 范围 | flush | write requests |
|---|---:|---:|---:|---:|---:|
| CE_GROUP | 1,468,400 | 1,458,648 | 1,394,217–1,550,405 | 2 | 85 |
| CE_PER_INODE | 1,175,529 | 1,173,508 | 1,097,143–1,254,094 | 18 | 108 |

该应用负载下，CE_GROUP 用较少的 flush 和请求换取更大的单次事务尾延迟。论文会同时报告两项结果。

## 2. CE_PER_INODE SMP4

问题根因是 `subsystems/config/build.rs` 按环境变量 `SMP` 生成 `CPU_NUM`。之前出现了 `CPU_NUM=1` 配合 QEMU `-smp 4` 的构建错配。新增 `run_d15_smp4_stability.sh` 强制 `SMP=4` 编译。

CE_GROUP 和 CE_PER_INODE 各完成三次 SMP4 新镜像运行，六次均为 PASS。四个 worker 均 ready、done，八个文件均为 NEW。

## 3. Linux 文件系统对照

扩展了 `run_external_fs_baseline.py`，支持一次命令传入多个 root 并输出 JSON 数组。WSL ext4 与 NTFS 重新采集各 40 个样本。

| root | samples | mean us | p50 us | p95 us | max us |
|---|---:|---:|---:|---:|---:|
| WSL ext4 | 40 | 31.58 | 22.61 | 62.27 | 149.05 |
| WSL NTFS path | 40 | 2,720.26 | 2,773.73 | 3,176.78 | 3,708.33 |

XFS 和 FAT32 的实际挂载需要 WSL 设备挂载权限。当前 sudo 会话无法无交互挂载 loop 镜像，xfsprogs 安装也因包索引更新无响应而未完成。脚本和缺口已保留，结果不会被写成 Linux 文件系统优越性结论。

## 4. 事务语义和兼容性

现有 D38 矩阵覆盖未提交、数据屏障、提交屏障、commit 返回、跨 inode ticket 和应用 marker。结果均有 OLD/NEW、ticket 和 no-MIXED 判据。pjdfstest ext4 日志已保留，权限相关用例仍失败，说明第三方兼容性尚未达到完整通过。

当前可主张的语义是 QEMU durable-shadow 模型下的 crash-decidable group durability。读隔离、写写冲突和通用 ACID 仍不纳入摘要主张。

## 5. full paper 与 artifact

新增 `paper/ccf_c_full_paper_draft.md` 和 `paper/artifact_appendix.md`。初稿包含问题定义、系统设计、恢复模型、实验矩阵、结果表、限制和复现实验命令。artifact appendix 记录源码、构建特性、QEMU 镜像、脚本、oracle 和已知环境限制。

## 总结

1-5 已在当前环境中完成可执行部分。剩余外部限制是物理掉电、完整 XFS/FAT32 挂载和 pjdfstest 全量通过。这些限制已显式写入论文和 artifact 文档。
