# CCF-C 标准评估与 TOS 投稿差距

## 先明确目标等级

CCF 推荐目录分为 A、B、C 三类。中国计算机学会 2026 年第七版目录的官方入口仍采用 A、B、C 分类。当前目录数据中，存储系统方向的 **ACM Transactions on Storage（TOS）列为 A 类**，所以“发 TOS”不是 CCF-C 目标，而是 A 类期刊目标。

参考：

- [CCF 推荐国际学术会议和期刊目录官方入口](https://www.ccf.org.cn/Academic_Evaluation/By_category/)
- [2026 年目录中的存储系统期刊列表](https://scdm-shu.github.io/ccf/2026-CCF-Ranking.pdf)

## 当前项目的论文状态

结论是：**已经超过普通课程项目和单点功能验证，具备系统论文原型，但距离可投 TOS 还差一轮关键闭环。投 CCF-C full paper 也建议先补完这些闭环。**

| 评审维度 | 当前状态 | 判断 |
|---|---|---|
| 问题重要性 | 面向数据库式事务在操作系统文件系统中的持久化、崩溃恢复和写回成本 | 足够形成系统论文问题 |
| 核心创新 | CE epoch、JammDB 多 key transaction、跨 inode group commit、恢复 oracle | 有潜力，但需要收敛为一个清晰机制 |
| 正确性证据 | 多 key 5/5、跨 inode group 1/1、跨 inode crash 2/2、CE 硬故障矩阵 5/5、恢复矩阵 8/8 | 原型证据较强，仍限于 QEMU durable-shadow |
| 性能证据 | M5 冷启动 30 次、warm-cache 3 次、CE 提交形状 3 次、CE 端到端 OFF/ON 各 3 次 | 有数据基础，缺真实应用和更强基线 |
| 持久性闭环 | CE OFF 已有退出/强杀证据 | CE ON 端到端写入尚未做重启和崩溃核对 |
| 应用级验证 | 目前主要是内核探针和 `dbfs_perf` | 缺 SQLite、LevelDB 或类似真实应用 |
| 对比实验 | `/tests` FAT32、`/dbfs` DBFS、WSL ext4 参考 | 还缺同机 Linux 文件系统和明确 I/O 深度对照 |
| 可复现性 | 源码、脚本、串口日志、CSV 已上传 GitHub | 这一项已经具备基础 |

## 建议收敛的论文主张

建议把主张收敛为下面一句话：

> Alien/DBFS2 将应用可见的事务组提交边界下沉到操作系统文件系统，在多个 inode 间用数据库事务记录提交决策，并用 CE 写回合并减少重复设备提交，同时提供可判定的崩溃恢复结果。

这句话需要四类证据同时支撑：

1. 多个 inode 的提交决策确实是单笔数据库事务。
2. 故障点恢复只出现完整旧状态或完整新状态，不出现混合状态。
3. CE ON 能减少设备写入、请求和 flush，并说明堆内存代价。
4. 真实应用或至少一个应用级事务 workload 能从该接口获得一致性收益。

## 还必须完成的工作

### P0，CE ON 持久性和崩溃一致性

- 正常退出后重启，逐字节验证 CE ON 写入。
- 在 data barrier、meta barrier、commit barrier、commit return 前后强杀 QEMU。
- 用同一恢复 oracle 验证 OLD、NEW 和 MIXED 三类结果。
- CE OFF 和 CE ON 使用相同 workload、镜像大小和故障点。

### P1，应用级事务验证

- 优先接入 SQLite 或 LevelDB 的最小 workload。
- 记录文件更新顺序、事务组 inode 集合和恢复状态。
- 验证数据库约束、键值顺序和文件集合，而不是只检查 syscall 返回值。

### P2，性能和异步 I/O

warm-cache 只能说明同一 QEMU 会话中的缓存与元数据复用。应增加队列深度 1、4、8，对 CE OFF/ON 分别测吞吐、p50/p95/p99、请求数、flush 数和堆峰值。异步 I/O 只有在请求可以重叠且不会破坏提交顺序时才作为机制贡献。若瓶颈主要来自 flush 和事务屏障，应先报告 CE 合并收益，再讨论异步化。

### P3，基线和范围

- 增加 Linux ext4 或 XFS 的同机基线。
- 说明 QEMU 单核和 durable-shadow 与真实掉电的差别。
- 若主张兼容 Linux 应用，再完成 FUSE3 适配和 pjdfstest 子集。

## 投稿判断

### CCF-C full paper

补完 P0 和至少一个应用级 workload 后，项目有机会达到 CCF-C 系统论文的完整性要求。当前状态更适合继续做实验和写技术报告，直接投稿的主要风险是贡献边界不够集中，证据仍偏内核探针。

### ACM TOS

TOS 是 CCF-A，审稿标准会明显高于“有一个能运行的文件系统原型”。除了 P0–P3，还需要把机制和已有文件系统、数据库事务层、崩溃一致性工作做清楚的相关工作比较，并给出统计充分、可复现、可解释的端到端结果。当前不建议马上投稿 TOS。

## 当前下一步

已完成 CE ON 的聚焦重启持久性和崩溃一致性矩阵。下一步是把用户态 workload 的标记文件接入同一恢复 oracle，再做 SQLite 或 LevelDB 的应用级验证。这样才能把 CE ON 的性能收益和事务安全性放在同一个端到端证据链中。
