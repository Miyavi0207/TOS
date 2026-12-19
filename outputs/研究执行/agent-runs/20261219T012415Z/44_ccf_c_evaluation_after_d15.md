# CCF-C full paper 评估更新

## 本轮新增

- 提交路径增加 `rdtime` 阶段计时
- 标准 Makefile 特性组合下完成 RISC-V kernel 编译
- QEMU SMP=2 新盘复跑 D09 应用事务
- CE_GROUP 与 CE_PER_INODE 均返回 `VERDICT=PASS`
- 原始日志和统计已归档到 `raw/D15-phase-timing`

## 截图清单状态

| 项目 | 当前状态 | 证据 |
|---|---|---|
| 系统集成与基础功能 | 满足 | DBFS2、Alien、VFS、持久化块设备和基础文件操作已通过自检 |
| 错误语义与容量处理 | 满足限定范围 | errno、容量边界和 ENOSPC 用户态测试已通过 |
| CE 持久化机制 | 满足 QEMU 模型 | CE ON 崩溃矩阵 5/5，恢复结果符合 OLD/NEW oracle |
| 跨 inode group commit | 满足原型和初步验证 | 2/4/8/16 inode 矩阵 18/18 PASS，ticket 与数据共事务 |
| 性能基准 | 满足基础实验 | 30 次冷启动、warm-cache、CE ON/OFF 和 D09 ablation 已完成 |
| 公平的跨 inode 性能比较 | 满足 SMP2 匹配口径 | 五次新镜像重复，CE_GROUP p50 中位数比 CE_PER_INODE 低 7.6%，flush 减少 50% |
| 并发和扩展性 | 基本满足 | 四调用者、重叠提交、SMP2 和 CE_GROUP SMP4 已通过，CE_PER_INODE SMP4 仍有 OpenSBI 启动不稳定 |
| 真实硬件及第三方兼容性 | 未完全满足 | 当前仍是 QEMU durable-shadow，没有物理掉电、dm-flakey 和完整 Linux FUSE3/pjdfstest 结果 |

## 对论文标准的判断

目前可以作为 CCF-C full paper 的候选系统和实验原型。核心贡献链条已经具备

1. 数据库事务边界被映射到操作系统文件系统的 CE 提交边界
2. 多 inode 的 group commit 共享一个 JammDB 事务和持久 ticket
3. 崩溃恢复通过数据、inode、空间账目和 ticket oracle 验证
4. 公平的 CE_GROUP 与 CE_PER_INODE 对照同时报告吞吐代价和尾延迟代价
5. D15 给出提交锁、事务构造和 `tx.commit()` 的运行时阶段证据

还不能写成无条件的“生产级强事务性”。当前强结论应限定为 QEMU durable-shadow 故障模型、SMP2 匹配基准和已覆盖的 crash barrier 点。读隔离、并发写写冲突策略、真实掉电恢复和第三方 Linux 文件系统兼容性仍应放入限制与后续工作。

## 剩余优先级

1. 统一 `rdtime` 与 `read_timer` 的时钟源，并对两种模式各采集五个新镜像
2. 复测 CE_PER_INODE SMP4 启动不稳定问题
3. 在可用 Linux VM 中补 dm-flakey 或真实块设备故障实验
4. 补 Linux FUSE3 与 pjdfstest 的完整通过率

结论是核心系统与论文主线已满足，剩余项目决定证据强度和投稿风险，暂不改变核心原型的可复现性结论。
