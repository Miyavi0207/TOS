#!/usr/bin/env bash
# 生成「块设备契约测试专用盘」。
#
# 为什么单独一块盘：
#   - sdcard.img 是 FAT32 根盘，dbfs.img 是 DBFS2 的持久化后端，两者都有真实数据；
#   - 契约测试要做**破坏性多扇区写**，写错盘就是数据事故。
# 因此测试盘独立生成、带标记，内核侧按标记识别（CONTRACT_DISK_MAGIC），没有标记就不测。
#
# 用法：tools/make_contract_disk.sh [镜像路径] [大小MiB]
set -euo pipefail

IMG="${1:-tools/blkcontract.img}"
SIZE_MB="${2:-4}"

dd if=/dev/zero of="$IMG" bs=1M count="$SIZE_MB" status=none
# 扇区 0 头部打标记（20 字节），与 drivers::block_device::CONTRACT_DISK_MAGIC 一致。
printf 'ALIEN-BLK-CONTRACT-V1' | dd of="$IMG" bs=1 seek=0 conv=notrunc status=none

echo "created $IMG ($SIZE_MB MiB)"
od -A d -c -N 20 "$IMG"
