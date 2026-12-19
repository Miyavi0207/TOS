# Evidence re-audit for D05, D07, D10

Date: 2026-12-19 UTC

## D05 crash matrix coverage

The existing M3-3 artifacts are internally consistent and preserve raw serial logs plus pre-restore SHA-256 pairs. The matrix currently has five CE single-inode hard-cut points (`ce_unsynced`, `ce_pre_barrier`, `ce_commit_barrier`, `ce_pre_flush`, `ce_commit_pre_flush`) and two cross-inode group points (`cross_inode_data_barrier`, `cross_inode_commit_barrier`). The reported results are 5/5 CE and 2/2 cross-inode group checks. The group test uses two inodes, one execution per fault point.

The evidence does not yet cover the plan's target dimensions of 4, 8, and 16 inodes, repeated trials per point, random write placement, or sector/torn-write injection. The current oracle is a QEMU durable-shadow model. It does not establish physical power-loss behavior, controller cache behavior, or media reordering.

The existing multi-key transaction matrix is stronger than a single-key check because it accepts only `OLD_PAIR` or `NEW_PAIR` after recovery. It still uses one run per point and one JammDB transaction, so it does not establish Alien-level multi-syscall transaction semantics.

## D07 benchmark evidence

`outputs/实验数据/CE-ablation/ce-summary.csv` contains 3 runs per selector. CE_OFF reports 8 commits, 311,808 bytes, 609 sectors, 97 write requests, and 16 flushes per run. CE_ON reports 1 commit, 39,424 bytes, 77 sectors, 13 write requests, and 2 flushes per run. This is a useful commit-shape ablation, but it is a microprobe rather than a representative application workload.

`outputs/实验数据/CE-e2e/ce-e2e-summary.csv` contains 3 OFF and 3 ON runs with the same `/dbfs` and `/tests` benchmark suite. The `/dbfs` random-write mean is 36.1567 IOPS OFF and 5204.0467 IOPS ON. `/dbfs` write latency is 14935.4767 us/op OFF and 206.1467 us/op ON. These values show a large CE-ON effect, but the current run set is small and the magnitude needs validation against a fair `CE_PER_INODE` baseline, warm/cold state, identical image preparation, and an application-level workload.

`M5-30` has 30 runs for the DBFS versus FAT comparison, with all listed metrics at runs=30. It is useful for storage-stack characterization but it is not a CE_OFF versus CE_ON controlled experiment. `M5-warm` has 3 runs per phase and is explicitly a reuse probe, not an independent cold-boot sample.

The benchmark scripts record QEMU version, `uname`, metrics, and completion markers. They do not record a complete commit hash in every run directory, CPU pinning, host load, or a cryptographic image identity. Add run metadata and a machine-readable result status before using these values as final paper numbers.

## D10 harness correctness

Strengths

- `run_tos_bench_repeated.sh` uses `set -euo pipefail`, checks required tools, rebuilds the kernel and user app, creates fresh images per run, waits for explicit benchmark completion, and requires the completion marker with `grep`.
- `run_ce_on_persistence.sh` waits for the intended crash marker, saves primary/shadow hashes before restore, restores the shadow, and runs a read-only oracle.
- The M3-3 summary correctly warns that the expect wrapper's PTY exit status is not sufficient and that guest PASS markers are the authority.

Remaining harness risks

- The expect wrappers have fixed timeouts and do not emit a canonical per-case exit status independent of PTY closure.
- Performance extraction is line-oriented and does not fail if one metric class is absent as long as the overall completion marker exists. Add expected metric cardinality checks.
- Fresh DBFS images are created, but the benchmark does not prove the same input data and directory state across OFF and ON beyond the script path. Record image SHA-256 and a workload manifest.
- No host load, CPU affinity, thermal state, or SMP setting is captured. Record guest vCPU, host CPU model, and background load.
- `CE-ablation` parses raw logs into metrics but does not independently verify all expected selector gates before emitting a summary. Add a strict selector/run completeness gate.

## Required next experiments

1. Extend cross-inode group crash cases to 2, 4, 8, and 16 inodes, with at least 10 repetitions per point and explicit counts of mixed old/new recovery outcomes.
2. Add torn-sector or partial-write injection at data and commit metadata boundaries. Report accepted outcomes and any UNKNOWN state separately.
3. Implement the fair `CE_PER_INODE` versus `CE_GROUP` benchmark with equal payload, equal inode count, equal image preparation, cold and warm phases, and at least 10 runs per cell.
4. Add an application workload that maps one logical operation to writes on multiple DBFS inodes, then verifies all-or-none recovery after crash.
5. Harden the harness with expected metric counts, image hashes, source revision, guest vCPU/SMP, and a canonical result file. Preserve raw logs unchanged.

## Audit conclusion

The current evidence supports a bounded claim that the prototype co-publishes two inode epochs and a decision ticket in one JammDB commit under the QEMU durable-shadow model. It does not yet support a general claim of database-like transaction semantics for arbitrary Alien syscalls, nor a statistical performance claim for the final paper.
