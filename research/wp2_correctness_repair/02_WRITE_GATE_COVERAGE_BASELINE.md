# WRITE_GATE Coverage Baseline

日期：2026-12-30  
状态：STATIC ONLY，尚未通过 WP2 覆盖验收

## 当前覆盖判断

当前实现对多个 DBFS2 写路径显式调用 `write_gate::enter()`，但这不能证明所有生产事务都被正确保护。现有 gate 是可拒绝的全局计数器，不是任务书要求的阻塞式、可重入 gate。

| 入口类别 | 当前观察 | 基线状态 |
|---|---|---|
| 普通 write / write_direct | `file.rs:203` 有 gate | PARTIAL，嵌套调用和完整事务生命周期未证明 |
| copy_file_range | `file.rs:731` 有 gate，内部调用 write | FAIL，存在嵌套 enter 风险 |
| truncate | `inode.rs:774` 和 `ce.rs:1727` 有 gate | FAIL，嵌套 enter 风险 |
| create / setattr / removeattr | `inode.rs` 多处有 gate | PARTIAL，生产/测试分类和事务覆盖未自动化 |
| rename / 目录操作 | `inode.rs:447,1098,1167` 等 | PARTIAL，内外层事务锁序未证明 |
| xattr、chmod、chown、utimens | `attr.rs` 有 gate | PARTIAL，缺少 D15 per-inode 检查 |
| link / unlink | `link.rs:31` 有 gate | PARTIAL，缺少 D15 per-inode 检查 |
| fallocate | `inode.rs:928` 有 gate | PARTIAL，缺少 D15 per-inode 检查 |
| pressure flush | `ce.rs:flush_oldest` | FAIL，当前未排除 reservation 成员 |
| recovery / reopen | `lib.rs:210` 清全局状态 | FAIL，未证明持 gate 且会清除全局 UNKNOWN |
| 初始化和测试事务 | `fs_type.rs`、`lib.rs`、examples | UNKNOWN，需从生产清单中隔离 |

## 结论

当前不能给出生产写事务覆盖率百分比。后续必须生成机器可读的 `tx_gate_audit.tsv`，为每个入口记录：

```text
path, line, function, kind, gate_location, how_verified, status
```

状态只能是 `PASS`、`FAIL`、`EXEMPT` 或 `UNKNOWN`。`UNKNOWN` 必须保留在分母内，不能通过删除条目来提高覆盖率。

## 最小验收要求

1. 自动扫描能够发现新增的裸 `tx(true)` 或未受保护生产入口。
2. 生产入口、初始化、测试和诊断事务有明确分类。
3. `removexattr` 的事务提交行为有专门回归测试。
4. recovery、reopen、pressure flush 和 group commit 的 gate/锁序有动态测试或可审计证明。
5. 第一阶段未通过前，不进入 E1–E6 大规模性能实验。
