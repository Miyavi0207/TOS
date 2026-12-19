#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
RUNS="${RUNS:-3}"
W="${D09_WORK_DIR:-$ROOT/work/d09-application-workload}"
mkdir -p "$W/logs"
GUEST="$ROOT/tools/m33_crash_guest.expect"

for tool in expect mkfs.vfat truncate; do
    command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done
test -f kernel-qemu || { echo "build kernel-qemu with qemu,talloc,fat,dbfs_persist,fsync_test first" >&2; exit 2; }
test -f tools/initrd/initramfs.cpio.gz || { echo "missing tools/initrd/initramfs.cpio.gz" >&2; exit 2; }

for run in $(seq 1 "$RUNS"); do
    for selector in 134 135 136; do
        rm -f -- "$W/selector-${selector}.img" "$W/dbfs-${run}-${selector}.img" "$W/shadow-${run}-${selector}.img"
        truncate -s "${selector}M" "$W/selector-${selector}.img"
        mkfs.vfat -I -F 32 "$W/selector-${selector}.img" >/dev/null
        truncate -s 16M "$W/dbfs-${run}-${selector}.img"
        truncate -s 16M "$W/shadow-${run}-${selector}.img"
        expect "$GUEST" verify '\[d09\].*VERDICT=PASS' \
            "$W/selector-${selector}.img" "$W/dbfs-${run}-${selector}.img" \
            "$W/shadow-${run}-${selector}.img" "$W/logs/run-${run}-sel-${selector}.log"
    done
done

echo "[d09-runner] PASS runs=$RUNS selectors=134,135,136 logs=$W/logs"
