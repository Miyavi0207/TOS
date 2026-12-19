artifact,rows,notes
"outputs\实验数据\CE-ablation\ce-summary.csv",6,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\CE-ablation\metrics.csv",17,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\CE-e2e\ce-e2e-summary.csv",44,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\CE-e2e\OFF\metrics.csv",71,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\CE-e2e\ON\metrics.csv",71,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\M5\m5-summary.csv",22,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\M5\metrics.csv",71,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\M5-30\m5-30-summary.csv",22,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\M5-30\metrics.csv",719,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\M5-warm\metrics-filtered.csv",143,"raw CSV rows counted by Import-Csv"
"outputs\实验数据\M5-warm\warm-summary.csv",44,"raw CSV rows counted by Import-Csv"

Known evidence boundaries
- M3-3 reports 5/5 CE hard-cut, 8/8 recovery, 5/5 multi-key transaction, 1/1 group commit and 2/2 cross-inode crash.
- CE-on-persistence reports 5/5 under QEMU durable-shadow.
- CE-e2e has n=3 per OFF/ON metric row and is an end-to-end ablation, not a concurrency study.
- No real power-loss, no FUSE3/pjdfstest Alien adapter, no multi-process isolation matrix, and no application-level transaction workload are evidenced.
