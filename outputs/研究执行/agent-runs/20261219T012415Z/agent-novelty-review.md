# D12 相关工作与创新点审计

## 执行范围

本审计只用于确定可投稿的技术主张边界。它不把已有的 QEMU durable-shadow 实验当作真实掉电证据，也不把 CE 的 group commit 当作完整的应用事务隔离。相关工作重点覆盖事务文件系统、应用级崩溃一致性、数据库提交与文件系统提交边界。

## 相关工作矩阵

| 工作 | 事务边界 | 持久化/恢复机制 | 隔离语义 | 与 Alien/DBFS2 的差异 | 可借鉴的评价维度 |
|---|---|---|---|---|---|
| TxFS, ACM TOS 2019 | 文件系统级 ACID 事务，借助 ext4 journal | journal transaction 原子应用，恢复重放 | 通过私有副本和冲突检测提供隔离 | TxFS 目标是通用 ext4 文件操作和完整 ACID。Alien/DBFS2 的 CE 是数据库后端中多个 inode epoch 的耐久提交手递交，当前没有完整应用隔离 | 多应用 workload、冲突率、事务大小、恢复结果 |
| T2FS / From Crash Consistency to Transactions, HotOS 2017 | 计划跨文件系统、嵌入式数据库、KV 的事务 | 依赖文件系统 journal，强调多存储抽象 | 目标是应用级事务 | 该工作已经提出跨存储抽象事务，所以“操作系统提供事务”本身不能作为唯一新颖性。Alien 需证明 DBFS2 内部数据库事务如何映射 inode epoch 和设备提交 | 跨抽象事务、API 边界、端到端应用 |
| CFS, USENIX ATC 2015 | 应用声明的 atomic code region | transactional flash 上的 atomic propagation group | 面向原子传播组，支持 abort/commit | CFS 的原子组是底层 flash 传播机制。Alien 的 CE 使用 JammDB COW 事务和 ticket，目标是 DBFS 文件切片、inode 元数据和空间账本的一次 commit | atomic group 大小、故障点、存储依赖 |
| OptFS, OSDI 2014 | 通过 osync/dsync 将写顺序和耐久性分离 | ext4 变体，优化 journal 提交 | 重点是 crash consistency 和 ordering | Alien 也减少不必要的 flush，但优化对象是同一 DBFS 事务中的多 inode epoch，不是 ext4 journal 顺序原语 | fsync/flush 数、延迟、顺序约束 |
| SQLite atomic commit/WAL | 数据库文件或 WAL 内部事务 | rollback journal/WAL + fsync | 数据库事务隔离由 SQLite 提供 | SQLite 已解决单数据库文件内 atomic commit。Alien 的差异只能在文件系统为应用提供跨 inode/文件集合的一致耐久边界，且必须用真实应用 workload 证明 | 数据库约束、WAL/rollback 模式、重启核对 |
| CCFS, ACM TOS 2017 | 应用更新协议的崩溃一致性 | 研究应用如何利用 fsync、rename 等协议 | 不提供通用 ACID API | 该工作说明应用通常依赖复杂顺序和 fsync。Alien 应量化减少 fsync 的同时是否保留应用所需恢复语义 | 应用协议、fsync 序列、恢复状态 |
| ALICE/应用崩溃一致性研究 | 应用级文件更新协议 | 枚举崩溃点和恢复结果 | 关注应用不变量 | Alien 的测试也应从文件系统探针扩展到应用不变量，而不是只报告 syscall 成功 | oracle、故障覆盖、应用不变量 |

主要来源：

- TxFS: https://dl.acm.org/doi/10.1145/3318159 ，论文预览 https://www.cs.utexas.edu/~witchel/pubs/hu18atc-txfs.pdf
- T2FS/From Crash Consistency to Transactions: https://doi.org/10.1145/3102980.3102997 ，https://www.cs.utexas.edu/~witchel/pubs/hu17hotos-txfs.pdf
- CFS: https://www.usenix.org/conference/atc15/technical-session/presentation/min ，论文 PDF https://gts3.org/assets/papers/2015/min%3Acfs.pdf
- OptFS: https://oslab.kaist.ac.kr/wp-content/uploads/esos_files/courseware/graduate/EE817/OptFS.pdf
- SQLite atomic commit: https://www.sqlite.org/atomiccommit.html ，WAL: https://www.sqlite.org/wal.html
- CCFS: https://dassl-uiuc.github.io/pdfs/papers/ccfs-tos.pdf
- TOS transactional integrity checker: https://www.eecg.utoronto.ca/~ashvin/publications/checking-tx-integrity-tos.pdf

## 当前可主张的创新点

在完成后续实验的前提下，最稳妥的创新表述是：

> Alien/DBFS2 introduces a database-backed durability handoff for file-system inode epochs. It freezes dirty per-inode epochs, validates all selected epochs under one commit lock, publishes data, inode metadata, space-accounting updates, and a durable group ticket in one JammDB transaction, and uses epoch buffering to merge repeated fsync-induced device submissions. The design exposes a recovery-decidable commit outcome for a group of DBFS inodes.

这个表述的重点是实现组合和可验证边界：

1. DBFS2 的文件内容、inode 元数据和空间账本都进入同一 JammDB commit，而不是只把 metadata 放进 journal。
2. group ticket 是同一数据库根中的决策记录，可用于恢复时区分已决定提交和未决定提交。
3. CE epoch 机制把写入与 fsync 提交分开，能在保持提交顺序约束的前提下合并重复设备提交。
4. 目前能主张的是“group durability handoff / crash-decidable outcome”。不能直接主张完整 ACID、跨应用抽象事务、真实掉电安全或线性一致性。

## 不能作为唯一创新点的说法

- “操作系统提供文件事务”已经被 T2FS、TxFS、CFS 等工作覆盖。
- “跨 inode 原子提交”单独看不足以区分已有事务文件系统，需要说明底层是 DBFS2/JammDB 的 COW 数据库事务、epoch 冻结和 ticket 恢复协议。
- “减少 fsync/flush”已有 OptFS、数据库 WAL/group commit 等先例，必须报告减少的设备写入、请求、flush、尾延迟以及堆峰值，并解释一致性约束。
- “支持 ACID”目前证据不足。CE 的代码注释已明确它是 commit-time group，不是 transaction isolation。只有补齐读隔离、并发冲突、abort、应用级不变量后才能讨论 ACID 的子集。
- “真实断电后安全”目前不能主张。已有矩阵是 QEMU durable-shadow 故障模型，属于可重复的持久性模型，不等价于物理介质掉电。

## 为 TOS/CCF-A 需要补齐的 D12 证据

1. 画出与 TxFS/T2FS/CFS/OptFS 的统一架构图，逐项标注 commit unit、data path、metadata path、durability oracle、isolation、API 层级。
2. 用同一应用 workload 对比 CE OFF、CE ON、普通 DBFS per-inode fsync、Linux ext4/XFS；至少报告事务完成率、p50/p95/p99、写请求数、flush 数、堆峰值和恢复后的应用不变量。
3. 运行 2/4/8/16 inode 的 group crash matrix，多次重复，覆盖 before-data, data-barrier, before-meta, meta-barrier, commit-return/unknown。每个结果都分类为 OLD、NEW、MIXED、UNKNOWN，不能把 UNKNOWN 归入 PASS。
4. 明确故障模型：QEMU durable-shadow、进程崩溃、内核崩溃、虚拟机断电、真实设备掉电分别能否覆盖。论文标题和摘要只能使用已经覆盖的模型。
5. 增加并发实验，包含重叠 inode 集、压力 flush 与显式 group commit 竞争、失败重试和 ticket 唯一性，记录是否出现 stale、double-commit、partial group。
6. 增加 SQLite 或 LevelDB 最小应用 workload，验证数据库约束和文件集合不变量。仅有内核探针不能支撑应用级事务主张。

## 结论

Alien/DBFS2 有潜力形成“数据库后端驱动的文件系统 group durability handoff + epoch writeback coalescing”这一论文主线。它与 TxFS 的分界在后端事务模型和文件数据表示方式，与 CFS/OptFS 的分界在不依赖 transactional flash 或 ext4 journal，而是把 DBFS2 的数据、元数据和空间账本纳入 JammDB 事务。当前证据仍不足以声称通用 ACID 或真实掉电安全。D12 的状态应记为 `PARTIAL`，直到上述对比、应用 workload 和故障矩阵完成。
