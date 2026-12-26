# 实现报告

## 已实现

1. DBFS2 增加全局写入准入闸。普通写、元数据变更、truncate、fsync、扩展路径和挂载同步路径进入闸门。
2. 组提交先建立 inode reservation，再关闭准入并排空活动写者。排空完成后进入 `SLICES` 临界区选择 epoch，这个位置定义为冻结点 F。
3. 组提交沿一个 JammDB 写事务写入成员 epoch 与 durable ticket。
4. commit outcome unknown 会保持全局 UNKNOWN 状态。只有恢复路径安装并验证新 DB 句柄后才清除 UNKNOWN。
5. kernel 增加 2010–2013 号 syscall ABI，并通过 adapter 调用 DBFS2。
6. `extend.rs:136` 的 `show_dbfs` 改为只读事务并归入诊断路径。

## 设计边界

写闸是全局、粗粒度的协调机制。当前实现以 bounded spin 排空活动写者，超时返回 `FsyncBusy`。reservation 表是内存表，ticket 的持久记录仍由 JammDB 提交产生。它适合验证机制和成本边界，不能作为已经完成的生产级多租户锁服务。

## 事务分类

生产事务由写闸覆盖。初始化事务保留在初始化入口。测试事务保留在 selftest。诊断事务使用只读事务。`extend.rs:184` 的通用 `execute_operate` 仍是扩展 API，尚未改签名，因此列为人工复核项。
