# External filesystem reference baseline

## Protocol

The same four-caller pattern was implemented in Python. Four processes each write two 4 KiB files and call `fsync` on both files after a common barrier. Ten rounds produce 40 commit-phase samples per backend.

## Results

| backend | root | samples | mean us | p50 us | p95 us | min us | max us |
|---|---|---:|---:|---:|---:|---:|---:|
| WSL ext4 | `/tmp` | 40 | 22.51 | 19.11 | 46.29 | 11.93 | 56.63 |
| Windows NTFS through WSL | `/mnt/c` | 40 | 1979.09 | 1894.84 | 2696.28 | 1441.80 | 2860.65 |

## Interpretation

These runs provide an independent reference for ordinary per-file fsync behavior outside Alien. They are not a direct replacement for a Linux ext4 or FAT32 kernel comparison because WSL ext4 and the `/mnt/c` 9P/NTFS path have different caching and virtualization layers. The result is included to show that the Alien QEMU latency numbers should be interpreted as guest-stack measurements rather than host filesystem throughput.

## Reproducibility

Script: `source/Alien-main/tools/run_external_fs_baseline.py`

The script records fresh files, four processes, a common barrier, two fsync calls per process, ten rounds, and p50/p95 summaries.
