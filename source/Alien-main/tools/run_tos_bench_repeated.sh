#!/usr/bin/env bash
# Run repeatable cold-boot performance measurements without sudo mount.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
RUNS="${RUNS:-3}"
OUT_DIR="${OUT_DIR:-$ROOT/results/tos-repeated/$(date -u +%Y%m%dT%H%M%SZ)}"
mkdir -p "$OUT_DIR/logs"
TESTS_IMG="$OUT_DIR/tests.img"
DBFS_IMG="$OUT_DIR/dbfs.img"
TARGET="$ROOT/target/riscv64gc-unknown-none-elf/release"

for tool in expect truncate mkfs.fat mcopy grep awk; do
  command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done

FEATURES="${FEATURES:-qemu,talloc,fat,dbfs_persist}"
make compile FEATURES="$FEATURES"
make -C user/apps build BUILD_CRATES='init dbfs_perf'

prepare_tests_image() {
  rm -f -- "$TESTS_IMG"
  truncate -s 72M "$TESTS_IMG"
  mkfs.fat -F 32 "$TESTS_IMG" >/dev/null
  mcopy -o -i "$TESTS_IMG" "$TARGET/init" ::/init
  mcopy -o -i "$TESTS_IMG" "$TARGET/dbfs_perf" ::/dbfs_perf
  for f in tests/testbin-second-stage/*; do
    [ -f "$f" ] && mcopy -o -i "$TESTS_IMG" "$f" ::/ >/dev/null || true
  done
}

run_one() {
  local run_id="$1" log="$OUT_DIR/logs/run-${run_id}.serial.log"
  rm -f -- "$DBFS_IMG"
  truncate -s 16M "$DBFS_IMG"
  prepare_tests_image
  cat > "$OUT_DIR/run-${run_id}.expect" <<EOF
set timeout 240
log_file -noappend $log
spawn make fake_run IMG=$TESTS_IMG NET=n DBFS_PERSIST=y DBFS_IMG=$DBFS_IMG
expect {
  -re {Alien.*#\s*\$} { send -- "cd /tests\\r" }
  timeout { puts "TIMEOUT shell"; exit 2 }
  eof { puts "EOF before shell"; exit 3 }
}
expect {
  -re {Alien.*tests.*#\s*\$} { send -- "./dbfs_perf /tests\\r" }
  timeout { puts "TIMEOUT tests"; exit 4 }
  eof { puts "EOF before tests"; exit 5 }
}
expect {
  -re {DBFS2.*性能基准完成} { send -- "./dbfs_perf /dbfs\\r" }
  timeout { puts "TIMEOUT FAT benchmark"; exit 6 }
  eof { puts "EOF before DBFS benchmark"; exit 7 }
}
expect {
  -re {DBFS2.*性能基准完成} { send -- "\\001x" }
  timeout { puts "TIMEOUT DBFS benchmark"; exit 8 }
  eof { puts "EOF before exit"; exit 9 }
}
expect eof
EOF
  expect "$OUT_DIR/run-${run_id}.expect"
  grep -q 'DBFS2.*性能基准完成' "$log"
  grep -E '^(PERF,(seq|rand|latency|scale)|HEAPSTATS,peak_extra)' "$log" \
    | sed "s/^/run=${run_id},/" >> "$OUT_DIR/metrics.csv"
}

: > "$OUT_DIR/metrics.csv"
printf 'run metadata\n' > "$OUT_DIR/metadata.txt"
printf 'runs=%s\n' "$RUNS" >> "$OUT_DIR/metadata.txt"
uname -a >> "$OUT_DIR/metadata.txt"
qemu-system-riscv64 --version | head -n 1 >> "$OUT_DIR/metadata.txt"
for run_id in $(seq 1 "$RUNS"); do
  echo "[tos-repeat] run=$run_id/$RUNS"
  run_one "$run_id"
done
echo "[tos-repeat] RESULT=PASS runs=$RUNS metrics=$OUT_DIR/metrics.csv"

