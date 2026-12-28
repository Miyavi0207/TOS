# WSL Linux 文件系统构建

Windows 盘上的项目目录适合保存源码和结果。cargo 编译时会频繁访问大量小文件，直接在 `/mnt/d` 构建会触发 WSL 的性能提示。

本项目的 Ubuntu 根文件系统位于 `D:\wsl\Ubuntu\ext4.vhdx`，因此 Linux 工作副本不会占用 C 盘。同步和构建脚本为 `source/Alien-main/tools/sync_and_build_wsl_linux.sh`。

在 WSL Ubuntu 中运行

```bash
bash /mnt/d/Codex/2026-12-16/acm-transactions-on-storage-tos/github-tos/source/Alien-main/tools/sync_and_build_wsl_linux.sh
```

脚本会把 D 盘主副本同步到 `/home/pinxiu/tos-build`，把 Cargo 产物写到 `/home/pinxiu/tos-target`，临时文件写到 `/home/pinxiu/tmp`。这些路径都在 D 盘背后的 WSL ext4 虚拟磁盘中。
