# QEMU boot summary

## First run

`qemu_boot_smoke.log` shows that the existing `kernel-qemu` was built with
`dbfs_persist`, but the first invocation omitted the second virtio disk. The
kernel stopped with the expected configuration diagnostic asking for
`tools/dbfs.img`.

## Persistent run

`qemu_boot_persist.log` attaches `tools/dbfs.img` with the Makefile's persistent
configuration. QEMU reached Alien initialization, mounted the initrd, started
the block device, and completed the M1 probe. The run was bounded by a 60-second
timeout and ended with signal 15.

For the next attempt, the compiled `dbfs_group_e2e` runner and `group_e2e`
binary were installed into the D: FAT image. The guest still produced no
user-process result before the bounded run was stopped, so the U-mode test is
recorded as **not executed** rather than PASS. The remaining issue is the guest
init/task launch path, not the Rust build of the test artifact.

This is a boot-environment result, not a P0-4 E2E pass.
