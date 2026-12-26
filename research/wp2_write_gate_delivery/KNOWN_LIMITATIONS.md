# 已知限制

1. reservation ownership 当前驻留内存，重启后只验证 durable ticket，不恢复内存 reservation。
2. gate 是全局粗粒度方案，所有生产写者共享一个 active count，可能放大组提交尾延迟。
3. drain 使用 bounded spin，没有 wait queue。
4. `extend.rs:184` generic execute API 尚未纳入自动准入。
5. QEMU 收尾命中既有 task assertion。
6. C4–C7、E1–E6 正式故障矩阵尚未重新批准和执行。
