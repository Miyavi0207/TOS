# 放行决策

当前建议为 CONDITIONAL GO。

已满足的放行项包括写闸最小机制、reservation 生命周期、重启后清空易失 reservation、事务清单补全、`extend.rs:136` 诊断分类、可失败的 `extend::try_execute`、锁顺序说明、QEMU shell gate、用户态 syscall smoke、21/21 M33 durable-shadow 回归和 4/8/16 inode 18/18 重复矩阵。

WP5 已完成 C4、C5、C6、C7 的布局核实与三次重复矩阵。C4 为 6/6 PASS，C5–C7 为 21/21 PASS。E1–E6 已使用 selector 89 完成三次 QEMU 正式运行，E1–E6 共 18/18 case-runs PASS。全部 10 个正式配置已经完成 oracle 和 SHA256 复核，`config_manifest_v1_3_wp5_verified.json` 的 `config_frozen` 已设为 `true`。`config_manifest_v1_3_draft.json` 保留为历史草案。旧 `execute` 为兼容包装，新代码应使用可显式返回错误的 `extend::try_execute`。
