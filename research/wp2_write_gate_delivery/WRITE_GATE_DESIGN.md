# WRITE_GATE 设计复审

## 状态

- OPEN：允许新写者进入
- CLOSED：拒绝新写者，等待 active count 排空
- UNKNOWN：上一次组提交结果不确定，拒绝普通写入

## 准入与排空

`enter` 使用原子计数和状态位。组提交先完成参数检查和 reservation，再设置 CLOSED。排空循环只观察 active count，不持有 DBFS2 inode 锁或 JammDB 事务锁。排空超时会清除 CLOSED 并返回 `FsyncBusy`。

## 冻结点 F

活动计数归零后，组提交获取 `SLICES`，验证全部成员状态，再把成员 epoch 切换到 committing。这个切换和随后的一次 JammDB 写事务构成当前实现的冻结与发布边界。

## 失败恢复

可确定失败会把 epoch 放回原位置并释放 reservation。`CommitOutcomeUnknown` 会标记 UNKNOWN。恢复代码完成 DB 句柄重建后调用 `recovered` 清除 UNKNOWN。尚未实现跨重启的 reservation 所有权恢复，这属于正式实验前的限制。
