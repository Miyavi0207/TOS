# Reproduce the current research extensions

Run from the Alien source root in WSL.

```sh
make compile FEATURES=qemu,talloc,fat,dbfs_persist,fsync_test
GROUP_MATRIX_WORK_DIR=work/group-crash-matrix-n tools/run_group_crash_matrix_n.sh
```

The script runs six isolated QEMU durable-shadow cases for group sizes 4, 8 and 16 at the data and commit metadata barriers. It preserves crash logs, verify logs and pre-restore hashes under the selected work directory.

The durable-shadow device is a repeatable fault model. It is not a physical power-loss test.
