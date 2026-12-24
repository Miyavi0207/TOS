# 01 — C4/C5/C6/C7 故障配置清单（Fault Manifest v1.3.2，设计通过；配置 BLOCKED）

- 日期：2026-12-23
- 归属：`00_RQ1_EXPERIMENT_DESIGN_V1_3_2.md`（v1.3.2）§5.3.2、§6、§12 的配套附件；v1.3.2 仅随主方案做文件名与版本引用同步，并明确以 UTF-8、LF、文件末尾保留换行的形式交付；配置清单本体、设计结构、config_id、字段、哈希与冻结规则与 v1.3.1 相同（v1.2 Fault Manifest 设计审查 **PASS**），配置参数仍为待 WP5 导出冻结的 TBD。
- **当前状态：BLOCKED · 待配置冻结**。文件结构、`config_id` 设计、字段清单与哈希规则已完成审查（设计通过）；具体镜像参数、DBFS 布局、扇区偏移、目标 meta 页、写入顺序与 `config_sha256` 仍须在未来 WP5/测试构建阶段导出并冻结。**设计通过不等于配置已冻结或可执行**；冻结前不得运行 C4–C7 注入，不得用 W09 旧配置/旧哈希直接替代生产路径重测。
- 性质：**配置清单与冻结规则**，不修改源码/测试/oracle，不运行 QEMU，不产生新数据，不批准 WP2。
- 故障模型：QEMU durable-shadow（影子盘仅在设备 flush 完成后吸收写入；崩溃=在该点丢弃未 flush 的影子写入并重启）。该模型不是物理掉电；不得外推任意撕裂/控制器缓存。
- 历史来源：W09 报告（测试探针路径，8 配置，每配置 1 次；W09 对 256 B 场景自述“无法证明关键元数据被撕裂”）。W09 仅作配置形状与方向性先验，**不作为生产路径 PASS**；生产路径的 C4/C5/C6/C7 必须按本附件冻结后重测。

---

## 1. 已固定的配置 ID、模型语义与预期 oracle（配置参数待填）

下表固定 `config_id`、故障点、模型操作语义、预期恢复及证据角色。实际镜像参数、扇区偏移、目标 meta 页/布局、写入顺序与 `config_sha256` 在第 2 节清单中逐项填写；**任何字段仍为 `TBD`、`oracle_status` 未达 `frozen` 的配置不得运行**。

| config_id | 对应 C 点 | 模型操作（durable-shadow） | 预期选根/恢复 | 预期 ticket/status | 用途 / 证据边界 |
|---|---|---|---|---|---|
| `C4-DATA-KEEP-1SEC` | C4（W4/W5a 数据页写出后、PRE 完成、meta 前） | data barrier 处只保留 1 个扇区（其余待落扇区丢弃） | 全 OLD | status=0/absent | 历史配置形状；纳入与 C5–C7 相同的字段/哈希冻结纪律；采用 durable-shadow 配置还是 hook 由 WP5 冻结时确定 |
| `C4-DATA-KEEP-4SEC` | C4 | data barrier 处只保留 4 个扇区（其余待落扇区丢弃） | 全 OLD | status=0/absent | 同上；不得与 C4 hook 路径写成两套配置管理纪律 |
| `C5-TEAR-16` | C5（W5b meta 撕裂/半写） | 首个待落 meta 扇区只保留前 16 B，其余扇区丢弃 | 全 OLD | status=0/absent | 来自 W09 配置形状；新页校验/关键字段须由布局证明验证被撕裂 |
| `C5-TEAR-64` | C5 | 首个待落 meta 扇区只保留前 64 B，其余扇区丢弃 | 全 OLD | status=0/absent | 同上 |
| `C5-TEAR-96` | C5 | 首个待落 meta 扇区只保留前 96 B，其余扇区丢弃 | 全 OLD | status=0/absent | 同上 |
| `C5-TEAR-256` | C5 | 首个待落 meta 扇区只保留前 256 B，其余扇区丢弃 | 全 NEW（历史复现） | status=1/present | **仅历史配置复现（historical reproduction only）**；W09 自述无法证明关键元数据被撕裂；**不得作为已验证的 meta 撕裂覆盖**，不得单独支撑 C5 覆盖结论 |
| `C6-META-KEEP-1SEC` | C6（W6-new meta 已持久、COMMIT 屏障未完成） | meta 屏障处只保留 1 个扇区（其余待落扇区丢弃） | 全 NEW（待布局验证） | status=1/present | **提案预期**：NEW 不能仅凭“保留 1 扇区”推断；必须由第 2 节 `meta_layout_verification` 验证实际 meta 页布局、目标页、首待落扇区与写入顺序后才能冻结 |
| `C6-META-DROP-NEW` | C6（配置选 OLD 边） | 丢弃/不持久化新 meta 页，保留旧根 | 全 OLD | status=0/absent | 仅在测试构建能确定性配置该行为时启用；否则该配置标 NOT RUN，不得用 C7 结果替代 C6 |
| `C7-META-PRE-FLUSH-STOP` | C7（W6-old meta 未持久） | 在 meta flush 前停止/丢弃未 flush 写入 | 全 OLD | status=0/absent | 来自 W09“元数据 flush 前停止 → OLD”；生产路径按本附件重测 |

> 说明：C5/C6/C7 的 n≥10（撕裂/模型随机配置），另每个 C 用例基础 n≥3；C4–C7 的实际运行次数与样本量按 v1.3.2 §5.3.2。C4 的 `C4-DATA-KEEP-1SEC`/`C4-DATA-KEEP-4SEC` 与 C5–C7 使用同一套配置清单、字段、布局证明、哈希与冻结流程，不设例外。

---

## 2. 运行前必须填全并冻结的配置字段

每个 `config_id` 对应一条机器可读记录（建议 JSON），必须包含以下字段；未填全不得执行：

| 字段 | 含义 / 要求 |
|---|---|
| `config_id` | 本附件第 1 节的固定 ID |
| `schema_version` | 配置 schema 版本（v1.3） |
| `fault_point` | C4 / C5 / C6 / C7（及对应 W 点） |
| `qemu_version` | 与运行 manifest 一致的 QEMU 版本（锁定单一版本） |
| `image_template_sha256` | 初始 DBFS 镜像模板 SHA-256 |
| `image_size_bytes` | 镜像大小 |
| `dbfs_geometry` | 块大小、meta 页/page0/page1 物理偏移与大小、结构页/root 页位置（按实际实现填写） |
| `target_meta_page` | 本次待写目标 meta 页（page0 或 page1）、新/旧页身份及判定方式 |
| `first_pending_sector_offset` | 首个待落扇区偏移（字节/扇区号）及扇区长度 512 B |
| `tear_bytes` / `keep_sectors` | 前缀保留字节数或保留扇区数；两类互斥，按 config_id 填对应项 |
| `write_sequence` | 触发该配置的写顺序/屏障点编号（如数据→PRE→meta→COMMIT 中的具体位置）及实际命令/屏障序列 |
| `meta_layout_verification` | **新增必填**：由 WP5 从实际代码/镜像布局导出的证据，至少证明 meta 页大小与 page0/page1 物理偏移、本次待写目标页、新/旧根判别、校验和/关键字段位置、首待落扇区偏移、写入与屏障顺序；附导出脚本版本/证据文件 SHA-256。`C6-META-KEEP-1SEC` 的 NEW 预期必须由此验证，不得由“保留 1 扇区”直接推断 |
| `coverage_role` | `targeted_tear` / `historical_reproduction` / `barrier_keep` / `barrier_drop` / `stop_before_flush` 等枚举；`C5-TEAR-256` 固定为 `historical_reproduction` |
| `shadow_operation` | `keep_prefix_only` / `keep_sectors_only` / `drop_pending` / `stop_before_flush` 等枚举 |
| `expected_root_relation` | 预期选中 `base_tx`（OLD）或 `base_tx+1`（NEW） |
| `expected_oracle` | 全 OLD / 全 NEW / 按配置成对列出；必须与第 1 节一致；`C6-META-KEEP-1SEC` 在布局验证完成前只能为 provisional 提案 |
| `expected_status` | 0/absent 或 1/present |
| `oracle_status` | `provisional` 或 `frozen`；仅 `frozen` 才可能进入运行清单；存在 `TBD` 字段时不得置为 `frozen` |
| `config_sha256` | 对**规范化 JSON**（字段按键排序、UTF-8、无额外空白；或明确记录的 canonical 规则；须包含上述全部字段与布局证明引用）计算的 SHA-256；写入每次 run manifest |

**冻结流程（要求在 WP5/测试构建阶段执行；本轮不执行）**：
1. 由 WP5 测试构建从实际代码/镜像布局导出每个 `config_id` 的上述字段，并完成 `meta_layout_verification` 证据（尤其 C6 的实际目标页、首待落扇区与写入顺序）；
2. 对 C5 覆盖清单，确认至少一个 `targeted_tear` 配置的布局证明显示新 meta 的校验/关键字段实际被撕裂；仅 `C5-TEAR-256` 不足以构成覆盖（见 §3.1）；
3. 生成 `config_manifest_v1_3.json`，为每个配置计算 `config_sha256`，并仅在全部字段填全且布局证据通过后把 `oracle_status` 置为 `frozen`；
4. 对整个 manifest 文件计算文件级 SHA-256，写入 v1.3.2 修订记录/运行 manifest；
5. 冻结后任何字段改动必须作为新 `config_id`（如 `C5-TEAR-64-r2`）追加，不覆盖旧配置，并在 run manifest 记录新旧哈希；
6. 每个 run manifest 必须记录 `config_id`、`config_sha256`、`config_oracle_status=frozen` 与配置冻结标记；哈希不匹配、配置缺失、仍为 provisional/TBD 或布局证据缺失 → 该 run 无效，不得运行。

---

## 3. 措辞边界与状态区分（回应 v1.1 复审的 Fault Manifest 审查）

- **3.1 `C5-TEAR-256`**：仅作历史配置复现。W09 自述该 256 B 场景不能证明关键元数据被撕裂，因此其“全 NEW”只能作为 W09 历史观察的复现预期，**不是已验证的 meta 撕裂覆盖证据**。C5 生产路径的覆盖结论必须依赖冻结清单中至少一个 `targeted_tear` 配置（由实际布局证明新 meta 校验/关键字段确实被撕裂）；若没有这样的配置，C5 覆盖声明为不完整/BLOCKED，不能仅凭 `C5-TEAR-256` 宣称 C5 已覆盖。
- **3.2 `C6-META-KEEP-1SEC`**：W09 的“保留 1 扇区 → NEW”只是历史观察，**不能仅凭“保留一个扇区”推断生产路径预期 NEW**。冻结前必须由 WP5 导出并验证实际 meta 页布局、目标 meta 页（page0/page1 与新/旧身份）、首个待落扇区偏移、写入与屏障顺序；若验证结果与“保留 1 扇区即新 meta 持久”不符，则不得沿用旧 ID/旧预期，应创建新 `config_id` 或标 NOT RUN，并在 manifest 记录原因。
- **3.3 C4 配置统一管理**：`C4-DATA-KEEP-1SEC` / `C4-DATA-KEEP-4SEC` 与 C5–C7 使用同一 `config_id`、字段清单、布局证明、`config_sha256`、冻结流程与运行 manifest 记录纪律。C4 若采用 durable-shadow 配置而非 hook 路径，不得另设一套不兼容的配置管理；若采用 hook，也须在运行 manifest 中记录对应的 hook 名称、触发点与代码/构建哈希，保持可追溯。
- **3.4 状态区分（不得混用）**：
  - **设计通过** = 本附件的结构、config_id、字段清单、哈希规则与措辞边界经复审认可；
  - **配置冻结** = WP5 导出实际参数并填全字段、`meta_layout_verification` 通过、`oracle_status=frozen`、`config_sha256` 写入运行 manifest 与修订记录；
  - **可运行** = 在配置冻结之后，且另有 WP2/运行批准；三者不得互相替代。当前 C4–C7 为 **设计通过、配置未冻结、BLOCKED**。

---

## 4. 与运行/判卷的衔接

- 每次 C4/C5/C6/C7 注入前，按 v1.3.2 §5.3.2 流程：记录注入前镜像快照哈希、注入后（mount 前）镜像快照哈希、崩溃点日志、重启后选根 `tx_id`、读回哈希与 2011 结果。
- C5 任一配置出现 MIXED → E3 FAIL；C6 预期选边与配置不符 → FAIL；C7 出现 NEW → FAIL；C4 若采用配置路径，出现与 OLD oracle 不符的 NEW/MIXED → FAIL。
- C17 的“镜像字节不变”比较基准是“注入损坏完成、mount 开始之前”的快照，不适用于 C4–C7（后四者是允许/预期选边的持久化状态变化）。
- 本附件所有配置参数在当前时点为**待冻结草案**；在 WP5 测试构建导出、布局验证并冻结前，C4–C7 标注 **BLOCKED**，不得用 W09 旧配置/旧哈希直接替代生产路径重测。
