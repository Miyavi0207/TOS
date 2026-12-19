#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="${D13_WORK_DIR:-$ROOT/work/d13-concurrent-baseline}"
mkdir -p "$W/logs"
for tool in expect mkfs.vfat truncate grep; do
    command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done
test -f kernel-qemu || { echo "build kernel-qemu with fsync_test and dbfs_persist first" >&2; exit 2; }
test -f tools/initrd/initramfs.cpio.gz || { echo "missing tools/initrd/initramfs.cpio.gz" >&2; exit 2; }

run_one() {
    local name="$1" selector_mib="$2"
    local selector="$W/${name}-selector.img"
    local dbfs="$W/${name}-dbfs.img"
    local shadow="$W/${name}-shadow.img"
    local log="$W/logs/${name}.log"
    rm -f -- "$selector" "$dbfs" "$shadow" "$log"
    truncate -s "${selector_mib}M" "$selector"
    truncate -s 16M "$dbfs" "$shadow"
    mkfs.vfat -I -F 32 "$selector" >/dev/null
    expect tools/m33_crash_guest_smp.expect verify '\[d12\].*VERDICT=PASS' \
        "$selector" "$dbfs" "$shadow" "$log" 2
    grep '\[d12\]' "$log"
}

run_one ce_group_disjoint 145
run_one ce_per_inode_disjoint 146
echo '[d13] SUMMARY'
grep '\[d12\] mode=' "$W"/logs/*.log
