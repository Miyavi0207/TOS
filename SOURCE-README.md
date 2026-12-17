# Alien / DBFS2 源码补充说明

此前仓库主要上传了实验输出和补丁包。这次补充了 `source/Alien-main/` 源码快照，方便检查 Alien、DBFS2 和测试程序本身。

代码目录说明见 [`source/README.md`](source/README.md)。实验数据仍在 [`outputs/实验数据/README.md`](outputs/实验数据/README.md)。

快照排除了构建产物、QEMU 镜像、内核二进制、busybox 副本和测试二进制。需要生成运行镜像时，请在 WSL 中按源码目录的 Makefile 和输出报告执行构建命令。
