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
timeout and ended with signal 15. It did not yet execute the new user-mode
`dbfs_group_syscall_e2e` program because that binary has not been installed into
the boot disk's `/tests` image.

This is a boot-environment result, not a P0-4 E2E pass.
