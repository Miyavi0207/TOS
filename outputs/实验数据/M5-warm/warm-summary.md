# Warm-cache validation

Three QEMU boots were run. Each boot measured cold_tests, cold_dbfs, warm_tests, and warm_dbfs in one guest session. Warm means the second invocation after the cold invocation in the same boot. Progress lines were filtered from the statistics.

| phase | operation | path | parameter | unit | n | mean | stdev | min | max |
|---|---|---|---:|---|---:|---:|---:|---:|---:|
| cold_dbfs | latency_write | /dbfs | 100 | us/op | 3 | 17989.64 | 3501.12 | 15557.41 | 22002.36 |
| cold_dbfs | rand_read | /dbfs | 100 | IOPS | 3 | 2633.60 | 406.86 | 2176.28 | 2955.43 |
| cold_dbfs | rand_write | /dbfs | 100 | IOPS | 3 | 36.14 | 2.68 | 33.08 | 38.08 |
| cold_dbfs | scale_depth | /dbfs | 1 | us | 3 | 11275.67 | 1234.35 | 10246.00 | 12644.00 |
| cold_dbfs | scale_depth | /dbfs | 8 | us | 3 | 91018.33 | 5551.22 | 86486.00 | 97210.00 |
| cold_dbfs | scale_files | /dbfs | 10 | us/file | 3 | 55050.43 | 6628.16 | 50734.90 | 62682.20 |
| cold_dbfs | scale_files | /dbfs | 30 | us/file | 3 | 54852.76 | 8596.17 | 48305.53 | 64587.37 |
| cold_dbfs | seq_read | /dbfs | 4096 | MB/s | 3 | 2.37 | 0.41 | 1.91 | 2.71 |
| cold_dbfs | seq_read | /dbfs | 65536 | MB/s | 3 | 2.56 | 0.30 | 2.23 | 2.83 |
| cold_dbfs | seq_write | /dbfs | 4096 | MB/s | 3 | 0.02 | 0.01 | 0.02 | 0.03 |
| cold_dbfs | seq_write | /dbfs | 65536 | MB/s | 3 | 0.02 | 0.00 | 0.02 | 0.02 |
| cold_tests | latency_write | /tests | 100 | us/op | 3 | 1799.19 | 116.88 | 1669.96 | 1897.51 |
| cold_tests | rand_read | /tests | 100 | IOPS | 3 | 1375.29 | 93.50 | 1287.35 | 1473.51 |
| cold_tests | rand_write | /tests | 100 | IOPS | 3 | 259.44 | 16.93 | 242.82 | 276.66 |
| cold_tests | scale_depth | /tests | 1 | us | 3 | 124476.00 | 11950.73 | 113174.00 | 136984.00 |
| cold_tests | scale_depth | /tests | 8 | us | 3 | 738985.33 | 68850.61 | 668892.00 | 806522.00 |
| cold_tests | scale_files | /tests | 10 | us/file | 3 | 70027.80 | 4408.82 | 66144.20 | 74820.20 |
| cold_tests | scale_files | /tests | 30 | us/file | 3 | 48667.08 | 2101.10 | 46321.93 | 50378.03 |
| cold_tests | seq_read | /tests | 4096 | MB/s | 3 | 1.24 | 0.05 | 1.19 | 1.28 |
| cold_tests | seq_read | /tests | 65536 | MB/s | 3 | 5.21 | 0.68 | 4.42 | 5.62 |
| cold_tests | seq_write | /tests | 4096 | MB/s | 3 | 0.03 | 0.01 | 0.02 | 0.03 |
| cold_tests | seq_write | /tests | 65536 | MB/s | 3 | 0.03 | 0.00 | 0.03 | 0.03 |
| warm_dbfs | latency_write | /dbfs | 100 | us/op | 3 | 22278.93 | 9561.34 | 15828.75 | 33263.89 |
| warm_dbfs | rand_read | /dbfs | 100 | IOPS | 3 | 1812.05 | 611.61 | 1106.10 | 2182.02 |
| warm_dbfs | rand_write | /dbfs | 100 | IOPS | 3 | 30.36 | 9.79 | 19.11 | 36.92 |
| warm_dbfs | scale_depth | /dbfs | 1 | us | 3 | 1477.67 | 371.09 | 1161.00 | 1886.00 |
| warm_dbfs | scale_depth | /dbfs | 8 | us | 3 | 21836.00 | 1996.68 | 19635.00 | 23531.00 |
| warm_dbfs | scale_files | /dbfs | 10 | us/file | 3 | 18569.70 | 1417.24 | 17104.30 | 19933.30 |
| warm_dbfs | scale_files | /dbfs | 30 | us/file | 3 | 17538.70 | 253.54 | 17336.53 | 17823.17 |
| warm_dbfs | seq_read | /dbfs | 4096 | MB/s | 3 | 1.56 | 0.65 | 0.84 | 2.11 |
| warm_dbfs | seq_read | /dbfs | 65536 | MB/s | 3 | 1.93 | 0.77 | 1.04 | 2.40 |
| warm_dbfs | seq_write | /dbfs | 4096 | MB/s | 3 | 0.03 | 0.01 | 0.02 | 0.03 |
| warm_dbfs | seq_write | /dbfs | 65536 | MB/s | 3 | 0.02 | 0.01 | 0.01 | 0.02 |
| warm_tests | latency_write | /tests | 100 | us/op | 3 | 2378.47 | 958.52 | 1680.23 | 3471.30 |
| warm_tests | rand_read | /tests | 100 | IOPS | 3 | 1196.02 | 516.60 | 599.65 | 1505.62 |
| warm_tests | rand_write | /tests | 100 | IOPS | 3 | 222.41 | 65.73 | 147.16 | 268.56 |
| warm_tests | scale_depth | /tests | 1 | us | 3 | 787.67 | 466.64 | 418.00 | 1312.00 |
| warm_tests | scale_depth | /tests | 8 | us | 3 | 1429.67 | 786.08 | 817.00 | 2316.00 |
| warm_tests | scale_files | /tests | 10 | us/file | 3 | 3448.67 | 1534.37 | 2460.50 | 5216.30 |
| warm_tests | scale_files | /tests | 30 | us/file | 3 | 3234.09 | 1262.78 | 2408.67 | 4687.77 |
| warm_tests | seq_read | /tests | 4096 | MB/s | 3 | 1.29 | 0.27 | 1.01 | 1.54 |
| warm_tests | seq_read | /tests | 65536 | MB/s | 3 | 5.06 | 0.58 | 4.69 | 5.73 |
| warm_tests | seq_write | /tests | 4096 | MB/s | 3 | 0.03 | 0.00 | 0.03 | 0.03 |
| warm_tests | seq_write | /tests | 65536 | MB/s | 3 | 0.03 | 0.00 | 0.03 | 0.03 |

Heap cold_dbfs: n=3, mean=576142.0 B, min=576142, max=576142.

Heap cold_tests: n=3, mean=37488.0 B, min=37488, max=37488.

Heap warm_dbfs: n=3, mean=574726.0 B, min=574726, max=574726.

Heap warm_tests: n=3, mean=6552.0 B, min=6552, max=6552.

This is a same-boot cache and metadata reuse probe in QEMU. It is not a physical-device cache benchmark, and cold and warm phases still execute the complete dbfs_perf workload.

