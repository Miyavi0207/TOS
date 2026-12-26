# 变更记录

- P0 采用实际归档的 Agent 版本并重算核心 SHA256SUMS。
- P0 补全 `extend.rs:136` 诊断事务分类。
- P1 加入写闸状态机、排空、UNKNOWN 恢复和 reservation 设计。
- P1 增加 2010–2013 syscall ABI 与 adapter 桥接。
- P2 完成最小机制代码、单元测试和 QEMU DBFS2 自测。
- QEMU 完整收尾仍有 task assertion，已记录为限制。
