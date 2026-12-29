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

### M3-3 多 key 事务扩展（2026-12-16）

在原 CE-ON 5 点矩阵之外，新增同一 JammDB 写事务同时更新两条 8 KiB key 的恢复测试。未提交、第一笔数据 flush 前、数据屏障后恢复 `OLD_PAIR`；提交元数据屏障后和 `tx.commit()` 成功返回后恢复 `NEW_PAIR`，五种场景 5/5 PASS。恢复器逐字节校验两条值，只接受全旧/全新，不接受部分提交。日志、哈希与解释见 M3-3 记录。

它直接验证了 DBFS2 使用的单个 JammDB 多 key transaction 的原子恢复，但仍不能推导多 syscall 的 Alien 应用事务原子性。样本是每个故障点一轮 QEMU durable-shadow 运行，不是物理掉电测试。

### 跨 inode 提交原型（2026-12-17）

新增 `ce_commit_group(ticket, inos)`，把多个 inode 的 CE epoch 与 `ce_group_commits_v1/<ticket>` 决策记录放进同一笔 JammDB commit。QEMU 实测两个独立 DBFS 文件各写 4 KiB，group commit 返回成功；随后冷启动查询 ticket 仍为 `present=true`。本轮完整汇总为 CE hard-cut 5/5、CE recovery 8/8、多 key transaction 5/5、跨 inode group 1/1、跨 inode crash 2/2 PASS。

这一步让研究原型从“数据库内部多 key 原子性”推进到“数据库事务提交边界穿过多个 DBFS inode”。结论仍限于显式 group API 和 QEMU durable-shadow 模型；用户态事务 API、并发隔离、真实设备和性能对照尚待完成。

### 跨 inode 崩溃恢复扩展（2026-12-17）

在 `ce_commit_group(ticket, inos)` 原型上完成两组隔离 QEMU durable-shadow 崩溃测试。数据屏障后恢复为 `OLD/OLD` 且无 ticket，元数据提交屏障后恢复为 `NEW/NEW` 且 ticket 存在，结果为 2/2 PASS。日志和恢复前哈希见 [`M3-3`](M3-3) 目录中的 `cross_inode_*` 文件。

测试脚本现等待实际 `FAULT_INJECT` 屏障日志再终止 QEMU。早期 `ARM` 后立即终止的时序问题已修正并在 M3-3 报告中披露。当前证据仍限于显式 group API 和 QEMU durable-shadow 模型，每个点执行一轮。


## M5 重复性能基准（2026-12-17）

已补齐无特权 QEMU 冷启动性能测量链路。脚本使用 `mtools` 准备 FAT 镜像，避免 `make run` 的 sudo 挂载依赖。三轮独立冷启动均完成 `/tests` FAT32 和 `/dbfs` 持久化 DBFS 的完整 `dbfs_perf`，结果全部 PASS。

| 指标 | `/tests` 均值 | `/dbfs` 均值 |
|---|---:|---:|
| 4 KiB 顺序读 | 1.47 MB/s | 2.68 MB/s |
| 64 KiB 顺序读 | 5.66 MB/s | 3.05 MB/s |
| 随机写 | 323.07 IOPS | 45.14 IOPS |
| 随机读 | 1815.67 IOPS | 3072.16 IOPS |
| 100 次小写延迟 | 1345.50 us/op | 13833.18 us/op |
| 堆峰值增量 | 37,488 B | 576,142 B |

完整均值、标准差、范围、原始串口日志和 iozone 宿主 ext4 对照见 [`M5`](M5)。宿主 ext4 的 iozone 64 KiB 顺序写为 3,181,111 kB/s，顺序读为 5,127,086 kB/s。Windows 挂载层上的同一 iozone 命令触发 sanity check，已单独保留日志，没有混入有效对照。

这里保留了早期 3 轮冷启动基线。CE 开关消融和更严格 iozone 参数仍需继续运行。QEMU 单核、FAT32 与 DBFS 使用不同后端，结果用于趋势和机制分析。

### M5 30 次冷启动重复（2026-12-17）

已完成 30 次独立 QEMU 冷启动重复。每次都重新启动同一份 Alien 镜像，并完整测量 `/tests` FAT32 与持久化 `/dbfs`。30 次均产生 22 项性能指标和两项堆峰值记录，没有出现 QEMU 超时或 EOF。

| 指标 | `/tests` 均值 | `/dbfs` 均值 |
|---|---:|---:|
| 4 KiB 顺序读 | 1.40 MB/s | 2.59 MB/s |
| 64 KiB 顺序读 | 5.60 MB/s | 3.22 MB/s |
| 随机写 | 302.22 IOPS | 42.61 IOPS |
| 随机读 | 1765.64 IOPS | 3347.69 IOPS |
| 100 次小写延迟 | 1538.36 us/op | 13313.27 us/op |
| 堆峰值增量 | 37,488 B | 576,142 B |

完整 30 次均值、标准差、范围、原始串口日志和批处理日志见 [`M5-30`](M5-30)。这仍是 QEMU 单核冷启动数据，`/tests` 和 `/dbfs` 使用不同后端。warm-cache 分组、CE 开关消融和 FUSE 适配层仍未完成。

### M5 warm-cache 验证（2026-12-18）

完成 3 次同一 QEMU 会话内的阶段化测量。每次依次执行 cold `/tests`、cold `/dbfs`、warm `/tests`、warm `/dbfs`，原始进度行已从统计表过滤。warm 阶段是在同一次启动中第二次执行完整 `dbfs_perf`，用于观察元数据和内存复用趋势。

| 指标 | cold `/tests` | warm `/tests` | cold `/dbfs` | warm `/dbfs` |
|---|---:|---:|---:|---:|
| 4 KiB 顺序读 | 1.24 MB/s | 1.29 MB/s | 2.37 MB/s | 1.56 MB/s |
| 64 KiB 顺序读 | 5.21 MB/s | 5.06 MB/s | 2.56 MB/s | 1.93 MB/s |
| 随机写 | 259.44 IOPS | 222.41 IOPS | 36.14 IOPS | 30.36 IOPS |
| 随机读 | 1375.29 IOPS | 1196.02 IOPS | 2633.60 IOPS | 1812.05 IOPS |
| 堆峰值增量 | 37,488 B | 6,552 B | 576,142 B | 574,726 B |

完整阶段统计、原始串口日志和脚本见 [`M5-warm`](M5-warm)。这组数据是同一 QEMU 会话中的缓存与元数据复用探针，不是物理设备缓存基准，且 warm 阶段仍执行完整 workload。

## M4 第三方兼容性环境（2026-12-17）

WSL2 已具备 FUSE3 和 `/dev/fuse`。pjdfstest 已获取并编译，源码提交为 `85a8aea9e685999ef0540392fd80535f873d7ff7`。在无 root user namespace 的 WSL 原生临时目录运行 `tests/open` 得到 143/337，通过项可确认测试工具链可执行，失败项主要来自 `chown`、uid/gid 切换和 `mknod` 权限限制。

仓库现在补充了独立的 DBFS2 到 Linux FUSE3 用户态适配源码，位于 `research/wp2_write_gate_delivery/m4-fuse3-adapter/`，启动、镜像初始化和固定版本见 [`M4_FUSE3_ADAPTER.md`](../research/wp2_write_gate_delivery/M4_FUSE3_ADAPTER.md)。这解除适配源码缺失这一阻塞，但尚未生成挂载后的 pjdfstest 正式结果，不能把原有 ext4 基线写成 Alien 兼容性结论。详细环境记录和原始日志见 [`M4`](M4)。

## 源码补充（2026-12-17）

仓库现在同时包含 `source/Alien-main/` 源码快照。快照包括 Alien 内核、DBFS2 核心、适配入口、用户性能程序和 M3/M5 脚本，排除了构建产物、磁盘镜像和测试二进制。目录说明见仓库根目录的 [`SOURCE-README.md`](../../SOURCE-README.md)。

## CE ON/OFF 提交形状消融（2026-12-18）

复用了 TAC-1 selector 58/59，各执行 3 次隔离 QEMU。CE OFF 对 8 次 4 KiB 写入执行 8 次独立提交，CE ON 对同样的 8 次写入执行 1 次缓冲提交。

| 模式 | 写入字节 | 扇区 | 请求 | flush |
|---|---:|---:|---:|---:|
| CE OFF，8 次提交 | 311,808 | 609 | 97 | 16 |
| CE ON，1 次提交 | 39,424 | 77 | 13 | 2 |

在这个固定 TAC workload 中，CE ON 相对 CE OFF 减少 87.4% 设备写入字节、86.6% 请求和 87.5% flush。两组 3/3 PASS。完整日志、CSV 和脚本见 [`CE-ablation`](CE-ablation)。

这是一组提交形状机制消融，不等价于完整 `dbfs_perf` 吞吐对照。相同开关随后已接入用户态性能 workload，端到端结果见下节。CE ON 的重启后持久性和崩溃恢复仍需单独核对。

## CE 端到端 `dbfs_perf` 消融（2026-12-18）

新增内核特性 `ce_default_on`，在用户态 workload 启动前打开 CE。CE OFF 和 CE ON 各完成 3 次独立冷启动，所有 `dbfs_perf` 运行均 PASS。`/tests` FAT32 作为同机对照，主要差异出现在持久化 `/dbfs`。

| `/dbfs` 指标 | CE OFF | CE ON |
|---|---:|---:|
| 随机写 | 36.16 IOPS | 5204.05 IOPS |
| 随机读 | 2819.95 IOPS | 3083.51 IOPS |
| 100 次小写延迟 | 14935.48 us/op | 206.15 us/op |
| 堆峰值增量 | 576,142 B | 1,744,922 B |

这是端到端性能信号，说明 CE 的写回合并显著减少了同步写路径等待，但 CE ON 也增加了堆占用。端到端 workload 的完整标记文件恢复核对仍需补做，当前性能加速不单独等价于完整 durability 结论。原始日志、统计和分组目录见 [`CE-e2e`](CE-e2e)。

## CE ON 重启持久性和崩溃一致性（2026-12-19）

完成 CE ON 聚焦故障矩阵 5/5 PASS。五个故障点分别覆盖未同步 epoch、数据屏障前、提交屏障后、数据 pre-flush 和元数据提交前 pre-flush。恢复结果依次满足 OLD、OLD、NEW、OLD、OLD，恢复 oracle 拒绝 MIXED 内容。

这组结果验证了 CE ON DBFS2 提交路径在 QEMU durable-shadow 模型下的可判定恢复行为。它不是物理掉电实验，也还不是完整 `dbfs_perf` 文件集合的重启校验。原始日志和哈希见 [`CE-on-persistence`](CE-on-persistence)。

## CCFS 对比和后续方案

已按 CCF-C 和 TOS 的投稿标准整理当前证据、缺口和实验顺序。TOS 在 2026 年 CCF 第七版目录中列为 A 类，因此当前目标高于 CCF-C。详见 [`CCF-C标准评估与TOS差距.md`](../论文/CCF-C标准评估与TOS差距.md)。
