# D15 提交路径分阶段计时

## 目的

为解释 CE_GROUP 与 CE_PER_INODE 的尾延迟差异，在 `dbfs2::ce::commit_epochs` 增加只读计时器。计时器使用 RISC-V `rdtime`，单位是 QEMU 的 timer tick，不参与提交裁决。

记录的阶段包括

- `lock`，数据库句柄获取、提交锁等待和代际校验
- `build`，JammDB 事务创建、数据与元数据写入、空间记账和 ticket 写入
- `commit`，`tx.commit()` 内部的持久化提交路径

## 运行环境

- QEMU virt
- OpenSBI timer 10 MHz
- SMP=2
- 16 MiB DBFS 持久化盘
- 16 MiB durable-shadow 盘
- D09 应用事务负载，8 个数据文件与 1 个 marker
- 每个模式使用新建的 135/136 MiB FAT32 selector 盘

## 结果

| 模式 | verdict | commits | flush | commit_us | phase_samples | lock_ticks | build_ticks | commit_ticks |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| CE_GROUP | PASS | 9 | 2 | 1,350,372 | 1 | 10 | 8,504 | 16,868,600 |
| CE_PER_INODE | PASS | 9 | 18 | 1,217,495 | 9 | 116 | 31,620 | 15,179,259 |

原始日志见 `raw/D15-phase-timing/d09-ce-group.log` 与 `raw/D15-phase-timing/d09-ce-per-inode.log`。

## 解释边界

这组数据确认了内部阶段计时已经可以从运行日志导出。CE_GROUP 把 9 个 inode 放在一个 JammDB 事务中，因此只产生一个 `commit` 阶段样本，CE_PER_INODE 产生 9 个样本。CE_GROUP 的 `build` 累计 tick 少于 CE_PER_INODE，和减少 flush 的结果一致。

`rdtime` 与现有端到端 `read_timer` 的数值在本次日志中没有完全一致，当前报告把 tick 当作同一 QEMU 配置内的相对指标，不把它换算成独立的微秒百分比。下一轮若要做论文级阶段占比，应在同一调用点统一时钟源，并扩展到至少五个新镜像重复。

## 判定

尾延迟解释从调用图推断提升为运行时阶段证据。D25 从 `PARTIAL` 更新为 `PARTIAL-EVIDENCE`，剩余工作是统一时钟源和重复采样。
