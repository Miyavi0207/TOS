# 写闸覆盖率

| 路径族 | 覆盖 | 说明 |
|---|---|---|
| data write / copy_file_range | PASS | 入口持有 Writer，嵌套写入只增加计数 |
| metadata mutation | PASS | attr、inode、link 变更入口持有 Writer |
| truncate / fallocate | PASS | CE 与 inode 路径均覆盖 |
| fsync / syncfs / mount sync | PASS | fsync 内部入口和 fs_type 同步入口覆盖 |
| group commit | PASS | reservation、CLOSED、drain、F 点和单事务发布 |
| diagnostics | PASS | `extend.rs:136` 使用只读事务 |
| initialization | EXCLUDED | 初始化阶段在 DBFS2 打开前执行 |
| selftest transactions | EXCLUDED | 仅测试夹具，不代表生产写路径 |
| `extend.rs:184` generic execute API | REVIEW | 保留旧签名，需后续调用者审计 |
