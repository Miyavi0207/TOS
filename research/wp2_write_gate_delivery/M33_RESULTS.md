# M33 durable-shadow 回归结果

- CE 崩溃点：5/5 PASS
- CE 重启恢复：8/8 PASS
- 双键事务原子性：5/5 PASS
- group commit durable ticket：1/1 PASS
- 跨 inode 崩溃：2/2 PASS
- 总计：21/21 PASS

五个 CE 崩溃点的恢复结果为 OLD、OLD、OLD、OLD、NEW。事务原子性用例在提交前恢复 OLD_PAIR，提交屏障和提交返回后恢复 NEW_PAIR。跨 inode 数据屏障恢复 `a=OLD, b=OLD, ticket=false`，跨 inode 提交屏障恢复 `a=NEW, b=NEW, ticket=true`。

这是 durable-shadow 工程回归，不是已批准的 C4–C7 或 E1–E6 正式实验。原始日志在 `outputs/研究执行/WP2-M33-20261227/`。
