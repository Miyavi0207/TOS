# CE ON reboot persistence and crash consistency

Five CE-ON failure points were run in isolated QEMU durable-shadow environments. Each point used a fresh 16 MiB DBFS image, killed QEMU at the requested barrier, restored the durable shadow, and rebooted an independent recovery oracle.

| failure point | expected recovery | result |
|---|---|---|
| unsynced epoch | OLD | PASS |
| before data barrier | OLD | PASS |
| after commit barrier | NEW | PASS |
| data pre-flush | OLD | PASS |
| metadata pre-flush before commit | OLD | PASS |

The focused matrix is **5/5 PASS**. The recovery oracle rejects MIXED content and accepts complete OLD or complete NEW according to the barrier point.

This validates the CE-ON DBFS2 commit path under the defined QEMU durable-shadow model. It is not a physical power-loss test and it is not yet a post-reboot check of the full user-space `dbfs_perf` file set. The next evidence item is to connect a user-workload marker file to the same recovery oracle.
