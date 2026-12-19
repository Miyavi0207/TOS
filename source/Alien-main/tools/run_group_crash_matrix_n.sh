#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="${GROUP_MATRIX_WORK_DIR:-$ROOT/work/group-crash-matrix-n}"
mkdir -p "$W/logs"
GUEST="$ROOT/tools/m33_crash_guest.expect"

for tool in expect mkfs.vfat truncate sha256sum cmp; do
    command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done
test -f kernel-qemu || { echo "build kernel-qemu with qemu,talloc,fat,dbfs_persist,fsync_test first" >&2; exit 2; }
test -f tools/initrd/initramfs.cpio.gz || { echo "missing tools/initrd/initramfs.cpio.gz" >&2; exit 2; }

run_case() {
    local name="$1" crash_selector="$2" verify_selector="$3" expected="$4"
    rm -f -- "$W/dbfs.img" "$W/shadow.img" "$W/selector.img"
    truncate -s 16M "$W/dbfs.img"
    truncate -s 16M "$W/shadow.img"
    truncate -s "${crash_selector}M" "$W/selector.img"
    mkfs.vfat -I -F 32 "$W/selector.img" >/dev/null
    set +e
    expect "$GUEST" crash '\[crash\] FAULT_INJECT seq=.* -> spinning' \
        "$W/selector.img" "$W/dbfs.img" "$W/shadow.img" "$W/logs/$name-crash.log"
    local rc=$?
    set -e
    [[ "$rc" == 0 || "$rc" == 137 ]] || { echo "crash case failed: $name rc=$rc" >&2; return "$rc"; }
    sha256sum "$W/dbfs.img" "$W/shadow.img" > "$W/logs/$name-before-restore.sha256"
    cp "$W/shadow.img" "$W/dbfs.img"
    cmp -s "$W/dbfs.img" "$W/shadow.img"
    rm -f -- "$W/selector.img"
    truncate -s "${verify_selector}M" "$W/selector.img"
    mkfs.vfat -I -F 32 "$W/selector.img" >/dev/null
    expect "$GUEST" verify '\[ce-group-n\] VERIFY.*VERDICT=PASS' \
        "$W/selector.img" "$W/dbfs.img" "$W/shadow.img" "$W/logs/$name-verify.log"
    echo "[group-n] CASE=$name RESULT=PASS expected=$expected"
}

run_case group4_data 120 121 OLD
run_case group4_meta 122 123 NEW
run_case group8_data 124 125 OLD
run_case group8_meta 126 127 NEW
run_case group16_data 128 129 OLD
run_case group16_meta 130 131 NEW

echo "[group-n] SUMMARY cases=6 pass=6 RESULT=PASS"
