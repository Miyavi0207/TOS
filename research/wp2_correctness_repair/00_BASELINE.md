# WP2 Correctness Repair Baseline

日期：2026-12-30  
仓库：`D:/Codex/2026-12-16/acm-transactions-on-storage-tos/github-tos`  
分支：`codex/wp2-write-gate-implementation`  
HEAD：`4e232d9360890a15d4c1a86d787485e92b0e9351`  
状态：基线阶段，尚未进入 WP2 修复验收

## 任务书版本核实

在当前仓库和已解压的 WP2 交付包中没有找到 SHA256 为 `2468136e1a11565375381b1bb28cc2d4d89876c2b356c2d72389e9d504c81a1d` 的任务书。当前唯一可定位的实现任务书是 `docs/WP2/CODEX_WP2_IMPLEMENTATION_AGENT.md`，SHA256 为 `7431fdc53653d61cfc2abf450aa677b574bec3a63335d188524ea2cca25e3fd5`。本轮先以用户提供的 `CODEX_WP2_REPAIR_AND_RESEARCH_EXECUTION_PLAN` 和该仓库内任务书共同作为依据，未擅自替换不存在的文件。

## 工作树和环境

- `git status --short --branch`：工作树干净，分支跟踪 `origin/codex/wp2-write-gate-implementation`
- Rust：`rustc 1.80.0-nightly (f705de596 2024-04-30)`
- Cargo：`cargo 1.80.0-nightly (b60a15551 2024-04-26)`
- WSL：Ubuntu 26.04.1，Linux `6.18.58.1-microsoft-standard-WSL2`
- QEMU：`qemu-system-riscv64 10.2.1`
- Cargo 缓存和 target：`D:/Codex/cargo-home`、`D:/Codex/cargo-target`

## 基线测试

| 命令 | 结果 | 证据 |
|---|---|---|
| `cargo test --offline --lib --manifest-path source/Alien-main/_dbfs2_alien/dbfs2/Cargo.toml` | PASS，4 passed，0 failed | `research/wp2_correctness_repair_baseline_dbfs2_lib_test.log` |
| `cargo test --offline --manifest-path source/Alien-main/_dbfs2_alien/dbfs2/Cargo.toml` | FAIL，examples 编译找不到 `rvfs` crate | `research/wp2_correctness_repair_baseline_dbfs2_test.log` |

通过的现有库测试包括 `write_gate` 两项和 `reservation` 两项。它们只能证明当前旧实现的局部生命周期行为，不能证明任务书要求的 reservation、并发或 syscall 契约。

## 当前实现结论

1. `dbfs2/src/write_gate.rs` 仍使用全局 `CLOSED`、`UNKNOWN`、活动计数和 `DRAIN_LIMIT` 自旋排空。`enter()` 在关闭窗口直接返回 `FsyncBusy`，不区分已经准入写者的嵌套进入。
2. `dbfs2/src/reservation.rs` 仍是 `BTreeMap<u64, Vec<u64>>`。reservation owner 是调用者提供的 ticket，没有 `handle`、`owner_pid`、per-inode `reserved` 计数或进程退出回收。
3. `kernel/src/fs/ce_group.rs` 的 2010–2013 仍是旧的 `reserve(ticket, inos)`、`commit(ticket, inos)`、`cancel(ticket)`、`validate(ticket, inos)` ABI。
4. 当前源码没有 `deny_if_frozen`、`HANDLES`、`owner_pid`、`next_ticket` 或 `fs_uuid` 实现命中。
5. 生产 `tx(true)` 和写闸调用点清单见 `01_CALLSITE_AND_LOCK_AUDIT.md`。当前存在初始化、测试和生产入口混在同一静态清单中的问题。
6. M4 FUSE3 pjdfstest 当前独立结果为 5448/8798 通过，3350 失败。该结果不是 WP2 正确性通过证据。

## 本阶段边界

在 P0/P1 未通过前，不运行大规模性能矩阵，不修改 WP1 结论，不改变故障 oracle，不把现有工程回归日志改写为 WP2 验收通过。
