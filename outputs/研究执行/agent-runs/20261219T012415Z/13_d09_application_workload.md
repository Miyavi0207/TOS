# D09 application-level logical transaction workload

The workload updates eight data files and one commit-marker file as one logical transaction. Each mode ran three fresh QEMU boots.

| mode | mean write bytes | mean write requests | mean sectors | mean flushes | mean latency | pass |
|---|---:|---:|---:|---:|---:|---:|
| CE_OFF | 354,816 B | 108 | 693 | 27 | 852,399 us | 3/3 |
| CE_PER_INODE | 354,816 B | 108 | 693 | 18 | 853,070 us | 3/3 |
| CE_GROUP | 310,784 B | 85 | 607 | 2 | 1,167,377 us | 3/3 |

All modes passed the marker and eight-file readback oracle. `CE_GROUP` reduced write bytes by **12.41%**, write requests by **21.30%**, and flushes by **92.59%**. It increased end-to-end latency by **36.95%** versus CE_OFF and **36.84%** versus CE_PER_INODE.

This is an application-level logical transaction proxy. The marker and data files are committed together in the group mode, while the other modes fsync each file independently. It does not yet inject a crash after the application marker is armed, so it cannot establish application-level crash atomicity. The latency increase is an important result and points to group-commit CPU/JammDB transaction overhead that must be profiled before claiming an end-to-end speedup.
