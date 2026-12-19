#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="${D08_WORK_DIR:-$ROOT/work/d08-overlap}"
mkdir -p "$W"
for tool in expect mkfs.vfat truncate; do
    command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done
test -f kernel-qemu || { echo "build kernel-qemu with qemu,talloc,fat,dbfs_persist,fsync_test first" >&2; exit 2; }
test -f tools/initrd/initramfs.cpio.gz || { echo "missing tools/initrd/initramfs.cpio.gz" >&2; exit 2; }
truncate -s 137M "$W/selector.img"
mkfs.vfat -I -F 32 "$W/selector.img" >/dev/null
truncate -s 16M "$W/dbfs.img" "$W/shadow.img"
expect tools/m33_crash_guest.expect verify '\[d08\].*VERDICT=PASS' \
    "$W/selector.img" "$W/dbfs.img" "$W/shadow.img" "$W/d08.log"
grep '\[d08\]' "$W/d08.log"
