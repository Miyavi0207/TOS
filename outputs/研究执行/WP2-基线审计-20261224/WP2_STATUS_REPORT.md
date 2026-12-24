# WP2 实现与数据状态报告

## 1. 目标与范围

本轮纳入新版交接包、中文/英文题目和 RQ1–RQ3，完成 WP2 的只读基线审计，并尝试基础工程编译。没有擅自修改生产源码，也没有运行 C4–C7 正式故障注入。

## 2. 交接资料

资料已放入 docs/WP2。RQ 表和架构图放在 docs/WP2/figures。实验设计和 Fault Manifest 保持原字节。README(3) 的说明表明 README 不纳入冻结校验。

## 3. 基线审计

- tx(true) 文本命中 99 条。
- 生产 DBFS2 源码命中 31 条，示例 5 条，vendor 60 条，注释 3 条。
- 该数量不是生产写事务总数，后续必须按调用上下文继续分类。
- 现有 CE 代码含 ce_commit_group、commit_epochs 和 ticket 查询。
- 未发现生产 syscall 2010–2013。
- 未发现 WRITE_GATE、ReserveSlot、reservation 生命周期或 deny_if_frozen。

## 4. 编译验证

命令为 make compile FEATURES=qemu,talloc,fat,dbfs_persist,dbfs_selftest。kernel release 构建完成，并生成 kernel-qemu。日志位于 build.log。存在编译警告，包括 unused import、dead code 和 private interface，这些没有阻止构建。

## 5. 启动验证

initramfs 构建被阻塞。日志显示 busybox 缺少 configs/alien_riscv64_defconfig，且 riscv64-linux-musl-gcc 不在 PATH。没有因此伪造 QEMU 启动或自检通过。

## 6. 数据结果

本轮没有产生新的正式论文数据。已上传既有 W12–W14 研究报告、原始结果索引和新的 WP2 审计。既有 D15、W07、W09 和 W10 数据保持其原有状态，不能标记为 WP2 新实验。

## 7. 限制

Fault Manifest 明确 C4–C7 的配置仍 BLOCKED，配置冻结前不能运行这些注入。WP2 任务书要求的 WRITE_GATE、reservation 和元数据拦截尚未实现，因此不能声称压力拆分已经被新机制消除。

## 8. GitHub 内容

新增 docs/WP2、paper/project_positioning_cn.md、outputs/research_agent/W12-20261221 至 W14-20261221、outputs/研究执行/RELATED_WORK_W12.md 和 WP2 基线审计目录。所有新增文件将在本次提交中保留。

## 9. 校验注意

附加 SHA256SUMS(3) 期望的 CODEX_WP2_IMPLEMENTATION_AGENT 哈希为 b526d2e1...，但当前随消息提供的同名 Agent 文件实际哈希为 7431fdc5...。两个核心实验文件哈希一致。未自行改写哈希，差异已记录，须由文件提供者补发匹配版本或确认以现有 Agent 文件为准。

## 10. 结论

**BASELINE-ONLY / BUILD-PASS / QEMU-BLOCKED**。题目、研究问题和可复现资料已归档，基础内核编译通过，启动依赖仍缺失，WP2 生产机制和新正式数据尚未完成。
