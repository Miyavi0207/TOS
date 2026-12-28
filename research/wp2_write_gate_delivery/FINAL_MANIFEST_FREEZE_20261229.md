# Fault Manifest 最终冻结记录

## 冻结结论

已完成全部正式配置的 oracle 复核和配置哈希复核。当前机器可读清单 `config_manifest_v1_3_wp5_verified.json` 的 `common.config_frozen` 为 `true`，状态为 `WP5_C4_C7_E1_E6_FROZEN`。

## 复核范围

| 范围 | 配置数 | QEMU 运行数 | 结果 |
|---|---:|---:|---|
| C4 DATA keep | 2 | 6 | 6/6 PASS |
| C5 tear、C6 meta keep、C7 pre-flush | 7 | 21 | 21/21 PASS |
| E1–E6 errno | 1 个聚合配置，6 个 case | 3 | 18/18 case-runs PASS |
| 合计 | 10 个正式配置 | 30 | 全部通过 |

## Oracle 复核

- C4 的 6 个 verify 日志全部为 `OLD/OLD/OLD/OLD`，且 `ticket_valid=false`。
- C5–C7 的 21 个 verify 日志全部出现预期的 `VERDICT=PASS`，包括 C5-TEAR-256 和 C6-META-KEEP-1SEC 的 NEW oracle。
- E1–E6 的 3 个日志均出现 E1 到 E6 的 `ok=1`，并出现 `pass=10 fail=0 cases=10 RESULT=PASS`。
- 三个证据目录中未发现 `VERDICT=FAIL`、`RESULT=FAIL` 或 panic 记录。

## 配置哈希

- 清单文件 SHA256 为 `cb92ea35fbe61b433e9d6a2fe4aeb19edecedf077f9c5b7e2d6caa6521fea80f`。
- 该值保存在 `config_manifest_v1_3_final_frozen.sha256`。
- 仓库 `SHA256SUMS` 共检查 162 项，结果为 `checked=162 bad=0`。
- 清单对应源码提交为 `0da9420f48b8a21e0de3831eeecfeb42119fbe1b`。

## 冻结边界

本次冻结覆盖 C4、C5、C6、C7 和 E1–E6 这 10 个正式配置。它确认故障 oracle 和归档内容一致，不能替代性能、第三方 FUSE 兼容性或论文写作阶段的其他审查。
