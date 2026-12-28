# C4 DATA KEEP 故障矩阵结果

## 结论

`C4-DATA-KEEP-1SEC` 和 `C4-DATA-KEEP-4SEC` 已完成正式三次重复实验。两组共 6 次运行全部通过，恢复后的四个 inode 均为 `OLD`，组 ticket 均保持无效，符合数据写回阶段故障的 oracle 预期。

| 配置 | 故障参数 | 重复次数 | oracle | 结果 |
|---|---:|---:|---|---|
| C4-DATA-KEEP-1SEC | keep=1 sector | 3 | OLD/OLD/OLD/OLD, ticket_valid=false | 3/3 PASS |
| C4-DATA-KEEP-4SEC | keep=4 sectors | 3 | OLD/OLD/OLD/OLD, ticket_valid=false | 3/3 PASS |

总计为 **6/6 PASS**。

## 实验条件

- 故障模型为 QEMU durable-shadow，`DBFS_PERSIST=y`。
- 每次运行创建独立的 16 MiB dbfs image 和 shadow image。
- 通过 selector image 选择 guest probe 161/162 和 163/164。
- crash probe 在 `Site::Data` 上调用 `arm_site(site, keep)`，命中 `[crash] FAULT_INJECT` 后强制终止 QEMU。
- 恢复阶段复制 shadow image 到 dbfs image，再使用 guest verify oracle 检查四个 inode 和 group ticket。
- 日志中的 `first_pending_lba=24` 位于 data 区间，满足本配置的故障点约束。

## 证据

完整 crash、verify 和 before-restore SHA256 日志位于 `c4-data-keep-logs-20261228/`。每个配置含 3 个 crash log、3 个 verify log 和 3 个 before-restore hash 文件。运行脚本为 `source/Alien-main/tools/run_c4_data_keep_matrix.sh`。

## 解释边界

C4 结果确认了跨 inode 提交在数据写回阶段被截断时不会发布 group ticket，恢复结果保持全 OLD。该结果与已验证的 C5、C6、C7 一起构成 WP5 的正式故障证据。E1–E6 尚未完成，因此总配置清单仍保持 `config_frozen=false`，不能把整个 Fault Manifest 宣称为最终冻结版。
