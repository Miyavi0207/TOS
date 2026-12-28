#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="${E1_E6_MATRIX_WORK_DIR:-/mnt/d/Codex/outputs/e1-e6-errno-matrix-20261229}"
REPEATS="${REPEATS:-3}"
mkdir -p "$W/logs"
GUEST="$ROOT/tools/m33_crash_guest.expect"

for tool in expect mkfs.vfat truncate sha256sum; do
    command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done
test -f kernel-qemu || { echo "missing kernel-qemu" >&2; exit 2; }
test -f tools/initrd/initramfs.cpio.gz || { echo "missing initramfs" >&2; exit 2; }

run_case() {
    local repeat="$1"
    local run_name="e1_e6_errno-r${repeat}"
    rm -f -- "$W/dbfs.img" "$W/shadow.img" "$W/selector.img"
    truncate -s 16M "$W/dbfs.img"
    truncate -s 16M "$W/shadow.img"
    truncate -s 89M "$W/selector.img"
    mkfs.vfat -I -F 32 "$W/selector.img" >/dev/null
    expect "$GUEST" verify '\[pb89\] SUMMARY pass=10 fail=0 cases=10 RESULT=PASS' \
        "$W/selector.img" "$W/dbfs.img" "$W/shadow.img" "$W/logs/$run_name.log"
    sha256sum "$W/logs/$run_name.log" "$W/dbfs.img" "$W/shadow.img" \
        > "$W/logs/$run_name.sha256"
    echo "[e1-e6] CASE=$run_name RESULT=PASS E1-E6=PASS"
}

for repeat in $(seq 1 "$REPEATS"); do
    run_case "$repeat"
done

echo "[e1-e6] SUMMARY repeats=$REPEATS result=PASS E1-E6=PASS"
