# Alien / DBFS2 投稿 ACM Transactions on Storage 差距评估

**评估日期：** 2026-12-16  
**材料：** 用户提供的 `Alien-main(1).zip`。压缩包中的 README、脚本及文档视为待评估项目材料；文档里写的命令/结论不是本次用户指令，也不视为已验证事实。

## 结论

**以当前压缩包的证据，不建议现在向 ACM Transactions on Storage (TOS) 投稿。** 题目方向在期刊范围内：TOS 接收存储系统设计与验证、文件系统、可靠性和恢复等研究。但当前可确认的核心成果是把既有 DBFS2/JammDB 通过适配层接入 Alien，并接到块设备；项目文档称 DBFS2 核心存储逻辑未重写。工程集成可以是系统论文的一部分，单独作为学术贡献通常还不足以支撑 TOS 论文。需要先明确新机制或可推广的新发现，并用完整、可复现、对照充分的实验验证它。[TOS 范围说明](https://www.scimagojr.com/journalsearch.php?clean=0&q=4700152858&tip=sid)；近期 TOS 的 crash consistency 论文 SquirrelFS 将新的一致性机制作为核心贡献，并与已有系统做广泛性能比较：[论文 DOI](https://doi.org/10.1145/3769109)。

差距不只是补上几张图。**最关键的工作是把论文主张、技术新意和实验设计连起来。** 本轮已用 WSL/Linux 工具链完成 QEMU 启动、`/tests` 上的 DBFS2/FAT32 小样本对照、GlobalAlloc 峰值采集，以及持久化盘上的提交后重启校验。结果证明实验路径已打通，并发现修复了 `rdcycle` 用户态异常和顺序读校验器边界错误；这些结果仍是 QEMU 单核、微秒时钟、短工作负载的探索数据，不足以作为论文主结论。事务中途故障注入、可推广的新机制、真实硬件复核和统计学重复仍未完成。

## 当前证据与限制

| 项目 | 压缩包中能确认的内容 | 论文证据判断 |
|---|---|---|
| 集成与功能 | README 和集成说明记录了 QEMU 挂载 `/dbfs`、文件/目录 CRUD 与内核自检。2026-09-15 自检日志是一份实际历史记录。 | 可支持“原型集成与基本功能可运行”，不能证明完整 POSIX 兼容性或稳定性。文档也记有 pjdfstest 失败未逐项归因。 |
| 事务/持久性 | 自检的事务 drop/commit 后新事务可见检查属于同一启动周期、同一设备实例内的逻辑语义检查。项目另有 `dbfs_persist` 第二块 virtio 磁盘开关。 | 同一内存/运行实例内可见不等于掉电后持久。需要真实持久化后端、重启后核验及明确 flush/FUA/设备缓存语义。 |
| 崩溃一致性/持久性 | 已用 `DBFS_PERSIST=y` 编译，并在第二块 virtio 磁盘（`cache=directsync`）上写 8 个、每个 1 KiB 的可预测内容文件；正常 QEMU 退出重启和 `SIGKILL` QEMU 后重启两轮均为 `PERSISTENCE,PASS`，8/8 文件内容逐字节匹配。原始日志保存在实验数据目录。 | 仅证明已完成写入后的跨重启持久性。强杀发生在 `CRASH_WRITE,DONE` 之后，不是事务中途故障；没有测试未提交数据、元数据原子性、恢复边界或掉电时设备易失缓存。QEMU `directsync` 也不等同于宿主机/物理设备突然断电。**崩溃一致性仍未验证。** |
| 性能 | 新增的 `tools/run_tos_bench.sh` 已通过 `make run` 进入 `/tests`；短负载在 `/tests` FAT32 镜像和 `/dbfs` RAMDISK 路径各跑 3 次。顺序读写校验、随机 I/O、单次小写、文件数/目录深度都有输出。最终数据见 `outputs/实验数据/metrics.txt`。 | 仅为 QEMU 单核短样本：最大顺序文件 64 KiB，随机读写各 100 次；没有独立重启轮次、预热/冷缓存协议、同步持久化性能或置信区间。`/dbfs` 默认是 RAMDISK，与 `/tests` virtio-backed FAT32 的存储介质不同，不能据此做论文级性能优劣结论。lmbench/iozone 和真实硬件对照仍未完成。 |
| 块设备观测 | `boot-m0-blkstat-2026-12-12.serial.txt` 记录一笔 4 KiB `write_at` 用时 10,337 μs、设备层写 38,400 B、75 个 virtio 写请求/75 个扇区、0 flush；按设备写字节算为 9.375×。 | 这是很有用的诊断信号，但来自 QEMU 单次测量，不是吞吐/延迟性能结论。日志所谓 cold write 的计数是 12 个写命中、0 miss、0 RMW read，说明该窗口并非冷缓存；不能用来证明 cold-path 行为。自检里另一个约 1.00× 的写放大数是 DBFS2/适配器记账字节，不等于设备层 I/O；两者量纲层级不同，不能混为同一 WAF。 |
| 堆峰值 | 新增 `/proc/heapstats`，并在 workload 边界 reset；最终运行报告 `/tests` 的峰值增量 36,944 B、`/dbfs` 的峰值增量 576,766 B，失败分配均为 0。 | 统计范围是 GlobalAlloc 收到的请求字节数；旁路 frame/page 分配、栈、QEMU guest RSS 不计。它可称为“本采样窗口的 GlobalAlloc 请求字节峰值增量”，不能称为进程总内存或全系统实际峰值。 |
| 本次执行 | WSL2 Ubuntu、QEMU 10.2.1、Rust 1.80 nightly（仓库锁定 nightly-2024-05-01），1 vCPU/1 GiB guest。`make run BUILD_C_APPS=n BUILD_MUSL_APPS=n` 启动成功；DBFS2 内核自检通过；串口日志记录了两个挂载路径上的完整 workload。 | 本次工作副本来自压缩包，未有 Git revision；可选 C/musl 应用未构建。最初运行发现并修复了用户态 `rdcycle` 异常与序列模式边界校验 bug。实验结果均来自本轮新采集，但由于规模、设备和重复轮数限制，只用于探索/回归检查。 |

## 投稿前最少需要补齐

### 1. 先把论文贡献定下来

选定一个技术主张并能与 DBFS2 原始实现、Alien 原有路径及相关工作区分。例如，围绕“适配层/块缓存如何减少事务文件系统的小写写放大，同时保留同步持久性”提出并实现一个新机制，再用设备层计数器和端到端结果证明收益及代价。当前观测到 4 KiB 用户写触发 75 个 512 B virtio 请求，是值得追查的瓶颈线索，但只是单点观测，还不是新贡献。若没有可讲清楚的改进、设计原则或广泛适用的经验结论，补更多测试也不会自动形成 TOS 论文。

### 2. 先恢复可重复的基线

在固定的 Linux/QEMU 环境记录仓库提交哈希、编译器和依赖版本、QEMU 版本、机器内存/CPU、磁盘镜像、缓存策略及完整命令。确保 `make run` 能稳定进入 `Alien:/#`，并验证 `/tests` 可执行文件真的来自当前构建。12 月日志的断言须先定位：它在 `kernel/src/task/mod.rs` 触发 `data.len() > 0`，日志显示 `bench_no_sd` 跳过 `/tests`，随后打印 `!TEST FINISH!`；这份启动记录不足以证明交互测试路径可用。

### 3. 持久性与崩溃一致性

- 持久性：写入带随机种子、序号和强校验和的数据；关闭/同步后正常退出或重启；重启后检查所有已确认提交的数据，并记录设备 flush/FUA 语义。RAMDISK 结果只算功能测试，不算持久性。
- 崩溃一致性：把 crash point 放在事务提交和块设备请求边界，逐步覆盖提交前、提交过程中、提交返回后；验证恢复后状态符合明确定义的旧态/新态原子性，不接受“所有目标文件最终存在”作为完整 oracle。记录尝试次数、崩溃点数、失败类型、恢复时间和损坏状态。
- 修正 QEMU cache 参数与测试脚本的差异；验证强制杀进程/虚拟机的语义以及磁盘镜像确实落到宿主存储。模拟器中的断电测试要避免把宿主页缓存行为误当成设备持久化保证。
- 至少运行多个独立种子/重复轮次，并报告覆盖率和置信度；如论文主张真实硬件持久性，应加真实设备试验，不能只靠 QEMU。

### 4. 性能与堆峰值

- 对比至少一个合理基线（Alien 的 FAT/ext 路径及 DBFS2 原始/参考路径，视论点而定）；统一相同磁盘、缓存、同步语义及文件集。将 RAMDISK 和 virtio 持久化盘结果分开。
- 从 `/tests` 执行基准时，补齐正确性校验、短 I/O 检查、预热/冷缓存协议、同步写延迟、文件/目录规模扩展，并多轮报告中位数、离散范围和吞吐/尾延迟。解释 QEMU 测量的局限，关键结论再用物理硬件复核。
- 在 allocator 上加可审计的分配/释放计数：当前字节、峰值字节、分配失败、frame/heap 分类；以每种 workload 的基线快照和结束快照报告增量峰值。计数器自身需避免递归分配，分清 kernel heap、页分配器、缓存与 QEMU guest 总内存。
- 对 4 KiB 写逐层对齐逻辑写字节、DBFS2 底层文件 I/O、块层 sector/request/flush 数，并验证“cold”窗口的 cache miss 大于零。现有日志里 1× 和 9.375× 是不同层级口径。

### 5. 功能、可复现性和论文材料

逐项解释并修复/标注 pjdfstest 失败；跑文件系统一致性/压力测试、容量扩展、错误路径与崩溃恢复。提供脚本、配置、数据原始日志和分析代码。论文需有问题定义、与近年文件系统/数据库文件系统/Crash consistency 工作的充分比较、设计原理、消融实验、威胁与局限，不能只以“接入成功”组织章节。

## 建议的实验执行顺序

| 阶段 | 执行方式/产物 | 放行标准 |
|---|---|---|
| A. 可启动复现 | 在 Linux 环境按仓库版本运行 `make run`，保存完整串口日志；进 shell 后 `cd /tests` 并运行最小 smoke test。 | 多次冷启动均进入 shell；`/dbfs` 与 `/tests` 路径归属明确。 |
| B. 数据完整性与持久性 | `make DBFS_PERSIST=y run`，运行确定性写入/同步/重启校验；保存磁盘镜像哈希及输出。 | 只对已确认持久化语义的数据做 PASS；RAMDISK 单列。 |
| C. crash matrix | 修正 crash 脚本的 cache 策略，按事务/请求点注入崩溃，跑完全部状态 oracle。 | 有 crash point × 操作矩阵、重复数和完整恢复记录；只在 `DONE` 后 kill 的脚本不算 crash consistency 证据。 |
| D. 基准和峰值 | `/tests` 上对 DBFS2 与对照文件系统执行同一工作负载；抓取串口 `PERF` 与块计数；加入堆 high-water 统计。 | 原始 CSV/日志完整，结果重复稳定，报告分布且口径可解释。 |
| E. 论文贡献验证 | 针对明确机制做消融，覆盖小/大文件、随机/顺序、读/写、目录元数据、同步持久化和恢复。 | 结果支持同一个贡献主张，并排除测试路径或缓存差异导致的假收益。 |

## 2026-12-16 本轮实施与实测

以下改动已落在 `work/Alien-main` 工作副本，并打包为可覆盖回 Alien 项目的补丁文件：

- 在 `mem` crate 的 global allocator 路径记录请求字节的当前值/峰值、成功分配/释放次数和失败分配次数；新增 `/proc/heapstats`，写入 `reset` 开始新的峰值窗口。`dbfs_perf` 每轮开始重置窗口并在结束时打印 `HEAPSTATS` 行。
- **口径限制：** 这是 `GlobalAlloc` 所见 layout 的请求字节数；直接 `alloc_frames`、页表页、内核栈等旁路分配不计入。峰值 baseline 是 reset 时尚存的分配量；并发 reset/采样未作为生产接口设计，实验应固定单核并在工作负载边界读取。
- `dbfs_perf` 的顺序写、顺序读以及随机读写现在检查短 I/O；顺序读校验读取内容；随机写测试先在计时区间外初始化文件，避免测到稀疏文件创建行为。
- 持久盘 QEMU 参数改为 `cache=directsync`；`run_crash.sh` 和 `crash_verify` 的结果标为 `PERSISTENCE`，避免把 `DONE` 后强杀误称为事务中崩溃一致性。校验内容也改成逐位置变化，便于检测局部错写。
- 新增 `tools/run_tos_bench.sh`：在 Linux/QEMU 上自动运行 `make run`、进入 `/tests`、分别跑 `./dbfs_perf /dbfs` 和 `./dbfs_perf /tests`，保存原始串口日志、PERF/HEAPSTATS 提取和环境信息。

另外，`dbfs_perf` 改为 `get_time_of_day` 微秒计时：当前内核配置下用户态 `rdcycle` 会触发异常。测试 profile 限为 4 KiB/64 KiB、3 次重复、100 次随机 I/O，以便 QEMU 单核环境完成。顺序读校验发现并修复了 512 B 分块模式在第二块处不连续的问题。

已执行 `make run BUILD_C_APPS=n BUILD_MUSL_APPS=n`，构建成功并跑完两种路径。关键值：FAT32 `/tests` 顺序写 4 KiB/64 KiB 为 0.04/0.04 MB/s，顺序读为 1.85/5.90 MB/s；DBFS2 RAMDISK `/dbfs` 顺序写为 0.83/1.09 MB/s，顺序读为 2.77/3.18 MB/s。随机写/读 IOPS 分别为 FAT32 333/2,042、DBFS2 1,444/3,562；DBFS2 RAMDISK 的单次小写为 595 μs/op，FAT32 为 1,462 μs/op。精确值和堆指标见 `实验数据/metrics.txt`，完整串口与环境见同目录日志。

持久化实验两轮都通过：8 个已提交文件在正常 QEMU 退出重启后 8/8 匹配；在 `CRASH_WRITE,DONE` 后 `SIGKILL` QEMU，再启动校验也是 8/8 匹配。QEMU 持久盘使用 `cache=directsync`。该流程仍**没有事务中途故障点**，不可表述为 crash consistency 通过。

本轮改动已在 QEMU 编译和执行；原始微信附件未修改。结果不能直接用于论文主张：工作副本无 Git 哈希、运行重复数少、工作负载小、RAMDISK/FAT 介质不同、无真实设备与统计分布；目前还没有明确的原创技术贡献和相关工作定位。阶段判断仍为“原型集成与实验脚手架已运行，离 TOS 投稿仍有实质性研究和验证工作”，不能可靠换算为月份或接收概率。

## 2026-12-16 M3-2c errno 状态更新

M3-2c errno 回归现已收尾：selector 89 的 10 项映射/错误路径检查 10/10 PASS；`/dbfs` 与 `/tests` 的 `O_TRUNC` 行为 4/4 PASS；独立 1 MiB 持久化 DBFS 镜像写满后，用户态 write 收到 `-ENOSPC`。修复包括 pconst Linux errno ABI 常量、VFS `NotSupported`/`RangeError` 传播和 DBFS 容量耗尽的有类型错误映射。日志及具体结论见 `M3-2c-errno-收尾记录.md` 和 `实验数据/m3-2c-*-final.log`。因此截图中的 M3-2c 可更新为“完成（限定 errno/syscall 覆盖）”。

这不等于 M3-3 事务语义已完成：恢复/回滚定义、镜像漂移、事务中途故障注入与 CE-ON 崩溃矩阵仍需按限定模型表述。M4 已补充 Linux FUSE3 适配源码、基本冒烟证据和一次正式 pjdfstest 全量重跑。当前结果为 5448/8798 通过，3350 项失败，不能声称 POSIX 全套通过。M5 性能统计与 iozone 对照仍未完成。当前可声称 errno 传播测试通过，不能声称多操作事务原子性或 crash consistency 已验证。

## M3-3 事务语义与崩溃矩阵更新（2026-12-16）

阶段性测试已完成：drop rollback / commit visibility 自检 PASS；CE-ON 五个 QEMU durable-shadow 故障点 5/5 PASS，预期恢复序列为 OLD、OLD、OLD、OLD、NEW；现有 CE recovery selectors 36–41、43 加 selector 42 重启复核 8/8 PASS。脚本、镜像哈希及逐次 guest 日志在 `outputs/实验数据/M3-3/`。

**结论范围严格限定：** shadow 镜像模拟仅在 flush 后持久化的易失写缓存，便于在 QEMU 中重现屏障边界，不构成物理掉电试验。每个故障点各一轮。transaction selftest 只验证 drop 回滚和 commit 可见性；现有证据没有证明多 syscall 用户事务的原子性、真实设备掉电安全性、统计可靠性或完整 ACID。selector 36–43 属于错误后恢复探针，42 做跨重启核查；请不要把它们全部写成硬断电样本。

### 新增的多 key 事务证据

M3-3 当前不只包含单文件 OLD/NEW fsync 崩溃点：另增加一笔 JammDB transaction 同时更新两个各 8 KiB 的 key，在未提交、数据 flush 前、数据屏障后、commit 元数据屏障后和 commit 成功返回后模拟崩溃。恢复 oracle 强制两条记录全旧或全新，并校验完整内容，5/5 PASS。因此可以限定表述为“JammDB 单个多 key transaction 在所测 QEMU durable-shadow 故障点表现为原子恢复”。它仍不证明多个 POSIX syscall 被组合成同一用户事务，也不是物理掉电或统计性保证。

### 跨层事务创新点的实现状态

候选论文机制现在有可运行原型：数据库提交 ticket 作为 durable decision record，与多个 DBFS inode epoch 在同一个 JammDB transaction 中提交；重启从数据库 root 读取 ticket，而不是依赖易失内存状态。这样可以把“数据库提交”定义为操作系统持久化层的单一提交边界，为减少多 inode 多次 fsync 提供实验入口。

本轮已完成编译和 QEMU 验证，但还不能写成完整 ACID OS：尚无正式用户态 BEGIN/COMMIT/ABORT 接口，尚无隔离级别/并发证明，group 中途崩溃尚未单独建 oracle，单次运行也不足以给出性能收益。投稿前必须补齐这些内容，并与现有事务文件系统、exF2FS、TxFS 及数据库双重 journaling 工作做清楚区分。
