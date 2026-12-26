# 构建与 QEMU 结果

BusyBox 使用静态配置构建成功。由于项目定制的 `alien_riscv64_defconfig` 和 musl 前缀在当前工作树中缺失，构建采用现有 RISC-V musl 工具链和最小 initramfs。QEMU 使用 kernel-qemu、FAT sdcard 和 DBFS 镜像启动。

已观察到的成功阶段包括 kernel boot、两个 virtio block device、DBFS mount、initrd population，以及全部 DBFS2 selftest 项目。终止前的完整 shell 路径在 `kernel/src/task/mod.rs:46` 断言 `data.len() > 0` 处停止。这个断言阻止了把本轮结果宣称为完整 QEMU 回归通过。

本轮环境无法重新调用 WSL，因此新增 syscall 的目标三元组 check 需要在 Linux/WSL 恢复后重跑。
