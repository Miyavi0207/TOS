#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="${D12_WORK_DIR:-$ROOT/work/d12-contention}"
mkdir -p "$W"
for tool in expect mkfs.vfat truncate grep; do
    command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done
test -f kernel-qemu || { echo "build kernel-qemu with fsync_test and dbfs_persist first" >&2; exit 2; }
test -f tools/initrd/initramfs.cpio.gz || { echo "missing tools/initrd/initramfs.cpio.gz" >&2; exit 2; }
rm -f -- "$W/selector.img" "$W/dbfs.img" "$W/shadow.img" "$W/d12.log"
truncate -s 143M "$W/selector.img"
truncate -s 16M "$W/dbfs.img" "$W/shadow.img"
mkfs.vfat -I -F 32 "$W/selector.img" >/dev/null
expect tools/m33_crash_guest_smp.expect verify '\[d12\].*VERDICT=PASS' \
    "$W/selector.img" "$W/dbfs.img" "$W/shadow.img" "$W/d12.log" 4
grep '\[d12\]' "$W/d12.log"
