# CODEX 实现 Agent：Alien / DBFS2 跨 inode 组提交（自包含交接版）

> 这份文档是给接手人和 Codex 的实现任务书。对方只需要原始 `Alien-main` 代码和本交接包，不需要依赖原项目的 `research/` 目录。
>
> 配套文件（与本文件同目录）：
> - `00_RQ1_EXPERIMENT_DESIGN_V1_3_2.md`：完整实验设计方案 v1.3.2，规定论文实验、统计口径、故障矩阵和主张边界；
> - `01_FAULT_MANIFEST_C5_C7.md`：C4–C7 故障配置清单（设计结构通过、配置 BLOCKED）。
>
> 本文件负责“实现什么、怎么实现、如何验收”；完整方案负责“为什么做、如何做实验、如何写论文”。两者冲突时，先停下来列出冲突，不要自行改方案。
>
> **最终用途：支撑一篇 CCF-C 论文（计算机系统/存储方向）的机制实现与可复现实验基座。** 不是只做工程 demo；实现必须能产出可追溯的正确性、成本与消融证据，同时保持论文主张克制。
>
> 建议把本文件放在 `Alien-main` 仓库根目录，然后把第 11 节的启动提示词交给 Codex。Codex 可以自己审计、改代码、编译并跑验证；不要只让它给建议。

---

## 0. 一句话目标

**最终成果用于撰写一篇 CCF-C 论文**：把原始 Alien/DBFS2 代码实现到可运行、可验证的 **跨 inode 组提交**版本，最终达到：

- 提供生产系统调用 **2010（组提交）、2011（ticket 查询）、2012（reservation）、2013（cancel）**；
- 所有可写 JammDB 事务受全局 **`WRITE_GATE`** 保护，不能有旁路；
- 组提交支持 **成员预留（reservation）/早冻结（early freeze）**、**冻结点 F**、**压力写回过滤**和 frozen 元数据写拦截；
- 在压力、并发和崩溃恢复场景中，成员文件数据 epoch 只能恢复为全 OLD 或全 NEW，**0 个 MIXED、0 个错判 Ok、0 个 panic**；
- 仓库可编译、可启动 QEMU、可运行自测和新增验收用例；
- 交付源码、diff、测试日志和中文实现报告。

这是实现任务，不是研究设计改写任务。不要修改统计方法、阈值或论文主张。

### 0.1 论文目标对实现的要求（CCF-C）

论文的核心机制是**组意图/早冻结 + 压力写回过滤 + 跨 inode epoch 单事务发布**，不是“把普通组提交包装成完整事务系统”。实现必须为论文提供以下可验证支撑：

1. **机制完整性**：2010–2013、`WRITE_GATE`、reservation、冻结/压力过滤、D15 元数据拦截全部真实落地，而不是只有接口或注释；
2. **正确性证据**：压力/并发/崩溃场景可产出 `0 MIXED / 0 错判 Ok / 0 panic` 的原始日志与判定结果；
3. **成本与性能证据**：保留计数器和可测点，至少能统计主路径写事务数、FLUSH 数、设备写入字节、提交阶段耗时、锁等待/吞吐及普通 fsync 影响；
4. **消融支持**：保留 `CE_OFF`、`CE_PER_INODE`、`CE_GROUP(k)` 以及 reservation/freeze/写闸诊断开关，用于论文消融；生产默认行为不得随意改变；
5. **可复现交付**：原始串口日志、配置、构建命令、源码状态和测试脚本齐全，论文表格/图可追溯到实际输出；
6. **主张克制**：不写成通用 ACID、完整事务文件系统、任意并发正确性、物理掉电安全或跨架构保证；结论必须受实验证据约束。

实现阶段可以先完成工程验证；正式论文数据采集必须按冻结的实验方案单独执行，不能把工程调试日志冒充正式结果。

---

## 1. 先检查你拿到的代码基线

进入 `Alien-main/` 后先执行只读检查：

```bash
cd Alien-main

# 1) 是否已有 2010/2011/2012/2013 生产入口
grep -RIn "syscall_func(2010)\|syscall_func(2011)\|syscall_func(2012)\|syscall_func(2013)" kernel/src

# 2) 是否已有 CE、ticket、ce_meta、reservation、写闸相关实现
grep -RIn "ce_group\|ce_meta\|next_ticket\|fs_uuid\|ReserveSlot\|reservation" \
  kernel/src _dbfs2_alien 2>/dev/null | head -200

# 3) 全量写事务调用点（不是只看注释）
grep -RIn "\.tx(true)" \
  _dbfs2_alien/dbfs2/src kernel/src _dbfs2_alien/adapter 2>/dev/null

# 4) 当前锁实现
grep -RIn "COMMIT_LOCK\|SLICES\|WRITE_GATE\|HANDLES" \
  _dbfs2_alien/dbfs2/src kernel/src 2>/dev/null | head -200
```

按结果选择路径：

| 当前代码状态 | 你要做的事 |
|---|---|
| 已有 2010/2011 + ticket v2/ce_meta，且 CE 组提交可用 | 保留现有行为，只做核对；从 §3.2 开始实现 WP2 |
| 已有 CE 引擎但没有 2010/2011 生产入口 | 先按 §3.1 补齐生产入口，再做 §3.2–§3.4 |
| 完全没有 CE/组提交 | 先按 §3.1 建立最小 2010/2011 与 ticket/ce_meta 基线，再做 §3.2–§3.4 |
| 已有部分实现但不完整 | 先列缺口表，保留可工作的部分；不要整文件重写 |

**不要假设旧清单是准确的**：任何 `tx(true)` 数量都必须重新检索、逐项登记。旧基线可能写“30 个非 CE 调用点”，但这不是永久常量，也不能硬编码为验收条件。

---

## 2. 项目背景与边界

- 项目：Alien OS + DBFS2（JammDB 作为 KV 后端的文件系统）。
- 关键目录：
  - `_dbfs2_alien/dbfs2/src/ce.rs`：CE epoch、组提交、ticket、冻结状态的核心实现；
  - `_dbfs2_alien/dbfs2/src/{inode,attr,extend,lib,fs_type,file,link}.rs`：通常含大量 `db.tx(true)` 事务调用点；
  - `_dbfs2_alien/adapter/src/`：内核到 DBFS2 的适配；
  - `kernel/src/fs/`：系统调用入口与内核 VFS；
  - `kernel/src/fs/fsync_test.rs`：既有测试/selector 入口，未经批准不要改 oracle 预期。
- 只处理 DBFS2 常规文件（`VfsNodeType::File`）；目录、符号链接、设备不属于组成员。
- 不是通用 ACID 文件系统，不是用户级 `BEGIN/COMMIT/ABORT` 事务 API，不提供读隔离/快照读/任意并发正确性，不提供目录命名空间原子性，不声称物理掉电安全。
- 组提交的原语是：**冻结调用时仍开放的 inode epoch，并通过一个 JammDB 写事务发布数据、大小/截断与空间账目**。ticket 是回执/查询身份，不是 OLD/NEW 判定的必要条件。
- 不要修改 `fsync`/`fdatasync`/`syncfs` 的既有可见 ABI；CE 关闭时行为与旧实现一致。

---

## 3. 必须实现的规格

### 3.1 前置基线：syscall 2010 / 2011 与 ticket 身份

如果当前代码没有这组入口，必须先实现；如果已有，逐项核对并保持兼容。

**2010 — `sys_dbfs_group_commit(fds: *const u32, nfds: usize, flags: usize) -> ticket`**

- `flags` 必须为 0，否则 `-EINVAL`；
- `nfds` 必须为 `1..=64`；`nfds == 0` → `-EINVAL`，`>64` → `-E2BIG`；
- 对用户指针做**非 panic 范围检查**，坏地址返回 `-EFAULT`；不要用会 `expect()`/panic 的路径处理坏地址；
- 解析 fd：非法 fd → `-EBADF`；非 DBFS inode → `-EINVAL`；非普通文件 → `-EINVAL`；不同挂载 → `-EXDEV`；
- 重复 fd 去重，组大小按去重后的集合计算；
- 所有校验必须在修改状态之前完成，失败时零状态修改；
- CE 未开启时返回 `-EOPNOTSUPP`；
- 成功返回 ticket：`1..=i64::MAX`，不能是 0，也不能溢出/回绕。

**2011 — `sys_dbfs_group_status(ticket: usize, fds: *const u32, nfds: usize) -> 0/1`**

- 返回 `1` 表示当前访问根中存在该 ticket 的有效记录；不存在返回 `0`；
- ticket 非法 → `-EINVAL`；
- CE 未开启 → `-EOPNOTSUPP`；
- `nfds > 0` 时按传入 fds 校验成员集合；
- 记录损坏/未知版本/长度非法 → `-EIO`；身份或成员不匹配按既定 ABI 返回 `-EINVAL`；
- 用户指针处理必须非 panic，错误不能造成状态修改。

**ticket 身份与持久记录**

- 每次生成 ticket 必须在同一个提交事务内递增持久计数器并写入提交记录，避免与历史记录冲突；
- 使用 `ce_meta` 保存本实例身份与计数器：
  - `fs_uuid`：16 字节，非全 0；首次需要时生成；
  - `next_ticket`：8 字节大端，单调递增；
- 提交记录保存在 `ce_group_commits_v1`（或仓库既有等价 bucket），至少包含记录版本、`fs_uuid`、成员 `(ino, seq)` 列表；
- ticket 值必须编码实例随机 tag 与计数器，防止不同 boot/重新格式化后的旧 ticket 误命中；若按现有代码实现，保持其 `ticket` 分配算法，不要改成裸递增值；
- `ce_group_commits_v1` 中记录不存在 → `2011` 返回 `0`；记录已存在但 `ce_meta`/`fs_uuid` 缺失或长度非法、记录结构损坏/未知版本/长度非法 → `-EIO`；`fs_uuid` 不匹配 → `-EINVAL`；不能把损坏记录当成“未提交”；
- 不要在 mount 阶段写设备；首次写元数据在真实提交事务内完成；
- 记录 v1（旧测试 API）可以保留兼容读取，但 syscall 2011 至少正确识别 v2 记录。

### 3.2 全局写闸 `WRITE_GATE`

**目标**：在 CE 生产模式下，任何可写 JammDB 事务都必须与组提交/未知裁决串行化，不能让非 CE 写事务在冻结点 F 之后、提交/裁决期间插入。

必须满足：

1. 在任何 `db.tx(true)` 之前取得 `WRITE_GATE`，并持有到事务 `commit()` 或 `drop` 完成；不得提前释放；
2. CE 的 `commit_epochs_ex` 路径全程持 `WRITE_GATE`；`COMMIT_LOCK` 可以与它合并为同一临界区，但获取顺序必须唯一；
3. 所有非 CE 写事务——元数据写、`dbfs_write_direct`/bypass、恢复相关写——同样受闸；**0 个 `tx(true)` 旁路**；
4. 读事务 `db.tx(false)` 不取闸；`clone_db` 等读路径不加锁；
5. 不能在持闸期间调用 `schedule()`/睡眠等待/设备长阻塞；需要等待时在取闸前完成；
6. `reopen_db_locked` 只能在已持闸时调用；不要在闸内调用会再次取闸的函数（自旋锁/非重入锁会自锁）；
7. 正式锁序固定为：

```text
WRITE_GATE → { DB.file mutex（JammDB 写事务内部）, SLICES, HANDLES, device 锁 }
```

`SLICES`、`HANDLES` 是叶锁：持有它们时不能取 `WRITE_GATE`、不能做 DB 读写、不能做设备 I/O、不能调度。

8. 实现方式二选一：
   - 给 `SafeDb` 增加安全的 `tx` 包装（如 `GateTx`，提交后释放 guard），或
   - 在每个写事务调用点显式取 guard；
   两种方式都必须保留完整审计清单；
9. 增加自动化审计/测试：检索所有 `tx(true)` 调用点；运行期检查 CE/hook 持闸；确认没有 `tx(true)` 绕过。验收以**重新检索的当次全部调用点**为准，而不是固定数字。

### 3.3 Reservation：syscall 2012 / 2013 与生命周期

**2012 — `sys_dbfs_group_reserve(fds: *const u32, nfds: usize, flags: usize) -> handle`**

- 参数/fd 校验与 2010 相同（`flags==0`、`1..=64`、去重、DBFS 常规文件、同挂载、非 panic 用户内存）；
- 成员已 `frozen` 或 `unresolved` → 整组 `-EBUSY`，不做部分预留；
- 不要求成员当前一定有 open epoch：允许先预留、后写；
- 成功分配 `handle`：`1..=i64::MAX`，boot 内单调不复用；溢出返回 `-EIO`；
- CE 未开启 → `-EOPNOTSUPP`；
- 预留是**调度保护**，不是事务锁；不阻止其他线程显式 `fsync`/组提交，也不提供隔离。

**2013 — `sys_dbfs_group_cancel(handle: usize) -> 0`**

- 未知/已释放 handle → `-EINVAL`；
- 非 owner 进程调用 → `-EINVAL`；
- owner 调用后释放该 handle 对应的全部 `reserved` 计数并删除槽位；
- 第二次取消同一 handle 必须返回 `-EINVAL`，不能静默成功；
- CE 未开启 → `-EOPNOTSUPP`。

**reservation 状态模型**

```text
ReserveSlot {
  handle: u64,          // >0，boot 内不复用
  owner_pid: usize,     // 创建进程
  inos: BTreeSet<u64>,  // 去重后的成员 inode
  created_ticks: u64,
}
HANDLES: 全局表
InodeState.reserved: u32  // 每个 inode 的预留计数，可重叠
```

生命周期必须满足：

| 事件 | 行为 |
|---|---|
| reserve 成功 | 成员 `reserved += 1`；`flush_oldest` 不选 reserved 成员 |
| fd 在 reserve 返回后关闭 | 不影响 reservation（不绑定 fd/File） |
| 进程退出/kill | 按 `owner_pid` 释放其全部 handle，幂等；可在 task exit 挂回调；若挂点改动太大，可做每次 reserve/cancel 的 owner 存活扫描，但必须写清实现选择 |
| 超时 | 不自动释放；`created_ticks` 仅诊断 |
| umount | 先排空/同步；仍有 HANDLES 或 dirty/frozen/unresolved → `-EBUSY`，挂载点保留；干净后清空表 |
| remount/重启 | 内存表清空；旧 handle 全部 `-EINVAL` |
| 组提交成功/失败/EIO | 不自动释放 reservation；调用方显式 cancel |
| 多组重叠 | 允许，计数累加；归零后恢复可被压力选中 |
| 预留期间显式 fsync/另一组提交 | 允许；可能导致该组 admission 得到 `-EAGAIN`，不能 panic 或部分提交 |
| 预算 8 MiB 耗尽且无可驱逐者 | 对 reserved 成员的新写在修改缓冲前返回 `-ENOSPC`；不驱逐 reserved、不回滚已成功写入；commit/cancel 后可重试 |

身份使用 `(fs_uuid, ino)`；同一挂载实例内 inode 编号不得复用；如果当前代码不能保证不复用，reservation 槽位/解析增加 generation 校验。

### 3.4 冻结协议、早冻结（reservation）与压力过滤

- **admission 原子性**：在单次 `SLICES` 临界区中校验整组；每个成员必须有 `open` epoch，且不能处于 frozen/committing/unresolved；否则整组拒绝（缺 open → `-EAGAIN`；frozen/committing → `-EBUSY`），不能只冻结一部分成员；
- **冻结点 F**：在 `SLICES` 临界区中把全部成员的 `open` epoch 迁入 `committing`，保证 F 之后的压力不再选中这些 epoch；冻结后的新写可以创建后继 open epoch，并按既有语义继承 deleted/truncated/mask；
- **压力过滤**：`flush_oldest` 的候选必须排除 `frozen`、`unresolved`、`committing`、`reserved`，从剩余成员中选最小 seq；不能选中组内成员；
- **冻结后的拒绝**：
  - `ce_write` 对 frozen/unresolved 成员拒绝；
  - `ce_fsync` 对 frozen/unresolved 返回错误；成员处于 committing 时生产路径进行**有界等待**而不是立即返回 `FsyncBusy`；
  - `ce_syncfs` 保持逐 inode，累计错误，遇到 frozen/unresolved 返回错误；
  - `dbfs_group_commit` 含 frozen/unresolved 成员时拒绝，不做部分提交；
  - 压力永不提交 frozen/unresolved/committing 成员；
- **D15 元数据写拦截**：在 DBFS2 内统一提供 `deny_if_frozen(ino)` 类型检查（查 `SLICES` 的 frozen/unresolved），覆盖至少：
  - truncate、rmdir、rename、fallocate、link、create（目标 inode 存在时）、unlink（目标）、
  - setxattr、removexattr、chmod、chown、utimens、
  - copy_file_range（目标）、`dbfs_write_direct` 入口；
  - 检查时只短暂取叶锁，不能在其他 `SLICES` 临界区内调用，不能造成锁反转；
- **旧行为兼容**：原有逐 inode `fsync`/`syncfs` 回归不得退化；CE 关闭时保持原设备屏障路径；
- **不要求本次实现 WP4/WP5**：UNKNOWN 五终态自动裁决、跨重启 v2 全链、`ce_meta` 故障注入等属于后续阶段。但本阶段的状态字段、frozen/unresolved 拒绝、错误返回不要破坏既有接口。如果代码已有相关函数，保留签名与兼容行为。

---

## 4. 明确不要做的事

- 不要修改统计方法、样本量、实验阈值或论文主张；
- 不要删除/改写已有测试 oracle 来让测试通过；
- 不要把“30 个”或“34 个”写成硬编码验收常量；
- 不要改造为通用 ACID 文件系统或新增用户级事务 API；
- 不要破坏 `fsync`/`fdatasync`/`syncfs` 既有语义；
- 不要声称已实现完整跨 inode 原子事务、目录原子性或物理掉电安全；
- 不要在 `WRITE_GATE` 内调用会阻塞/调度/再次取闸的函数；
- 不要在 `SLICES` 内做 DB 读写、设备 I/O 或取 `WRITE_GATE`。

---

## 5. 实现顺序（按此执行，避免返工）

1. **只读审计**：运行 §1 命令，建立当前 `tx(true)` 清单、锁清单、CE/state 现状和缺失项表；
2. **最小基线**：如果缺 2010/2011/ticket v2，先补齐并编译；已有则核对错误语义和测试；
3. **写闸**：实现 `WRITE_GATE` + `GateTx`/显式 guard，逐项接入重新审计得到的全部写事务调用点，补审计测试；
4. **reservation**：实现 2012/2013、`HANDLES`、`reserved` 计数、进程退出回收、umount/remount 清表和 ENOSPC 路径；
5. **冻结/压力**：原子 admission、冻结点 F、`flush_oldest` 过滤、frozen/unresolved 拒绝、D15 元数据守卫；
6. **测试**：先跑编译和已有回归，再跑新增矩阵；记录失败原因，不要掩盖；
7. **交付报告**：写清改动、未覆盖项、测试日志和能力边界。

每个阶段完成后先编译，不要把大量未验证改动堆到最后。

---

## 6. 验收标准（Definition of Done）

实现完成必须同时满足：

### 6.1 编译与基本运行

- [ ] 在原始代码基础上可编译通过（建议 `qemu,talloc,fat,dbfs_persist` 配置）；
- [ ] 可启动 QEMU 并进入 shell；DBFS 可挂载；
- [ ] 开启 `dbfs_selftest` 时自检通过（如仓库提供该 feature）；
- [ ] 原有逐 inode fsync、syncfs、基础文件读写回归不退化。

### 6.2 系统调用与错误语义

- [ ] 2010 成功返回 ticket；2011 对同一成员集合返回 1；不存在 ticket 返回 0；
- [ ] 非法 flags/nfds/坏指针/目录 fd/跨挂载/错误 fd 返回约定 errno，且**零状态修改**；
- [ ] CE 关闭时 2010–2013 全部返回 `-EOPNOTSUPP`；
- [ ] 2012 返回 handle；2013 取消后第二次取消返回 `-EINVAL`；跨进程取消返回 `-EINVAL`；
- [ ] 进程退出后 reservation 自动释放；fd 关闭不会释放 reservation；
- [ ] 重叠 reservation 计数正确，全部取消后压力可重新选中成员。

### 6.3 写闸与冻结

- [ ] 重新检索到的全部 `tx(true)` 调用点均有 `WRITE_GATE` 保护，无旁路；
- [ ] 编译期/运行期审计证明 hook/CE 路径全程持闸，且无重复取闸自锁；
- [ ] 压力场景下，reserved 成员不会被 `flush_oldest` 提前提交；
- [ ] 一次组提交的成员在压力下只出现全 OLD 或全 NEW，**0 MIXED、0 错判 Ok、0 panic**；
- [ ] frozen/unresolved 成员的写、fsync、组提交均被拒绝；
- [ ] D15 列出的元数据入口对 frozen/unresolved 成员拒绝；
- [ ] 8 MiB 预算耗尽时，reserved 成员的新写返回 `-ENOSPC`，已成功写入仍可读回；commit/cancel 后可继续写。

### 6.4 交付结果与论文支撑

- [ ] 源码已修改并编译通过；
- [ ] 提供 `git diff` 或补丁文件；
- [ ] 提供 `tx_gate_audit.tsv`（或等价表）：每个写事务位置、是否受闸、如何验证；
- [ ] 提供测试日志：编译、启动、自检、reservation 生命周期、冻结/压力、错误路径；
- [ ] 提供论文可复用证据：原始串口日志、命令与配置、关键计数器/指标输出，且标注“工程验证”还是“冻结方案下的正式实验”；
- [ ] 提供中文实现报告：改动文件、设计选择、未完成/未验证项、限制声明和 CCF-C 论文可用贡献点。

---

## 7. 如何构建与运行（给接手人）

推荐环境：**Linux 或 WSL2（Ubuntu 22.04+）**。这是历史构建路径最稳的环境；macOS 上可能缺少 Makefile 假定的工具链路径。

需要：

- QEMU `qemu-system-riscv64`，版本 ≥ 7.0；
- Rust nightly，按仓库 `rust-toolchain.toml` 安装（当前为 `nightly-2024-05-01`，含 `rust-src`、`llvm-tools-preview`、`rustfmt`、`clippy`，target `riscv64gc-unknown-none-elf`）；
- 构建用户程序时安装 `riscv64-linux-musl` 工具链；
- `expect`、`dosfstools`、`mtools`、`make`、`gcc` 等基础工具。

在仓库根目录执行：

```bash
# 1) 编译内核（持久化 + 自检 feature）
make compile FEATURES=qemu,talloc,fat,dbfs_persist,dbfs_selftest

# 2) 如需构建用户态测试程序
make -C user/apps build BUILD_CRATES='init dbfs_perf'

# 3) 如果仓库有重复性能/启动脚本，先用最小 1 次运行验证环境
RUNS=1 ./tools/run_tos_bench_repeated.sh

# 4) 普通启动（依赖当前 Makefile 的 sdcard 目标；需要 sudo mount 权限）
make run DBFS_PERSIST=y SELFTEST=y
```

说明：

- 第 3 步脚本若不存在，说明你的原始快照未包含该工具，改用第 4 步或仓库现有测试脚本；不要从网上下载不明脚本；
- 如果 `make` 因工具链路径、busybox、musl 或权限失败，把完整错误输出保留到 `test_results/build_error.log`，先解决环境再改代码；
- 每次运行后保留串口日志和关键输出；不要删除失败运行日志；
- 实现阶段可以留下用于 CCF-C 论文的可复现验证证据，但不得伪造数据、改写统计阈值或把调试运行冒充正式论文实验；正式数据采集需按冻结实验方案另行执行。

---

## 8. 交付物清单

接手人最终应返回以下内容（可放在统一目录 `wp2_delivery/`）：

1. 修改后的源码 + `git diff` / `wp2.patch`；
2. `tx_gate_audit.tsv`：当前源码全部写事务调用点审计；
3. `test_results/`：编译日志、启动日志、功能/压力/错误路径日志；
4. `experiment_support/`：论文可复用的原始串口日志、配置、命令、计数器/指标 CSV，并区分工程验证与正式冻结实验；
5. `WP2_IMPLEMENTATION_REPORT.md`：实现报告，包含论文可用贡献、证据位置和主张边界；
6. 若做了实现选择（如 `GateTx` vs 显式 guard、owner 回收用退出回调 vs lazy 扫描），在报告中写明理由与未覆盖风险；
7. 如发现无法完成的依赖或冲突，单列 `BLOCKERS.md`，不要假称完成。

---

## 9. 最终报告模板

```markdown
# WP2 实现报告

## 1. 目标与范围
- 本次完成：
- 本次未做：

## 2. 基线审计
- 当前 tx(true) 调用点总数：
- 逐文件清单：见 tx_gate_audit.tsv
- 已有 2010/2011 状态：
- 是否存在绕过路径：

## 3. 修改文件
| 文件 | 改动 | 原因 |
|---|---|---|

## 4. 关键实现
- WRITE_GATE 获取/释放位置与锁序：
- Reservation 生命周期：
- 冻结/压力过滤：
- D15 元数据拦截：

## 5. 验证结果
| 测试 | 命令 | 结果 | 日志 |
|---|---|---|---|

## 6. 未验证项与限制
- ...

## 7. CCF-C 论文支撑
- 可支撑的贡献点：
- 可复用的实验证据路径（日志/指标）：
- 当前不能支撑的主张：
- 尚需正式实验补齐的项：

## 8. 能力声明边界
- 本实现不声称：...
```

---

## 10. 常见坑

- **不要把 `grep .tx(true)` 的行数当验收数字**：注释、包装函数、宏、条件编译、bypass 都要人工核对；
- **不要只加全局锁但留下 bypass**：`dbfs_write_direct` 和元数据写同样是写事务；
- **不要持锁做 `schedule()`**：会导致系统卡死；
- **不要在 `SLICES` 内取 `WRITE_GATE`**：锁序反转；
- **不要把 reservation 当事务锁**：它只影响压力调度，显式 fsync/其他组提交仍可提交成员；
- **不要在 commit 后自动释放 reservation**：调用方必须显式 cancel；
- **不要因为 `fsync` 遇到 committing 就返回 `FsyncBusy`**：生产路径应等待完成或超时；
- **不要把 `status` 的“记录不存在”与“记录损坏”混成同一个错误**：按 §3.1 错误语义区分；
- **不要修改旧版本文件或旧测试 oracle**；只追加新测试与报告。

---

## 11. 可直接复制给 Codex 的启动提示词

```text
你是 Alien / DBFS2 项目的实现代理。最终目标是为撰写一篇 CCF-C 论文提供可复现的机制实现与实验基座：在当前原始代码基础上完成跨 inode 组提交所需的 WP2 实现，并交付可编译、可运行、可验证的代码、证据与报告。不要只做设计评审，也不要等额外批准；本文件就是完整任务书。先阅读仓库根目录的 CODEX_WP2_IMPLEMENTATION_AGENT.md，再开始。

执行顺序：
1. 先做只读基线审计：检索 kernel/、_dbfs2_alien/adapter/、_dbfs2_alien/dbfs2/src/ 中全部 .tx(true) 调用点；检查是否已有 syscall 2010/2011、ticket v2/ce_meta、reservation、WRITE_GATE、freeze 状态；输出缺口表，不要做无关重构。
2. 如果缺少 2010/2011 与 ticket/ce_meta 基线，先按文档 §3.1 补齐；如果已有，核对错误语义并保留。
3. 实现 §3.2 全局 WRITE_GATE：所有写事务必须在整个事务生命周期持闸，重新审计全部调用点，禁止旁路和重入自锁。
4. 实现 §3.3 reservation 2012/2013、HANDLES、owner 退出回收、umount/remount 清表、ENOSPC 路径。
5. 实现 §3.4 冻结协议、早冻结、压力过滤、frozen/unresolved 拒绝和 D15 元数据拦截。
6. 按文档 §7 构建并运行验证；保存所有日志；严格按 §6 的 Definition of Done 检查。
7. 输出 §8 的交付物：补丁/diff、tx_gate_audit.tsv、测试日志、experiment_support/、WP2_IMPLEMENTATION_REPORT.md。

论文目标约束：本实现服务于 CCF-C 论文，必须保留真实可复现的正确性/成本/消融证据和可测开关；不得把工程验证冒充正式实验，不得伪造指标，不得把实现写成超出证据的“完整 ACID 文件系统”或“任意并发正确性”。

硬约束：不修改测试 oracle 来伪造通过；不把 30/34 当作硬编码数字；不声称完整 ACID 或通用事务文件系统；不在 WRITE_GATE 内调度或阻塞；不在 SLICES 内取 WRITE_GATE、做 DB 读写或设备 I/O；不改 fsync/syncfs 既有 ABI；遇到无法解决的冲突写入 BLOCKERS.md 并停止相关修改。
```