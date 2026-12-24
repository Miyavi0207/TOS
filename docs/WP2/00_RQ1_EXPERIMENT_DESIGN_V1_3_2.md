# 00 — RQ1 完整实验设计方案 v1.3.2

**中文题目：** 数据库后端文件系统中的跨 inode 耐久提交协调与成本权衡
**英文题目：** Cross-Inode Durable Commit Coordination and Cost Trade-offs in Database-Backed File Systems

- 版本：**v1.3.2（勘误修订，保持版本号；待用户签字冻结）**
- 日期：2026-12-23
- 修订依据：用户 2026-12-23 对 v1.3.1 的正式复审（裁定 **REVISE**；Newcombe 动态 \(z(\alpha)\) 判 PASS，契约内拒绝与协议失败互斥分类基本 PASS，固定窗口 ITT 与 H4 沿用 PASS），据此形成 v1.3.2 初版：(1) 修正 Fault Manifest 末尾换行与哈希声明不一致的问题，重新计算并统一主方案文首引用、`SHA256SUMS` 与文件实际 SHA-256；(2) 明确 run-level 与 event/call-level 计数单位，拆分 `n_protocol_fail_runs`/`n_protocol_fail_events`/`n_rejected_calls`/`n_attempted_calls`/`n_runs_with_rejection`，并据此修正失败率与拒绝率分子分母。随后用户 2026-12-23 对 v1.3.2 的正式复审裁定 **REVISE**，本轮按该复审做勘误修订并保持版本号不变：(a) 将 `n_protocol_fail_events` 拆为 `n_protocol_fail_calls`（提交调用级）与 `n_integrity_failure_events`（独立完整性事件级），保留 `n_protocol_fail_runs` 及配对比较定义不变，并规定同一根因级联表现不重复计数；(b) 统一 `TP_complete` 的措辞为完成运行条件下的描述性/条件指标，明确 `TP_ITT` 是唯一确认性吞吐端点。随后用户 2026-12-23 对 v1.3.2 勘误稿再次复审，裁定 **REVISE**（确认 `n_protocol_fail_calls`/`n_integrity_failure_events` 拆分与 `TP_ITT` 唯一确认性端点方向正确；指出交付代码块与 `SHA256SUMS` 不一致，且根因归并规则尚不可审计），本轮继续做最小勘误：(c) 在 §7.2B.1 固定 `root_cause_id`/`incident_id` 的分配、唯一关联、`ROOT_CAUSE_UNKNOWN`、原始日志依据、人工复核与冻结规则，并同步 §3.3、§7.2B、§7.3、§12、§13 与附录 H；(d) 以实际保存文件字节重算、校验并交付 `SHA256SUMS`，不手工修改哈希。勘误不改变研究定位、RQ、H1–H6、E1–E6、样本量、既有阈值、Newcombe 算法、固定窗口 ITT、H4 计时口径、故障模型或 WP2 边界；详见附录 H。随后用户 2026-12-23 对 v1.3.2 交付稿再次复审，裁定 **REVISE**（确认根因归并主要规则与统计口径通过；指出主方案交付代码块哈希与声明不一致、追加式审计表缺少版本快照与有效关联规则、`attribution_manifest_sha256` 缺少可执行的文件结构与哈希算法），本轮继续最小勘误：(e) 在 §7.2B.1 增加版本快照与有效关联规则、`attribution_manifest` 文件结构与哈希验证规则，并同步 §7.3、§12、§13 与附录 H；(f) 以实际保存的三个独立文件字节重算并交付 `SHA256SUMS`，不再以合并代码块替代原始文件；本轮不改变前轮已通过项。随后用户 2026-12-23 对 v1.3.2 代码块交付稿再次复审，裁定 **REVISE**（P1-A 版本快照与 P1-B manifest 主要设计通过；指出主方案代码块哈希仍不匹配、`linked_incident_ids` 等 CSV 复合字段缺少确定性序列化规则），本轮保持版本号做最后一轮最小勘误：(g) 在 §7.2B.1 第 10 条补充 CSV 复合字段的规范 JSON 序列化、排序/去重、空数组/空值、文本转义与标量格式规则，并同步 §12、§13 与附录 H；(h) 以实际保存的三个独立原始文件重新生成并校验 `SHA256SUMS`，以三个独立文件附件交付，不以合并代码块替代原始文件；本轮不改变前轮已通过项。随后用户 2026-12-23 对 v1.3.2 代码块交付稿与 CSV 复合字段序列化补充再次复审，裁定 **REVISE**（确认 CSV 复合字段序列化主体通过；指出按 run 重建根因计数缺少 `run_id` 过滤，且主方案的交付字节仍未通过哈希），本轮保持版本号做最小勘误：(i) 在 §7.2B.1 第 9 条补充按 `run_id` 过滤的逐 run 重建公式及 `root_cause_log.run_id` 一致性约束，并同步验证步骤、§7.3、§12、§13 与附录 H；(j) 重新生成并校验 `SHA256SUMS`，以三个真正独立的原始文件附件交付（不在回复正文中合并代码块）；本轮不改变前轮已通过项。
- 前版：v1.3.1：`research/rq1_experiment_design_v1_3_1/00_RQ1_EXPERIMENT_DESIGN_V1_3_1.md`，SHA-256 `18ad0769e15d35f39cbd3c80832707d7527e770e74e2138736916cc0332aef55`；其 Fault Manifest 按“UTF-8、LF、末尾保留换行”交付规范的 SHA-256 为 `635151f319e0c6b0118a983585a707e76eafef3b7f4d027fb2e8c77f635dca89`（v1.3.1 归档文件未在本地追加末尾换行时，`shasum` 会得到 `d83e7b8b5c8b54f68abce1f5b1e349731be34d0f43ca848513eea0206a34249b`；v1.3.2 起统一以“UTF-8、LF、末尾换行”的字节序列作为唯一交付与哈希口径）。v1.3：`research/rq1_experiment_design_v1_3/00_RQ1_EXPERIMENT_DESIGN_V1_3.md`，SHA-256 `8da88ec66207a7a766a4e8692bc6c91258cad2b8394067a26ef43bbcd6ec6467`；其配套 Fault Manifest SHA-256 `439a42f5f6c5782ee9289dd18187fa56573c39d379c9eefbbd2338cd01e53293`；v1.2：`research/rq1_experiment_design_v1_2/00_RQ1_EXPERIMENT_DESIGN_V1_2.md`，SHA-256 `6b22ea1aa7a8cef42b3f4dfbbeab514148d843350f0cb723c676a0dc1a97048b`；v1.1：`research/rq1_experiment_design_v1_1/00_RQ1_EXPERIMENT_DESIGN_V1_1.md`，SHA-256 `79721dbf65d939cd205b2ab18163aa954bec8882b08d09ba4d87ebebe5a763d5`；更早 v1：`research/rq1_experiment_design_v1/00_RQ1_EXPERIMENT_DESIGN_V1.md`，SHA-256 `6367e657b8c87e27138bf3b876c4c94d88b0ea1f1e2b1c10a4de8bb3fc49d75e`。**v1、v1.1、v1.2、v1.3 与 v1.3.1 原样保留，不覆盖、不改写**；v1.3.2 写在独立目录。
- 文件交付格式：本目录全部文件采用 **UTF-8 编码、LF 换行、文件末尾恰好一个 LF**（无 BOM、无 CRLF）；`SHA256SUMS` 与文首引用均按该字节序列计算。
- 性质：**实验设计修订文本**。本文件不批准 WP2，不修改源码/测试/oracle/Git，不运行 QEMU，不产生新实验数据。
- 当前项目基线（沿用，不重开）：WP1 工程交付 PASS·CLOSED；WP1 最终归档 PASS·CLOSED；Q5 持久 ticket CONDITIONAL；WP2 FROZEN（未获批准实施）。
- 研究对象：基于 JammDB 的 DBFS（运行于 Alien OS）。
- 依据材料：`rq1_gate1/`、`rq1_gate2/`、`rq1_gate2_rev1/`、`rq1_wp1/`、`rq1_wp1_review_final/`、`outputs/实验数据/`、`outputs/研究执行/`；W09 报告（C5/C6/C7 故障配置历史来源）。
- 配套附件：`01_FAULT_MANIFEST_C5_C7.md`（C4/C5/C6/C7 配置清单，v1.3.2 版本同步，SHA-256 `b69c2cb25fc7171b11476bef4c48ea89a88ac301103ce8b754ad6a8a78ae052d`；正文 §5.3.2 引用；当前状态为设计通过、配置 BLOCKED）。
- 行数说明：本文件不手写行数；以实际文件内容和 `SHA256SUMS` 为准（修正 v1 中静态行数描述问题）。
- 编号沿用：实验组 **E1–E6**、假设 **H1–H6**；历史证据编号（M0/M1/M2/W03/W07/D15/WP1/W09 等）只作引用，不与本轮实验混号。

---

## 0. 一页摘要

| 项 | 固定内容 |
|---|---|
| 核心研究问题 | 在数据库后端文件系统中，当多个 inode 发生修改时，如何协调它们的提交与持久化，在保证明确崩溃一致性语义的同时，降低同步 I/O、持久化屏障和提交协调成本，并控制对应用延迟及并发性能的影响？ |
| RQ1 | 跨 inode 提交协调能否保证预期的崩溃一致性？（主要实验：E2、E3） |
| RQ2 | 组提交能否降低持久化成本？（主要实验：E1、E5） |
| RQ3 | 降低持久化成本需要付出什么性能代价？（主要实验：E4、E5、E6） |
| 六组实验 | E1 基线性能与成本；E2 跨 inode 提交正确性；E3 崩溃一致性与恢复；E4 并发与锁竞争；E5 规模与负载敏感性；E6 消融与外部对照 |
| 主对照组 | `CE_PER_INODE`（逐 inode 提交）；参照 `CE_OFF`；处理组 `CE_GROUP(k)`（生产入口 syscall 2010 的 k 成员组提交）；固定开销对照 `CE_GROUP(1)` |
| 核心判据 | 正确性：在受测故障模型与预注册成员/修改类型下，成员文件数据 epoch 全 OLD 或全 NEW，**0 MIXED**、0 错判 Ok、0 panic；成本：主路径数据库写事务数 `N_tx_main` k→1、FLUSH 数显著减少；代价：按 §7 预注册配对 CI 与非劣效/显著代价规则分类，不做“组提交一定更快”的预设 |
| 统计核心 | 配对区组 `block_id`；固定暴露窗 ITT；run-level 失败率与 call-level 拒绝率（计数单位分开）；配对/独立失败率方法；E5 确认性 family 多重比较控制；H4 阶段归因证据门槛（§7.2–§7.4） |
| 研究边界 | 只研究“跨 inode 耐久提交协调 + 成本权衡”；**不**主张通用 ACID 文件系统、用户级事务 API、隔离级别、完整 inode 状态或目录命名空间原子性、物理掉电安全或任意崩溃安全；外部文件系统对照在无同语义基线时标 BLOCKED |

---

## 1. 研究定位、问题与边界

### 1.1 研究定位

本研究不是泛泛的文件系统研究，也不是实现通用 ACID 文件系统。研究对象是数据库后端文件系统（DBFS2/JammDB，运行于 Alien OS）在**多个 inode 同时被修改**时的提交与持久化协调问题。

四个研究重点（固定）：

1. **跨 inode 提交协调机制**：多个 inode 如何形成提交组，如何冻结修改集合，如何协调数据库提交；
2. **耐久性与崩溃恢复**：提交前、提交中、提交后发生崩溃时，恢复结果究竟是什么；
3. **提交成本模型**：减少多少数据库事务、块设备请求、FLUSH 和同步操作；
4. **性能代价与适用边界**：组提交是否增加锁等待、提交延迟，什么负载下有收益、什么负载下反而有害。

### 1.2 研究问题（RQ1–RQ3）

| 编号 | 核心问题 | 操作化表述 | 主要实验 | 主要产出 |
|---|---|---|---|---|
| **RQ1** | 跨 inode 提交协调能否保证预期的崩溃一致性？ | 在预注册成员集合、数据修改类型（覆盖写/追加写/同 inode 多写合并）与 QEMU durable-shadow 故障模型下，组提交成员的文件数据 epoch 恢复后是否严格为全 OLD 或全 NEW、无 MIXED、ticket/status 与选根一致、非法成员零状态修改、冻结边界成立？ | E2、E3 | 正确性结论 + 崩溃点/成员/错误覆盖矩阵 |
| **RQ2** | 组提交能否降低持久化成本？ | 相同文件集、相同逻辑写入字节下，`CE_GROUP(k)` 相对 `CE_PER_INODE(k)` 的主路径数据库写事务数 `N_tx_main`、块设备写请求/字节、FLUSH 数是否下降；辅助/后台/恢复事务单列；下降幅度随 k 如何变化？ | E1、E5 | 成本模型（主事务/辅助事务/请求/FLUSH/字节）+ k、负载敏感性曲线 |
| **RQ3** | 降低持久化成本需要付出什么性能代价？ | 组提交的提交延迟、锁等待、排队、对普通 fsync 的影响、吞吐与尾部分布如何变化？代价落在哪个阶段？多大规模/并发/负载下满足预注册非劣效界限、何时出现显著代价？ | E4、E5、E6 | 代价分解 + 适用区间/边界图 + 消融归因 |

论文结论形态（固定）：回答“**跨 inode 耐久提交协调在什么条件下有效、为什么有效、代价是什么、适用边界在哪里**”，而不是简单证明“组提交比逐 inode 提交快”。负结果（例如设备工作下降但应用延迟上升）是合法的研究结论，必须如实报告。

### 1.3 明确不主张（红线）

- 不主张已实现通用 ACID 文件系统、完整事务文件系统或用户级 `BEGIN/COMMIT/ABORT` 事务 API；
- 不主张读隔离、快照读、写写冲突检测或任意并发正确性；
- 不主张完整 inode 状态（时间戳、权限、所有者、目录项、命名空间等）原子发布；H1 的原子性**只限定**为预注册成员文件的数据 epoch（预注册切片内容及由此确定的文件长度）；
- 不主张物理掉电（physical power-loss）安全、任意写重排/随机撕裂安全或真实设备持久性（QEMU durable-shadow 是模型，不是物理掉电）；
- 不主张 ticket 是 OLD/NEW 恢复的必要条件（W03 已证伪；ticket 是可选的持久回执/身份）；
- 不主张“自动组恢复”或“挂载期组裁决”；
- 不主张 `CE_OFF`、`CE_PER_INODE`、`CE_GROUP` 之外未经实测的加速比；外部文件系统对照在无同语义基线时一律标 BLOCKED，不写跨系统优势；
- 不主张 64 / 8 MiB / 10 s 为最优参数（仅作实现配置与实验假设）；
- 不把同一实验批次的旧量值（如 D15/W07 的绝对耗时）与本方案新量值并表合并；
- 不把“满足预设非劣效界限”写成“统计等效”。

---

## 2. 研究假设（H1–H6，预先固定）

每条假设给出可观测预测与证伪条件。所有假设作为**确认性分析**冻结；数据采集后的新假设只能列为探索性并明确标注。

| 编号 | 对应 | 假设陈述 | 可观测预测 | 证伪条件 |
|---|---|---|---|---|
| **H1** | RQ1（E2/E3） | 经生产入口准入的组提交，在**预注册成员集合、数据修改类型与 QEMU durable-shadow 故障模型**下，对受测崩溃点表现为**成员数据 epoch 的原子发布**：恢复后组内成员文件的数据 epoch 全 OLD 或全 NEW，ticket/status 与恢复结果一致；同 boot UNKNOWN 裁决不猜测、不返回错误 Ok。该假设不覆盖时间戳、权限、目录项、命名空间等完整 inode 状态。 | 所有 E3 用例：0 MIXED；全 OLD 时 status=0/absent，全 NEW 时 status=1/present；同 boot 五终态与状态机预期一致。 | 任一用例出现可复现的 MIXED、部分成员 NEW、成员数据长度/内容不一致、错误 Ok 或内核 panic/损坏。 |
| **H2** | RQ1（E2） | 组提交的成员集合与冻结边界受控：成员=去重后的合法 DBFS 常规文件集合；任一成员非法→整组拒绝且零状态修改；冻结完成后，写回压力不能在选择集内单独提交组内成员。 | 合法组全部读回 NEW、组外文件不变；非法成员返回 ABI 规定的 errno 且镜像/状态哈希不变；压力场景不再出现 `NEW/OLD/OLD/OLD` 类分裂。 | 出现部分提交、部分成员状态变化、非法成员被接受、或冻结后压力仍把成员单独提交。 |
| **H3** | RQ2（E1/E5） | 在相同文件集与逻辑字节下，组提交降低持久化成本：一次组提交主路径只产生 1 个 JammDB 写事务（`N_tx_main=1`；逐 inode 为 k 个），辅助/后台/恢复事务单列并纳入 `N_tx_total`；设备 FLUSH 数随组大小显著下降；块设备写请求/字节不高于逐 inode（或不升高的结论需限定）。 | 主路径事务数严格 1 vs k；k≥2 时 FLUSH 数中位数比值 ≤0.5（k≥4 时更接近 1/k）；写请求/字节给出比值与 CI；`N_tx_total` 闭合。 | 同负载同字节下 `N_tx_main` 不为 1 vs k（核算错误）；或 FLUSH 数没有下降；或设备字节/请求反而上升且无解释；或辅助/恢复事务被漏记。 |
| **H4** | RQ3（E4/E1） | 组提交若产生性能代价，主要落在**提交执行阶段** `T_commit_core = T_commit_spill + T_pre + T_meta + T_commit_barrier`（`tx.commit` 内部：数据/元数据写与屏障、构建事务），而非准入/锁获取阶段；并发升高时锁等待会上升，但不是唯一来源。 | 按 §7.4 配对区组差分与最低有效配对门槛：`ΔT_commit_core` 为正且占正 `ΔT_total` 的多数；`ΔT_freeze + ΔT_lock` 不占多数；并发扫描给出锁等待随 c 的量化变化。 | 主要代价稳定出现在准入或锁获取阶段（而不是提交阶段），或阶段差分无法解释总延迟差，或阶段计时不自洽（重叠/缺项），或有效配对不足。 |
| **H5** | RQ2/RQ3（E5） | 组提交存在**适用区间**：收益与代价随组大小 k、每 inode 数据量、提交频率、并发度、8 MiB 预算边界而变；存在可重复的净收益条件和代价条件，不是全场景一致更快或一致更慢。不确定区是预注册 CI 规则的残余分类，不要求作为独立研究发现出现。 | 在 §5.5 的确认性 anchor cell 中至少存在一个可重复的**净收益区** cell 和一个可重复的**代价区** cell（同时置信区间 + 失败率门槛）；不确定区按 §5.5 规则标记并如实报告。 | 所有确认性 anchor 均落入同一类（全净收益/全代价/全不确定），或净收益/代价分类无法复现；只有探索性 cell 有信号不构成确认性支持；此时报告未观察到确认性边界差异并检查因素选择。 |
| **H6** | RQ3（E6） | 组件作用可分解：ticket 对 OLD/NEW 判定非必要（W03 既有结论），冻结/写闸是阻止压力分裂组提交的必要条件，reservation/ticket/计时插桩各自有可度量的成本贡献。 | ticket ON/OFF 恢复类别一致、成本差可测；无冻结时复现 `NEW/OLD/OLD/OLD`，有冻结时为全 OLD/全 NEW；插桩开销可量化。 | 消融结果与既有语义/成本预期相反且无法解释，或消融改变了生产默认行为。 |

---

## 3. 变量与操作化定义

### 3.1 自变量（因素与水平）

| 符号 | 因素 | 水平 | 适用实验 | 说明 |
|---|---|---|---|---|
| **M** | 提交模式 | `CE_OFF`（参照基线）；`CE_PER_INODE`（主对照）；`CE_GROUP(k)`（处理）；`CE_GROUP(1)`（固定开销对照） | E1–E6 | `CE_GROUP(k)` 经生产 syscall 2010 发起；`CE_PER_INODE` 走既有逐 inode fsync/提交路径；`CE_OFF` 为 CE 关闭的原路径 |
| **k** | 组大小（去重后成员数） | 1, 2, 4, 8, 16, 32, 64 | E1/E2/E3/E5 | 上限 `MAX_GROUP_INODES=64`；E2 正确性含 64；E1/E3 主网格 2/4/8/16 |
| **p** | 每个 inode 逻辑写入量 | 4 KiB, 32 KiB, 128 KiB | E5 | 32 KiB=1 slice；组总脏量 k×p 与 8 MiB 预算显式关系 |
| **f** | 提交频率/间隔 | 背靠背（无空档）、100 ms、1000 ms | E5 | 代表连续压力提交、中等间隔、稀疏提交；间隔计时从上一提交返回到下一次调用 |
| **c** | 并发调用者数 | 1, 2, 4, 8 | E4/E5 | 固定 QEMU vCPU=4（SMP4）；c=8 为超订，用于观察竞争 |
| **W** | 负载类型 | Micro-k（k 文件 × p 覆盖写+提交）；App-9（8 数据文件+1 marker，每文件 4 KiB，D09/D15 形态） | E1/E2/E4/E5 | App-9 用于与历史 pilot 的方向性对照（不合并绝对值） |
| **T** | 修改类型 | 覆盖写（同尺寸原地写）；追加写（跨 slice 扩展）；同 inode 多次写合并为一个 epoch（多次 write 后一次组提交） | E2/E3 | 每个成员在组提交前必须处于 open/有未提交修改状态；truncate/chmod 等元数据写不属 CE 数据 epoch 组提交路径（D15 拦截范围），列为 out-of-scope，不进入 E2/E3 主用例 |
| **F** | 故障注入点/配置 | W1–W17（见 §6）；durable-shadow 的 data/meta 屏障与 meta 撕裂配置（C4–C7 以 `01_FAULT_MANIFEST_C5_C7.md` 为准） | E3 | 每个故障点对应固定 oracle；每个 run 记录 `config_id` 与 `config_sha256` |
| **A** | 消融开关 | ticket ON/OFF；reservation ON/OFF；freeze/early-freeze ON/OFF；计时插桩 ON/OFF；写闸 ON/OFF（诊断） | E6 | 仅测试分支/获批构建；不得改变生产默认 |

### 3.2 控制变量（固定或配对控制）

| 控制项 | 固定值/规则 |
|---|---|
| 运行环境 | QEMU RISC-V virt；单/kernel 镜像固定；每批实验锁定 QEMU 版本（历史记录存在 7.2.22 与 10.2.1 两个版本，最终运行清单必须显式锁定一个，禁止跨版本合并）；vCPU 见各实验（E1/E2/E3 默认 SMP2，E4/E5 并发用 SMP4；同组对照内 vCPU 固定） |
| 内存 | guest 1 GiB（如平台需要可调，但同实验组内一致并记录） |
| 根盘/工作盘 | 相同大小、相同后端（virtio）、相同 cache 策略（持久化盘 `cache=directsync`，durable-shadow 盘与测试镜像按既有配置）；每轮新建/隔离镜像；镜像 SHA-256 在运行前后记录 |
| 文件系统参数 | `MAX_GROUP_INODES=64`、`CE_BUDGET_BYTES=8 MiB`、切片 32 KiB（除 E5 明确扫描的预算边界外不改）；`WAIT_TIMEOUT_TICKS` 不在 T1 改动生产默认（测试可注入时钟） |
| 文件集与初态 | 每轮 pre-create 文件并写入初始 generations（可校验哈希）；所有成员已 open 且有 open epoch；文件大小/初始内容固定 |
| 数据内容 | 每文件两个已知 generation：OLD（初始）与 NEW（本轮写入），含文件序号、generation 号与校验和，便于严格 oracle |
| 计时源 | QEMU virt 10 MHz `rdtime`（`CLOCK_FREQ=10_000_000`）用于内核阶段；用户可见延迟用 guest 时钟并在同批内校准；不同时钟源不得混算 |
| 插桩等级 | 同一对比中两侧插桩等级一致；E6 A4 专门量化插桩开销；分阶段计时为独立开关 |
| 配对区组 `block_id` | 同一 cell 的主对照与处理组各 1 个 run 组成 1 个配对 block，共享同一镜像模板、内核构建与宿主时段；`block_id` 贯穿 manifest、原始 CSV 与统计脚本（§4.2、§7.1） |
| 运行顺序 | 每个 block 内只有两个 run，顺序为预注册的 `AB` 或 `BA`（`pair_order ∈ {AB, BA}`）；跨 block 使用随机化平衡的 AB/BA 序列（如 4 个 block 为 AB/BA/BA/AB），不使用 block 内 ABBA；顺序由运行清单预先给出并记录在 manifest |
| 测量窗口 | 从用户态调用前开始到返回后结束；不计入 setup、格式化、文件初建与日志关闭时间；读回校验在计时窗口之外；H4 阶段计时另按 §7.4 的统一内核 `rdtime` 入口/返回边界定义，两者不得混算 |

### 3.3 响应变量（指标词典）

度量分四层，**层间不得互相替代**；同一指标必须绑定层与来源。

| 层 | 指标（符号） | 操作化定义 / 公式 | 单位 | 数据来源 |
|---|---|---|---|---|
| 设备层 | 写请求数 `N_req` | 测量窗口内块设备写请求（含 flush 是否单列见 `N_flush`） | 次 | 块层/virtio 计数器与串口日志 |
| 设备层 | 写扇区数 `N_sec` / 写字节 `B_dev` | 写扇区总数；`B_dev = N_sec × 512` | 扇区 / B | 同上 |
| 设备层 | FLUSH 数 `N_flush` | 窗口内块设备 FLUSH 请求次数 | 次 | 同上 |
| 设备层 | 设备写放大 `WA_dev` | `B_dev / B_logical`，`B_logical = k × p`（微基准）或总用户载荷字节（App 负载） | 无量纲 | 计算 |
| 数据库层 | 主路径写事务数 `N_tx_main` | 窗口内组提交主事务数：组提交数据切片、size、space 与**同一事务内**的 ticket/ce_meta 更新合计为 1；逐 inode k 次=k | 次 | 事务计数/钩子或按调用路径核算并核对 |
| 数据库层 | 辅助写事务数 `N_tx_aux` | ticket 记录或 `ce_meta` 若在独立事务写入则计入（当前设计二者与组提交同一事务，应为 0；以源码/钩子核对为准） | 次 | 同上 |
| 数据库层 | 后台/恢复写事务数 `N_tx_bg` / `N_tx_rec` | 窗口内后台压力写回、恢复/维护写事务分别计数 | 次 | 同上 |
| 数据库层 | 全部写事务数 `N_tx_total` | 窗口内全部 `tx(true)` 提交数；必须满足 `N_tx_total = N_tx_main + N_tx_aux + N_tx_bg + N_tx_rec` | 次 | 同上 |
| 数据库层 | 阶段耗时 | `T_freeze/T_lock/T_build/T_commit_spill/T_pre/T_meta/T_commit_barrier/T_finish/T_wait/T_total`；另定义 `T_commit_core = T_commit_spill+T_pre+T_meta+T_commit_barrier`（要求互斥非重叠，见 §7.4）；`T_total` 在 H4 中特指同一 `rdtime` 时钟、同一 syscall 入口/返回边界取得的内核路径总时间（`T_total_kernel`，§7.4）；`T_other = T_total − (T_freeze+T_lock+T_build+T_commit_core+T_finish)`（`T_wait` 若为主路径外等待则另列）；`T_lock` 是“取 `COMMIT_LOCK`”等待，不与含句柄获取的旧 `lock` 阶段混用；tick→µs 按 10 MHz（10 ticks/µs）且经校准核对 | µs | 仅插桩构建（独立开关）；与非插桩运行成对校验 |
| 应用/系统调用层 | 单次提交延迟 `T_commit_us` | 用户态调用 2010（或对应 fsync）返回耗时；每 run 内计算中位数/IQR，跨 run 以 run-level 中位数为观测 | µs | guest 用户态计时（主）+ 内核 rdtime（辅，分开报告） |
| 应用/系统调用层 | 吞吐 `TP` / `TP_ITT` | 固定窗口主指标 `TP_ITT`：每个进入测量窗口的 run 按 §7.2B 持续执行预注册循环负载直至 `W_plan`，`TP_ITT = Σ窗口内实际成功提交数 / (n_started × W_plan)`；完成计划最小批次后仍继续循环，不提前停止。完整运行吞吐 `TP_complete` 另按实际活动窗口计算，仅作描述；报 `files/s = k × commits/s` | ops/s、files/s | 由窗口内成功计数与固定 `W_plan` 计算；实际窗口字段另记 |
| 应用/系统调用层 | 计数单位与失败/拒绝指标（run-level、call-level 与完整性事件级分开） | **run 级**：`n_started`（启动 run 数）、`n_valid`（协议完整、至少完成 `N_min_plan` 且读回正确）、`n_protocol_fail_runs`（至少发生 1 次协议失败的 run 数；同一 run 多次失败只计 1）、`n_runs_with_rejection`（至少发生 1 次契约内拒绝的 run 数）。**调用级**：`n_protocol_fail_calls`（发生协议违背的提交调用数；两种模式均以实际提交调用为单位：`CE_GROUP` 每次协议违背的 syscall 计 1，`CE_PER_INODE` 每个协议违背的成员提交调用计 1；契约内预期拒绝不计入；仅作调用级描述，不用于 run-level 失败率或配对比较）、`n_attempted_calls`（测量窗口内实际发起的提交调用数；`CE_GROUP` 每批 1 次、`CE_PER_INODE` 每批 k 次）、`n_rejected_calls`（符合 ABI 的契约内预期拒绝调用数：`-EBUSY/-EAGAIN/-ENOSPC` 等且该次调用零状态修改；单列，不自动计入协议失败）。**完整性事件级**：`n_integrity_failure_events`（独立完整性事件数：panic、超时、断言、最终读回失败、计数缺失等；按不同 `root_cause_id` 去重：同一根因的级联表现只计 1 次，每个 `incident_id` 只关联一个 `root_cause_id`；`ROOT_CAUSE_UNKNOWN` 每个未归并事件单独建根因、不共享合并键；完整分配、复核与冻结协议见 §7.2B.1；同时报告 `n_root_cause_unknown`；与 `n_protocol_fail_calls` 分开报告，不简单相加后用于跨模式优劣判断）。**固定公式**：`failure_rate = n_protocol_fail_runs / n_started`、`rejection_rate = n_rejected_calls / n_attempted_calls`、`success_rate = n_valid / n_started`（§7.2）。 | run/次、% | run manifest / 日志 / syscall 返回 |
| 应用/系统调用层 | 接收/拒绝率与 errno 分桶 | 调用级拒绝率 = `n_rejected_calls / n_attempted_calls`；按 errno 分桶的调用计数（`-EAGAIN/-EBUSY/-ENOSPC/-EINVAL/-EFAULT/-EBADF/-EXDEV/-EIO` 等）；契约内预期拒绝只进拒绝分桶与 `n_rejected_calls`，契约外 errno 计入 `n_protocol_fail_calls`（调用级）；同一调用不得同时归入契约内拒绝与协议违背调用两类；若同一根因还导致完整性异常，按 §7.2B 规则单独记录 `n_integrity_failure_events`，不重复计同一根因的级联表现 | 次、% | syscall 返回统计 |
| 恢复/正确性层 | 恢复判卷 `V` | 每成员内容哈希与 OLD/NEW 比对，并校验文件长度；`V ∈ {all-OLD, all-NEW, MIXED, 其他/损坏}` | 类别 | 重启后读回与哈希 |
| 恢复/正确性层 | ticket/status 一致性 | 2011 返回值/errno 与记录状态、选根、成员集合一致（`0` absent / `1` present / 规定 errno）；**仅核对本轮 manifest 登记的 ticket**，不把历史 ticket 当作本轮判据 | 布尔/errno | 重启后 2011 与记录校验 |
| 恢复/正确性层 | 不变量计数 | `CE_EPOCH_DOUBLE_COMMIT==0`；dirty bytes 账平衡；frozen 成员写全部拒绝；每次 Ok(0) 有有效 ticket | 计数 | 状态快照/断言 |
| 资源层 | 堆峰值增量 `H_peak` | `/proc/heapstats` 在测量窗口的 GlobalAlloc 请求字节峰值增量（采样窗重置） | B | 内核接口（口径按既有 M5 记录，非进程总内存） |
| 资源层 | ticket/元数据字节 | 每次提交追加的记录字节：key 8 B + value `17+16k` B；`ce_meta.next_ticket` 8 B + `fs_uuid` 16 B（首次） | B | 记录格式核算 + 实测（E6 A1） |

**指标层纪律**：设备计数下降不等于持久性；应用提交延迟不等于设备工作量；恢复判卷结论不等于生产恢复路径；不同插桩/环境/镜像的耗时不得合并。以上与 gate1 冻结口径一致。

---

## 4. 对照组与实验条件

### 4.1 模式定义

| 代号 | 定义 | 角色 | 关键说明 |
|---|---|---|---|
| `CE_OFF` | CE 关闭（既有写路径，逐 inode 同步/提交） | 外部参照基线 | 用于说明原始路径成本；不作为组提交的主对照（机制不同，变化不止组提交） |
| `CE_PER_INODE` | CE 开，逐 inode 提交（k 个成员各自提交） | **主对照组** | 与处理组同文件集、同逻辑字节、同镜像、同环境、同插桩 |
| `CE_GROUP(k)` | CE 开，经生产 syscall 2010 对 k 个成员一次组提交 | **处理组** | k=1 时等价单成员组路径，用作固定开销对照 |
| `CE_GROUP(1)` | 生产组提交路径的 1 成员特例 | 固定开销对照 | 对比 `CE_PER_INODE` 的单成员路径，分离“组 API 固定开销”与“k 增大效应” |
| 消融变体 | `NO_TICKET` / `NO_RESERVATION` / `NO_FREEZE` / `PROBE_OFF` / `NO_WRITE_GATE`（诊断） | E6 消融 | 仅测试构建或获批分支；不改生产默认 |
| 外部基线 | 同客体可用 ext4/FAT32 等 | 可选外部对照 | 仅当同持久化语义、同 harness、稳定可重复时纳入；否则 BLOCKED 并仅报 DBFS 内部权衡 |

### 4.2 对照匹配与配对规则

1. 同一对比内，文件数、文件初态、每成员写入字节、总写入字节、提交次数（逻辑批次）一致；
2. 每轮均为**独立冷启动**（新 QEMU 进程 + 新镜像或从同一只读模板复制）；镜像哈希记录；
3. 同环境的两种模式必须使用同一内核构建（消融除外，消融用单独构建并记录 hash）；
4. 负对照（非法成员/参数）必须证明“零状态修改”：对比调用前后的镜像/状态摘要（数据、记录、ce_meta 字节）一致；
5. 历史 pilot（D15/W07 等）只作假设来源与方向性预期，不进入最终统计表；最终表格只用按本方案新采集的数据（或显式标为 historical）；
6. **配对区组规则**：对每个性能/成本 cell 分配唯一 `block_id`；一个完整 block 包含主对照与处理组各 1 个 run（若含 `CE_OFF` 参照，则另记同 block 的参照 run，不进入主配对对比）。block 内执行顺序为预注册的 `AB` 或 `BA`（`pair_order ∈ {AB, BA}`）；跨 block 使用随机化平衡的 AB/BA 序列（如 AB/BA/BA/AB），**不是 block 内 ABBA**。两模式共享同一镜像模板、内核构建与宿主时段；`block_id`、`pair_order` 写入 run manifest 与原始 CSV；
7. **不完整配对**：若 block 只有一侧（缺失、启动失败、未进入测量窗口等），该 block 记为 `incomplete`，不进入主配对推断；必须保留并报告 `incomplete` 的原因与两侧数据，不得悄悄当作完整配对；完整案例分析与按启动 run 的 ITT 汇总按 §7.2 分开报告。失败率端点的配对定义、不完整处理与最低配对数按 §7.2B；两侧均已进入测量窗口且二元协议结果可判定的失败 block 仍是失败率端点的完整配对，不因连续性能指标缺失而自动退出失败率配对。

---

## 5. 实验组 E1–E6 详细方案

> 每组按“目的—因子—流程—指标—通过标准—依赖”固定。n 为独立冷启动轮数/配对数；“run”是本方案的基本实验单元（一次独立 QEMU 冷启动执行一个固定 case/配置）；“block”见 §4.2。

### 5.1 E1 — 基线性能与成本测量（RQ2，兼 RQ3 描述）

**目的**：在固定负载下建立 `CE_OFF`、`CE_PER_INODE`、`CE_GROUP(k)` 的设备层成本与提交延迟基线；验证成本模型（1 个主路径数据库事务 vs k 个；2 次 FLUSH vs 2k 次）。

**因子与水平**
- E1a（App-9 主基线，k=9 成员=8 数据+1 marker，每文件 4 KiB 覆盖写）：`CE_OFF`、`CE_PER_INODE`、`CE_GROUP(9)`；每模式 n=10 个独立冷启动（主对照 vs 处理组为 10 个配对 block）；每次运行至少完成 20 个提交批次（每批 9 成员逻辑写）；若 20 批在 `W_plan` 前完成，按 §7.2B 在同一窗口内继续循环同一 20 批序列，直到 `W_plan` 截止，窗口内全部成功批次计入 `TP_ITT`。
- E1b（单成员固定开销对照）：`CE_PER_INODE(1)` vs `CE_GROUP(1)`，每模式 n=10 个配对 block；其余同 E1a（每批 1 文件 4 KiB，20 批）。
- 可选分阶段计时（E1c）：在 E1a/E1b 中抽取配对子集（n=5 个 block）用插桩构建跑 `T_freeze..T_finish`；与非插桩主结果分开报告，用量化后的插桩开销校正；不得把两套耗时并表。阶段计时须满足 §7.4 的互斥/非重叠要求。

**流程（每 run）**
1. 隔离镜像 → 冷启动 → 挂载 → 创建 9 文件（App-9）或 k 文件，写入 OLD generation，确保全部 open 并读写预热（固定预写字节，不计时）；
2. 记录起始镜像/状态摘要；开始计时窗口；至少执行 20 个批次；若 20 批在 `W_plan` 前完成，则在同一窗口内继续循环同一 20 批序列直到 `W_plan` 截止（按 manifest 的 `block_id`/`pair_order` 执行）：
   - `CE_PER_INODE`：对每成员执行逐 inode 提交（每个计划批次对应 k 次单 inode 提交；20 批为最小，额外循环批次同理）；
   - `CE_GROUP`：每个批次调用 syscall 2010 提交 k 个成员（每个计划批次 1 次 syscall；20 批为最小，额外循环批次同理）；
   - `CE_OFF`：按既有路径执行同样 20 批写入/同步（额外循环批次同理）；
3. 记录每批次延迟、返回码、设备计数窗口、堆峰值；窗口结束后读回校验（不计时）；
4. 输出固定格式 CSV 行（每 run 一行汇总 + 每批明细）并保存原始串口日志；记录 `n_started/n_valid/n_protocol_fail_runs/n_protocol_fail_calls/n_integrity_failure_events/n_root_cause_unknown/n_attempted_calls/n_rejected_calls/n_runs_with_rejection`。

**主/辅指标**：主指标 = `N_tx_main`、`N_flush`、`N_req`、`B_dev`、`T_commit_us`（每批中位数）、`TP`；辅指标 = `N_tx_aux/N_tx_bg/N_tx_rec/N_tx_total`、阶段耗时（E1c）、`WA_dev`、`H_peak`、错误/拒绝数、失败率。

**通过标准（判定规则）**
- 数据完整性门槛：每 run 必须至少完成计划最小 20 批且读回正确，并继续按 §7.2B 循环到 `W_plan`；出现运行失败、计数缺失或镜像哈希不一致 → 该 run 记 `protocol_fail` 并按 §7.2 处理，不静默剔除；
- 成本核算门槛：`N_tx_main` 必须严格满足：每个窗口内成功批次在 `CE_GROUP` 为 1、在 `CE_PER_INODE` 为 k，`CE_OFF` 按既有路径计数；计划最小 20 批只作完整运行门槛，窗口内额外循环批次同样计入；`N_tx_aux/N_tx_bg/N_tx_rec` 全部记录并核对 `N_tx_total` 闭合；若窗口内有辅助/后台/恢复事务，必须单列，不得并入 `N_tx_main` 或隐去；`N_flush` 若与理论模型（JammDB 每提交 2 次 FLUSH；逐 inode 2k 次）不一致，必须逐一解释（如预写/后台活动），否则该批数据不作成本结论；
- H3 支持条件（操作化）：同一负载/字节下，每个有效配对 block 的 `N_tx_main` 严格为 1 vs k，且 `N_flush` 配对区组中位数比值 ≤0.5（k≥2）且配对 bootstrap 95% CI 上限 <1；`N_req/B_dev` 报告比值与 CI，若未下降则 RQ2 结论限定为“主路径事务与屏障数减少”，不得写“设备工作量全面下降”；
- H4 描述性/归因判据：按 §7.4 计算配对阶段差分与占比；若出现显著延迟上升，必须报告是否满足 H4 支持规则；不满足时只能报告阶段现象，不得声称“提交阶段主导”；
- 失败率与性能：延迟/吞吐主估计只使用 `n_valid` 完整运行，必须同时报告 `n_valid`、`n_protocol_fail_runs`、`n_protocol_fail_calls`、`n_integrity_failure_events`、`n_root_cause_unknown`、`n_attempted_calls`、`n_rejected_calls`、`n_runs_with_rejection`、run-level `failure_rate`、call-level `rejection_rate` 与 `W_plan` 口径下的 ITT 有效吞吐（§7.2）；若按 §7.2B 预注册配对方法计算的 run-level 失败率差 95% CI 排除 0，该 cell 不得用于净收益结论；
- 负结果：如果组提交在该主负载上延迟上升（如 D15/W07 方向），必须原样报告差值、CI 与阶段占比，不能只报 FLUSH 下降。

**依赖与当前状态**：`CE_GROUP` 的 syscall 2010 入口与 `CE_PER_INODE` 路径已在 WP1 基线可用；E1a/E1b 的机制前提已满足；E1c 需要计时插桩构建（T2 型改动，需批准）；本轮不运行。

---

### 5.2 E2 — 跨 inode 提交正确性（RQ1；非崩溃语义层）

**目的**：验证成员集合完整性、重复/无效成员、修改类型、冻结边界与部分成员失败处理；保证 syscall/API 语义与 ABI v2 一致。

#### E2a — 成员集合、错误路径与修改类型（生产入口，非崩溃）

**因子与水平**
- k ∈ {1, 2, 4, 8, 16, 64}（合法组成员，修改类型：覆盖写 / 追加写（跨 slice）/ 同 inode 多次写合并为一个 epoch）；
- 成员组合负例：
  - 重复 fd：`[fa, fa, fb]` → 去重后 k=2，应成功且只提交 {fa,fb}；
  - 含已关闭 fd：`[fa, closed_fd]` → `-EBADF`，零状态修改；
  - 含目录 fd：`[fa, dir_fd]` → `-EINVAL`，零状态修改；
  - 含非 DBFS inode（管道/设备等，若可构造）→ `-EINVAL`，零状态修改；
  - 跨挂载成员（若未来有第二个挂载）→ `-EXDEV`，零状态修改（单挂载下标记 NOT RUN）；
  - 参数边界：`nfds=0` → `-EINVAL`；`nfds=65` → `-E2BIG`；`fds=NULL,nfds=1` → `-EFAULT`；`flags≠0` → `-EINVAL`；
  - 2011 查询：`ticket=0`/`ticket>i64::MAX` → `-EINVAL`；legacy v1 记录 → `-EINVAL`；不存在 ticket → 0；成员不符 → `-EINVAL`（按 rev2 07 D-5.2）；`fs_uuid`/ce_meta 缺失且记录存在 → `-EIO`（D-5.1，仅在可构造损坏分支测试时）；
- 每组 n=3 次独立冷启动；每个 run 内依次执行该 k 的合法/负例用例并记录每例结果。

**流程**：镜像准备 OLD → 逐用例发起 2010/2011 → 记录返回值/errno、ticket、读回（合法组全 NEW、组外不变）、调用前后状态摘要（非法组零修改）→ 输出逐用例结果行。

**通过标准（必须全满足，否则 E2 失败）**
1. 全部合法组用例：k 个成员全部读回 NEW（哈希一致），非成员文件保持 OLD；
2. 所有非法/边界用例：返回 ABI 指定 errno，**调用前后镜像/状态摘要逐字节一致**（零状态修改）；
3. 重复 fd 用例：去重后行为与显式 k 成员组一致；
4. 部分成员失败（任一成员非法或预算拒绝）：整组拒绝，无任何成员变为 NEW，无 ticket 记录；
5. `CE_EPOCH_DOUBLE_COMMIT==0`，dirty bytes 账平衡；
6. 0 panic、0 未映射错误。

#### E2b — 冻结边界与压力竞争（RQ1；并发/写回层）

**目的**：验证组冻结后写回压力不能把组内成员单独提交（消除 W02 反例：先提交成员 0 → `NEW/OLD/OLD/OLD`），并验证部分成员失败的处理。

**因子与水平**
- 条件 A（历史反例复现，无早冻结/无写闸）：4 成员组，成员 0 填满 8 MiB 预算触发压力先提交成员 0，然后调用组提交 → 预期复现 `NEW/OLD/OLD/OLD`（作为负面对照，证明实验能检测问题）；
- 条件 B（有早冻结/写闸机制）：同一场景 → 压力在组完成前不得选组内成员；预期组提交成功全 NEW，或整组明确拒绝且全 OLD（二者之一由状态机决定，不允许混合）；
- 条件 C（组事务前后 hook 注入 pressure）：压力触发点在组事务前/后，观察受害 ino 是否为组外；
- 条件 D（部分成员失败）：某成员写前预算/权限失败 → 整组拒绝、全 OLD、无 ticket；
- 每条件 n=10 次独立运行（调度相关）；确定性 hook 场景另加 n=3。

**通过标准**
- 条件 A 必须复现历史反例（证明检测灵敏度）；若未复现需检查压力触发路径，不得据此宣布机制有效；
- 条件 B/C：**10/10 运行**中，组内成员无单独提交、无 MIXED；组结果只能为全 NEW（成功且有 ticket）或全 OLD（明确拒绝且无 ticket）；
- 条件 D：全部运行整组拒绝、全 OLD、成员仍可继续被合法提交；
- 任何 MIXED、部分成员改变、压力绕过冻结 → E2 失败并阻塞 RQ1 结论。

**依赖与当前状态**：E2a 在 WP1 基线上可运行（selector 147 已有 48 例 pilot 覆盖，但最终以本方案用例与统计为准）；E2b 依赖 WRITE_GATE/冻结协议/早冻结（Q3 尚未实现，WP2 冻结），当前 **BLOCKED**，不得在未实现前声称冻结边界成立。

---

### 5.3 E3 — 崩溃一致性与恢复（RQ1）

**目的**：在提交过程的不同阶段注入故障，检查恢复结果为全 OLD、全 NEW、UNKNOWN、INVALID、MIXED 中哪一种；严格区分**同 boot 的 UNKNOWN 裁决**与**跨重启恢复**。

#### 5.3.1 两种恢复层（不得混为一谈）

| 维度 | 同 boot UNKNOWN 裁决 | 跨重启恢复 |
|---|---|---|
| 触发 | 提交点后结果未知（LostAck、屏障/设备错误、probe 不确定等） | 崩溃/重启后 mount |
| 状态来源 | 进程内 CE 状态机 + 磁盘根/切片探测（若实现，WP4 五终态） | JammDB 双 meta 选根 + 切片/记录读回；**无持久 frozen 状态**；mount 不调用 `recover()` |
| 终态/输出 | `NEW_DURABLE`（返回 ticket）/`OLD`（`-EAGAIN`）/`UNRESOLVED`/`INVALID`/`MIXED`（`-EIO` 冻结） | 恢复判卷 OLD 或 NEW（每成员全同代）；2011 status 0/1/errno |
| 判定依据 | 当前内存 CE 状态机与探测结果 | 只依赖持久根与读回，不依赖 ticket 作为恢复判据（W03） |
| 测试组 | E3b（依赖 WP4 实现） | E3a/E3c（崩溃点矩阵） |

#### 5.3.2 故障注入点（W1–W17；对 gate2 09 §4 的固定映射）

故障模型固定为既有 **QEMU durable-shadow**：影子盘仅在设备 flush 完成后吸收写入；崩溃=在该点丢弃未 flush 的影子写入并重启。该模型不是物理掉电；不得外推任意撕裂/控制器缓存。每用例：注入 → 重启 → mount → 读回 + 2011 status → 断言。

**配置唯一来源声明（回应 P1-7 与 v1.1 复审）**：C4–C7 的每个 durable-shadow 配置以配套附件 `01_FAULT_MANIFEST_C5_C7.md` 为唯一清单；C4 的 durable-shadow 配置（若采用）也纳入同一字段与哈希冻结纪律。每个 run 的 manifest 必须记录 `config_id`、`config_sha256` 与配置冻结状态。偏移、目标 meta 页/布局、首待落扇区、写入顺序与配置哈希未填全前，该配置不得运行；不得在观察结果后临时选择配置或解释。**设计通过不等于配置已冻结**：附件当前为“结构设计通过、具体配置 BLOCKED”。W09 的 8 配置仅作历史配置来源（测试探针路径、每配置 1 次，且 256 B 场景不能证明关键元数据被撕裂），**不作为生产路径 PASS**；其中 `C5-TEAR-256` 仅作历史配置复现，不能当作已验证的 meta 撕裂覆盖；`C6-META-KEEP-1SEC` 的 NEW 预期须由实际 meta 页布局、目标页、首待落扇区与写入顺序验证，不能仅凭“保留一个扇区”推断。

| ID | 故障点（W） | 注入方式（固定） | 预注册恢复 oracle |
|---|---|---|---|
| C1 | W1 未进入/准入拒绝 | syscall 前停机 / 触发 admission 拒绝 | 全 OLD；status absent（0） |
| C2 | W2 freeze 后、锁前 | 停机于 `HOOK_BEFORE_COMMIT_LOCK` | 全 OLD；status 0 |
| C3 | W3 持锁、tx 前 | 停机于 `HOOK_BEFORE_TX` | 全 OLD；status 0 |
| C4 | W4/W5a 数据页写出后、PRE 完成、meta 前 | `HOOK_AFTER_PRE_BARRIER` 或 durable-shadow 数据屏障配置（参考 W09：`C4-DATA-KEEP-1SEC`/`C4-DATA-KEEP-4SEC`→OLD；实际配置以附件为准） | 全 OLD；status 0；无 MIXED |
| C5 | W5b meta 撕裂/半写 | durable-shadow 配置见附件：`C5-TEAR-16`/`C5-TEAR-64`/`C5-TEAR-96` → OLD；`C5-TEAR-256` → NEW（按 W09 历史配置；生产路径须按附件重测） | 按附件逐配置：OLD 或 NEW；**绝不 MIXED**；mount 不 panic；status 与选根一致 |
| C6 | W6-new meta 已持久、COMMIT 屏障未完成 | durable-shadow 配置见附件：`C6-META-KEEP-1SEC` → NEW；若配置为丢弃/未持久新 meta → OLD（配置在附件中预先成对定义） | 按配置为全 NEW 或全 OLD（配置决定，预注册）；绝不 MIXED；status 与读回一致 |
| C7 | W6-old meta 未持久 | durable-shadow 配置见附件：`C7-META-PRE-FLUSH-STOP` → OLD | 全 OLD；status 0 |
| C8 | W7 COMMIT 后、finish_ok 前 | 停机于 `HOOK_AFTER_COMMIT_BARRIER` | 全 NEW；status 1 |
| C9 | W8/W9 finish 后 / 返回后 | 停机于 `HOOK_AFTER_GROUP_COMMIT` / syscall 返回后 | 全 NEW；status 1 |
| C10 | W10 pressure 并发提交崩溃 | 写回压力 hook + durable-shadow | 组 M 全 NEW 或全 OLD；pressure inode 自身全 NEW 或全 OLD；无跨组混合 |
| C11 | W11 fsync 等待者崩溃 | 在飞组 + 等待者 + 停机 | 同 C6/C7；无等待残留 |
| C12 | W12 bypass 写交错崩溃 | 触发 `dbfs_write_direct`（预算耗尽 bypass）+ 停机 | 两组事务各自全 OLD/全 NEW；无 MIXED；ticket 身份正确 |
| C13 | W13 admission 拒绝 | 触发 EBUSY/EAGAIN 后停机 | 全 OLD；无残留 |
| C14 | W14 裁决中崩溃 | 注入 Meta.LostAck 触发 hook，在 hook 判定/恢复 flush/apply 前停机 | 按 W5/W6 选边；重启不跑 `recover()`；读回与选根一致 |
| C15 | W15 恢复 flush 后、apply 前 | hook 内停机：`commit_epochs_ex` 的 unknown 分支 probe=VISIBLE_NEW → `dev.fsync()` 成功 → 在内存裁决 apply（`finish_ok_batch`/`SLICES` 更新）前停机；见下方 C15 专项定义 | 重启后全 NEW；status=1（仅本轮 ticket）；选根为 `base_tx+1` 的新 meta；无 MIXED |
| C16 | W16 clean unmount 后重启 | 卸载 → 重启 | 全 NEW；**仅本轮 manifest 登记的 ticket 集合**全部 present |
| C17 | W17 mount 预检失败 | 破坏两 meta 页/结构页 | mount 返回 `-EIO`；不 panic；不自动格式化；镜像字节与**注入损坏完成、mount 开始之前**的快照逐字节一致 |
| C18 | 单 inode 生产 fsync 的 W 点 | 同 C4–C9，但 n=1（组退化） | 同构断言；ticket 存在/缺失一致 |

**C15 专项定义（回应 P0-4）**：

- **调用路径**：C15 属于**同 boot UNKNOWN 裁决路径**，不是跨重启 mount 恢复路径。`commit_epochs_ex` 在 `tx.commit()` 返回 `outcome_unknown` 后、持 `WRITE_GATE` 调用 group recovery hook；hook 内 probe 发现 `VISIBLE_NEW`（选中根 `base_tx+1`，ticket 记录与 k/k 切片匹配），执行一次恢复期 `dev.fsync()`；C15 注入点在 `dev.fsync()` 成功返回之后、hook 返回后 `apply` 裁决之前（建议 hook 名 `HOOK_AFTER_RECOVERY_FLUSH_BEFORE_APPLY`，WP4 实现时固定并在 manifest 记录）。
- **崩溃时持久化状态**：恢复 flush 已完成，因此新的 meta 页/根（`base_tx+1`）与成员数据切片已在持久模型中；尚未发生的是**内存** CE 状态 apply（`SLICES` 的 committed/finish 更新、dirty 账结算），这些内存状态在重启后全部丢失。
- **重启后判卷路径**：mount 做 meta 页结构预检 → `DB::open` 按 JammDB 双 meta 选 `tx_id` 最大的有效根（即 `base_tx+1`）→ `ce_on_mount_reset()` 清空内存 CE 状态；**不调用 `recover()`**；读回全部成员应为 NEW，2011 查询本轮 ticket 为 present=1。若实际观察到 OLD，说明恢复 flush 未使新 meta 持久或选根逻辑与模型不符，按 FAIL 处理，不得改 oracle。
- **层级归属**：C15 的**注入**发生在 E3b（同 boot UNKNOWN 路径），其**崩溃后判卷**使用 E3a 的跨重启 oracle；因此它列在 E3a/E3b 交叉项，依赖 WP4（hook/未知裁决）与 WP5（跨重启查询/挂载预检）均实现后才能运行，当前 **BLOCKED**。

样本量：每个 C 用例 n≥3 次独立崩溃运行；C5/C6/C7 类模型随机/撕裂配置追加至 n≥10（对齐 gate2 09 与 W09 配置）；k 维度在关键屏障点取 k∈{2,4,8,16}（C4/C6/C7 各 n≥3），其余点 k=8 固定。

#### 5.3.3 E3 子块

- **E3a 跨重启崩溃点矩阵（单调用者、无压力）**：C1–C9、C13、C16、C17、C18；验证持久根选边、全 OLD/全 NEW、ticket/status 与 v2 记录一致性；其中 v2 ticket 跨重启的 2011 查询属于 Q5/G7 必须补齐项（WP5）。C14/C15 的崩溃后判卷复用 E3a 的跨重启 oracle（注入点属 E3b；见 §5.3.2 专项定义）。
- **E3b 同 boot UNKNOWN 裁决（WP4 依赖）**：注入 LostAck/不确定结果，验证五终态：NEW_DURABLE→ticket；OLD→-EAGAIN 可重试；UNRESOLVED/INVALID/MIXED→-EIO 且全组冻结，不猜测、不返回错误 Ok；构造 INVALID/MIXED 场景；包含 C14/C15 的同 boot hook 注入（崩溃后按 E3a 判卷）；若 WP4 未实现则整块 **NOT RUN/BLOCKED**，不写 PASS。
- **E3c 崩溃 + 并发/压力（C10/C11/C12，WP2/WP3 依赖）**：组与压力/普通写交错崩溃，组各自选边，无 MIXED/跨组混合。

**通过标准**
1. 每个预注册 cell 的全部运行必须满足其 oracle；任一 MIXED、内容损坏、部分成员、错判 status、panic → E3 失败并阻塞 RQ1；
2. 全 OLD 的运行不得存在有效 ticket（status=0/absent）；全 NEW 的运行 status=1/present（v2 记录；按具体设计一致的语义）；ticket 核对只针对本轮 manifest 登记的 ticket；
3. 同 boot UNKNOWN 五终态每类用例全部符合状态机（含不进死循环、不错误释放冻结）；
4. 统计门槛不是“多数通过”：正确性用例要求 100% 通过；
5. 失败场景按原样保留日志与镜像哈希，不重跑“洗白”；
6. C17 比较基准为注入损坏完成、mount 开始前的镜像快照，不是损坏前原始镜像。

**依赖与当前状态**：E3a 可用 WP1 2010 入口 + 既有 durable-shadow 基建起步，但 C5/C6/C10/C12 等需要写闸/冻结与恢复路径（WP2–WP5）完整后才有意义；v2 跨重启查询（G7）与 `ce_meta` 升级/故障分支（G8/G9）尚未验证；C14/C15 依赖 WP4+WP5；C4–C7 配置须先由 `01_FAULT_MANIFEST_C5_C7.md` 冻结。E3b 依赖 WP4。本轮不运行。

---

### 5.4 E4 — 并发与锁竞争（RQ3）

**目的**：改变并发调用者数量，研究锁等待时间、提交排队时间、写入竞争、组提交对普通 fsync 的影响。

**因子与水平**
- 并发调用者 c ∈ {1, 2, 4, 8}（QEMU guest SMP=4 固定；c=8 为超订）；
- 模式：`CE_PER_INODE` vs `CE_GROUP(k)`；主网格 k=8（与 App-9 同规模），边界补充 k∈{1,2,4}（仅 c=1,4）；
- 每个调用者拥有私有 k 个文件（不重叠组）；每个调用者的计划最小提交批次数按 `N_c = max(50, ceil(200/c))` 固定：c=1→200，c=2→100，c=4→50，c=8→50；因此每个 run 计划最小总提交批次 ≥200（c=8 为 400）；若在 `W_plan` 前完成，按 §7.2B 继续循环提交直到 `W_plan` 截止，额外成功批次计入 `TP_ITT`；
- 背景任务：1 个普通 fsync 任务在独立非成员文件上循环（周期固定 50 ms），测“组提交对普通 fsync 的影响”（延迟/次数/错误）；
- 每组 n=10 个独立冷启动（主对照与处理组按配对 block 组织；c>1 时同一次运行内并发）。

**指标**：主 = 每 run 的提交延迟中位数/IQR、固定窗口吞吐 `TP_ITT`（总成功提交/窗口；完整运行 `TP_complete` 另列）、锁等待 `T_lock`（插桩子集）、对背景 fsync 的延迟中位数；辅 = 排队/拒绝数（`-EBUSY/-EAGAIN` 等）、wakeup 次数、`H_peak`、`CE_EPOCH_DOUBLE_COMMIT`、成功/尝试率、失败率。p95/p99 仅当单 run 样本 ≥1000 次操作时作描述性报告；否则报每 run 最大延迟（并注明含义）。

**流程**：镜像准备 → 冷启动 → 启动 c 个任务（各自私有文件组，预热不计时）→ 计时窗口内并发提交至少 `N_c` 批；若提前完成则继续循环至 `W_plan` → 记录每操作延迟/返回码/设备计数/阶段（插桩子集）→ 结束读回校验全部成员 NEW、非成员不变、无数据丢失。

**通过标准**
- 正确性门槛：0 死锁/挂死（看门狗超时判 `protocol_fail`）、0 数据丢失/部分提交、所有成功提交读回正确、重叠组（若含）按契约明确拒绝；
- 性能判定：按 §7.2 配对区组估计 `CE_GROUP/CE_PER_INODE` 比值与 95% CI；H4 交互检验：报告延迟/锁等待随 c 的配对变化（c=4 vs c=1 的比值的 CI）；同时报告失败率与 `n_valid`；
- 若插桩与非插桩存在可测开销（>10%），结论以非插桩运行为主，插桩仅用于阶段归因；
- 不得把“p95 显著改善”建立在小样本或每轮 4 任务的伪 p95 上（按 gate1 口径修正）。

**依赖与当前状态**：完整 E4 需要 WRITE_GATE/冻结与普通 fsync 等待契约（Q3 未实现，WP2 冻结）；在 WP1 基线上只能做以 COMMIT_LOCK 串行为主的探索性 pilot，且须标注“无 WRITE_GATE”，不写入最终 RQ3 结论。当前 **BLOCKED（最终版）**。

---

### 5.5 E5 — 规模与负载敏感性（RQ2/RQ3；求适用边界）

**目的**：改变 inode 数量、每 inode 数据量、提交频率和并发度，确定组提交的适用范围，而不是只展示一个有利参数。采用**分阶段（staged）设计**，非全因子交叉（全交叉成本过高且统计功效分散）；每个阶段预先固定。

**因子与水平（staged）**

| 阶段 | 因子 | 水平 | 模式 | n（配对 block） | 目的 |
|---|---|---|---|---|---|
| E5-S1 组规模扫描 | k | 1, 2, 4, 8, 16, 32, 64 | `CE_PER_INODE(k)` vs `CE_GROUP(k)` | 10 | 成本—延迟随 k 的曲线；64 上限行为 |
| E5-S2 每 inode 数据量 | p（k=8 固定） | 4 KiB, 32 KiB, 128 KiB | 同上 | 10 | 单事务变重对延迟/屏障占比影响；脏量对预算影响 |
| E5-S3 提交间隔 | f（k=8, p=4 KiB） | 背靠背, 100 ms, 1000 ms | 同上 | 10 | 稀疏提交是否仍有收益；组窗口边界 |
| E5-S4 并发叠加 | c（k=4,8） | 1, 4 | 同上 | 10 | 与 E4 共享部分 cell，不重复跑 |
| E5-S5 预算边界探针 | 总脏量/8 MiB | 0.25, 0.5, 1.0, 1.25（k=16,32,64 × p 组合构造） | `CE_GROUP(k)`（及必要 `CE_PER_INODE` 对照） | 3（探索性） | ENOSPC/拒绝/降级边界，记录拒绝率与读回一致性 |

> 说明：S1 的 S2/S3 未在其自身全部 k 上交叉；若后续要外推，按明确的未测格标明，不得暗示全因子覆盖。S5 为探索性边界探针，除非预注册为主指标，不用于主结论的显著性宣称。

**指标**：同 §3.3；主 = `N_flush`、`N_req`、`B_dev`、`N_tx_main`、`T_commit_us`、`TP_ITT`（完整运行 `TP_complete` 另列）；辅 = `N_tx_aux/N_tx_bg/N_tx_rec/N_tx_total`、`WA_dev`、阶段占比（插桩子集）、拒绝率/ENOSPC 率、失败率、`H_peak`、ticket/记录大小（按 k）。

**确认性 family 与探索性 cell（回应 v1.1 复审第 3 项）**

- **确认性主要比较（`F_E5`，预注册，固定 6 个 anchor cell）**：`S1-k2`（k=2, p=4 KiB, f=背靠背, c=1）、`S1-k8`（k=8, p=4 KiB, f=背靠背, c=1）、`S1-k32`（k=32, p=4 KiB, f=背靠背, c=1）、`S2-p128`（k=8, p=128 KiB, f=背靠背, c=1）、`S3-f1000`（k=8, p=4 KiB, f=1000 ms, c=1）、`S4-c4-k8`（k=8, p=4 KiB, f=背靠背, c=4）。这 6 个 cell 分别位于组规模低/中/高、每 inode 大写入、稀疏提交与并发边界；不得在数据采集后替换。
- 每个确认性 anchor cell 有 3 个确认性端点：`N_flush` 比值（成本下降）、`T_commit_us` 比值、`TP_ITT` 比值（后文无下标 `TP` 均指固定窗口 `TP_ITT`，完整运行 `TP_complete` 单独描述）；`N_tx_main` 为确定性核算检查，不作显著性检验；`N_req/B_dev` 为次要描述，不计入确认性 family。确认性 family 大小 `m = 6 × 3 = 18`。
- **多重比较控制**：确认性 anchor cell 使用 **Bonferroni 同时置信区间**（族置信度 95%；每个区间按双侧 `1−0.05/18` 置信水平计算，bootstrap 下/上分位分别为 `0.05/(2×18)` 与 `1−0.05/(2×18)`；Newcombe 类区间传入同一 \(\alpha=0.05/18\) 并按 §7.2B-bis 重新计算 \(z(\alpha)\)，不得沿用 \(\alpha=0.05\) 的临界值）；§7.2C 的阈值保持不变，但以该同时置信区间判定；同时报告未调整的 95% CI 供描述。不得用未调整 CI 单独宣称 H5 的确认性净收益区/代价区。
- **其余 cell 均为探索性**（包括 S1 的 k=4/16/64、S2 的 p=4/32、S3 的 f=0/100、S4 未列入 anchor 的 cell、S5 全部）：使用未调整 95% CI，结果表明确标 `exploratory`；描述性模式可用于提出假设，不用于确认性 H5 区域。
- **H5 支持条件（操作化）**：净收益区和代价区都必须在上述确认性 anchor cell 中各至少有一个 cell 满足对应判据（使用同时置信区间、成本下降条件与 §7.2B 失败率门槛）；只有探索性 cell 有信号时，不得宣称 H5 得到确认性支持，只能报告探索性观察。若所有确认性 anchor 均落入同一类或证据不足，报告未观察到确认性边界差异。

**通过标准与分类规则（预注册）**
对每个 (模式,k,p,f,c) cell，使用完整配对 block 计算 `CE_GROUP(k) / CE_PER_INODE(k)` 的区组比值与差值（确认性 anchor 用 Bonferroni 同时区间；探索性 cell 用未调整 95% CI）：
1. **成本下降成立**：每个有效 block 的 `N_tx_main` 严格 1 vs k，且 `N_flush` 配对区组中位数比值 ≤0.5（k≥2）且相应 CI（确认性用同时 CI，探索性用 95% CI）上限 <1；同时报告 `N_req/B_dev` 的比值与 CI；
2. **有显著代价**：`T_commit_us` 配对区组比值的相应 CI 下限 >1.10，或 `TP_ITT` 配对区组比值的相应 CI 上限 <0.90；
3. **满足预设非劣效界限（未观察到超过界限的性能代价）**：`T_commit_us` 配对区组比值相应 CI 上限 ≤1.10 且 `TP_ITT` 配对区组比值相应 CI 下限 ≥0.90（要求 CI 同时满足，不接受“p>0.05 即无差异”）。**不称为“等效”**；
4. **其余**：CI 跨阈值 → **不确定**；
5. **适用区间分类**（操作化，不替代统计推断）：
   - **净收益区** = 成本下降成立 + 满足预设非劣效界限 + 未被 §7.2B 失败率规则排除（即预注册配对 95% CI 未排除 0 且配对数量达到门槛）；若配对数量低于门槛，归不确定区；
   - **代价区** = 成本下降成立 + 有显著代价；
   - **不确定区** = 其余（含成本下降不成立、CI 落在边界、失败率门槛不足或失败率差 CI 排除 0 的格）；不确定区是残余分类，不要求作为独立研究发现出现；
6. 必须输出完整分类图，且区分确认性 anchor 与探索性 cell；ENOSPC/拒绝率单独列出，不得把拒绝当成功；
7. 若某格数据缺失/失败，按 §7.2 规则报告，不补造。

**依赖与当前状态**：S1–S3 主要依赖 WP1 生产入口（k≤64 已支持）+ 块计数；ENOSPC/预算契约在 WP2 冻结；E5 完整版需 WP2 后；当前不运行。

---

### 5.6 E6 — 消融与外部对照（RQ3）

**目的**：分离 ticket、reservation、冻结机制等组件的作用；若环境允许再与其他文件系统或数据库后端比较；无法公平建立外部基线时如实报告限制。

#### 5.6.1 消融块（每块预注册）

| 块 | 对比 | 目的 | 最小样本 | 通过/判读标准 |
|---|---|---|---|---|
| A1 ticket ON/OFF | `CE_GROUP(k)`（默认带 ticket）vs `NO_TICKET`（测试构建，生产默认不改） | ticket 对恢复类别是否必要 + 写入成本（1 KV 记录 + ce_meta 计数器） | 恢复语义 n=3（复用定点崩溃场景）；性能 n=10 个配对 block（App-9, k=8） | 两模式恢复判卷类别一致（与 W03 一致）；按 §7.2 报告记录字节/事务、`T_commit_us` 与设备字节差的配对比值/CI 及失败率；若成本不可测，报告“在同一分辨率下未观测到可测差异” |
| A2 reservation ON/OFF | `CE_GROUP(k)`（无 reservation）vs `CE_GROUP(k)+reserve/cancel`（WP2 实现后） | reservation 生命周期开销与语义是否改变成本/延迟 | 性能 n=10 个配对 block + 生命周期事件矩阵 n≥3 | 若 WP2 未实现 → NOT RUN/BLOCKED；实现后报告额外 syscall 开销与 ENOSPC 契约行为；不得改变生产默认 |
| A3 freeze/early-freeze ON/OFF | 无冻结（W02 场景）vs 有冻结（WP2/WP3 实现后） | 冻结边界是否为消除压力分裂所必需；其额外成本 | 压力反例 n=10/条件 + 正常路径 n=10 个配对 block 性能 | 无冻结必须复现历史 `NEW/OLD/OLD/OLD`（证明检测灵敏）；有冻结 10/10 全 OLD/全 NEW（0 MIXED）；报告正常路径延迟差 CI |
| A4 计时插桩 ON/OFF | 同一 cell 插桩构建 vs 非插桩构建（成对，同镜像同负载） | 量化插桩开销，避免把探针代价写成机制代价 | n=10 个配对 block（App-9 k=8） | 按 §7.2 报告配对差值及其 CI；若主指标上开销 >10%，主性能结论只用非插桩数据，插桩数据仅作阶段归因 |
| A5 写闸 ON/OFF（诊断） | 无写闸并发 vs 有写闸（WP2 实现后） | 证明写闸必要性（压力/普通写并发是否可分裂组） | 与 A3 共用/补充 n=10 | 无写闸预期出现分裂/异常；有写闸 0 MIXED；此块作机制必要性诊断，不把“关闭写闸”作为可用配置推荐 |

#### 5.6.2 外部对照（条件性，非默认通过项）

- 前置条件：同客体（Alien/QEMU RISC-V）可稳定运行、`fsync`/持久化语义可等价论证、相同 workload 与统计口径、无测试框架随机失败。
- 当前已知状态（W08，历史）：同客体 FAT32（fat-vfs）6 轮 3 过 3 败；ext4（lwext4）首次 210 s 超时；XFS 未挂载 → 外部对照 **BLOCKED**。
- 本方案规则（自 v1.3 起）：外部对照只作**可选探索**（时间盒，不挤占 E1–E5 主实验）；若未达到前置条件，正式标 **BLOCKED**，论文只报告 DBFS 内部权衡，不写任何跨系统加速比/优劣比较。

---

## 6. 故障注入点与恢复 oracle（汇总）

- 注入点定义：§5.3.2 的 C1–C18（对应 W1–W17 与单 inode 退化 C18）；C4–C7 配置以 `01_FAULT_MANIFEST_C5_C7.md` 为唯一清单。
- 统一 oracle：
  1. 每个成员文件必须**全 OLD（generation 0 哈希）**或**全 NEW（generation 1 哈希）**，并校验文件长度；任何成员处于第三态/部分写/长度错误 → `MIXED`/损坏 → **FAIL**；该判据限定在预注册成员文件的数据 epoch，不扩展到完整 inode 状态/目录命名空间；
  2. 全 OLD 运行的 ticket 状态必须 absent（0）且无有效记录；全 NEW 运行必须 present（1）且记录校验通过（v2 记录绑定 fs_uuid；成员集合一致）；**ticket 核对只针对本轮 manifest 登记的 ticket 集合**，历史 ticket 不参与判卷；
  3. 同 boot UNKNOWN 用例必须落到五终态之一且符合状态转移，不得错判 Ok，不得自动猜测 MIXED/INVALID；
  4. mount 预检失败（C17）必须失败关闭（`-EIO`）、不 panic、不自动格式化；镜像字节必须与**注入损坏完成、mount 开始之前**的快照逐字节一致（不是与损坏前原始镜像比较）；
  5. 任何用例中 `CE_EPOCH_DOUBLE_COMMIT != 0`、dirty bytes 账不平、frozen 后仍可写/提交 → 该用例 FAIL；
  6. C15 按 §5.3.2 专项定义判卷：重启后选根为恢复 flush 持久化的新 meta（`base_tx+1`）→ 全 NEW、本轮 status=1、不调用 `recover()`；不得仅凭“flush 后”字面预期 NEW；
  7. 每个 C4–C7 run 必须先记录 `config_id`/`config_sha256` 与 `config_oracle_status=frozen`，配置不完整、未冻结或哈希不匹配 → 该 run 无效，不得进入结果。
- 禁止外推：durable-shadow 为“flush 后吸收”的确定性模型；不能写物理掉电安全、任意 torn 安全、真实 NVMe/控制器缓存结论。

---

## 7. 统计方法与决策规则

### 7.1 实验单元、配对区组与缺失规则

- **统计单元**：一次独立 QEMU 冷启动（新的 QEMU 进程 + 隔离镜像）为一个 replicate；**同一 run 内的多次提交/操作不当作独立样本**（避免伪重复）。
- **配对区组**：每个性能/成本 cell 的每个完整 block 含主对照与处理组各 1 个 run（`block_id` 唯一）；同一 block 内两模式共享镜像模板、内核构建与宿主时段；block 内顺序为预注册 `AB` 或 `BA`（`pair_order ∈ {AB, BA}`），跨 block 使用随机化平衡的 AB/BA 序列（如 AB/BA/BA/AB），不是 block 内 ABBA；`block_id` 与 `pair_order` 写入 run manifest、原始 CSV 与分析脚本输入。
- **缺失/不完整配对**：只有一侧的 block 记 `incomplete`；不进入主配对推断；保留并报告原因与两侧数据；完整案例（complete-case）配对推断与按启动 run 的 ITT 失败/成功率汇总分开报告，不得把残缺 block 当作完整配对。
- **样本量**（固定，不再按结果临时更改）：
  - 正确性/崩溃/压力：确定性 n≥3/格；随机或撕裂相关 n≥10/格；要求 **100% 通过**，不做统计让步；
  - 性能主网格（E1/E4/E5-S1–S4）：n=10 个完整配对 block/格；
  - 预注册自适应规则：若某格前 5 个完整 block 中任一模式的主指标 CV >25% 或区组对数比值的 CV >25%，该格样本量统一扩至 20 个 block（仅基于前 5 个 block 的方差，不看方向）；
  - 探索性边界探针（E5-S5）：n=3，仅作描述，不宣称显著性。
- 功率：不做事后功效计算；报告实际 CI 宽度与最小可检测差异（按观测方差估计）供读者判断。

### 7.2 估计量、配对推断、失败运行处理与决策规则

**A. 配对估计量（回应 P0-1）**

- 对每个完整 block `b`，设处理组观测 `Y_g,b`、对照组 `Y_c,b`（延迟用 run 内中位数；计数用 run 总量；吞吐用固定窗口 `TP_ITT`）：
  - 区组比值 `r_b = Y_g,b / Y_c,b`；
  - 区组差值 `d_b = Y_g,b − Y_c,b`；
  - 对数比值 `l_b = log(r_b)`（用于符号置换/相对效应）。
- 跨 block 的主要效应量：区组比值的中位数与区组差值的中位数（必要时同时报告 IQR/min/max）。
- **置信区间**：对完整 block 做 10,000 次配对 bootstrap（对 block 有放回重采样，保留每个被抽中 block 的 `r_b/d_b`），预注册为 percentile bootstrap，给出 95% CI；不得把两模式当作独立样本重采样。
- **假设检验**：置换检验采用**区组内模式标签交换/配对差值符号置换**（对 `d_b` 或 `l_b` 进行 10,000 次符号翻转），双侧 p 值仅作辅助；结论以配对 CI 与预注册阈值为主。未列入预注册的对比只能作探索性。
- 若同时展示两模式的边际分布，仅作描述性附录，明确标注未利用配对结构，不用于主推断。

**B. 失败运行、ITT 与性能指标（回应 P0-2）**

所有启动的 run 必须进入以下三个互不替代的估计量，禁止静默删除失败 run，禁止给无返回值的失败 run 编造延迟：

1. **完成运行性能分布（complete-case/conditional on success）**：仅使用 `n_valid`（协议完整完成且读回正确）的 run；延迟 `T_commit_us` 与完整运行吞吐 `TP_complete` 在此集合内按配对 block 做**完成运行条件下的描述性/条件性能分析**。`TP_ITT` 是唯一确认性吞吐端点；`TP_complete` 仅用于完整运行样本的补充描述，不参与 H3/H4/H5 确认性判定。报告必须显式写明“条件于成功完成”，并同时报告 `n_valid` 与失败率。失败 run 没有返回值时不进入中位数，不做任何 imputation。
2. **失败率/拒绝率（run-level 与 event/call-level 分开；回应 v1.3.1 复审）**：对每个模式按以下固定统计单位报告，不得把事件数除以 run 数，也不得把 run 数除以调用数：

   | 指标 | 统计单位 | 定义与用途 |
   |---|---|---|
   | `n_started` | run 数 | 进入测量窗口的启动 run 数（ITT 分母） |
   | `n_valid` | run 数 | 协议完整、至少完成 `N_min_plan` 且最终读回正确的 run 数 |
   | `n_protocol_fail_runs` | run 数 | 至少发生 1 次协议失败的 run 数；同一 run 内多次协议失败只计 1；用于 `failure_rate` 与 §7.2B-bis 配对比较 |
   | `n_protocol_fail_calls` | 提交调用数 | 发生协议违背的提交调用数；两种模式均以实际提交调用为单位：`CE_GROUP` 每次协议违背的 syscall 计 1，`CE_PER_INODE` 每个协议违背的成员提交调用计 1（同一调用只计 1，不因多个异常重复计）；契约内预期拒绝不计入；仅作调用级故障描述，不作 `failure_rate` 或 §7.2B-bis 配对比较的分子，也不与 `n_integrity_failure_events` 简单相加后用于跨模式优劣判断 |
   | `n_integrity_failure_events` | 独立完整性事件数 | panic、超时、断言、最终读回失败、计数缺失等独立完整性事件数；按不同 `root_cause_id` 去重：同一 run 内同一根因（同一 `root_cause_id`）导致的级联表现只计 1 次，不同根因分别计 1。每个可观测表现分配唯一 `incident_id`，每个 `incident_id` 必须且只能关联到一个 `root_cause_id`；一个根因可关联多个表现。每个事件在原始日志/审计表中记录 `incident_id`、`root_cause_id`、原始日志定位与判定依据；完整分配、关联、`ROOT_CAUSE_UNKNOWN`、人工复核与冻结规则见 §7.2B.1。仅作完整性描述，不与 `n_protocol_fail_calls` 简单相加，也不作 `failure_rate` 或配对比较的分子 |
   | `n_attempted_calls` | 调用数 | 测量窗口内实际发起的提交调用数：`CE_GROUP` 每批 1 次 syscall；`CE_PER_INODE` 每批 k 个成员各 1 次提交调用；含到达截止时已发起但未返回的调用；run 因协议失败中止后未发起的计划调用不计入 |
   | `n_rejected_calls` | 调用数 | 符合 ABI 的契约内预期拒绝调用数：仅限该调用明确允许的 `-EAGAIN/-EBUSY/-ENOSPC` 等 errno，且该次调用未修改任何状态；`CE_PER_INODE` 按每个被拒绝的成员调用计 1；单列，不自动计入协议失败 |
   | `n_runs_with_rejection` | run 数 | 至少发生 1 次契约内拒绝的 run 数；仅作描述，不作拒绝率分母 |

   **固定公式**：`failure_rate = n_protocol_fail_runs / n_started`（run-level，Wilson 95% CI）；`rejection_rate = n_rejected_calls / n_attempted_calls`（call-level，Wilson 95% CI，按调用计）；`success_rate = n_valid / n_started`（run-level）。**契约内预期拒绝**只计入 `n_rejected_calls`（以及 `n_runs_with_rejection`），不自动计入 `n_protocol_fail_calls`、`n_integrity_failure_events` 或 `n_protocol_fail_runs`，同一调用/事件不得同时归入契约内拒绝与协议违背。契约外 errno、拒绝后仍发生状态变化、`CE_GROUP` 部分成员生效等协议违背按实际受影响的提交调用计入 `n_protocol_fail_calls`；panic、超时、断言、最终读回失败、计数缺失等按 §7.2B.1 的根因协议计入 `n_integrity_failure_events`（与上述协议违背同根因的级联表现不重复计）；发生任一协议失败（含上述协议违背调用或完整性事件）的 run 计入 `n_protocol_fail_runs`（每个 run 至多 1）。同时报告 `n_missing_pair` 与 `n_root_cause_unknown`。归并计数示例：同一底层故障（同一 `root_cause_id`）先造成协议违背调用、随后导致最终读回失败时，`n_protocol_fail_calls` 按实际协议违背的提交调用计（`CE_GROUP` 为 1 次 syscall；`CE_PER_INODE` 按实际违背的成员提交调用逐个计），`n_integrity_failure_events` 只计 1 次（该根因下的读回失败；若随后还有同根因的超时/计数缺失，不重复计）；若两个独立协议错误分别导致两个读回失败且日志不能证明同一根因，则分别建 `root_cause_id`，`n_integrity_failure_events` 计 2 次；若同一协议违背后出现多个完整性表现但无法确认是否同源，各未归并 incident 分别建 `ROOT_CAUSE_UNKNOWN` 根因并按 §7.2B.1 计。
3. **复合成功率与固定窗口 ITT 吞吐（方案 A：固定窗口循环负载；回应 v1.2 复审 P0-1）**：成功 = 协议完整 + 读回正确；复合成功率 = `n_valid / n_started`。每个 cell 在运行前由 manifest 固定两个量：(i) 计划最小批次数 `N_min_plan`（E1 为 20 批/run；E4 按 `N_c` 换算为每个调用者的计划最小批次数；E5 各 cell 为 20 批/run；E6 性能块为 20 批/run；其他 cell 按其预注册批量），(ii) 统一测量窗口 `W_plan`（同一 cell 的两模式、所有 block 相同；从首个被测操作开始计时）。`W_plan` 必须在确认性数据采集前固定并写入 manifest：若使用独立校准运行（不进入分析），按两模式完成 `N_min_plan` 的时间较大者 ×2、向上取整到 10 s；若不做校准，则使用 manifest 预注册超时；两者都不得用确认性 run 的实际失败/完成时间调整。

   **固定窗口执行规则**：每个进入测量窗口的 run 必须持续执行预注册循环负载直到 `W_plan` 截止。完成 `N_min_plan` 后**不得提前停止**，应立即重复同一批处理序列（使用确定性的下一 generation/下一轮文件初态规则，循环序列预先写入 manifest），窗口内全部成功批次均计入 `N_success`。批次成功定义为：`CE_GROUP` 的一次 syscall 返回成功；`CE_PER_INODE` 的该批 k 个成员提交全部返回成功。每次实际发起的提交调用计入 `n_attempted_calls`（`CE_GROUP` 每批 1 次；`CE_PER_INODE` 每个成员提交 1 次）。若某批调用返回符合 ABI 契约的预期拒绝（仅限该调用明确允许的 `-EAGAIN/-EBUSY/-ENOSPC` 等，且该次调用未修改任何状态），该批不计成功、不计入 `N_success`，每个被拒绝的调用计入 `n_rejected_calls`，该 run 计入 `n_runs_with_rejection`；该拒绝**不因此记入 `n_protocol_fail_calls`、`n_integrity_failure_events` 或 `n_protocol_fail_runs`**，同一调用不得同时归入契约内拒绝与协议违背两类。仅当出现契约外 errno、`CE_GROUP` 返回成功但仅部分成员生效、拒绝后仍发生状态变化等协议违背时，该批不计成功；每个实际发生协议违背的提交调用记 1 次 `n_protocol_fail_calls`（`CE_GROUP` 该批 1 次 syscall 最多计 1；`CE_PER_INODE` 按实际协议违背的成员提交调用逐个计 1），并将该 run 计入 `n_protocol_fail_runs`（每个 run 至多计 1）。panic、超时、断言、最终读回失败、计数缺失等按 §7.2B.1 的根因协议计入 `n_integrity_failure_events`，并同样使该 run 计入 `n_protocol_fail_runs`；同一根因的级联表现不重复计为多个完整性事件。对 `CE_PER_INODE`，各成员为独立提交；单个成员的契约内拒绝不构成“组部分提交”，其余成员各自符合逐 inode 契约时不因此记入 `n_protocol_fail_calls`、`n_integrity_failure_events` 或 `n_protocol_fail_runs`；但该批因未全部成功而不计入 `N_success`。到达 `W_plan` 时停止发起新批次；已发起但截止时未返回的调用已计入 `n_attempted_calls`，仅返回时间戳不晚于 `t_start + W_plan` 的 syscall 成功计入 `N_success`；截止时仍在飞的单个批次不计成功，但若该 run 已完成 `N_min_plan` 且此前无协议失败，该在飞批次只是窗口截断，不判为协议失败。若 run 在完成 `N_min_plan` 前发生协议失败，按上述规则记录 `n_protocol_fail_calls`/`n_integrity_failure_events` 并计入 `n_protocol_fail_runs`，其失败前成功数仍计入 ITT 分子；若完成 `N_min_plan` 后在窗口内发生协议失败/panic，同样按上述规则记录并计入 `n_protocol_fail_runs`。若窗口结束时因契约内拒绝导致成功批次不足 `N_min_plan`，该 run 不进入 `n_valid`，但仅凭这些拒绝不计入 `n_protocol_fail_calls`、`n_integrity_failure_events` 或 `n_protocol_fail_runs`，须同时报告 `n_rejected_calls`、`n_runs_with_rejection`、`n_attempted_calls` 与 `N_success`。对每个进入测量窗口的启动 run，ITT 暴露时间一律计 `W_plan`（成功、失败、超时均按 `W_plan`，不得按失败前实际时长缩短分母）。因此：

   \[
   TP_{ITT}=\frac{\sum_{i=1}^{n_{started}} N_{success,i}(W_{plan})}{n_{started}\times W_{plan}}
   \]

   未进入测量窗口的基础设施启动失败单列 `n_launch_fail`，不进入 `n_started`/ITT 分母但仍须报告。窗口结束后在计时窗口之外进行一次最终读回校验（校验各成员最后一个成功 generation 的内容与长度；读回失败按 §7.2B.1 记为完整性 incident 并计入 `n_integrity_failure_events`：若可确认是同一 run 内已记录协议违背的同一 `root_cause_id` 之后续表现，则该根因只计 1 次，否则按新根因记 1 次；并将该 run 计入 `n_protocol_fail_runs`）。`TP_complete` 仅对 `n_valid` 完整运行按实际活动窗口计算（从首个操作开始到实际停止计时；仅用于完成运行样本的补充描述，不参与 H3/H4/H5 确认性判定）；唯一确认性吞吐端点为 `TP_ITT`，确认性阈值与配对区组比值均使用 `TP_ITT`，完整案例 `TP_complete` 必须同时报告并注明分母不同。若某 cell 无法预先固定 `W_plan`，则不得事后定义，ITT 吞吐标 `NOT ESTIMABLE`，只报告失败率与完整案例 `TP_complete`（描述性）。

**失败对结论的约束**：
- 若某 cell 任一组存在 `n_protocol_fail_runs>0`（等价于 `failure_rate>0`），所有延迟/吞吐结论必须同时报告 run-level `failure_rate`、`n_protocol_fail_runs`、`n_protocol_fail_calls` 与 `n_integrity_failure_events`（后两者分别展示，不简单相加后用于跨模式优劣判断），并明确为条件于成功完成的结论；不得只报延迟而隐去失败。
- 若按 §7.2B-bis 预注册配对方法计算的**两组 run-level 协议失败率差**（处理组−对照组，失败定义为该 run 的 `n_protocol_fail_runs=1`）95% CI 排除 0，该 cell **不得判为净收益区**，归不确定区（详见 §5.5）；若 CI 包含 0 且配对数量达到门槛，仍须在结果表中同时给出两组的 `failure_rate`、`n_protocol_fail_runs`、`n_protocol_fail_calls`、`n_integrity_failure_events` 与 `n_started/n_valid`。
- 预定义的基础设施失败（宿主 OOM、QEMU 启动失败、镜像传输失败且未进入 workload）可排除出性能分母但必须单列（`n_launch_fail`）；其他失败（超时、断言、panic、读回失败、计数缺失）按 ITT 计入并报告。不得删除离群 run；报告 min/max。

**B.1 完整性事件根因归并与审计协议（固定；回应 v1.3.2 复审 P1/P1-1/P1-2）**

本节是 `n_integrity_failure_events` 的唯一归并、复核与冻结规则；§3.3、§7.2B、§7.2B-bis、§7.3、§12 均引用本节，不得另设口径，也不得在数据分析阶段用结果导向的合并或拆分替代。

1. **作用域与 ID 分配**：根因归并以 run 为作用域，不得跨 run 合并。每个独立故障起因分配一个 study 内唯一、跨 run 不复用的 `root_cause_id`（建议格式 `RC-<run_id>-<NN>`）；每个可观测完整性表现分配一个 study 内唯一、跨 run 不复用的 `incident_id`（建议格式 `INC-<run_id>-<NN>`）。ID 在日志接收/解析时按接收顺序由追加式脚本分配，只追加、不重用、不复用；旧 ID 不得重新编号。
2. **incident 的最小计量单位**：一个 incident 是一次可复核的完整性失败表现：一次 panic 记录、一次断言失败、一次超时判定（单个调用/批次/watchdog 判定为一次）、一次最终读回判卷失败、一次计数缺失异常各为一个 incident；同一记录的重复打印或同一超时机制的重复日志行归为一个 incident，并在审计表中保留全部原始日志行号范围，不按日志行数重复计事件。
3. **唯一关联（多对一）**：每个 `incident_id` 必须且只能关联到一个 `root_cause_id`；一个 `root_cause_id` 可以关联多个 `incident_id`。禁止一个 incident 同时关联多个根因，禁止通过复制 incident 行使其进入多个根因，也禁止把没有因果证据的 incident 仅按发生顺序并入已有根因。
4. **根因分配与合并条件**：每个独立故障起因创建新的 `root_cause_id`；只有满足以下全部条件才允许把 incident 关联到已有 `root_cause_id`：(i) 同一 run；(ii) 原始日志、串口输出、内核栈、断言点、oracle 判卷或同一次提交调用/事务/镜像状态的证据给出**明确、可复核的因果链**；(iii) 关联理由可由第二人按原始证据复核。时间接近、错误文本相似、同属一个 run、同批实验、同一实验组或数值相邻均**不构成**合并依据。两个独立协议错误分别导致两个读回失败时，不得因为发生在同一 run 就合并，必须分别建立 `root_cause_id`。同一根因同时造成协议违背调用与完整性 incident 时，前者按实际提交调用进入 `n_protocol_fail_calls`，后者进入 `n_integrity_failure_events`，该完整性根因只计 1；两个指标分别展示，不得相加后作跨模式优劣判断。
5. **`ROOT_CAUSE_UNKNOWN` 规则**：无法从原始证据确认根因，或无法确认两条 incident 是否同源时，必须标记 `root_cause_status=ROOT_CAUSE_UNKNOWN`；每个未归并 incident 单独创建唯一 `root_cause_id`，不得让多个未知 incident 共享同一个 `ROOT_CAUSE_UNKNOWN` 键或彼此合并。只有在补充原始证据并完成第 6 条人工复核后，才能把该 incident 重新关联到已有或新建的确定根因；复核前的未知根因按 1 个独立根因计入 `n_integrity_failure_events`，并计入 `n_root_cause_unknown`。
6. **原始依据、人工复核与追加式审计表**：归并必须保留原始日志依据、判定理由和人工复核记录；三张表均为 append-only（不得覆盖或删除原行）：
   - `incident_log.csv` 至少包含：`incident_id, run_id, incident_class, observed_at_ticks, raw_log_path, raw_log_line_start, raw_log_line_end, root_cause_id, root_cause_status, attribution_reason, attribution_version, reviewer, reviewed_at`；
   - `root_cause_log.csv` 至少包含：`root_cause_id, run_id, root_cause_status, origin_evidence, linked_incident_ids, reviewer, reviewed_at, attribution_version`；
   - `attribution_review_log.csv` 至少包含：`review_id, affected_ids, old_value, new_value, raw_evidence_refs, decision_reason, reviewer, reviewed_at, attribution_version`。
   任何合并、拆分或重新关联都以新的 `review_id` 追加到 `attribution_review_log.csv`，并递增 `attribution_version`；原记录和旧版本不得删除。`root_cause_status` 取值固定为 `CONFIRMED` 或 `ROOT_CAUSE_UNKNOWN`。三张主表只追加；每个冻结版本另生成完整不可变快照（第 9 条），其文件格式与哈希按第 10 条执行。
7. **冻结与禁止事后改写**：三张主表、每个冻结版本的完整快照目录（第 9 条）及其 `attribution_manifest_sha256`（第 10 条）必须在确认性数据采集前或最迟在分析开始前随 run manifest 冻结。**数据分析阶段不得修改归并关系以改变统计结果**；分析开始后发现归并错误时，只能用新增复核记录生成新的完整版本快照，并作为注明原因的敏感性分析同时报告冻结版本与修正版本，主分析仍使用冻结版本，不得静默替换、覆盖或选择性重算。
8. **计数公式**：每个 run 的 `n_integrity_failure_events` 等于该 run 中“至少关联 1 个完整性 incident 的不同 `root_cause_id` 数”；每个 `ROOT_CAUSE_UNKNOWN` 根因按 1 计；`n_root_cause_unknown` 等于该 run 中 `root_cause_id` 状态为 `ROOT_CAUSE_UNKNOWN` 的不同根因数。只有协议违背而无任何完整性 incident 的根因不计入 `n_integrity_failure_events`（仍按规则计入 `n_protocol_fail_calls`）。上述两个完整性计数均不进入 `failure_rate`、`success_rate` 或 §7.2B-bis 四格表分子。
9. **版本快照与有效关联规则（回应 P1-1）**：
   - `attribution_version` 为从 1 开始单调递增的正整数；每个版本对应一个完整、不可变、可独立重建的归并快照。每次合并、拆分或重新关联产生一个新版本；同一版本可包含多条 `review_id`，但必须在全部复核动作完成后一次性生成并冻结该版本快照，生成后不得修改。旧版本快照保留原关联，不得覆盖、删除或重写。
   - 冻结版本 \(v\) 时，生成只读目录 `attribution_snapshots/attribution_v<NNNN>/`（如 `attribution_v0001/`），目录内包含三份完整快照 CSV：`incident_log.csv`、`root_cause_log.csv`、`attribution_review_log.csv`，以及 `attribution_manifest.json`（第 10 条）。新版本只追加新目录，不原地修改旧版本目录；三张主表仍按追加式保存，但不得作为主分析计数输入。
   - 版本 \(v\) 的有效关联按以下固定规则确定，**禁止“取最新行”或跨版本混合**：
     (a) `incident_log.csv` 快照包含该版本已知的全部 incident 的唯一一行，且每行 `attribution_version=v`；同一 `incident_id` 在同一版本快照内只能出现一次，因此该版本只能有一个有效 `root_cause_id`；未变更关联的 incident 也必须在新版本快照中以 `v` 完整重落一行（carry-forward），不得留空依赖旧版本。
     (b) `root_cause_log.csv` 快照包含该版本 incident 所引用的全部 `root_cause_id` 的唯一一行，且每行 `attribution_version=v`；`linked_incident_ids` 必须与该快照 `incident_log.csv` 的关联完全一致（集合相等），不得包含未被引用的根因或遗漏已引用根因；同一 `root_cause_id` 在 `incident_log.csv` 与 `root_cause_log.csv` 中的 `root_cause_status` 必须一致。
     (c) `attribution_review_log.csv` 快照为截至版本 \(v\) 的完整复核历史（即主表 `attribution_review_log.csv` 中 `attribution_version ≤ v` 的全部行，按原追加顺序），记录所有合并/拆分/重新关联的 `review_id`、`old_value`、`new_value`、依据与复核记录；该表只作审计追溯，不参与 incident/root-cause 计数。
   - 主分析只读取 run manifest 冻结的单一版本 \(v\) 对应的快照目录，不得读取主表后按“最新”合并，也不得把不同 `attribution_version` 的行混合计数。统计脚本重建版本 \(v\) 的逐 run 指标时，只使用该快照目录中的三份 CSV，并且必须先按 `run_id` 过滤后再计数：对当前 `run_id = r`，`n_integrity_failure_events(r) = count(distinct incident_log.root_cause_id) where incident_log.run_id = r`（仅计至少有一条完整性 incident 的根因）；`n_root_cause_unknown(r) = count(distinct root_cause_id) where root_cause_log.run_id = r and root_cause_log.root_cause_status = ROOT_CAUSE_UNKNOWN`；不得直接对整张快照的 `root_cause_id` 做不分 run 的 distinct 计数。所有 `root_cause_id` 必须存在于同一版本的 `root_cause_log.csv`，且 `root_cause_log.run_id` 必须与该根因所关联的全部 `incident_log.run_id` 一致（每个根因只属于一个 run）；否则该快照无效。合并或拆分后，旧版本逐 run 根因计数仍可由旧版本快照独立重建，新版本只通过新版本快照体现新关联。

10. **`attribution_manifest` 文件结构与哈希算法（回应 P1-2）**：
   - `attribution_manifest.json` 是每个版本快照目录内的独立 JSON 文件，UTF-8 无 BOM、LF、末尾恰好一个 LF，不嵌入自身哈希。其规范序列化为：对象键按 Unicode 码点字典序递归排序，字符串按 UTF-8 原样输出（`ensure_ascii=False`），无多余空白（等价于 Python `json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(',', ':'), allow_nan=False) + "\n"`）；数组保持语义顺序。
   - 顶层字段固定为：`schema_version`（固定 `"attribution_manifest_v1.3.2"`）、`attribution_version`（正整数）、`frozen_at`（UTC ISO 8601 时间）、`frozen_by`（复核人/复核组标识）、`snapshot_rule`（固定 `"exact_version_complete_snapshot"`）、`tables`（对象，键固定为 `incident_log`、`root_cause_log`、`attribution_review_log`）、`counts`（对象，至少含 `incident_count`=该版本 `incident_log.csv` 数据行数、`root_cause_count`=该版本 `root_cause_log.csv` 数据行数、`root_cause_unknown_count`=该版本 `root_cause_status=ROOT_CAUSE_UNKNOWN` 的不同 `root_cause_id` 数）。
   - `tables` 中每个表对象至少包含：`file`（快照目录内相对文件名，固定为 `<表名>.csv`）、`byte_size`（精确字节数）、`sha256`（小写十六进制 SHA-256）、`data_rows`（不含表头的数据行数）、`encoding`（固定 `"UTF-8"`）、`line_endings`（固定 `"LF"`）、`trailing_newline`（固定 `true`）、`field_order`（与 CSV 表头逐列一致的字段名数组）、`csv_quoting`（固定 `"RFC4180_MINIMAL"`）。三份快照 CSV 均按 UTF-8 无 BOM、LF、末尾恰好一个 LF、逗号分隔、RFC 4180 最小引号规则（等价 Python `csv.writer(..., lineterminator="\n", quoting=csv.QUOTE_MINIMAL)`）写入；审计文本字段不得包含裸 CR/LF（具体编码见下一项），以便逐行计数与字节哈希。
   - **CSV 复合字段的确定性序列化（回应 P1-B 补充）**：所有复合字段先按规范 JSON 生成字段字符串，再由上述 RFC 4180 最小引号规则做 CSV 转义（CSV 引号不替代 JSON 引号；JSON 采用 UTF-8、`ensure_ascii=False`、无多余空白、对象键按 Unicode 码点递归升序、`allow_nan=False`）。具体规则：(1) `linked_incident_ids`、`affected_ids`、`raw_evidence_refs` 一律为规范 JSON 字符串数组：元素为字符串，按 Unicode 码点升序排序并去重，快照中不得保留重复元素；空集合固定写作 `[]`，不得写作空字段、`null` 或省略；`linked_incident_ids` 每元素必须是 `incident_id`，`affected_ids` 每元素必须是 `incident_id` 或 `root_cause_id`（不得混入自由文本），`raw_evidence_refs` 每元素为证据引用字符串（例如 `相对路径#L起-L止` 或 `sha256:<hex>`）。(2) `old_value`、`new_value` 一律为规范 JSON 值：单值为 JSON 字符串，集合为按上述规则排序去重的 JSON 数组，多字段状态为键按 Unicode 码点升序的 JSON 对象；`null` 仅用于明确表示该复核动作没有旧值/新值（如首次建立关联时的 `old_value`），空字符串写作 `""`，空集合写作 `[]`，不得以空字段或省略表示。(3) 文本字段（如 `attribution_reason`、`origin_evidence`、`decision_reason`、`reviewer`、`frozen_by`）为普通 UTF-8 单行字符串并按 Unicode NFC 规范化；不得含裸 CR/LF/TAB；需要换行、制表或反斜杠时分别写作字面转义 `\n`、`\r`、`\t`、`\\`（不外加 JSON 引号）。(4) 标量字段：ID 与枚举按原字符串；`observed_at_ticks`、`raw_log_line_start`、`raw_log_line_end`、`attribution_version` 为无前导零的十进制非负整数字符串（`0` 除外）；`reviewed_at` 与 `frozen_at` 使用 UTC ISO 8601 `YYYY-MM-DDTHH:MM:SSZ`。示例（字段值，非整行 CSV）：`linked_incident_ids` 写作 `["INC-r1-01","INC-r1-02"]`，空集写作 `[]`；`old_value`/`new_value` 可写作 `"RC-r1-01"` 与 `"RC-r1-02"`，或 `null` 与 `{"incident_ids":["INC-r1-01"]}`。字段缺失、用 `null`/空字段/`[]` 互相冒充、ID 数组未排序或含重复、JSON 键未排序或含多余空白，均判该快照无效，按验证步骤拒绝。
   - **哈希计算**：每个表的 `sha256` 等于该快照 CSV 文件实际全部字节的 SHA-256（含末尾 LF）；`attribution_manifest_sha256 = SHA-256(attribution_manifest.json 实际全部字节，含末尾 LF)`，均输出小写十六进制。`attribution_manifest_sha256` 不写入 manifest 自身，而外部记录在 run manifest、`SHA256SUMS` 与结果归档清单中（避免自引用）。run manifest 中的 `incident_log_sha256`、`root_cause_log_sha256`、`attribution_review_log_sha256` 均指该冻结版本快照目录内对应 CSV 的文件哈希，不是主表当前文件的哈希。
   - **验证步骤（固定；任一步失败即判该快照无效并阻止进入分析）**：1) 按 run manifest 取得版本 \(v\) 与 `attribution_manifest_sha256`，计算 `attribution_snapshots/attribution_v<NNNN>/attribution_manifest.json` 的字节哈希并比对；2) 解析 manifest，核对 `schema_version`、`attribution_version=v` 与 `snapshot_rule`；3) 逐表核对 `file`、`byte_size`、`sha256`、`encoding`、`line_endings`、`trailing_newline`、`data_rows`，核对 CSV 表头逐列等于 `field_order`，并按本节复合字段序列化规则核对每行字段值；4) 核对版本内唯一性与关联约束（每个 `incident_id` 仅一行、每个 `root_cause_id` 仅一行、每个 incident 仅关联一个根因、`root_cause_log.run_id` 与所关联 incident 的 `run_id` 一致且每个根因只属于一个 run、`root_cause_log.linked_incident_ids` 与 `incident_log` 的关联集合一致、两表 `root_cause_status` 一致）及 `counts`；5) 全部通过后按第 9 条先按 `run_id` 过滤再计算逐 run 统计量。文件缺失、CRLF/BOM、末尾换行不符、行数或哈希不符、字段顺序不符、跨版本混合或约束冲突，均不得以主表当前内容“修复”快照或重算哈希。

**B-bis. 协议失败率差的比较方法（固定，分析时不得选择；回应 v1.1/v1.2/v1.3.1 复审第 2 项）**

- **主要估计（完整配对 block；run-level 二元结果）**：仅使用两侧都进入测量窗口且二元协议失败结果均可判定的 block（即使一侧失败，仍是完整的二元配对；连续性能指标的缺失不影响本二元配对）。配对单元是 block（每个 block 含处理组 T 与对照组 C 各 1 个 run）；每个 run 的二元结果定义为 `protocol_fail_run = 1` 当且仅当该 run 的 `n_protocol_fail_runs=1`（至少发生一次协议失败），否则为 0。契约内拒绝不使 `protocol_fail_run=1`。记处理组为 T、对照组为 C，四格表按“run-level 协议失败=1、无协议失败=0”定义如下：

  | | C 成功（0） | C 失败（1） |
  |---|---|---|
  | **T 成功（0）** | \(d=n_{00}\) | \(c=n_{01}\) |
  | **T 失败（1）** | \(b=n_{10}\) | \(a=n_{11}\) |

  其中 \(n_{10}=b\) 为处理组 run-level 失败/对照组成功，\(n_{01}=c\) 为处理组成功/对照组失败，\(a=n_{11}\) 为两侧均失败，\(d=n_{00}\) 为两侧均成功；\(n_{pairs}=a+b+c+d\) 为完整配对 block 数；\(p_T=(a+b)/n_{pairs}\) 与 \(p_C=(a+c)/n_{pairs}\) 分别是处理组与对照组的 run-level 协议失败率（对应各臂 `n_protocol_fail_runs / n_started` 的配对完整案例版本），配对失败率差 \(\Delta p=p_T-p_C=(b-c)/n_{pairs}\)。确认性检验使用双侧**精确 McNemar 检验**：在 \(n_{10}+n_{01}=0\) 时 \(p=1\)；否则以 \(B\sim\mathrm{Binomial}(n_{10}+n_{01},0.5)\) 计算 \(p=\min\{1,\,2\Pr(B\le\min(n_{10},n_{01}))\}\)。此分析不使用 `n_protocol_fail_calls`、`n_integrity_failure_events` 或调用级拒绝数作为分子。§7.2B.1 的根因归并仅影响 `n_integrity_failure_events` 的去重与描述，不改变本节的 run-level 二元结果、四格表或 McNemar/Newcombe 计算。

- **固定 CI 算法（Newcombe 1998 method 10，paired hybrid Wilson score / MOVER-Wilson with \(\phi\) correction）**：不得只引用方法名，按以下可复现规范实现；该定义与 Newcombe (1998, *Statistics in Medicine* 17:2635–2650) 的 paired method 10 及 statsmodels 0.16 的 `confint_proportions_paired(method="newcomb", alpha=0.05)` 一致（以统计文献公式为准，statsmodels 仅作交叉校验）：
  1. **每次调用按传入的双侧置信水平 \(\alpha\) 动态计算临界值**：\(z(\alpha)=\Phi^{-1}(1-\alpha/2)\)。\(z\) 不是跨调用固定常数；默认 \(\alpha=0.05\) 时 \(z(0.05)=1.959963984540054\)（该数值仅对应 \(\alpha=0.05\)），当传入 E5 Bonferroni 水平 \(\alpha=0.05/18\) 时，必须由同一函数重新计算 \(z(0.05/18)\approx2.991316115183780\)，不得沿用 \(1.959963984540054\)。用该 \(z\) 对边际失败率 \(p=p_T,p_C\) 分别计算 Wilson score 区间 \([L,U]\)：
     \[
     L(p)=\frac{p+\frac{z^2}{2n}-\;z\sqrt{\frac{p(1-p)+\frac{z^2}{4n}}{n}}}{1+\frac{z^2}{n}},\qquad
     U(p)=\frac{p+\frac{z^2}{2n}+\;z\sqrt{\frac{p(1-p)+\frac{z^2}{4n}}{n}}}{1+\frac{z^2}{n}}
     \]
     并将区间端点截断到 \([0,1]\)；记处理组区间为 \([L_T,U_T]\)、对照组为 \([L_C,U_C]\)。
  2. 计算修正 \(\phi\)（配对相关性修正）：令 \(M=(a+b)(c+d)(a+c)(b+d)\)。若 \(M=0\)（任一边际计数为 0），置 \(\phi=0\)；否则令 \(\kappa=ad-bc\)；若 \(\kappa>0\)，先令 \(\kappa=\max(\kappa-n_{pairs}/2,0)\)；再令 \(\phi=\kappa/\sqrt{M}\)（\(\kappa\le0\) 时保留负值，不截断）。
  3. 令 \(d_{TL}=p_T-L_T\)、\(d_{CU}=U_C-p_C\)、\(d_{TU}=U_T-p_T\)、\(d_{CL}=p_C-L_C\)，则
     \[
     W_L=\sqrt{\max\!\left(0,\; d_{TL}^2-2\phi\,d_{TL}d_{CU}+d_{CU}^2\right)},\qquad
     W_U=\sqrt{\max\!\left(0,\; d_{TU}^2-2\phi\,d_{TU}d_{CL}+d_{CL}^2\right)}
     \]
     \[
     CI_{1-\alpha}(\Delta p)=\left[\max(-1,\;\Delta p-W_L),\;\min(1,\;\Delta p+W_U)\right].
     \]
     该区间始终位于 \([-1,1]\)，且在无任何不一致对时仍有正宽度；默认 \(\alpha=0.05\) 时即 95% CI。不得用 Wald、bootstrap 或其他区间替代。
- **实现与测试向量冻结**：分析脚本版本固定为 `stats_paired_newcombe_v1.3.1`，输入必须是上述配对四格表（不是两组独立比例），不得从边际计数重新构造独立性假设；脚本源码 SHA-256、Python 版本与单元测试日志在数据采集前写入预分析 manifest。最小测试向量（默认 \(\alpha=0.05\)；`(a,b,c,d)` → `Δp` 与 95% CI 端点）必须逐项通过：
  - `(0,0,0,10)`（全成功，零不一致）→ `0`，`[-0.2775327999, +0.2775327999]`；
  - `(10,0,0,0)`（全失败，零不一致）→ `0`，`[-0.2775327999, +0.2775327999]`；
  - `(4,0,0,6)`（零不一致、边际混合）→ `0`，`[-0.1755968627, +0.1755968627]`；
  - `(0,3,0,7)`（仅 \(n_{10}=3\)）→ `+0.3`，`[-0.0375924346, +0.6032218525]`；
  - `(1,2,1,6)`（两侧均有一致与不一致）→ `+0.1`，`[-0.2646141672, +0.4353855954]`；
  - `(0,0,3,7)`（仅 \(n_{01}=3\)）→ `-0.3`，`[-0.6032218525, +0.0375924346]`。
  - **Bonferroni 传递校验（\(\alpha=0.05/18\)，\(z\approx2.991316115183780\)）**：`(1,2,1,6)` → `+0.1`，`[-0.4081618910, +0.5551850484]`；若实现仍使用 \(\alpha=0.05\) 的 \(z=1.959963984540054\)，会得到 `[-0.2646141672, +0.4353855954]`，该测试必须失败。
  上述测试向量在数据采集前由同一脚本重算并留存日志；任一不匹配即停止分析、不得开始确认性数据采集。若 E5 确认性 family 的同时区间需要对失败率端点使用 Bonferroni 水平，则对同一函数传入 \(\alpha=0.05/18\)，由函数按 \(z(0.05/18)=\Phi^{-1}(1-0.05/36)\) 重新计算 Wilson 区间与最终 CI；不得沿用 \(\alpha=0.05\) 的 \(z\)，也不得临时更改算法或置信水平。
- **次要独立分析（仅在预注册条件下使用）**：当设计本身无配对、需报告按启动 run 的 ITT 臂级率、或需展示不完整配对中的已启动 run 时，使用两独立比例比较（run-level）：`Δp_ind = x_g/n_g − x_c/n_c`，其中 \(x_g,x_c\) 分别为该臂 `n_protocol_fail_runs` 数、\(n_g,n_c\) 分别为该臂 `n_started`；Newcombe 独立比例差 95% CI（各臂 Wilson 区间），Fisher 精确检验双侧 p 值。该分析必须标 `unpaired/secondary`，不得与配对分析合并计数，也不得在配对检验结果不理想时替换主结果。
- **不完整配对处理**：一侧未进入测量窗口或二元结果无法判定的 block 记 `incomplete_failure_pair`，不进入 `n_pairs/n10/n01` 和配对 CI；在结果表列出数量与原因；该 block 中已进入窗口的一侧只进入按启动 run 的 ITT 独立敏感性汇总，不得偷偷混入完整配对分析。
- **最低配对数与 gating**：每个 cell 运行前固定 `n_planned_blocks`；确认性失败率比较要求完整配对 block 数 `n_pairs ≥ ceil(0.8 × n_planned_blocks)`（n=10→≥8，n=20→≥16；n=3/5 小样本只作描述）。低于门槛时，该 cell 不得判为净收益区，归不确定区；仍报告精确 McNemar 与独立敏感性结果，但不作确认性净收益主张。

**C. 决策阈值（预注册，回应 P0-3）**

> 本节所有 `TP` 端点均指 §7.2B 定义的固定窗口 `TP_ITT`；`TP_complete` 只作完整运行条件吞吐的描述性附表，不参与阈值判定。

- **成本下降（RQ2）**：在全部有效配对 block 上 `N_tx_main` 严格 1 vs k；`N_flush` 配对区组中位数比值 ≤0.5（k≥2）且配对 bootstrap 95% CI 上限 <1；`N_req/B_dev` 报告比值与 CI（若 CI 上限 ≥1，RQ2 结论限定为“主路径事务/屏障数减少”，不得写“设备工作量全面下降”）；`N_tx_total` 与辅助事务单列核对。
- **有显著代价（RQ3）**：`T_commit_us` 配对区组比值 95% CI 下限 >1.10，或 `TP_ITT` 配对区组比值 95% CI 上限 <0.90。
- **满足预设非劣效界限（未观察到超过界限的性能代价）**：`T_commit_us` 配对区组比值 95% CI 上限 ≤1.10 且 `TP_ITT` 配对区组比值 95% CI 下限 ≥0.90（要求 CI 同时满足，不接受“p>0.05 即无差异”）。**不使用“等效/等价”术语**；只有另设双侧等效区间并要求 CI 完全落入时才能称等效，本方案不采用。
- **其余**：CI 跨阈值的格归“不确定”，不强行二分类。
- **多重比较（回应复审第 3 项）**：确认性 family 必须在运行前逐项列明并冻结。E1 主对比固定 1 个（`CE_GROUP(9)` vs `CE_PER_INODE`）；E4 确认性并发交互固定 1 个（`c=4 vs c=1`），其余 c 水平为描述/探索；两者沿用本节 95% CI 阈值。E5 确认性 family 为 §5.5 的 6 个 anchor cell × 3 端点（`N_flush`、`T_commit_us`、`TP`，m=18），使用 Bonferroni 同时置信区间（族置信度 95%，每个 Newcombe/Bonferroni 端点按 \(\alpha=0.05/18\) 重新计算 \(z(\alpha)\)）；其余 E5 cell 标为探索性。E6 各消融块在预注册块内 family 使用 Holm–Bonferroni。任何未列入确认性 family 的对比只能作探索性，不能用于 H5 的确认性区域判定。次要指标仅在各自预注册 family 内控制；不做数据后再选主指标。

**D. 缺失/失败与数据报告**：见 §7.1、§7.2B 与 §7.3；不做“先看结果再选主指标”。

### 7.3 数据报告格式（最低要求）

每个主表每行至少：`exp, block_id, mode, k, p, f, c, n_plan_min, n_started, n_valid, n_protocol_fail_runs, n_protocol_fail_calls, n_integrity_failure_events, n_root_cause_unknown, n_attempted_calls, n_rejected_calls, n_runs_with_rejection, n_launch_fail, n_incomplete_failure_pair, failure_rate, rejection_rate, success_rate, W_plan_s, window_actual_s, n_success_window, n_cycles_extra, n_runs, metric, median, IQR, min, max, ratio_to_baseline, 95% CI, n_failed, timer_invalid, clock_source_h4, stats_script_version, stats_script_sha256, config_id, config_sha256, config_oracle_status, attribution_version, incident_log_sha256, root_cause_log_sha256, attribution_review_log_sha256`；原始 run 级 CSV 与串口日志可追溯（见 §12）。

完整性事件报告必须同时提交 append-only 的三张主表，以及 run manifest 冻结的单一版本完整快照目录 `attribution_snapshots/attribution_v<NNNN>/`（含三份完整快照 CSV 与 `attribution_manifest.json`）及其哈希；`attribution_manifest_sha256` 与三份快照 CSV 哈希按 §7.2B.1 第 10 条计算。主表 `n_integrity_failure_events` 与 `n_root_cause_unknown` 必须能仅由该冻结版本快照按 §7.2B.1 第 9 条先按 `run_id` 过滤、再重新计算并逐项对上；不得将不同版本的行混合计数，也不得以主表当前内容替代冻结快照。任何结果表不得只给 `n_integrity_failure_events` 汇总数而不附根因/复核依据；不得把 `n_protocol_fail_calls` 与 `n_integrity_failure_events` 相加成“总故障数”作跨模式比较。

### 7.4 阶段计时与 H4 归因规则（回应 P1-1、v1.1 复审第 5 项与 v1.2 复审 P1-1）

- **统一计时源与调用边界（回应 v1.2 复审 P1-1）**：H4 阶段归因只允许一种时钟源、一种调用边界：
  - **时钟源**：同一插桩构建、同一 run 内全部阶段时间与 `T_total_kernel` 均直接读取 `rdtime`（10 MHz，10 ticks/µs），由同一内核侧时间戳序列产生；禁止用 guest 用户态 `clock_gettime`、用户态端到端计时、宿主时钟、其他时钟源或跨时钟换算计算 `T_other`。`T_commit_us`（用户态可见端到端延迟）单独报告，仅用于 §7.2 主延迟端点与性能描述，**不得参与 `T_other`、阶段差分或 `share` 计算**。
  - **调用边界**：`t_entry` 取 syscall 入口保存上下文后、CE 分发前；`t_exit` 取 syscall 返回用户态前的最后一个内核时间戳；`T_total_kernel=(t_exit−t_entry)/10` µs。各阶段时间戳必须落在 `[t_entry,t_exit]` 内，首尾相接且互斥非重叠。
  - **跨时钟禁止**：H4 不接受跨时钟源校准；若出现跨时钟源/换算、时间戳缺失、`rdtime` 回绕/非单调、阶段边界与 `t_entry/t_exit` 不一致，或换算刻度不是固定 10 MHz → 该 run 标记 `timer_invalid`，整个 run 的阶段归因无效。
- **阶段定义（与 gate2 09 §11 对齐，且必须无重叠地覆盖主路径；以下 `T_total` 均指 `T_total_kernel`）**：
  - `T_freeze`：syscall 进入 → admission+freeze 完成；
  - `T_lock`：freeze 完成 → 取得 `COMMIT_LOCK`；
  - `T_build`：持锁 → `tx` 内存构造完成（bucket/slice/size/space/ticket 准备）；
  - `T_commit_core = T_commit_spill + T_pre + T_meta + T_commit_barrier`：`tx.commit()` 开始 → COMMIT 屏障完成；四个子阶段必须为互斥区间（`T_commit_spill`=数据/freelist 页写出；`T_pre`=PRE 屏障；`T_meta`=meta 页写；`T_commit_barrier`=COMMIT 屏障）；
  - `T_finish`：COMMIT 屏障完成 → syscall 返回；
  - `T_wait`：主路径之外等待者/唤醒延迟（若有），单列，不并入主路径 `T_total`；
  - `T_other = T_total_kernel − (T_freeze + T_lock + T_build + T_commit_core + T_finish)`，只由同一 `rdtime` 时间戳序列计算，覆盖未归类的计时/开销。
- **自洽性与无效情况（先于归因执行）**：
  1. `T_freeze/T_lock/T_build/T_commit_core/T_finish` 必须为互斥非重叠区间，阶段和不得超过 `T_total_kernel`；若实际调用链存在嵌套计时（例如 commit barrier 内含 flush 的重复计时），必须改为 exclusive 区间或记录重叠标记。
  2. **`T_other < 0`（等价于阶段和 > `T_total_kernel`）、任一阶段为负、时钟源/边界不符合本节规定或阶段计时不自洽 → 该 run 标记 `timer_invalid`，整个 run 的阶段归因无效，不得进入任何阶段差分/share 计算；不得把 `T_other` 截断为 0 或重新分摊后继续使用。**
  3. `d_total,b ≤ 0` 的 block 不计算 `share_b`（也不得按 0 或负 share 纳入汇总或 CI）；结果表报告其数量。
  4. `d_other,b = T_other_group,b − T_other_control,b`，`share_other,b = d_other,b / d_total,b`（仅对有效 `d_total,b>0` 定义）。若 `median(share_other) > 0.50` 或 share_other 的配对 bootstrap 95% CI 下限 >0.50，则阶段归因不成立；**不得把 `d_other` 重新分摊给 `T_commit_core` 或其他阶段**，结论只能报告现象。
  5. 插桩与非插桩的耗时不得并表；E6 A4 量化插桩开销，>10% 时主性能结论只用非插桩数据。
- **最低有效配对数量（证据门槛）**：对每个 cell，进入 H4 计算的完整 block 必须同时满足阶段计时自洽（`timer_invalid=0`）且 `d_total,b > 0`（即存在有效 `share_b`）。要求 `n_share_valid ≥ 8`（n=10 主网格）或 `≥16`（CV>25% 扩至 20 的网格）；E1c 的 n=5 子集只作描述、不用于 H4 确认性支持。若 `n_share_valid` 低于门槛，H4 判为**证据不足**，不得用剩余少数 block 得出支持结论。
- **配对归因**：对每个完整 block `b` 和每个阶段 `s`，计算 `d_s,b = S_group,b − S_control,b` 与 `d_total,b = T_total_kernel_group,b − T_total_kernel_control,b`。仅对有效 `d_total,b>0` 的 block 计算 `share_b = d_commit_core,b / d_total,b`（`d_commit_core,b = d_commit_spill,b + d_pre,b + d_meta,b + d_commit_barrier,b`）；报告阶段差分中位数、有效 share 中位数、配对 bootstrap 95% CI 与 `n_share_valid`。
- **H4 判定（三态）**：
  1. **支持**：满足 `n_share_valid` 门槛与插桩开销检查，`median(d_total) > 0`、`median(d_commit_core) > 0`、`median(share) > 0.50` 且 share 的 95% CI 下限 >0.50，且 `T_other` 不占多数（`median(share_other) ≤0.50` 且其 CI 下限 ≤0.50）；
  2. **不支持**：`n_share_valid` 达标，但 `median(d_total) > 0` 且出现以下任一：`median(d_commit_core) ≤ 0`；share 的 95% CI 上限 ≤0.50；`(d_lock,b+d_freeze,b)/d_total,b` 中位数 >0.50 且其 95% CI 下限 >0.50；或 `T_other` 占多数（`median(share_other)>0.50` 或其 CI 下限 >0.50）；
  3. **证据不足**：`n_share_valid` 低于门槛；或 `median(d_total) ≤ 0`（无可归因的额外延迟，报告“未观察到可归因的额外延迟”，不强行归因）；或阶段计时不自洽导致有效样本不足。
- 不使用“占比变化”比较作为唯一证据；阶段占比变化可作为描述性补充，主判据为上述配对差分、share CI 与有效样本门槛。

---

## 8. 通过标准总览（按 RQ）

| RQ | 对应实验 | 通过/支持条件（全部固定） | 失败即阻塞 |
|---|---|---|---|
| **RQ1** | E2、E3 | E2a/E2b 全部用例 100% 满足 §5.2 标准；E3a/E3c 中每格 100% 符合 oracle（成员数据 epoch 0 MIXED、0 错判 status、0 panic）；E3b 若 WP4 未实现则明确 NOT RUN，不宣称；C4–C7 配置来自冻结 manifest | 任一 MIXED/部分成员数据/非法成员被接受/冻结失效/错判 Ok → RQ1 失败（先修复再重测） |
| **RQ2** | E1、E5 | 成本下降判据（§7.2C）在 E1 主对照成立，且 E5 至少 map 出成本随 k/p/f 下降/失效的边界；有效 block 上 `N_tx_main` 严格 1 vs k；`N_tx_total` 与辅助事务核对 | 成本不下降或边界不可复现 → 不如实宣称 RQ2 |
| **RQ3** | E4、E5、E6 | 给出延迟/吞吐/锁等待的配对效应量与 CI；按 §7.2C/§5.5 的确认性 anchor 与同时置信区间输出净收益区/代价区/不确定区；E6 消融解释代价来源（至少 A1/A3/A4 可运行并完成；未实现项标 BLOCKED）；同时报告失败率与 `n_valid` | 若无法解释“成本下降但延迟上升”的来源，论文结论只能写现象与适用边界，不得写机制归因；失败率不允许时不得宣称为净收益 |
| 全局红线 | 所有 | 原始日志/哈希/脚本完整；不合并不同环境；不把 `PASS-WITH-LIMITATION` 写成 PASS；不把 QEMU durable-shadow 写成真实掉电；不写 ACID/完整事务 API；不把非劣效写成等效；不把数据 epoch 原子性扩大为完整 inode 状态原子性 | 违反任一红线 → 相应结论不得进入论文 |

---

## 9. 效度威胁与边界声明

1. **构念效度（construct）**：设备层计数（请求/字节/FLUSH）只是持久化成本的一部分，不等价于持久性或用户收益；应用延迟只代表所测负载；`WA_dev` 与 DBFS 逻辑记账字节不同层，不混用；正确性 oracle 只验证预注册成员文件数据 epoch（内容哈希与长度），不验证完整 inode 状态/目录命名空间。
2. **内部效度**：镜像/宿主缓存/预热状态/执行顺序/QEMU 版本/插桩开销均需控制或量化；QEMU vCPU 与宿主机负载噪声通过配对 block、跨 block 随机化平衡 AB/BA 顺序、n≥10、报告 IQR/CI 处理；时钟源需校准（rdtime 10 MHz 与用户态时钟不能混算）；失败运行与不完整配对会造成条件性能偏差，必须按 §7.2 报告失败率与 ITT 指标。
3. **外部效度**：QEMU RISC-V 单/4 vCPU、8 MiB 预算、≤64 inode、4 KiB–128 KiB 写入、单一 JammDB 后端、无真实硬件/NVMe/控制器缓存、无真实数据库负载（本轮不纳入外部应用；如需加做只作探索性），结论外推受限；非 RISC-V 无跨架构保证（`ce_ticks()==0` 导致 entropy 退化，见 `rq1_wp1_review_final/06_RISCV_ARCH_BOUNDARY.md`）。
4. **结论效度**：正确性采用 100% 全过门槛而非显著性；性能用预注册配对 CI 与非劣效/显著代价阈值，不做 HARKing；负结果照报；不因单次大数据或删异常点改变结论；不确定区为残余分类，不包装为发现。
5. **模型边界**：durable-shadow 是 flush 后吸收的确定性模型，非物理掉电；外部 FS 对照在无同语义基线时 BLOCKED；同 boot UNKNOWN 仅故障注入下可测，跨重启恢复是另一独立路径（不得互相代替）；C15 是二者交叉点，已按 §5.3.2 专项定义区分。

---

## 10. 已有实验基础（复用登记，不是本方案结果）

| 基础（用户编号） | 已有内容（仓库） | 在本方案中的作用 | 限制 |
|---|---|---|---|
| **M0** | 数据库后端写入路径与 I/O 放大测量（如 4 KiB 写→38,400 B 设备写、75 个 virtio 写请求、0 flush 的单点日志） | 说明问题来源；指导 `B_dev/N_req/N_sec` 定义 | 单次、非冷缓存证明；只作 pilot，不是 E1 结论 |
| **M1** | 已冻结测量口径（层间不替代、不同环境不合并、PASS-WITH-LIMITATION 不改写 PASS） | 直接作为本方案 §3.3/§9 的硬约束 | 口径冻结不等于数据完整 |
| **M2** | 组提交成本与恢复探测证据（CE hard-cut 5/5、CE recovery 8/8、多 key 5/5、跨 inode group 1/1、跨 inode crash 2/2） | 证明链路可行；为 E2/E3 提供 pilot 与用例来源 | 显式 test API；每点 1 轮；非生产入口、非统计重复 |
| **W03** | ticket ON/OFF 消融（8 inode 组，恢复类别一致；ON 可区分被覆盖历史提交） | 支撑 H6 的 ticket 非必要结论；指导 E6-A1 | 隔离场景；不测 ticket 性能成本（E6 补） |
| **D15/W07** | 组提交减少设备工作但应用延迟增加：D15 flush 2 vs 18、write 85 vs 108、commit 中位 1,468,400 vs 1,175,529 µs（+24.9%）；W07 413,410 vs 281,622 µs（+46.8%），差异在 `tx.commit`，lock 0.7 vs 5.7 µs | 形成 H3/H4/H5 与 E1/E4/E5 的假设来源；E5 适用区间的动机 | **不可合并**（不同环境/插桩/镜像）；n=5；无 p95/p99；需按本方案重测（E1/E4） |
| **WP1** | 生产 syscall 2010/2011 注册表分发、fd 生命周期、非 panic 用户内存检查、ticket/ce_meta 基础；selector 147 48/48、108→109、23 回归；G1 CONDITIONAL PASS（未跑 U-mode ecall） | E1/E2/E3 的生产入口基础；`N_tx_main/N_flush` 对账的代码基线 | 未实现 WRITE_GATE/冻结/2012-2013/UNKNOWN 五终态/跨重启 v2 全链（G7/G8/G9 待补）；不等于完整跨 inode 原子提交 |
| **W09** | 测试探针路径 8 配置 durable-shadow 崩溃注入（每配置 1 次；meta 1 扇区 NEW、16/64/96 B OLD、256 B NEW 等） | 仅作 C4–C7 配置来源与方向性先验；指导 `01_FAULT_MANIFEST_C5_C7.md` | 测试探针非生产入口；每配置 1 次；256 B 场景未证明关键元数据被撕裂；**不作为生产路径 PASS** |
| 其他 pilot（CE-ablation、CE-e2e、M3-3、M5-30 等） | 如 CE ON/OFF 设备写字节 −87.4%、flush −87.5%、随机写 5204 vs 36 IOPS | 背景与量级参考；不进入最终表格 | 机制/负载/环境不同；仅作探索与对照说明 |

> 复用规则：历史 pilot 只用于假设、量级与脚本/环境经验；**最终统计表只使用按本方案新采集、带完整 manifest 的数据**；若引用历史数据，单独列“historical”且注明环境与 n，不与新数据合并。

---

## 11. 实验—实现依赖矩阵（明确不越权）

> 本表只定义依赖，不构成 WP2 开工许可；当前 WP2 FROZEN。

| 实验块 | 依赖机制/实现 | 当前状态（2026-12-23） | 现在能否运行 |
|---|---|---|---|
| E1a/E1b | syscall 2010 生产入口（WP1）；`CE_PER_INODE` 路径 | 已有 | 机制就绪；按用户另行批准运行（本轮不跑） |
| E1c 阶段计时 | 计时插桩（T2 型代码改动）+ §7.4 非重叠计时设计 | 未批准 | 需单独批准 |
| E2a | 生产入口 + ABI 错误语义（WP1） | 已有；最终以机制冻结后构建复测 | 可作 pilot；最终待 WP2 后 |
| E2b 冻结边界/压力 | WRITE_GATE + 早冻结/冻结协议 + 压力过滤 | **未实现（Q3、WP2 冻结）** | BLOCKED |
| E3a 跨重启崩溃矩阵 | WP1 入口 + durable-shadow 基建；C4–C7 配置 manifest 冻结；v2 ticket 跨重启（Q5/G7）、ce_meta 升级（G8）、故障分支（G9） | 部分未验证/未实现 | 部分 BLOCKED（待 WP5/后续） |
| E3b 同 boot UNKNOWN | 五终态、自动裁决、冻结/回填（Q3/WP4）；C14/C15 hook | 未实现 | BLOCKED |
| E3c 并发/压力崩溃 | WRITE_GATE/冻结/写闸 + 恢复路径 | 未实现 | BLOCKED |
| E4 | WRITE_GATE/并发隔离；普通 fsync 与组提交的等待契约 | 未实现 | 最终版 BLOCKED（仅可做有标注的 pilot） |
| E5 | k≤64、8 MiB 预算（已有）；ENOSPC/reservation 契约（Q2/WP2） | 部分 | S1–S3 待 WP2 后完整；S5 依赖 WP2 |
| E6-A1 | ticket ON/OFF 测试构建开关 | 需批准 | 未开始 |
| E6-A2/A3/A5 | reservation/冻结/写闸实现（WP2） | 未实现 | BLOCKED |
| E6-A4 | 插桩构建与非插桩配对 | 需批准（T2） | 未开始 |
| E6 外部对照 | 同客体稳定 ext4/FAT32 基线 | 历史 W08 BLOCKED | BLOCKED |

**关键提醒**：不能把“WP1 生产入口完成”写成“30 个非 CE 事务调用点已纳入统一冻结协调”。WP1 只完成注册表分发、fd 生命周期与 ticket 基础；WRITE_GATE/冻结覆盖是 WP2 及后续的首轮工作（且 WP2 开工第一步是**重新审计全部事务调用点、确认 WRITE_GATE 真实覆盖范围**，再定最小修改方案）。

---

## 12. 数据、复现与变更控制

1. **run manifest**（每次运行一条，机器可读）：`run_id, exp, block_id, pair_order, mode, k, p, f, c, fault_point, config_id, config_sha256, config_oracle_status, config_frozen, n_expected, n_plan_min, n_started, n_valid, n_protocol_fail_runs, n_protocol_fail_calls, n_integrity_failure_events, n_root_cause_unknown, n_attempted_calls, n_rejected_calls, n_runs_with_rejection, n_launch_fail, n_incomplete_failure_pair, n_success_window, n_cycles_extra, n_ops, W_plan_s, window_actual_s, clock_source_h4, timer_invalid, stats_script_version, stats_script_sha256, attribution_version, attribution_snapshot_dir, attribution_manifest_sha256, incident_log_sha256, root_cause_log_sha256, attribution_review_log_sha256, start_time, end_time, host, qemu_version, kernel_build_id, source_tree_sha256, image_before_sha256, image_after_sha256, order_index, seed, verdict`。其中 `attribution_snapshot_dir` 为该 run 绑定的冻结版本快照目录（如 `attribution_snapshots/attribution_v0001/`）；`attribution_manifest_sha256` 与三张表哈希均指该快照目录内文件的实际字节哈希（§7.2B.1 第 10 条），不是主表当前文件哈希。
2. **原始证据**：完整串口日志、原始 CSV、解析脚本版本、镜像哈希、失败日志全部保留且只追加不覆盖；失败运行不得删除；不完整配对保留并标注。完整性事件的 `incident_log.csv`、`root_cause_log.csv` 与 `attribution_review_log.csv` 主表按 §7.2B.1 只追加保存，必须保留原始日志行号/证据引用、判定理由、复核人、复核时间与 `attribution_version`；每个冻结版本还必须生成并保留只读完整快照目录 `attribution_snapshots/attribution_v<NNNN>/`，其中三份快照 CSV 与 `attribution_manifest.json` 一经冻结不得修改，新版本只能追加新目录。旧版本快照、三张主表与原始串口日志共同归档；任何合并、拆分或重关联不得覆盖、删除或重写旧快照或旧行。
3. **分析脚本**：统计脚本与阈值在数据采集前冻结（本方案 §7）；所有聚合可由原始 CSV 重新生成；配对 bootstrap/符号置换、失败率与 ITT 指标必须由脚本显式计算并输出。根因归并协议（§7.2B.1）的冻结版本快照必须在分析前生成并冻结；分析脚本必须按第 10 条验证 `attribution_manifest.json` 的字节哈希、版本号、三份 CSV 的字节数/哈希/行数/字段顺序、复合字段规范序列化及版本内关联约束（含 `root_cause_log.run_id` 与关联 incident 的 `run_id` 一致），且主分析只读取该冻结版本快照，逐 run 统计先按 `run_id` 过滤，不得读取主表或其他版本行混合计数。分析阶段不得为改变统计结果修改归并关系；发现错误只能追加复核并生成新版本快照，在结果中同时报告冻结版本与敏感性版本，主分析仍使用原冻结版本。
4. **环境锁定**：QEMU 版本、编译工具链、内核 feature 开关、磁盘镜像模板、SMP/内存、cache 策略在每批 manifest 中记录；跨环境数据不合并；C4–C7 配置使用冻结的 `01_FAULT_MANIFEST_C5_C7.md` 并记录配置哈希。
5. **变更控制**：本 v1.3.2 经用户确认后冻结；后续任何假设/因子/阈值/样本量/统计口径变更必须以 v1.x 修订记录（写明原因、是否在数据采集前）追加，不覆盖 v1、v1.1、v1.2、v1.3、v1.3.1 或 v1.3.2；数据采集后的变更只能作为探索性分析并标注，不得改写确认性结论。§7.2B.1 的根因归并关系及冻结版本快照在分析开始前冻结；分析阶段不得为改变统计结果修改归并关系，事后修订只能追加新版本快照作为透明报告的敏感性分析，不得覆盖冻结版本或其 manifest/CSV 字节。
6. **与 WP2 的边界**：实验设计批准不等于 WP2 批准；WP2 的开工需要单独任务书与批准；本方案只给 WP2 提供“验收要跑哪些实验、对应哪些故障点/指标/阈值”的目标约束。

---

## 13. 待用户签字的固定点（签字即冻结 v1.3.2）

1. 题目与三 RQ 映射（§1.2）；
2. H1–H6 及其证伪条件（§2），包括 H1 的数据 epoch 范围与 H5 的核心支持条件；
3. E1–E6 的因子、水平、对照、样本量（§3–§5），包括 E4 的 `N_c = max(50, ceil(200/c))`；
4. 故障注入点 C1–C18/W1–W17 与统一 oracle（§5.3、§6），包括 C15 专项定义、C16 本轮 ticket 清单、C17 损坏后快照基准、C4–C7 配置 manifest（`01_FAULT_MANIFEST_C5_C7.md`，当前为设计通过、配置 BLOCKED）；
5. 统计规则与阈值（§7：`block_id` 配对区组与跨 block 随机化 AB/BA 顺序、配对 bootstrap/符号置换、固定 `W_plan` 循环负载的 `TP_ITT`、配对精确 McNemar + Newcombe method 10 可复现算法与测试向量（`alpha` 到 `z(\alpha)` 动态计算、含 Bonferroni 传递校验）、E5 确认性 family 与 Bonferroni 同时区间、契约内预期拒绝与协议失败的互斥归类、run-level `n_protocol_fail_runs`、call-level `n_protocol_fail_calls`/`n_rejected_calls`/`n_attempted_calls` 与完整性事件级 `n_integrity_failure_events` 的计数单位和失败率/拒绝率公式、§7.2B.1 的 `root_cause_id`/`incident_id` 分配与唯一关联、`ROOT_CAUSE_UNKNOWN`、人工复核与冻结规则、追加式审计表的完整版本快照与有效关联规则、`attribution_manifest.json` 的文件结构/规范序列化/字节哈希/验证规则、CSV 复合字段确定性序列化（集合型 JSON 数组排序/去重/空数组/空值规则、`old_value`/`new_value` 编码与文本转义）、主分析只读取单一冻结版本快照、逐 run 计数先按 `run_id` 过滤且不跨版本混合计数、非劣效术语、§7.4 同一 `rdtime` 内核时钟/边界的阶段归因与最低有效配对数量、n=10 配对 block、CV>25% 扩至 20）；
6. 已有证据复用边界（§10）与依赖矩阵（§11）；
7. 红线声明（§1.3、§9）。

> 签署后，下一步才是根据本方案决定 WP2 的范围与批准；在 WP2 未获批准前，不进行任何源码修改、不运行 QEMU、不补测 WP1。

---

## 附录 A — 实验—RQ—假设—对照 速查表

| 实验 | 主 RQ | 主假设 | 主对照 | 关键输出 | 当前可运行性 |
|---|---|---|---|---|---|
| E1 | RQ2（兼 RQ3） | H3、H4 | `CE_PER_INODE`；`CE_GROUP(1)`；`CE_OFF` 参照 | 成本基线 + 延迟方向 + 阶段占比 | 机制就绪（待批准运行）；E1c 需插桩批准 |
| E2 | RQ1 | H1、H2 | 非法/重复/边界负对照 | 成员/错误/冻结矩阵 | E2a 可 pilot；E2b 需 WP2 |
| E3 | RQ1 | H1 | W1–W17 durable-shadow | 崩溃点 × 恢复 oracle；同 boot vs 跨重启 | E3a 部分；E3b/E3c BLOCKED；C5–C7 需冻结 manifest |
| E4 | RQ3 | H4 | `CE_PER_INODE` vs `CE_GROUP(k)`，c=1..8，`N_c=max(50,ceil(200/c))` | 锁等待/延迟/吞吐/fsync 影响 | 最终版需 WP2 |
| E5 | RQ2/RQ3 | H3、H4、H5 | 同上，k/p/f/c 分阶段 | 净收益区/代价区/不确定区 | 部分待 WP2 |
| E6 | RQ3 | H6 | ticket/reservation/freeze/插桩 开/关；外部条件性 | 组件归因 + 外部限制 | A1/A4 需批准；A2/A3/A5 需 WP2；外部 BLOCKED |

## 附录 B — 论文写作禁用表述清单（从本案继承）

- 不写“事务文件系统 / 完整 ACID / 通用 ACID 文件系统”；
- 不写“用户态事务 API / BEGIN/COMMIT/ABORT 已实现”；
- 不写“recovery uses the ticket / ticket 是恢复必要条件”；
- 不写“physical power-loss safe / 真实掉电安全 / 任意 torn 安全”；
- 不写“组提交一定更快 / 全场景加速”；
- 不写“p50/p95 显著改善”而无 CI 与足够样本；
- 不写跨文件系统加速比（外部基线 BLOCKED 时不比较）；
- 不把“WP1 生产入口完成”等同于“完整跨 inode 原子提交已实现”或“WRITE_GATE 已覆盖 30 个调用点”；
- 不把旧 pilot 数字（D15/W07/M3-3 等）与本案新数据并表或改写成 PASS；
- 不把“满足预设非劣效界限”写成“统计等效/等价”；
- 不把成员文件数据 epoch 的原子发布写成“完整 inode 状态或目录命名空间原子性”。

## 附录 C — v1 → v1.1 审查问题修订对照

| 审查项 | 问题摘要 | v1.1 修订位置 |
|---|---|---|
| P0-1 | 配对实验与统计推断未统一 | §4.2 配对规则；§7.1 `block_id`/缺失配对；§7.2A 区组比值/差值、配对 bootstrap、区组内符号置换 |
| P0-2 | ITT 失败运行如何进入性能指标未定义 | §3.3 失败指标；§7.2B 三估计量（完成运行分布、失败率、复合成功率/ITT 有效吞吐）、失败率约束；§7.3 报告字段 |
| P0-3 | “无显著代价”直接称“等效” | §5.5、§7.2C、§8 改称“满足预设非劣效界限”；明确不使用等效术语；附录 B 加入禁用表述 |
| P0-4 | C15 恢复路径与 §5.3.1 不一致 | §5.3.2 C15 专项定义（调用路径、持久化状态、重启判卷、层级归属/依赖）；§5.3.3 与 §6 同步 |
| P0-5 | H1 “原子发布”范围过宽 | §1.2、§1.3、§2 H1、§6、§9 限定为预注册成员文件的数据 epoch（内容与长度），不扩展到完整 inode 状态/目录命名空间 |
| P1-1 | H4 阶段归因不操作化 | §3.3 阶段定义；§7.4 互斥/嵌套规则、`T_other`、配对差分与 share CI、H4 支持/不支持判据 |
| P1-2 | H5 支持条件与三类区域不一致 | §2 H5；§5.5 明确不确定区为残余分类、H5 核心为可重复净收益/代价 cell |
| P1-3 | E4 操作数量算术矛盾 | §5.4 改为 `N_c=max(50, ceil(200/c))`（c=1/2/4/8→200/100/50/50，总≥200） |
| P1-4 | N_tx 计数范围未锁定 | §3.3 拆为 `N_tx_main/N_tx_aux/N_tx_bg/N_tx_rec/N_tx_total`；§5.1、§5.5、§7.2C 同步 |
| P1-5 | C17 “镜像字节不变”缺少比较基准 | §5.3.2 C17、§6.4 改为“注入损坏完成、mount 开始之前的快照逐字节一致” |
| P1-6 | C16 ticket 检查未限定本轮 | §5.3.2 C16、§6.2 改为仅核对本轮 manifest 登记的 ticket 集合 |
| P1-7 | C5/C6/C7 撕裂配置不可复现 | 新增配套附件 `01_FAULT_MANIFEST_C5_C7.md`；§5.3.2、§6.7、§12 要求 run manifest 记录 `config_id`/`config_sha256`，配置未冻结不得运行 |
| 行数 | v1 写死“536 行”与实际换行计数不一致 | 文件头改为“行数以实际文件为准”，不再手写行数 |

## 附录 D — v1.1 → v1.2 复审修订对照

| 复审项 | 问题摘要 | v1.2 修订位置 |
|---|---|---|
| 1 | ITT 有效吞吐的时间分母未固定 | §3.3 吞吐口径；§7.2B 第 3 点：每 cell 预注册固定 `W_plan`，所有启动 run 按 `W_plan` 计暴露，`ITT_TP = Σ成功提交数/(n_started×W_plan)`；完整运行 TP 另按实际窗口；不可固定时标 NOT ESTIMABLE |
| 2 | 失败率差 CI 未固定配对/独立方法 | §4.2 第 7 条；§7.2B-bis：主要用完整配对 block 的精确 McNemar + Newcombe 配对比例差混合 Score 95% CI；独立 Newcombe/Fisher 仅作预注册次要/敏感性分析；不完整配对不混入；最低配对数门槛 |
| 3 | E5 多 cell 比较缺少多重比较控制 | §5.5 确认性 family：6 个 anchor cell × 3 端点（m=18），Bonferroni 同时置信区间；其余 E5 cell 全部标探索性；H5 的净收益区/代价区必须由确认性 anchor 支持；§7.2C 同步 |
| 4 | ABBA 与单 block 双 run 结构不一致 | §3.2、§4.2、§7.1、§9：block 内只含两个 run，顺序为随机化 `AB`/`BA`（`pair_order`）；跨 block 使用平衡随机化 AB/BA 序列，不使用 block 内 ABBA |
| 5 | H4 阶段差分缺少无效情况与最低有效配对规则 | §7.4：`T_other<0`/不自洽 → `timer_invalid` 整 run 不参与归因；`T_other` 多数不得重新分摊；`d_total≤0` 不计 share；有效 share block 数门槛（n=10→≥8，n=20→≥16），不足判证据不足 |
| Fault Manifest | 设计通过但配置未冻结；C5-TEAR-256 覆盖边界；C6 布局验证；C4 统一纪律 | `01_FAULT_MANIFEST_C5_C7.md` v1.2：明确“设计通过 ≠ 配置冻结/可执行”；C5-TEAR-256 仅历史复现、不作关键 meta 撕裂覆盖；C6 NEW 预期须经实际 meta 布局/目标页/首扇区/写入顺序验证；C4 配置纳入同一字段与哈希纪律 |

## 附录 E — v1.2 → v1.3 复审修订对照

| 复审项 | 问题摘要 | v1.3 修订位置 |
|---|---|---|
| P0-1 | 固定 `W_plan` 下提前完成批次后停止，指标不再是固定窗口吞吐 | §3.3 吞吐口径；§5.1、§5.4、§5.5；§7.2B 第 3 点：采用方案 A，完成 `N_min_plan` 后继续循环预注册负载直到 `W_plan`；所有窗口内成功返回批次计入 `N_success`；`TP_ITT = Σ N_success/(n_started×W_plan)`；`TP_complete` 仅作完整运行描述；截止时在飞批次不计成功但不改变固定暴露分母 |
| P0-2 | Newcombe 配对比例差 CI 缺少可复现算法定义 | §7.2B-bis：固定四格表方向（a=n11,b=n10,c=n01,d=n00）、Wilson 边际区间公式、修正 φ（`M`、`κ`、`n/2` 修正）、`W_L/W_U` 与 CI 截断；引用 Newcombe 1998 method 10；固定 `alpha=0.05`、`z=1.959963984540054`、脚本版本与 6 个边界测试向量；保留精确 McNemar |
| P1-1 | H4 的 `T_total` 与阶段时间可能来自不同时钟源/调用边界 | §3.3 阶段口径；§7.4：H4 阶段与 `T_total_kernel` 全部使用同一 `rdtime` 10 MHz 与 syscall 入口/返回边界；`T_commit_us` 用户态端到端延迟单独报告、不参与残差；跨时钟源/缺失/回绕/边界不符直接 `timer_invalid`；配对比值改用 `T_total_kernel` |

## 附录 F — v1.3 → v1.3.1 复审修订对照

| 复审项 | 问题摘要 | v1.3.1 修订位置 |
|---|---|---|
| Newcombe α→z | 传入 `alpha=0.05/18` 时仍可能沿用 `z=1.959963984540054`，Bonferroni 宽度没有真正调整 | §5.5、§7.2B-bis、§7.2C：固定 \(z(\alpha)=\Phi^{-1}(1-\alpha/2)\) 每次调用动态计算；默认 \(\alpha=0.05\) 时 \(z=1.959963984540054\)，E5 传入 \(\alpha=0.05/18\) 时重新计算 \(z\approx2.991316115183780\)；增加 `(1,2,1,6)` 的 Bonferroni 传递校验向量；脚本版本升至 `stats_paired_newcombe_v1.3.1` |
| 契约内拒绝分类 | §7.2B 原先把批次中任何成员失败都记 `n_protocol_fail`，与 `n_rejected` 可能重复归类 | §3.3、§7.2B：契约内预期拒绝（ABI 允许的 `-EAGAIN/-EBUSY/-ENOSPC` 等且零状态修改）只计 `n_rejected`，不计成功、不自动计入 `n_protocol_fail`；契约外 errno、`CE_GROUP` 部分成员生效、拒绝后状态变化、panic/超时/读回错误等计 `n_protocol_fail`；同一事件不重复归类；`CE_PER_INODE` 单成员契约内拒绝不构成组部分提交 |
| 哈希一致性 | 交付文本中的 `SHA256SUMS` 曾出现与 Fault Manifest 实际文件不一致的手写记录，存在哈希漂移风险 | v1.3.1 的 `SHA256SUMS` 由实际文件重新计算；Fault Manifest 版本同步后的实际 SHA-256 写入文首配套附件引用并与 `SHA256SUMS` 一致；v1.3 文件原样保留，不覆盖 |
| Fault Manifest | 配置仍不可冻结；设计结构已 PASS | `01_FAULT_MANIFEST_C5_C7.md` 仅同步为 v1.3.1 文件名/版本引用；配置字段、`meta_layout_verification`、C4–C7 边界与 BLOCKED 状态不变 |

## 附录 G — v1.3.1 → v1.3.2 复审修订对照

| 复审项 | 问题摘要 | v1.3.2 修订位置 |
|---|---|---|
| Fault Manifest 哈希与末尾换行 | v1.3.1 交付文本中 Fault Manifest 在保留末尾换行时的实际 SHA-256 为 `635151f3...35dca89`，与文首引用/SHA256SUMS 的 `d83e7b8b...34249b`（无末尾换行版本）不一致 | 本目录全部文件统一为 UTF-8、LF、文件末尾保留换行；`01_FAULT_MANIFEST_C5_C7.md` 同步 v1.3.2 版本引用后按实际字节重算为 `b69c2cb25fc7171b11476bef4c48ea89a88ac301103ce8b754ad6a8a78ae052d`，写入文首配套附件引用与 `SHA256SUMS`；主方案修改后重新计算自身 SHA-256 并写入 `SHA256SUMS` |
| run-level 与 event/call-level 计数单位 | §3.3、§7.2B 原先把 run 数与拒绝/失败事件数放在同一指标定义中，`n_rejected/n_started` 可能超过 100%，`n_protocol_fail/n_started` 也可能失去概率含义 | §3.3、§7.2B：拆为 run 级 `n_protocol_fail_runs`、`n_runs_with_rejection`，调用级 `n_protocol_fail_calls`、`n_attempted_calls`、`n_rejected_calls`，与完整性事件级 `n_integrity_failure_events`；固定 `failure_rate = n_protocol_fail_runs / n_started`（run-level）与 `rejection_rate = n_rejected_calls / n_attempted_calls`（call-level）；§7.2B-bis 配对四格表明确使用 run-level 二元协议失败；§7.3、§12 报告与 run manifest 字段同步更新 |
| 未变更边界 | 不重开研究设计 | RQ、H1–H6、E1–E6、样本量、统计阈值、Newcombe `z(\alpha)` 算法与测试向量、固定窗口 ITT、H4 计时源、故障模型、Fault Manifest 配置字段与 C4–C7 边界均保持不变；Fault Manifest 配置仍 BLOCKED，WP2 仍 FROZEN，本轮不批准源码实施或 QEMU 实验 |

## 附录 H — v1.3.2 勘误修订记录（保持版本号）

| 复审项 | 问题摘要 | 勘误处理 |
|---|---|---|
| P1-1 | `n_protocol_fail_events` 在 `CE_GROUP` 与 `CE_PER_INODE` 下事件粒度不一致，且将 syscall 违背与 panic/超时/读回失败等完整性事件混在同一计数中 | §3.3、§5.1、§7.2B、§7.2B-bis、§7.3、§12、§13：废弃 `n_protocol_fail_events`，拆为 `n_protocol_fail_calls`（发生协议违背的提交调用数，两种模式均以实际提交调用为单位）与 `n_integrity_failure_events`（panic、超时、断言、最终读回失败、计数缺失等独立完整性事件；同一根因的级联表现只计 1 次，日志记录 `incident_id/root_cause_id`）；`n_protocol_fail_runs`、`failure_rate` 与 §7.2B-bis 配对 McNemar/Newcombe 定义不变；两类指标分别报告，不简单相加后用于跨模式优劣判断 |
| P1-2 | §7.2B 第 1 点把 `TP_complete` 称为“主比较”，与第 3 点“确认性吞吐端点统一使用 `TP_ITT`”冲突 | §7.2B 第 1 点改为完成运行条件下的描述性/条件性能分析；第 3 点、§7.2C 注与 §3.3/§5.4/§5.5 统一：`TP_ITT` 为唯一确认性吞吐端点，`TP_complete` 仅用于完整运行样本补充描述，不参与 H3/H4/H5 确认性判定 |
| 本轮 P0 交付哈希 | 上一轮交付文本中的代码块与本地文件/`SHA256SUMS` 不一致：Fault Manifest 代码块多一个末尾换行，主方案代码块字节也未能复现声明哈希 | 以实际保存的两个 Markdown 文件字节为唯一来源重算 `SHA256SUMS`（UTF-8、LF、保留末尾换行）；交付文件与 `SHA256SUMS` 同目录呈交，不手工修改哈希；本地执行 `shasum -a 256 -c SHA256SUMS` 并保留完整输出。`01_FAULT_MANIFEST_C5_C7.md` 内容未变，按实际字节仍为 `b69c2cb25fc7171b11476bef4c48ea89a88ac301103ce8b754ad6a8a78ae052d` |
| 本轮 P1 根因归并 | §7.2B 虽已有 `incident_id/root_cause_id` 与去重原则，但未固定根因 ID 的产生、唯一关联、未知根因和人工复核记录，无法审计 `n_integrity_failure_events` | 新增 §7.2B.1：run 作用域唯一 `root_cause_id`/`incident_id`；每个 incident 必须且只能关联一个根因；仅明确因果链可合并，时间接近/表现相似不可合并；无法确认根因时标记 `ROOT_CAUSE_UNKNOWN` 且每个未归并 incident 单独建根因、不共享合并键；三张 append-only 审计表、`attribution_version`、复核记录与 `attribution_manifest_sha256` 在分析前冻结，分析阶段不得修改；同步 §3.3、§7.2B、§7.3、§12、§13 |
| 本轮 P0 独立文件哈希 | 上一轮把三个文件合并为一个回复代码块贴出，用户从代码块提取的主方案字节数与本地实际文件不符（126,773 vs 126,767；哈希 `951a6ee6a3ef245d9b66ee86af47433b344d0fc992fa052c79556dde3856e8a3` vs `d812f44296bc5ee8558de90353086a1a131345ee879856744bc67413a4ded4b0`），不能作为原始文件校验依据 | 本轮不贴合并代码块，按要求分别交付三个独立原始文件（`00_RQ1_EXPERIMENT_DESIGN_V1_3_2.md`、`01_FAULT_MANIFEST_C5_C7.md`、`SHA256SUMS`）；`SHA256SUMS` 以实际保存文件字节（UTF-8、LF、末尾换行）由脚本重新计算，不手工修改；本地执行 `shasum -a 256 -c SHA256SUMS`。`01_FAULT_MANIFEST_C5_C7.md` 内容未改，按实际字节仍为 `b69c2cb25fc7171b11476bef4c48ea89a88ac301103ce8b754ad6a8a78ae052d` |
| 本轮 P1-1 版本快照与有效关联 | 追加式表只保留旧行，未规定同一 `incident_id` 在多个 `attribution_version` 出现时统计脚本如何确定该版本的有效关联 | §7.2B.1 第 9 条：每个版本为完整不可变快照目录 `attribution_snapshots/attribution_v<NNNN>/`；快照 `incident_log.csv`/`root_cause_log.csv` 按版本全量 carry-forward 且版本内唯一；`attribution_review_log.csv` 为截至该版本的复核历史；主分析仅读取 run manifest 冻结的单一版本快照，禁止“取最新行”或跨版本混合；旧版本保留原关联并可独立重建根因计数 |
| 本轮 P1-2 manifest 结构与哈希 | `attribution_manifest_sha256` 只有字段名，未规定 manifest 是独立文件还是组合清单、CSV 格式、规范序列化与验证步骤 | §7.2B.1 第 10 条：固定 `attribution_manifest.json` 顶层字段与三表 `file/byte_size/sha256/data_rows/encoding/line_endings/trailing_newline/field_order/csv_quoting` 字段；固定 CSV 与 JSON 规范格式；规定 `attribution_manifest_sha256 = SHA-256(manifest 实际全部字节，含末尾 LF)` 并外部记录，给出五步验证流程；同步 §7.3、§12、§13 |
| 本轮 P1-B 补充 CSV 复合字段序列化 | `linked_incident_ids`、`affected_ids`、`raw_evidence_refs`、`old_value`、`new_value` 等复合字段虽已要求 CSV/JSON 格式，但未固定数组排序去重、空数组/空值、文本转义与标量格式，可能出现语义相同但字节不同的 CSV | §7.2B.1 第 10 条新增 CSV 复合字段确定性序列化：集合型字段统一规范 JSON 字符串数组（Unicode 码点升序、去重、空集 `[]`、禁止空字段/`null` 代替）；`old_value`/`new_value` 为规范 JSON 值（字符串/数组/对象，对象键排序，仅无值用 `null`）；文本字段 Unicode NFC、无裸 CR/LF/TAB 并固定转义；整数与时间戳格式固定；验证步骤同步检查；同步 §12、§13 |
| 本轮 P0 独立文件交付 | 上一轮仍以合并回复文本交付，用户从代码块提取的主方案为 137,880/137,881 字节、SHA-256 `92428a0730e2267a13ced61163c717136783a7ed1fcc3378d6eca64ba884eaf7`，与本地实际文件不符 | 本轮不再以合并代码块交付；以三个独立原始文件（`00_RQ1_EXPERIMENT_DESIGN_V1_3_2.md`、`01_FAULT_MANIFEST_C5_C7.md`、`SHA256SUMS`）附件方式提交；`SHA256SUMS` 按实际保存文件字节由脚本重新计算并本地校验；Fault Manifest 内容与 SHA-256 保持不变 |
| 本轮 P1 按 run 重建根因计数 | §7.2B.1 第 9 条的重建公式未限定 `run_id`，直接对整张快照做 distinct 会得到 study 总数而非当前 run 计数 | §7.2B.1 第 9 条：逐 run 公式改为先按 `run_id` 过滤再 distinct：`n_integrity_failure_events(r) = count(distinct incident_log.root_cause_id) where incident_log.run_id = r`；`n_root_cause_unknown(r) = count(distinct root_cause_id) where root_cause_log.run_id = r and root_cause_status = ROOT_CAUSE_UNKNOWN`；要求 `root_cause_log.run_id` 与关联 incident 的 `run_id` 一致且每个根因只属于一个 run；验证步骤、§7.3、§12、§13 同步 |
| 本轮 P0 主方案交付哈希 | 用户从上一轮代码块提取主方案为 142,429 字节、SHA-256 `11181ca0a65c4a6fce0abfcea2b0ffaaa20a8ff8a67e80e2017642cf330298d6`，与本地文件 142,421 字节、`025ba5b9...` 不一致 | 重新按本地实际文件字节计算 `SHA256SUMS`；以三个独立原始文件附件交付，不在回复正文中粘贴合并代码块；`01_FAULT_MANIFEST_C5_C7.md` 内容与 SHA-256 保持不变 |
| 交付边界 | 保持版本号，不生成 v1.3.3；Fault Manifest 配置状态与 WP2 边界不变 | 版本仍为 v1.3.2；主方案更新后按实际文件字节重新计算 SHA-256 并写入 `SHA256SUMS`；`01_FAULT_MANIFEST_C5_C7.md` 内容与 SHA-256 保持不变（`b69c2cb25fc7171b11476bef4c48ea89a88ac301103ce8b754ad6a8a78ae052d`）；Fault Manifest 配置仍 BLOCKED，WP2 仍 FROZEN，本轮不批准源码实施或 QEMU 实验 |
