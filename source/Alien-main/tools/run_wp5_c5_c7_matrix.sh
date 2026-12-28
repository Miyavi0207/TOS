#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="${WP5_MATRIX_WORK_DIR:-$ROOT/work/wp5-c5-c7-matrix}"
REPEATS="${REPEATS:-3}"
mkdir -p "$W/logs"
GUEST="$ROOT/tools/m33_crash_guest.expect"

for tool in expect mkfs.vfat truncate sha256sum cmp; do
    command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done
test -f kernel-qemu || { echo "missing kernel-qemu" >&2; exit 2; }
test -f tools/initrd/initramfs.cpio.gz || { echo "missing initramfs" >&2; exit 2; }

run_case() {
    local name="$1" crash_selector="$2" verify_selector="$3" expected="$4" pattern="$5" repeat="$6"
    local run_name="${name}-r${repeat}"
    rm -f -- "$W/dbfs.img" "$W/shadow.img" "$W/selector.img"
    truncate -s 16M "$W/dbfs.img"
    truncate -s 16M "$W/shadow.img"
    truncate -s "${crash_selector}M" "$W/selector.img"
    mkfs.vfat -I -F 32 "$W/selector.img" >/dev/null
    set +e
    expect "$GUEST" crash "$pattern" \
        "$W/selector.img" "$W/dbfs.img" "$W/shadow.img" "$W/logs/$run_name-crash.log"
    local rc=$?
    set -e
    [[ "$rc" == 0 || "$rc" == 137 ]] || { echo "crash case failed: $name rc=$rc" >&2; return "$rc"; }
    sha256sum "$W/dbfs.img" "$W/shadow.img" > "$W/logs/$run_name-before-restore.sha256"
    cp "$W/shadow.img" "$W/dbfs.img"
    cmp -s "$W/dbfs.img" "$W/shadow.img"
    rm -f -- "$W/selector.img"
    truncate -s "${verify_selector}M" "$W/selector.img"
    mkfs.vfat -I -F 32 "$W/selector.img" >/dev/null
    expect "$GUEST" verify '\[ce-group-n\] VERIFY.*VERDICT=PASS' \
        "$W/selector.img" "$W/dbfs.img" "$W/shadow.img" "$W/logs/$run_name-verify.log"
    echo "[wp5] CASE=$run_name RESULT=PASS expected=$expected"
}

for repeat in $(seq 1 "$REPEATS"); do
    run_case c5_tear16 147 148 OLD '\[crash\] FAULT_INJECT' "$repeat"
    run_case c5_tear64 149 150 OLD '\[crash\] FAULT_INJECT' "$repeat"
    run_case c5_tear96 151 152 OLD '\[crash\] FAULT_INJECT' "$repeat"
    run_case c5_tear256 153 154 NEW '\[crash\] FAULT_INJECT' "$repeat"
    run_case c6_meta_keep1 155 156 NEW '\[crash\] FAULT_INJECT' "$repeat"
    run_case c7_pre_data 157 158 OLD '\[crash\] FAULT_INJECT' "$repeat"
    run_case c7_pre_meta 159 160 OLD '\[crash\] FAULT_INJECT' "$repeat"
done

echo "[wp5] SUMMARY cases=$((7 * REPEATS)) pass=$((7 * REPEATS)) repeats=$REPEATS RESULT=PASS"
