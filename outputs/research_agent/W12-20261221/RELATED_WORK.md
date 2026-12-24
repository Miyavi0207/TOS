# W12 相关工作机制审计

比较口径为研究对象、持久化模型、事务边界、恢复语义与本项目差异。项目指 Alien 中 DBFS2 的 CE/group 原型。以下文献中，官方文档和技术报告按其实际类型列出。未确认的条目不得当作正式论文引用。

## 1. TxFS
**TxFS: Leveraging File-system Crash Consistency to Provide ACID Transactions**，Yige Hu、Zhiting Zhu、Ian Neal、Youngjin Kwon、Tianyu Cheng、Vijay Chidambaram、Emmett Witchel，ACM Transactions on Storage，2019。[论文](https://doi.org/10.1145/3318159)

问题是通用文件系统缺少应用事务。利用文件系统 journal 提供原子持久化，通过私有副本和冲突处理支持隔离。边界是应用显式开始和提交的文件系统事务，恢复依靠 journal 的提交与重放。本项目使用 JammDB 单事务发布指定 inode 的冻结 epoch，当前没有同等的通用应用事务隔离。数据库后端本身不足以构成新颖性。

## 2. T2FS
**From Crash Consistency to Transactions**，Yige Hu、Youngjin Kwon、Vijay Chidambaram、Emmett Witchel，HotOS 2017。[论文](https://doi.org/10.1145/3102980.3102997)

研究跨文件系统、KV 和嵌入式数据库的应用事务设计，提出利用文件系统 journal 协调多个存储抽象。边界拟覆盖应用的跨抽象更新，恢复依托共同提交机制。该文为设计与初步结果，不能将所有设想当成已实现功能。当前项目的实验集中于一个 DBFS2 后端内的 inode 组。

## 3. CFS
**Lightweight Application-Level Crash Consistency on Transactional Flash Storage**，Changwoo Min、Woon-Hak Kang、Taesoo Kim、Sang-Won Lee、Young Ik Eom，USENIX ATC 2015。[论文](https://www.usenix.org/conference/atc15/technical-session/presentation/min)

针对应用更新中的写入排序成本，使用支持事务的闪存设备，选择性原子传播数据和元数据，延迟释放。边界为应用声明的原子代码区域及对应传播组，恢复依赖设备的原子传播保证。项目依赖数据库事务和块设备持久化契约，未证明具备 CFS 的完整接口。

## 4. OptFS
**Optimistic Crash Consistency**，Vijay Chidambaram、Thanumalayan Sankaranarayana Pillai、Andrea C. Arpaci-Dusseau、Remzi H. Arpaci-Dusseau，SOSP 2013。[论文](https://doi.org/10.1145/2517349.2522726) [作者介绍](https://research.cs.wisc.edu/adsl/Publications/optfs-sosp13.html)

研究日志文件系统的排序和耐久开销，通过 osync/dsync 分离顺序和耐久要求，结合校验与恢复协议。边界由文件系统更新及同步调用定义，不提供通用应用 ACID 事务。本项目在数据库提交中合并选定 inode 的持久化工作，不能将减少 flush 本身作为独有贡献。

## 5. CCFS
**Application Crash Consistency and Performance with CCFS**，Thanumalayan Sankaranarayana Pillai、Ramnatthan Alagappan、Lanyue Lu、Vijay Chidambaram、Andrea C. Arpaci-Dusseau、Remzi H. Arpaci-Dusseau，ACM TOS 2017。[期刊论文](https://doi.org/10.1145/3119897)

通过 stream 保证流内更新顺序并允许流间重排，帮助应用实现崩溃一致性。恢复保持所需顺序约束，流不等同于全有或全无事务。项目针对选定 epoch 的同一数据库提交，需单独证明多 inode 原子发布边界。该期刊版扩展 FAST 2017 版本。

## 6. SQLite WAL
**Write-Ahead Logging**、**Atomic Commit In SQLite**，SQLite 项目官方文档，持续维护，无固定论文年份或会议。[WAL](https://www.sqlite.org/wal.html) [原子提交](https://www.sqlite.org/atomiccommit.html)

WAL 以日志帧和提交记录表示数据库事务，读者使用快照，checkpoint 将内容写回主数据库。恢复识别有效提交；耐久性随 synchronous 设置及设备保证变化。WAL 模式下多个 ATTACH 数据库的事务不保证整体原子。项目的组成员是文件系统 inode，需证明其上层契约，不能把 SQLite 的隔离保证直接移植过来。

## 7. ALICE
**All File Systems Are Not Created Equal: On the Complexity of Crafting Crash-Consistent Applications**，Thanumalayan Sankaranarayana Pillai、Vijay Chidambaram、Ramnatthan Alagappan、Samer Al-Kiswany、Andrea C. Arpaci-Dusseau、Remzi H. Arpaci-Dusseau，OSDI 2014。[论文与工具](https://research.cs.wisc.edu/adsl/Publications/alice-osdi14.html)

研究应用更新协议对文件系统持久化属性的依赖。BOB 测试属性，ALICE 分析操作轨迹及可能的崩溃状态。事务边界由应用协议决定，恢复由应用执行。项目可借鉴应用不变量和故障枚举方法，现有 QEMU shadow 测试覆盖范围较窄。

## 8. exF2FS
**exF2FS: Transaction Support in Log-Structured Filesystem**，Joontaek Oh、Sion Ji、Yongjin Kim、Youjip Won，FAST 2022。[论文](https://www.usenix.org/conference/fast22/presentation/oh)

研究日志结构文件系统中的跨文件事务。通过显式事务成员、支持写回的事务设计和恢复机制协调多文件更新，实验包含 SQLite 和 RocksDB。其跨文件事务与写回处理高度相关。项目需在数据库 COW、epoch 选择、压力写回交错及成本方面给出可复核差异，不能主张首次跨 inode 提交。

## 9. DurableFS
**DurableFS: A File System for Persistent Memory**，Chandan Kalita、Gautam Barua、Priya Sehgal，2018 arXiv 预印本。[预印本](https://arxiv.org/abs/1811.00757)

针对 NVRAM 文件操作，数据使用 COW，元数据使用 redo log，以文件关闭为持久化与原子性边界。恢复依靠日志和已发布数据。项目使用块设备上的数据库事务，边界可包含选定的多个 inode。此处未核实正式期刊或会议版本。

## 10. AMINO
**Extending ACID Semantics to the File System**，Charles P. Wright、Richard Spillane、Gopalan Sivathanu、Erez Zadok，ACM TOS 2007。[论文](https://www.fsl.cs.sunysb.edu/docs/amino-tos06/amino.pdf)

直接在 Berkeley DB 之上构建事务文件系统，使用用户态 ptrace 拦截调用，借助数据库日志、锁和缓存。应用显式事务可覆盖多个系统调用，支持提交与回滚并提供隔离。该工作直接削弱数据库支撑文件事务的宽泛原创主张。项目聚焦内核适配下的 inode epoch 写回和组耐久路径，尚未达到其通用事务语义。

## 11. IFS / Inversion
**The Design and Implementation of the Inversion File System**，Michael A. Olson，USENIX Winter 1993。[论文](https://dsf.berkeley.edu/papers/S2K-93-28.pdf)

在 POSTGRES 上实现文件系统，利用数据库事务保护文件和元数据，提供历史访问和崩溃恢复。边界映射数据库事务。项目同样继承数据库耐久能力，差异须落在 epoch 冻结、写回与具体后端实现及评价上。IFS 在此按 Inversion 解释，须在投稿前确认引用意图。

## 12. Oracle iFS
**Oracle Internet File System**，Oracle 产品文档，9.0.1 版，未确认独立论文或 DOI。[官方文档](https://docs.oracle.com/cd/A91034_01/DOC/ifs.901/a81197/getstart.htm)

数据库支持的内容管理和文件访问服务，研究比较重点是数据库存储与文件访问接口。公开入门文档不足以核实底层提交粒度和恢复协议，故不推断跨 inode 原子性。与项目的具体内核提交协议不同，细节比较待技术资料支持。

## 13. SquirrelFS
**SquirrelFS: using the Rust compiler to check file-system crash consistency**，Hayley LeBlanc、Nathan Taylor、James Bornholt、Vijay Chidambaram，OSDI 2024。[论文](https://www.usenix.org/conference/osdi24/presentation/leblanc)

针对持久内存文件系统元数据顺序，采用同步 soft updates 和 Rust typestate 检查操作次序。恢复安全取决于元数据更新顺序，边界为相应更新协议，不提供通用多文件事务。项目的 Rust 实现不能据此声称编译期已验证崩溃安全。

## 14. Capybara
**Capybara: an Edge-Friendly Distributed Object Store for Diverse Serverless Functions**，Xin Chen、Manoj Prabhakar Paidiparthy、Chen Qian、Liting Hu，ACM Middleware 2025。[论文](https://doi.org/10.1145/3721462.3730946)

面向边缘无服务器函数，使用 DHT/P2P 对象存储和可编程处理器定制状态管理。其操作和策略边界服务于分布式对象访问。本文未确认其提供本项目所讨论的本地跨 inode 原子提交或相同恢复模型，作为外围工作引用。

## 15. Komainu
尚未定位到与文件系统事务或崩溃一致性明确对应的正式论文。公开同名项目包含不同领域的软件，例如 [OAuth 服务](https://docs.rs/crate/komainu-server/latest)。无法核实预期作品的题名、作者、年份、发表地、事务边界和恢复语义。此项标为待识别，需提供作者或论文链接后补审，暂不作为技术对比依据。

## 16. BreezeFS
**PlanetP: Infrastructure Support for P2P Information Sharing**，Francisco Matias Cuenca-Acuna、Christopher Peery、Richard P. Martin、Thu Nguyen，Rutgers 技术报告，2001。[机构存档](https://doi.org/10.7282/t3-s25f-3e50)

BreezeFS 是该报告中的语义文件系统，利用 PlanetP 为分布式文件提供内容查询与目录。数据由各节点本地文件系统保存。报告未给出与本项目可比的跨 inode 事务及崩溃恢复协议。作为外围工作，不能将其写成独立事务文件系统论文。
