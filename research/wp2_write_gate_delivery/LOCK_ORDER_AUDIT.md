# 锁顺序审计

当前可观察的顺序为 `WRITE_GATE admission → reservation table → SLICES → JammDB tx → block device`。Writer Drop 只做原子计数递减，不获取 SLICES 或 JammDB 锁。Reservation guard 在组提交返回后释放，不跨越 inode 锁获取。

组提交在获取 `SLICES` 前已经完成 gate drain。普通写路径只获取 gate 后进入既有 inode/JammDB 锁。没有发现新的反向顺序。`dbfs_common_copy_file_range` 和 `dbfs_common_truncate` 可能嵌套获取 Writer，但这是计数嵌套，不是锁嵌套。

剩余人工复核项是 `extend.rs:184` 的回调 API。它没有被当前生产调用点命中，仍需在正式合并前由调用者清单确认。
