# 论文定位与研究问题

## 中文题目

数据库后端文件系统中的跨 inode 耐久提交协调与成本权衡

## English title

Cross-Inode Durable Commit Coordination and Cost Trade-offs in Database-Backed File Systems

## 研究目标

研究 DBFS2/JammDB 中多个 inode 同时修改时，如何在不被后台写回压力拆分的前提下，将一组 inode 的修改 epoch 通过一次写事务持久发布，并量化正确性、持久化成本、提交延迟代价和适用边界。

## 创新点候选

面向数据库型文件系统，研究跨 inode 提交与持久化协调机制，揭示不同提交粒度下持久化成本、崩溃一致性和应用延迟之间的权衡，并通过可重复的故障注入和性能实验验证。

该表述仍是候选研究主张。它不等同于通用 ACID、完整事务文件系统、物理掉电安全或跨架构保证。正式论文必须使用冻结实验方案和实际结果支撑每一条结论。

## 研究问题

| RQ | 问题 | 当前可操作化结论 |
|---|---|---|
| RQ1 | 跨 inode 提交协调能否保证预期的崩溃一致性？ | 在预注册成员、指定写入类型和 QEMU durable-shadow 模型下，检查成员数据 epoch 是否全 OLD 或全 NEW，并记录 MIXED、错误判定和 panic。 |
| RQ2 | 组提交能否降低持久化成本？ | 在相同文件集和逻辑写入下比较主路径事务数、设备写请求、写入字节和 FLUSH，辅助/后台/恢复事务单独统计。 |
| RQ3 | 降低持久化成本需要付出什么性能代价？ | 比较提交延迟、锁等待、排队、普通 fsync 影响、吞吐和尾部指标，确定收益区、代价区和不确定区。 |

## 研究边界

- 数据原子性只覆盖预注册成员文件的数据 epoch、内容和由此确定的长度。
- 不声称目录命名空间、完整 inode 元数据、读隔离或任意并发正确性。
- QEMU durable-shadow 是可重复的故障模型，不是物理掉电测试。
- ticket 是持久回执和身份查询机制，不是 OLD/NEW 判定的必要条件。
- C4–C7 Fault Manifest 在配置冻结前保持 BLOCKED。

## 资料

- [RQ1 实验设计](../docs/WP2/00_RQ1_EXPERIMENT_DESIGN_V1_3_2.md)
- [WP2 实现任务书](../docs/WP2/CODEX_WP2_IMPLEMENTATION_AGENT.md)
- [Fault Manifest](../docs/WP2/01_FAULT_MANIFEST_C5_C7.md)
- [RQ 表](../docs/WP2/figures/rq-table.png)
- [架构图](../docs/WP2/figures/architecture.png)
