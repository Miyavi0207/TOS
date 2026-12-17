# M5 30-run cold-start performance baseline

Thirty independent QEMU cold starts were run on the same host. Each run measures the Alien FAT32 test volume at /tests and persistent DBFS at /dbfs.

| operation | path | parameter | unit | n | mean | stdev | min | max |
|---|---|---:|---|---:|---:|---:|---:|---:|
| latency_write | /dbfs | 100 | us/op | 30 | 13313.27 | 987.28 | 11979.67 | 17185.52 |
| latency_write | /tests | 100 | us/op | 30 | 1538.36 | 180.11 | 1308.46 | 2315.34 |
| rand_read | /dbfs | 100 | IOPS | 30 | 3347.69 | 229.12 | 2655.90 | 3609.33 |
| rand_read | /tests | 100 | IOPS | 30 | 1765.64 | 112.38 | 1352.21 | 1903.96 |
| rand_write | /dbfs | 100 | IOPS | 30 | 42.61 | 4.09 | 31.40 | 48.98 |
| rand_write | /tests | 100 | IOPS | 30 | 302.22 | 20.85 | 249.75 | 346.72 |
| scale_depth | /dbfs | 1 | us | 30 | 8871.70 | 987.90 | 7222.00 | 11848.00 |
| scale_depth | /dbfs | 8 | us | 30 | 78270.33 | 4880.93 | 71555.00 | 93180.00 |
| scale_depth | /tests | 1 | us | 30 | 112468.30 | 35745.05 | 85828.00 | 287143.00 |
| scale_depth | /tests | 8 | us | 30 | 637111.17 | 86724.40 | 516667.00 | 966200.00 |
| scale_files | /dbfs | 10 | us/file | 30 | 41714.97 | 3811.25 | 38555.00 | 57097.00 |
| scale_files | /dbfs | 30 | us/file | 30 | 40383.05 | 3157.82 | 38024.90 | 53712.37 |
| scale_files | /tests | 10 | us/file | 30 | 58089.30 | 6560.03 | 47812.30 | 84713.90 |
| scale_files | /tests | 30 | us/file | 30 | 42124.74 | 4460.79 | 35520.90 | 57188.37 |
| seq_read | /dbfs | 4096 | MB/s | 30 | 2.59 | 0.21 | 1.99 | 2.80 |
| seq_read | /dbfs | 65536 | MB/s | 30 | 3.22 | 0.22 | 2.51 | 3.47 |
| seq_read | /tests | 4096 | MB/s | 30 | 1.40 | 0.17 | 0.97 | 1.83 |
| seq_read | /tests | 65536 | MB/s | 30 | 5.60 | 0.63 | 3.73 | 6.36 |
| seq_write | /dbfs | 4096 | MB/s | 30 | 0.03 | 0.00 | 0.02 | 0.03 |
| seq_write | /dbfs | 65536 | MB/s | 30 | 0.03 | 0.00 | 0.02 | 0.03 |
| seq_write | /tests | 4096 | MB/s | 30 | 0.04 | 0.00 | 0.03 | 0.04 |
| seq_write | /tests | 65536 | MB/s | 30 | 0.03 | 0.00 | 0.03 | 0.04 |

Heap peak extra bytes: n=60, mean=306815.0 B, stdev=271599.8 B, range=37488-576142 B.

These results are for trend and dispersion comparisons in the QEMU single-core environment. /tests and /dbfs use different backends, so the values are not direct real-device throughput claims.

