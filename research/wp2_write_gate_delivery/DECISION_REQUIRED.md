# 放行决策

当前建议为 CONDITIONAL GO。

已满足的放行项包括写闸最小机制、reservation 生命周期、事务清单补全、`extend.rs:136` 诊断分类、锁顺序说明、QEMU shell gate 和 21/21 M33 durable-shadow 回归。

放行正式实验前仍需完成用户态 syscall smoke、冻结 Fault Manifest 与 oracle，并重新执行 C4–C7、E1–E6。通用 `execute` API 仍需决定保持人工复核还是改成可显式返回准入错误的新接口。
