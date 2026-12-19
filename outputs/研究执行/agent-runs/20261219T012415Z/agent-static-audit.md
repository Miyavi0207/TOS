# D01-D04 静态审计

审计对象 `work/Alien-main`，仅阅读源码，没有修改生产代码。

## D01 组提交语义合约

- `ce_commit_group(ticket, inos)` 先检查 CE 开关、ticket 非零、inode 列表非空和重复 inode，随后在 `SLICES` 锁内完整验证所有 inode，再一次性摘出每个 `open` epoch，并将它们放进 `committing`。证据 `_dbfs2_alien/dbfs2/src/ce.rs:1055-1084`。
- `commit_epochs` 将所有 epoch 的数据、删除项、inode 元数据以及 `ce_group_commits_v1/<ticket>` 决策记录放入同一个 JammDB 写事务，最后只调用一次 `tx.commit()`。证据 `ce.rs:923-1047`。
- 源码注释明确这是“commit-time group”，不是事务隔离或命名空间原子性。已经提交的早期写入可能被压力刷写或其他调用者提前持久化。证据 `ce.rs:1050-1054`。论文表述必须限定为跨 inode 的持久化提交边界，不能称为通用应用事务。
- 成功路径对所有 epoch 调用 `finish_ok`，失败路径逐个 `put_back_failed`。证据 `ce.rs:1086-1100`。

## D02 pressure flush / bypass 交互

- `ce_write` 缓存预算不足时调用 `flush_oldest()`，成功后再次尝试缓存，仍失败才进入直写。证据 `ce.rs:626-656`。
- 直写前若 inode 仍脏，先调用该 inode 的 `ce_fsync`，避免旧 epoch 之后的直写被旧快照覆盖。失败直接返回，不静默丢数据。证据 `ce.rs:647-655`。
- `flush_oldest` 在全局表中选择最小 epoch 序号，跳过 unknown/frozen 和 committing inode，随后调用 `ce_fsync`。证据 `ce.rs:1472-1530`。
- 因此 pressure flush 保证的是“最老可提交 epoch 优先”和单 inode 顺序安全，不能把未显式纳入 `ce_commit_group` 的 inode 自动并入组提交。`ce_syncfs` 也逐 inode 调用 `ce_fsync`，没有跨 inode 合并。证据 `ce.rs:1538-1563`。
- 仍需实验覆盖 D02 的边界，尤其是 group 前后预算压力、某组成员被压力提前提交、以及 bypass 后 ticket 只覆盖剩余 open epoch 的情况。

## D03 多 inode 失败、回滚和 unknown

- 组提交在摘取前验证整个 inode 集合，验证失败不会改变任何槽位。证据 `ce.rs:1063-1074`。
- 事务构造期间的错误以 `(DbfsError, base_tx)` 返回，调用者为每个 epoch 调用 `put_back_failed`。证据 `ce.rs:916-928, 1086-1100`。
- `DbfsError::from(jammdb::Error)` 先用 `outcome_unknown()` 分类。PRE、meta write、commit barrier 的确定失败退化为 `Io`，而 lost-ack/commit 后不确定结果被映射为 `CommitOutcomeUnknown`。证据 `_dbfs2_alien/dbfs2/src/common.rs:95-119`。
- `put_back_failed` 对 unknown 将该 epoch 标记 `CommitOutcomeUnknown` 并放入 `inflight`，冻结 inode，禁止新写和继续合并。对确定未提交失败则恢复为 `open`，允许后续重试或与较新 open epoch 合并。证据 `ce.rs:1368-1463`。
- 该策略保持“每个成员都不静默丢失”，但组级结果分类仍需实测。当前实现没有独立的 group-level unknown record，也没有在恢复后通过 ticket 内容逐成员核对提交是否完整。因此当同一事务的 commit barrier lost-ack 后，论文只能声称结果进入保护性 unknown，而不能声称能够自动判定整组已提交。

## D04 ticket 内容验证

- `commit_epochs` 在同一事务中创建 `ce_group_commits_v1` bucket，以 big-endian ticket 为 key，记录内容为版本字节 `1` 加上每个 epoch 的 `(ino, seq)`。如果 key 已存在返回 `InvalidArgument`，事务随后整体丢弃。证据 `ce.rs:1026-1046`。
- `ce_commit_group` 只在内存中检查 ticket 非零，重复 ticket 的持久化检查发生在已经写入数据/元数据之后的事务中。JammDB 事务丢弃应使该次操作原子失败，但尚缺专门的 duplicate-ticket 测试记录。
- `ce_group_ticket_present` 只检查 bucket/key 是否存在，不验证版本字节、记录长度、inode 集合或 epoch 序号。证据 `ce.rs:1103-1114`。这是 D04 未闭合项，恢复流程可能把损坏或错组 ticket 误当作有效决策。
- 建议补充 `ticket_validate(ticket, inos, seqs)`，至少校验 version=1、记录长度为 `1 + 16*n`、所有 `(ino, seq)` 与本次 group 成员匹配，并为缺 bucket、缺 key、版本错误、长度错误、错 inode、重复 ticket 建立 FAIL/PASS 矩阵。

## 当前结论

D01 的核心提交边界已经在代码中实现，D02 的压力路径有明确顺序规则，D03 对 unknown 采取保守冻结。D04 仍有实质缺口，因为恢复端只验证 ticket 存在而没有验证 ticket 内容。论文中暂时可使用的安全表述是“同一 JammDB commit 中写入数据、元数据和组决策记录，并在不确定结果时冻结相关 inode”，不能表述为已经证明了跨 inode 完整恢复裁决或应用级事务原子性。
