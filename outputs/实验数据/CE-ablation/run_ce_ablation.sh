#!/usr/bin/env bash
# Repeat the existing TAC-1 CE-off/CE-on commit-shape probes.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
RUNS="${RUNS:-3}"
OUT_DIR="${OUT_DIR:-$ROOT/results/ce-ablation}"
mkdir -p "$OUT_DIR/logs"
DBFS="$OUT_DIR/dbfs.img"
SHADOW="$OUT_DIR/shadow.img"

for tool in expect truncate mkfs.vfat; do
  command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done

make compile FEATURES=qemu,talloc,fat,dbfs_persist,fsync_test
make initramfs

for selector in 58 59; do
  rm -f "$OUT_DIR/selector-${selector}.img"
  truncate -s "${selector}M" "$OUT_DIR/selector-${selector}.img"
  mkfs.vfat -I -F 32 "$OUT_DIR/selector-${selector}.img" >/dev/null
done

run_probe() {
  local selector="$1" run_id="$2"
  rm -f "$DBFS" "$SHADOW"
  truncate -s 16M "$DBFS"
  truncate -s 16M "$SHADOW"
  expect tools/m33_crash_guest.expect verify '\[m1\] DONE' \
    "$OUT_DIR/selector-${selector}.img" "$DBFS" "$SHADOW" \
    "$OUT_DIR/logs/sel-${selector}-run-${run_id}.log"
}

: > "$OUT_DIR/metrics.csv"
printf 'CE ablation metadata\n' > "$OUT_DIR/metadata.txt"
printf 'runs_per_selector=%s\n' "$RUNS" >> "$OUT_DIR/metadata.txt"
uname -a >> "$OUT_DIR/metadata.txt"
qemu-system-riscv64 --version | head -n 1 >> "$OUT_DIR/metadata.txt"
for run_id in $(seq 1 "$RUNS"); do
  echo "[ce-ablation] run=$run_id/$RUNS selector=58 mode=CE_OFF"
  run_probe 58 "$run_id"
  echo "[ce-ablation] run=$run_id/$RUNS selector=59 mode=CE_ON"
  run_probe 59 "$run_id"
done
for log in "$OUT_DIR"/logs/*.log; do
  selector=$(basename "$log" | cut -d- -f2)
  run_id=$(basename "$log" | sed -E 's/.*run-([0-9]+)\.log/\1/')
  mode=CE_ON
  [ "$selector" = 58 ] && mode=CE_OFF
  awk -v selector="$selector" -v run="$run_id" -v mode="$mode" '
    /\[tac\] (58|59) (GATE|RESULT)/ { print "selector=" selector ",run=" run ",mode=" mode "," $0 }
    /\[tac\] (58|59) (WRITE_PHASE|COMMIT)/ { print "selector=" selector ",run=" run ",mode=" mode "," $0 }
  ' "$log" >> "$OUT_DIR/metrics.csv"
done
echo "[ce-ablation] RESULT=PASS runs_per_selector=$RUNS metrics=$OUT_DIR/metrics.csv"
