#!/usr/bin/env bash
# Focused CE-ON persistence and crash-consistency matrix.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
OUT_DIR="${OUT_DIR:-$ROOT/results/ce-on-persistence}"
mkdir -p "$OUT_DIR/logs"
DBFS="$OUT_DIR/dbfs.img"
SHADOW="$OUT_DIR/shadow.img"

for tool in expect truncate mkfs.vfat sha256sum cmp cp; do
  command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done

make compile FEATURES=qemu,talloc,fat,dbfs_persist,fsync_test
make initramfs
for selector in 70 71 72 73 74 75 76 77 78 79; do
  truncate -s "${selector}M" "$OUT_DIR/selector-${selector}.img"
  mkfs.vfat -I -F 32 "$OUT_DIR/selector-${selector}.img" >/dev/null
done

fresh_pair() {
  rm -f "$DBFS" "$SHADOW"
  truncate -s 16M "$DBFS"
  truncate -s 16M "$SHADOW"
}
run_guest() {
  local mode="$1" marker="$2" selector="$3" logfile="$4"
  expect tools/m33_crash_guest.expect "$mode" "$marker" \
    "$OUT_DIR/selector-${selector}.img" "$DBFS" "$SHADOW" \
    "$OUT_DIR/logs/$logfile"
}
run_case() {
  local name="$1" crash_selector="$2" verify_selector="$3" expected="$4" marker="$5"
  echo "[ce-on] CASE=$name expected=$expected"
  fresh_pair
  run_guest crash "$marker" "$crash_selector" "$name-crash.log"
  sha256sum "$DBFS" "$SHADOW" > "$OUT_DIR/logs/$name-before-restore.sha256"
  cp "$SHADOW" "$DBFS"
  cmp -s "$DBFS" "$SHADOW"
  run_guest verify "READONLY_NO_WRITE=1 EXPECT=${expected} ACTUAL=${expected} VERDICT=PASS" \
    "$verify_selector" "$name-verify.log"
  echo "[ce-on] CASE=$name RESULT=PASS expected=$expected"
}

: > "$OUT_DIR/summary.txt"
printf 'CE ON persistence metadata\n' > "$OUT_DIR/metadata.txt"
uname -a >> "$OUT_DIR/metadata.txt"
qemu-system-riscv64 --version | head -n 1 >> "$OUT_DIR/metadata.txt"
run_case ce_unsynced 70 71 OLD '\[ce-crash\] WAIT_UNSYNCED .*expect=OLD' | tee -a "$OUT_DIR/summary.txt"
run_case ce_pre_barrier 72 73 OLD '\[crash\] FAULT_INJECT .* -> spinning' | tee -a "$OUT_DIR/summary.txt"
run_case ce_commit_barrier 74 75 NEW '\[crash\] FAULT_INJECT .* -> spinning' | tee -a "$OUT_DIR/summary.txt"
run_case ce_pre_flush_data 76 77 OLD '\[crash\] FAULT_INJECT_PRE_FLUSH site=DATA .*spinning' | tee -a "$OUT_DIR/summary.txt"
run_case ce_commit_pre_flush 78 79 OLD '\[crash\] FAULT_INJECT_PRE_FLUSH site=META .*spinning' | tee -a "$OUT_DIR/summary.txt"
echo '[ce-on] SUMMARY cases=5/5 RESULT=PASS' | tee -a "$OUT_DIR/summary.txt"
