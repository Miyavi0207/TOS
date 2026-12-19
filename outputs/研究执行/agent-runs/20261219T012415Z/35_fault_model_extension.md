# Fault-model extension audit

## Capability check

The WSL host provides `dmsetup` and `losetup` binaries, but the device-mapper kernel driver cannot be opened by the available user. `dmsetup targets` reports `open failed: Permission denied` and `Failure to communicate with kernel device-mapper driver`. Passwordless sudo is unavailable. No physical block device was exposed for a power-loss run.

## Result

The existing QEMU durable-shadow model remains the strongest reproducible fault model in this workspace. A dm-flakey or physical power-loss experiment cannot be completed without elevated block-device access or a real test device. This is recorded as a boundary rather than represented as a completed experiment.

## Paper wording

Use `QEMU durable-shadow crash model` in the abstract and evaluation section. Reserve `physical power-loss safety` for future work.
