# W13 论文主张冻结

判定口径中，PROVEN 表示在明确的源码路径或已测条件内有直接证据，未表示形式化证明。PARTIALLY PROVEN 表示部分条件已验证。所有数字均限于对应实验。

| ID | 主张 | 状态 | 依据与边界 |
|---|---|---|---|
| C1 | DBFS2 有显式跨 inode 耐久交接路径 | PROVEN | ce.rs:1136、985、1120。调用方指定成员，验证冻结后进入提交；仅适用于该组提交入口。W02、W05 支持指定交错。 |
| C2 | 成功的 group commit 在同一 JammDB 写事务内发布所选 inode epoch | PROVEN | ce.rs:985–1120 中写入切片、大小、空间账本，可选 ticket 与数据同事务提交。W02、W03、W05 验证所测场景。依赖 JammDB 和设备屏障契约。 |
| C3 | 恢复算法能判定任意文件集合的 OLD/NEW | PARTIALLY PROVEN | W03、W09、W10 的指定故障模型下，测试 oracle 读回所测集合得到完整 OLD 或 NEW。recover.rs:284 按 inode 恢复，未实现自动组级联合裁决。任意集合与任意故障尚无证明。 |
| C4 | 指定负载下组提交减少写请求及 flush | PROVEN | W06 D15：85 对 108 写请求，2 对 18 flush，GROUP 对 PER_INODE。W07 应用负载计数相同。两者成功完成相同文件更新，提交中途的跨 inode 原子性不同。 |
| C5 | 减少设备操作可能伴随更高单次提交延迟 | PROVEN | W06 D15 的五次中位数为 1,468,400 对 1,175,529 微秒，GROUP 高约 24.9%。W07 诊断为 413,410 对 281,622 微秒，约高 46.8%。环境与插桩不同，不合并估计。额外耗时原因尚未完全归因。 |
| C6 | ticket 是所测数据原子性的必要条件 | UNSUPPORTED | W03 无 ticket 对照同样恢复完整 OLD/NEW。ticket 可辅助历史身份查询，依赖唯一性和保留契约。W04 现有接口不验证调用方期望 epoch。 |
| C7 | 提供通用 ACID、可串行化及任意并发读隔离 | UNSUPPORTED | W05 覆盖部分写入交错和冲突拒绝，缺少完整事务隔离和回滚语义证明。 |
| C8 | 自动恢复总是使用 group ticket 联合裁决 | UNSUPPORTED | recover.rs:284 走逐 inode 恢复。W03 区分显式 ticket 查询与自动恢复。 |
| C9 | 组提交普遍提升吞吐、降低尾延迟或优于 Linux 文件系统 | UNSUPPORTED | W06/W07 样本不足以估计稳定尾分位，吞吐证据不足；W08 外部 FAT32 对照存在失败，且提交保证不同。 |
| C10 | 该机制首次实现数据库支撑的文件事务 | UNSUPPORTED | W12 的 AMINO、Inversion、TxFS、exF2FS 构成相关先例。机制差异仍需以限定范围论证。 |
| C11 | 物理掉电安全及真实设备性能 | OUT OF SCOPE | W09 使用 QEMU durable-shadow 指定故障；真实设备掉电和硬件性能未测。 |
| C12 | Linux FUSE3 上 DBFS2 全套 POSIX 兼容 | OUT OF SCOPE | W11 的 ext4 全套和 Alien 内部探针通过；DBFS2 FUSE3 挂载测试仍 BLOCKED。 |
| C13 | 完整真实数据库应用事务集成 | OUT OF SCOPE | W10 为数据、索引、manifest 和标记组成的模拟应用负载，尚未验证 SQLite 或 LevelDB 端到端集成。 |

## 可用于论文的限定表述

在 Alien 的 DBFS2 原型中，我们实现了显式选择 inode epoch 的组耐久提交路径。指定的 QEMU durable-shadow 故障场景中，测试读回完整旧代或新代。所测应用负载中，组提交降低写请求和 flush 数量，同时增加了提交耗时。结果依赖工作负载及设备模型。

## 禁止扩展的措辞

不得把测试 oracle 说成自动组恢复算法。不得把模拟应用说成数据库端到端集成。不得声称普遍性能优势、物理掉电安全、完整 ACID 或相关机制首创。W12 的继承工作和作者归属限制继续有效。
