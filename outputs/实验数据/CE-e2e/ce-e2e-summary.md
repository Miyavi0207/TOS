# CE end-to-end dbfs_perf ablation

Three cold QEMU boots were run for each build. OFF uses the normal kernel feature set. ON enables the `ce_default_on` kernel feature before user workloads start.

| mode | operation | path | parameter | unit | n | mean | stdev | min | max |
|---|---|---|---:|---|---:|---:|---:|---:|---:|
| OFF | latency_write | /dbfs | 100 | us/op | 3 | 14935.48 | 385.14 | 14494.02 | 15202.81 |
| OFF | latency_write | /tests | 100 | us/op | 3 | 1681.53 | 68.91 | 1601.98 | 1722.75 |
| OFF | rand_read | /dbfs | 100 | IOPS | 3 | 2819.95 | 230.84 | 2619.04 | 3072.10 |
| OFF | rand_read | /tests | 100 | IOPS | 3 | 1551.00 | 105.99 | 1435.17 | 1643.14 |
| OFF | rand_write | /dbfs | 100 | IOPS | 3 | 36.16 | 3.94 | 31.76 | 39.35 |
| OFF | rand_write | /tests | 100 | IOPS | 3 | 282.17 | 18.21 | 262.28 | 298.02 |
| OFF | scale_depth | /dbfs | 1 | us | 3 | 10153.00 | 2081.61 | 8354.00 | 12433.00 |
| OFF | scale_depth | /dbfs | 8 | us | 3 | 86912.00 | 3199.69 | 83227.00 | 88986.00 |
| OFF | scale_depth | /tests | 1 | us | 3 | 109573.33 | 3665.93 | 107014.00 | 113773.00 |
| OFF | scale_depth | /tests | 8 | us | 3 | 669609.67 | 2326.45 | 666976.00 | 671385.00 |
| OFF | scale_files | /dbfs | 10 | us/file | 3 | 48589.00 | 2082.28 | 46239.70 | 50206.90 |
| OFF | scale_files | /dbfs | 30 | us/file | 3 | 45938.43 | 1315.20 | 44436.17 | 46882.33 |
| OFF | scale_files | /tests | 10 | us/file | 3 | 61521.40 | 979.51 | 60539.70 | 62498.70 |
| OFF | scale_files | /tests | 30 | us/file | 3 | 45432.79 | 2111.81 | 44059.00 | 47864.47 |
| OFF | seq_read | /dbfs | 4096 | MB/s | 3 | 1.53 | 0.57 | 0.99 | 2.13 |
| OFF | seq_read | /dbfs | 65536 | MB/s | 3 | 2.44 | 0.37 | 2.16 | 2.86 |
| OFF | seq_read | /tests | 4096 | MB/s | 3 | 1.25 | 0.05 | 1.21 | 1.30 |
| OFF | seq_read | /tests | 65536 | MB/s | 3 | 5.01 | 0.68 | 4.44 | 5.76 |
| OFF | seq_write | /dbfs | 4096 | MB/s | 3 | 0.03 | 0.01 | 0.02 | 0.03 |
| OFF | seq_write | /dbfs | 65536 | MB/s | 3 | 0.03 | 0.01 | 0.02 | 0.03 |
| OFF | seq_write | /tests | 4096 | MB/s | 3 | 0.04 | 0.01 | 0.03 | 0.04 |
| OFF | seq_write | /tests | 65536 | MB/s | 3 | 0.03 | 0.01 | 0.02 | 0.03 |
| ON | latency_write | /dbfs | 100 | us/op | 3 | 206.15 | 24.00 | 186.17 | 232.77 |
| ON | latency_write | /tests | 100 | us/op | 3 | 1612.92 | 95.09 | 1511.30 | 1699.74 |
| ON | rand_read | /dbfs | 100 | IOPS | 3 | 3083.51 | 312.78 | 2775.31 | 3400.67 |
| ON | rand_read | /tests | 100 | IOPS | 3 | 1806.42 | 104.15 | 1687.02 | 1878.57 |
| ON | rand_write | /dbfs | 100 | IOPS | 3 | 5204.05 | 332.26 | 4995.75 | 5587.22 |
| ON | rand_write | /tests | 100 | IOPS | 3 | 289.98 | 5.41 | 284.22 | 294.95 |
| ON | scale_depth | /dbfs | 1 | us | 3 | 13927.33 | 1021.89 | 12829.00 | 14850.00 |
| ON | scale_depth | /dbfs | 8 | us | 3 | 108211.33 | 1149.93 | 106885.00 | 108929.00 |
| ON | scale_depth | /tests | 1 | us | 3 | 121509.33 | 25930.16 | 103101.00 | 151164.00 |
| ON | scale_depth | /tests | 8 | us | 3 | 671915.33 | 7939.05 | 667058.00 | 681077.00 |
| ON | scale_files | /dbfs | 10 | us/file | 3 | 13883.07 | 432.22 | 13600.20 | 14380.60 |
| ON | scale_files | /dbfs | 30 | us/file | 3 | 9390.97 | 192.60 | 9191.90 | 9576.37 |
| ON | scale_files | /tests | 10 | us/file | 3 | 61564.83 | 2106.64 | 59148.80 | 63017.80 |
| ON | scale_files | /tests | 30 | us/file | 3 | 44094.78 | 1017.68 | 43480.17 | 45269.47 |
| ON | seq_read | /dbfs | 4096 | MB/s | 3 | 2.11 | 0.45 | 1.67 | 2.56 |
| ON | seq_read | /dbfs | 65536 | MB/s | 3 | 2.84 | 0.25 | 2.59 | 3.09 |
| ON | seq_read | /tests | 4096 | MB/s | 3 | 1.46 | 0.06 | 1.41 | 1.53 |
| ON | seq_read | /tests | 65536 | MB/s | 3 | 5.45 | 0.29 | 5.27 | 5.78 |
| ON | seq_write | /dbfs | 4096 | MB/s | 3 | 2.49 | 0.21 | 2.32 | 2.72 |
| ON | seq_write | /dbfs | 65536 | MB/s | 3 | 7.19 | 0.91 | 6.15 | 7.86 |
| ON | seq_write | /tests | 4096 | MB/s | 3 | 0.04 | 0.01 | 0.03 | 0.04 |
| ON | seq_write | /tests | 65536 | MB/s | 3 | 0.03 | 0.00 | 0.03 | 0.03 |

Heap OFF peak_extra_bytes=37488: n=3, mean=37488.0 B, min=37488, max=37488.
Heap OFF peak_extra_bytes=576142: n=3, mean=576142.0 B, min=576142, max=576142.
Heap ON peak_extra_bytes=1744922: n=3, mean=1744922.0 B, min=1744922, max=1744922.
Heap ON peak_extra_bytes=37488: n=3, mean=37488.0 B, min=37488, max=37488.

The ON/OFF runs use separate kernel builds and fresh persistent DBFS images. This is an end-to-end performance ablation, while the TAC selector experiment remains the direct device-write mechanism measurement.

