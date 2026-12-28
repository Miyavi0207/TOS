# 已知限制

1. reservation ownership 当前驻留内存，重启后只验证 durable ticket，不恢复内存 reservation。
2. gate 是全局粗粒度方案，所有生产写者共享一个 active count，可能放大组提交尾延迟。
3. drain 使用 bounded spin，没有 wait queue。
4. `extend.rs:184` generic execute API 尚未纳入自动准入。
5. `extend.rs` 的通用 `execute` API 保留旧的泛型返回签名，尚未纳入可返回 `FsyncBusy` 的自动准入，因此列为人工复核项。当前源码搜索未发现其生产调用者。
6. M33 是 durable-shadow 工程回归，不等价于真实设备物理掉电实验。
7. C4–C7、E1–E6 已完成正式三次重复矩阵，oracle 和 SHA256 已复核，Fault Manifest 已冻结。当前证据仍基于 QEMU durable-shadow 模型，不等价于真实设备物理掉电。
