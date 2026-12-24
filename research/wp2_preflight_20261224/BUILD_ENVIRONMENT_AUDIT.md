# BUILD_ENVIRONMENT_AUDIT

## Re-run evidence in repository

- `outputs/研究执行/WP2-基线审计-20261224/build.log` records `make compile FEATURES=qemu,talloc,fat,dbfs_persist,dbfs_selftest` completing the kernel release build and producing `kernel-qemu`.
- `outputs/研究执行/WP2-基线审计-20261224/initramfs.log` records the failed initramfs prerequisite check.

## Blocked items

- BusyBox does not contain `configs/alien_riscv64_defconfig`.
- `riscv64-linux-musl-gcc` is not on PATH.
- No initramfs was generated.
- QEMU was not booted and DBFS selftest was not run in this audit.

## Gate separation

Kernel build: `PASS`.
Initramfs: `BLOCKED`.
QEMU boot: `UNVERIFIED`.
DBFS selftest in QEMU: `UNVERIFIED`.

The presence of `kernel-qemu` is not treated as a boot result.
