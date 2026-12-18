#!/usr/bin/env bash
# Compare the first and second dbfs_perf invocation in one QEMU boot.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
RUNS="${RUNS:-3}"
OUT_DIR="${OUT_DIR:-$ROOT/results/tos-warm-cache}"
mkdir -p "$OUT_DIR/logs"
TESTS_IMG="$OUT_DIR/tests.img"
DBFS_IMG="$OUT_DIR/dbfs.img"
TARGET="$ROOT/target/riscv64gc-unknown-none-elf/release"

for tool in expect truncate mkfs.fat mcopy awk; do
  command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done

make compile FEATURES=qemu,talloc,fat,dbfs_persist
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
  -re {Alien.*#\s*\$} { send -- "cd /tests\r" }
  timeout { puts "TIMEOUT shell"; exit 2 }
  eof { puts "EOF before shell"; exit 3 }
}
expect {
  -re {Alien.*tests.*#\s*\$} { send -- "echo PHASE_COLD_TESTS\r" }
  timeout { puts "TIMEOUT cold tests marker"; exit 4 }
  eof { puts "EOF before cold tests"; exit 5 }
}
expect {
  -re {PHASE_COLD_TESTS} { send -- "./dbfs_perf /tests\r" }
  timeout { puts "TIMEOUT cold tests"; exit 6 }
  eof { puts "EOF before cold dbfs marker"; exit 7 }
}
expect {
  -re {DBFS2.*性能基准完成} { send -- "echo PHASE_COLD_DBFS\r" }
  timeout { puts "TIMEOUT cold dbfs marker"; exit 8 }
  eof { puts "EOF before cold dbfs"; exit 9 }
}
expect {
  -re {PHASE_COLD_DBFS} { send -- "./dbfs_perf /dbfs\r" }
  timeout { puts "TIMEOUT cold dbfs"; exit 10 }
  eof { puts "EOF before warm tests marker"; exit 11 }
}
expect {
  -re {DBFS2.*性能基准完成} { send -- "echo PHASE_WARM_TESTS\r" }
  timeout { puts "TIMEOUT warm tests marker"; exit 12 }
  eof { puts "EOF before warm tests"; exit 13 }
}
expect {
  -re {PHASE_WARM_TESTS} { send -- "./dbfs_perf /tests\r" }
  timeout { puts "TIMEOUT warm tests"; exit 14 }
  eof { puts "EOF before warm dbfs marker"; exit 15 }
}
expect {
  -re {DBFS2.*性能基准完成} { send -- "echo PHASE_WARM_DBFS\r" }
  timeout { puts "TIMEOUT warm dbfs marker"; exit 16 }
  eof { puts "EOF before warm dbfs"; exit 17 }
}
expect {
  -re {PHASE_WARM_DBFS} { send -- "./dbfs_perf /dbfs\r" }
  timeout { puts "TIMEOUT warm dbfs"; exit 18 }
  eof { puts "EOF before exit"; exit 19 }
}
expect {
  -re {DBFS2.*性能基准完成} { send -- "\001x" }
  timeout { puts "TIMEOUT final warm dbfs"; exit 20 }
  eof { puts "EOF before final exit"; exit 21 }
}
expect eof
EOF
  expect "$OUT_DIR/run-${run_id}.expect"
  grep -q 'PHASE_WARM_DBFS' "$log"
  awk -v run="$run_id" '
    /PHASE_COLD_TESTS/ { phase="cold_tests"; next }
    /PHASE_COLD_DBFS/ { phase="cold_dbfs"; next }
    /PHASE_WARM_TESTS/ { phase="warm_tests"; next }
    /PHASE_WARM_DBFS/ { phase="warm_dbfs"; next }
    phase != "" && ($0 ~ /^PERF,(seq|rand|latency|scale)/ || $0 ~ /^HEAPSTATS,peak_extra/) {
      print "run=" run ",phase=" phase "," $0
    }
  ' "$log" >> "$OUT_DIR/metrics.csv"
}

: > "$OUT_DIR/metrics.csv"
printf 'warm-cache metadata\n' > "$OUT_DIR/metadata.txt"
printf 'runs=%s\n' "$RUNS" >> "$OUT_DIR/metadata.txt"
uname -a >> "$OUT_DIR/metadata.txt"
qemu-system-riscv64 --version | head -n 1 >> "$OUT_DIR/metadata.txt"
for run_id in $(seq 1 "$RUNS"); do
  echo "[tos-warm] run=$run_id/$RUNS"
  run_one "$run_id"
done
echo "[tos-warm] RESULT=PASS runs=$RUNS metrics=$OUT_DIR/metrics.csv"
