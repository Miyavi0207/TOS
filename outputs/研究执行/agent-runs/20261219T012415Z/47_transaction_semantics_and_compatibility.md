# 事务语义与第三方兼容性收尾

## 已完成的事务语义证据

现有 crash matrix 和应用 marker 组合覆盖以下状态

- 未提交写入恢复为 OLD
- 数据屏障前后的恢复结果
- 提交元数据屏障后的 NEW
- `commit()` 返回后的 NEW
- 两个值在同一 JammDB 事务中的 OLD_PAIR/NEW_PAIR 原子性
- 2、4、8、16 inode group 的 ticket 与数据一致性
- 应用层八个数据文件加一个 marker 的统一恢复结果

矩阵结果为 18/18 PASS，观测结果只有 OLD 或 NEW，没有 MIXED。该证据支撑 crash-decidable group durability。

## 语义边界

当前实现没有完整的读隔离、写写冲突检测、跨命名空间回滚和通用 ACID API。group commit 是持久化提交边界，不等同于完整事务隔离。论文摘要和结论只使用 durability handoff、atomic publication 和 recovery-decidable outcome。

## 第三方兼容性

WSL ext4 上的 pjdfstest open 子集日志已保留。基础 open 用例通过，涉及 chown、非 root uid/gid 创建和权限继承的用例失败，当前不能宣称完整 pjdfstest 兼容。

完整 Linux FUSE3 适配仍需要可挂载的 Linux 用户空间环境。当前 WSL 无法无交互地挂载 loop 镜像，因此 XFS 和 FAT32 的 Linux 实际挂载基准没有伪造结果。

## 论文写法

主文把事务语义分成三层

1. 数据库事务原子性
2. 文件集合的 crash-decidable durable publication
3. 通用 ACID 隔离

当前实验完整覆盖前两层，第三层作为未完成扩展和限制保留。
