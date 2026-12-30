# WRITE_GATE 设计复审

日期：2026-12-30  
状态：设计完成，代码实施尚未放行

## 目标

组提交需要在后台写回压力下获得一个明确的冻结点 F。F 之前已经准入的普通写者可以完成，F 之后的新写者必须等待或得到可重试错误。组提交只能在排空完成后选取成员 epoch，并且压力写回不能绕过 reservation、冻结成员或 UNKNOWN 状态。

## 状态和事件

```text
OPEN
  enter -> ACTIVE(n + 1)
  close -> DRAINING

DRAINING
  enter -> reject/retry
  active reaches 0 -> FROZEN(F)
  timeout -> OPEN, no member state changed

FROZEN(F)
  select epochs -> commit one JammDB transaction
  deterministic success -> OPEN, release reservation
  deterministic failure -> OPEN, restore retryable epochs
  unknown outcome -> UNKNOWN, keep reservation and reject new writers

UNKNOWN
  verified recovery -> OPEN, explicitly clear affected volatile state
```

当前代码已有 `OPEN`、`DRAINING` 的原子计数和 `UNKNOWN` 全局位。缺少的是可传递的持有凭据、冻结成员集合和成员级 UNKNOWN 记录，因此本文件不把当前实现标记为完成。

## 准入和计数

1. 普通写入口先取得 `Writer` 凭据，再创建 `tx(true)`。
2. 凭据必须覆盖整个写事务生命周期，不能只覆盖一个辅助函数。
3. 组提交调用 `close` 后记录冻结点 F。排空计数只等待 F 之前的凭据。
4. 嵌套写调用需要继承同一凭据，不能在已持有写凭据时重新参加全局计数。
5. 超时只允许回到 OPEN，不能遗留 CLOSED、COUNT 或半冻结成员。

## 冻结点 F 和锁序

计划中的锁序固定为：

```text
WRITE_GATE admission
  -> RESERVATION table
  -> SLICES state
  -> COMMIT_LOCK
  -> JammDB transaction
  -> device flush/sync
```

禁止在 `SLICES` 或 reservation 叶锁内做数据库 I/O、设备 flush、调度或再次获取 WRITE_GATE。压力 flush 只能读取候选快照，释放叶锁后再执行提交。

组提交的冻结区间必须证明以下顺序：

1. 先关闭新写准入并排空旧 writer。
2. 取得成员 reservation 并检查成员没有 unresolved、committing 或 frozen 冲突。
3. 在释放 `SLICES` 后取得 `COMMIT_LOCK`，构造成员 epoch 快照。
4. 只执行一次 JammDB 写事务和一次持久化边界。
5. 根据确定性成功、确定性失败或 UNKNOWN 分别释放、恢复或保留 reservation。

## 失败恢复

- 确定性失败必须恢复可重试 epoch，不能把未持久化状态标成 durable。
- UNKNOWN 必须保留受影响成员和 reservation，直到恢复探测得出裁决。
- 数据库句柄重开后只能清理由恢复明确判定为 volatile 的 reservation。
- cancel、重复 cancel 和成员不匹配必须返回明确 errno，不能用成功返回值携带 `-1`。

## 放行条件

1. 生产写入口清单全部有 gate 位置和调用链证明。
2. 嵌套写路径有凭据继承测试，或者被重构为单一入口。
3. F 前后并发测试证明不存在漏写、越序写回和锁反转。
4. pressure flush、reopen、cancel 和 UNKNOWN 有独立回归结果。
5. 只有满足上述条件后，才重新批准 C4–C7 和 E1–E6 正式矩阵。

## 当前差距

当前实现仍是全局原子计数器。它可以拒绝新写者并在有限次数内排空，但没有任务级可重入凭据、成员级冻结集合或成员级 UNKNOWN 集合。因此 `tx_gate_audit.tsv` 中的 UNKNOWN/FAIL 仍然有效，不能把本设计文档当作实现通过证据。
