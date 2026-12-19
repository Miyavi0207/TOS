# D05 repeated group crash matrix

The expanded matrix was repeated three times per cell after isolating stale QEMU sessions. The six cells are group sizes 4, 8 and 16 at the data barrier and commit metadata barrier.

| group size | data barrier | commit metadata barrier |
|---:|---:|---:|
| 4 | 3/3 PASS, all OLD and no ticket | 3/3 PASS, all NEW and validated ticket |
| 8 | 3/3 PASS, all OLD and no ticket | 3/3 PASS, all NEW and validated ticket |
| 16 | 3/3 PASS, all OLD and no ticket | 3/3 PASS, all NEW and validated ticket |

Total **18/18 PASS**. Each run used fresh 16 MiB DBFS and shadow images. Raw logs and hashes are in `raw/D05-group-matrix-rep3/`.

The evidence remains within the QEMU durable-shadow model. Torn-sector injection, physical devices and larger repeat counts remain open.
