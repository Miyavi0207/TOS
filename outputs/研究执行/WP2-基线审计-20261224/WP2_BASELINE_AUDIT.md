# WP2 基线审计

## 1. 任务目标

只读核对 WP2 实现入口、已有 CE 代码、2010–2013 系统调用、全局写闸和 reservation，并为后续工程验证建立可追溯基线。

## 2. 当前证据

审计对象是 'source/Alien-main' 的 GitHub 快照。'dbfs2/src/ce.rs' 已有 Commit Epoch、显式 'ce_commit_group'、ticket 查询和压力相关计数器。内核测试通过 adapter 直接调用 CE 函数。

## 3. 证据缺口

源码中未发现 '#[syscall_func(2010)]' 至 '#[syscall_func(2013)]' 或对应生产 syscall 实现。未发现 'WRITE_GATE'、'ReserveSlot'、'reserved' 生命周期和 'deny_if_frozen' 的 WP2 实现。'tx(true)' 文本命中 99 次，包含注释、示例、vendor 和生产 DBFS2 路径，不能直接当作生产调用点数量。

## 4. 执行方案

本轮只读扫描源码，记录所有 'tx(true)' 文本命中以及 2010–2013、WRITE_GATE、reservation 和元数据拦截关键词。没有修改生产源码，没有运行 C4–C7 故障注入。

## 5. 风险

文本扫描包含 vendor、示例、测试和注释。后续必须人工按调用上下文分类，并重新核对条件编译路径。Fault Manifest 明确 C4–C7 当前 BLOCKED，未冻结前不能运行正式故障数据。

## 6. 执行结果

- 'tx(true)' 文本命中：99。
- 生产 CE 函数：已有 'ce_commit_group'、ticket 查询和 'commit_epochs'。
- 生产系统调用 2010–2013：未发现。
- 'WRITE_GATE'：未发现。
- reservation/ReserveSlot：未发现。
- 'deny_if_frozen'：未发现。
- 已有论文和历史实验数据保留，未改写为 WP2 正式结果。

## 7. 证据路径

- 'source/Alien-main/_dbfs2_alien/dbfs2/src/ce.rs'
- 'source/Alien-main/_dbfs2_alien/dbfs2/src/lib.rs'
- 'source/Alien-main/kernel/src/fs/fsync_test.rs'
- 'tx_gate_audit.tsv'
- 'baseline_keywords.tsv'

## 8. 状态裁定

**BASELINE-ONLY**。WP2 实现尚未完成，不能声称写闸、reservation 或生产 syscall 已落地。

## 9. CCF-C 论文影响

新增中文题目、英文题目和 RQ 定义已归档。当前论文仍只能主张已有 CE 原型在限定模型中的行为。WP2 机制完成后，必须用独立工程验证和正式冻结实验区分调试结果与论文数据。

## 10. 下一步

下一步是把 'tx_gate_audit.tsv' 中的 99 条命中按生产/测试/vendor/注释分类，再从最小 'WRITE_GATE' 设计开始。C4–C7 仍等待配置冻结。
