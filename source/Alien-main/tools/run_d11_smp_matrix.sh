#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="${D11_MATRIX_WORK_DIR:-$ROOT/work/d11-smp-matrix}"
mkdir -p "$W/logs"
for tool in expect mkfs.vfat truncate grep; do
    command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done
test -f kernel-qemu || { echo "build kernel-qemu with fsync_test and dbfs_persist first" >&2; exit 2; }
test -f tools/initrd/initramfs.cpio.gz || { echo "missing tools/initrd/initramfs.cpio.gz" >&2; exit 2; }

run_one() {
    local name="$1" smp="$2"
    local selector="$W/${name}-selector.img"
    local dbfs="$W/${name}-dbfs.img"
    local shadow="$W/${name}-shadow.img"
    local log="$W/logs/${name}.log"
    rm -f -- "$selector" "$dbfs" "$shadow" "$log"
    truncate -s 142M "$selector"
    truncate -s 16M "$dbfs" "$shadow"
    mkfs.vfat -I -F 32 "$selector" >/dev/null
    expect tools/m33_crash_guest_smp.expect verify '\[d11\].*VERDICT=PASS' \
        "$selector" "$dbfs" "$shadow" "$log" "$smp"
    grep '\[d11\] smp_expected' "$log"
}

run_one smp2_r1 2
run_one smp2_r2 2
run_one smp2_r3 2
run_one smp4_r1 4

echo '[d11-matrix] SUMMARY'
grep '\[d11\] smp_expected' "$W"/logs/*.log
