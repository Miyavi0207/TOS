# 变更记录

- P0 采用实际归档的 Agent 版本并重算核心 SHA256SUMS。
- P0 补全 `extend.rs:136` 诊断事务分类。
- P1 加入写闸状态机、排空、UNKNOWN 恢复和 reservation 设计。
- P1 增加 2010–2013 syscall ABI 与 adapter 桥接。
- P2 完成最小机制代码、单元测试和 QEMU DBFS2 自测。
- QEMU 完整收尾仍有 task assertion，已记录为限制。
- 2026-12-28 增加 `first_pending_lba` 屏障留痕和 147–160 号跨 inode 故障入口。
- 2026-12-28 完成 C5、C6、C7 三次重复矩阵，21/21 PASS，并保留 C4、E1–E6 的 provisional 状态。
- 2026-12-29 增加 161–164 号 C4 DATA keep 故障入口和正式矩阵脚本。
- 2026-12-29 完成 C4-DATA-KEEP-1SEC、C4-DATA-KEEP-4SEC 三次重复矩阵，6/6 PASS，C4 oracle 升级为 verified。
- 2026-12-29 增加 E1–E6 errno 正式矩阵脚本，selector 89 三次 QEMU 运行均通过，E1–E6 共 18/18 case-runs PASS。
- 2026-12-29 完成 C4–C7、E1–E6 的 oracle 与配置哈希复核，`config_manifest_v1_3_wp5_verified.json` 冻结为 `config_frozen=true`。
