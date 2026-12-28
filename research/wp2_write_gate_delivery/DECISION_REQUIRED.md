# 放行决策

当前建议为 CONDITIONAL GO。

已满足的放行项包括写闸最小机制、reservation 生命周期、重启后清空易失 reservation、事务清单补全、`extend.rs:136` 诊断分类、可失败的 `extend::try_execute`、锁顺序说明、QEMU shell gate、用户态 syscall smoke、21/21 M33 durable-shadow 回归和 4/8/16 inode 18/18 重复矩阵。

放行正式实验前仍需冻结 Fault Manifest 与 oracle，并重新执行 C4–C7、E1–E6。`config_manifest_v1_3_draft.json` 是机器可读草案，状态为 `PROVISIONAL_NOT_RUN`。旧 `execute` 为兼容包装，新代码应使用可显式返回错误的 `extend::try_execute`。
