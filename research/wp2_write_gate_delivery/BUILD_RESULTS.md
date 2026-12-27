# 构建与 QEMU 结果

BusyBox 使用静态配置构建成功。由于项目定制的 `alien_riscv64_defconfig` 和 musl 前缀在当前工作树中缺失，构建采用 D 盘上的 RISC-V musl 工具链和最小 initramfs。QEMU 使用 kernel-qemu、FAT sdcard 和 DBFS 镜像启动。

已观察到的成功阶段包括 kernel boot、两个 virtio block device、DBFS mount、initrd population、全部 DBFS2 selftest 项目、`/tests/init` 启动和 Alien OS Shell。补齐 `/tests/init` 与 `/tests/bash` 后，shell gate 已通过，日志中没有 `panic` 或 `assertion failed`。

测试内核已启用 `fsync_test`，M33 durable-shadow 回归 21/21 PASS。正式 C4–C7、E1–E6 仍未运行。
