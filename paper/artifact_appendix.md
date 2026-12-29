# Artifact Appendix

## Artifact contents

- `source/Alien-main` contains Alien, DBFS2, patched dependencies, kernel probes, and build files.
- `tools/run_m33_crash_matrix.sh` runs the CE and JammDB crash matrix.
- `tools/run_d15_phase_repeats.sh` runs five D09 repeats for CE_GROUP and CE_PER_INODE.
- `tools/run_d15_smp4_stability.sh` compiles with `SMP=4` and runs three repetitions per mode.
- `tools/run_external_fs_baseline.py` accepts multiple filesystem roots and emits JSON summaries.
- `outputs/研究执行/agent-runs/20261219T012415Z` stores reports and raw logs.

## Build

Use the WSL Rust nightly toolchain.

```bash
cd source/Alien-main
SMP=2 cargo build --release -p kernel \
  --target riscv64gc-unknown-none-elf \
  --features qemu,talloc,fat,dbfs_selftest,dbfs_persist,fsync_test,ce_default_on
cp target/riscv64gc-unknown-none-elf/release/kernel kernel-qemu
```

For SMP4 experiments, replace `SMP=2` with `SMP=4` and use QEMU `-smp 4`. The generated `CPU_NUM` must match the QEMU hart count.

## Crash matrix

```bash
bash tools/run_m33_crash_matrix.sh
```

The script creates fresh selector and DBFS images, runs crash selectors, restores the durable shadow, and checks OLD/NEW and ticket markers after reboot.

## Phase timing repeats

```bash
bash tools/run_d15_phase_repeats.sh
```

The script produces five new images per mode under `work/d15-phase-repeats/logs`. It records end-to-end latency, flushes, write requests, and the `lock`, `build`, and `commit` stage counters.

## SMP4 stability

```bash
bash tools/run_d15_smp4_stability.sh
```

The script compiles with `SMP=4`, runs three fresh-image tests per mode, and checks four ready workers, four completed workers, and uniform NEW recovery.

## External filesystem reference

```bash
python3 tools/run_external_fs_baseline.py \
  --root /tmp/tos-ext4 --label wsl-ext4 \
  --root /mnt/c/tos-ntfs --label wsl-ntfs \
  --rounds 10
```

The current artifact records WSL ext4 and the Windows NTFS path. XFS and FAT32 loop-image runs require WSL loop and mount privileges. The artifact reports that boundary explicitly.

## Expected evidence

- CE crash matrix reports PASS with OLD or NEW and no MIXED outcome.
- D09 group mode reports 2 flushes and 85 low-level write requests.
- D09 per-inode mode reports 18 flushes and 108 low-level write requests.
- D15 SMP4 reports three PASS runs for each mode.
- External reference output contains 40 samples per root for ten rounds and four callers.

## Environment boundary

The crash model is QEMU durable-shadow. It is suitable for deterministic barrier-point testing. It does not establish physical power-loss behavior. The artifact now includes a buildable FUSE3 adapter and a basic smoke test, while a formal pjdfstest pass rate and the privilege-sensitive cases still require a root-capable Linux userspace mount environment.
