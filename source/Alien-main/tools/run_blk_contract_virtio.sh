#!/usr/bin/env bash
# 在 VirtIO 专用测试盘上跑块设备契约的**破坏性**用例（多扇区写 + 读回 + flush + 跨重启）。
#
# 两遍执行是刻意的：
#   第 1 遍  写持久性标记 → 打 stage=PERSIST_WRITTEN_RERUN_TO_VERIFY
#   第 2 遍  重启后读回标记 → 打 stage=PERSIST_OK_AFTER_REBOOT
# 同时宿主侧直接 od 镜像文件，双重确认（不依赖 guest 自述）。
#
# 不修改 Makefile、不影响 make run：本脚本自带 QEMU 参数。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

QDIR="${QDIR:-$HOME/.local/dbfs-tools-q722}"
IMG="tools/blkcontract.img"
RUNS="${RUNS:-2}"
TIMEOUT="${TIMEOUT:-45}"
FEATURES="qemu,talloc,fat,blk_contract_virtio_write"

if [ ! -f "$IMG" ]; then
    echo "== 生成测试盘 =="
    bash tools/make_contract_disk.sh "$IMG" 4
fi

echo "== 编译（features=$FEATURES）=="
PATH="$HOME/.cargo/bin:$PATH" CARGO_HOME="$HOME/.cargo" RUSTUP_HOME="$HOME/.rustup" \
    cargo build --release -p kernel --target riscv64gc-unknown-none-elf \
    --features "$FEATURES" 2>&1 | tail -3
cp target/riscv64gc-unknown-none-elf/release/kernel ./kernel-qemu

for i in $(seq 1 "$RUNS"); do
    echo "== 第 $i/$RUNS 次启动 =="
    LD_LIBRARY_PATH="$QDIR/usr/lib/x86_64-linux-gnu" timeout "$TIMEOUT" \
        "$QDIR/usr/bin/qemu-system-riscv64" -M virt -L "$QDIR/usr/share/qemu" -bios default \
        -drive file=tools/sdcard.img,if=none,format=raw,id=x0 \
        -device virtio-blk-device,drive=x0 \
        -drive file="$IMG",if=none,format=raw,id=x1 \
        -device virtio-blk-device,drive=x1 \
        -kernel kernel-qemu -nographic \
        -device virtio-net-device,netdev=net0 \
        -netdev user,id=net0,hostfwd=tcp::5555-:5555,hostfwd=udp::5555-:5555 \
        -initrd tools/initrd/initramfs.cpio.gz -append "rdinit=/init" \
        -smp 1 -m 1024M -serial mon:stdio < /dev/null \
        > "/tmp/blk-contract-run$i.log" 2>&1
    grep -E "blk-contract|blk\] WARN" "/tmp/blk-contract-run$i.log" || echo "(无 blk-contract 输出)"
done

echo "== 宿主侧镜像校验（扇区 8 = offset 4096）=="
od -A d -c -j 4096 -N 16 "$IMG"
