# 结论与证据索引

下列路径相对于工作区根目录。原稿没有独立图件。修订稿仅保留表 1，图件须另行制作并建立相同追溯关系。

| 位置 | 结论 | 直接证据 |
|---|---|---|
| 1–4 | 显式冻结、同事务写数据与账本、ticket | work/W01-20261221/TOS-main/source/Alien-main/_dbfs2_alien/dbfs2/src/ce.rs，函数 ce_commit_group、commit_epochs；W13 CLAIM_FREEZE C1–C2 |
| 3、5 | ticket 用途、逐 inode 恢复、UNKNOWN | 同一源码树 adapter/src/recover.rs；outputs/research_agent/W03-20261221/RESULTS.csv 及 crash/verify 日志；W04_REPORT.md |
| 6.1 | D05 18 次为 4/8/16 × 两个故障点 × 三次 | outputs/research_agent/W01-20261221/D05_AUDIT.csv；源日志在 work/W01-20261221/TOS-main/outputs/研究执行/agent-runs/20261219T012415Z/raw/D05-group-matrix-rep3 |
| 6.1 | 压力交错与冲突拒绝 | outputs/research_agent/W02-20261221/RESULTS.csv、W05-20261221/W05_REPORT.md 及 writers.log、freeze.log、retry.log |
| 6.1 | 八种部分写入场景 | outputs/research_agent/W09-20261221/W09_RESULTS.csv、c0–c7 的 crash/verify 日志与扇区 JSON |
| 6.1 | 五文件引用链六个故障点 | outputs/research_agent/W10-20261221/W10_AUDIT.csv、c0–c5 的 crash/verify 日志 |
| 表 1、摘要 | D15 每模式五次，中位数及设备计数 | outputs/research_agent/W06-20261221/D15_RUNS.csv、D15_SUMMARY.json；CSV 指向原始串口日志及 SHA-256 |
| 6.2 | 独立诊断计时及四调用者计数 | outputs/research_agent/W07-20261221/W07_RUNS.csv、W07_SUMMARY.json、各轮日志 |
| 6.2、8 | 外部对照失败及语义差异 | outputs/research_agent/W08-20261221/W08_RUNS.csv、W08_REPORT.md |
| 7、9 | 相关工作和继承归属 | outputs/research_agent/W12-20261221/RELATED_WORK.md、W12_REPORT.md |

表 1 的模式、计数和时间对应同一 D15 负载。计数降低比例为 1 − 85/108 与 1 − 2/18。时间变化为 1468400/1175529 − 1。W07 时间使用不同环境，不能合并统计。

原始数据保留失败、拒绝和 UNKNOWN 的记录。实验 oracle 给出所测集合的判定，自动恢复仍按 inode 处理。
