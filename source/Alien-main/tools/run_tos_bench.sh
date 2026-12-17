#!/usr/bin/env bash
# Reproducible DBFS2-vs-FAT32 benchmark and heap high-water capture.
# Run from a Linux host with the project's Rust/QEMU toolchain and expect installed.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
OUT_DIR="${OUT_DIR:-$REPO/results/tos/$STAMP}"
mkdir -p "$OUT_DIR"
export LOG_PATH="$OUT_DIR/benchmark.serial.log"

{
    printf 'started_utc=%s\n' "$STAMP"
    printf 'git_revision='
    git rev-parse HEAD 2>/dev/null || printf 'unavailable (archive checkout)\n'
    printf '\n'
    uname -a
    qemu-system-riscv64 --version | head -n 1
    cargo --version
    rustc --version
    printf 'mode=QEMU; DBFS2=RAMDISK; /tests=FAT32 image; SMP=Makefile default\n'
} > "$OUT_DIR/metadata.txt" 2>&1

expect <<'EXPECT_EOF'
set timeout 300
log_file -noappend $env(LOG_PATH)
proc abort_run {message code} {
    global spawn_id
    puts $message
    # Ask QEMU to exit via its serial monitor on a script timeout.
    catch {send -- "\x01x"}
    after 1000
    catch {close}
    exit $code
}
spawn make run BUILD_C_APPS=n BUILD_MUSL_APPS=n
expect {
    -re {Alien.*#\s*$} { }
    timeout { abort_run "ERROR: timeout waiting for Alien shell" 2 }
    eof { abort_run "ERROR: QEMU exited before Alien shell" 3 }
}
send -- "cd /tests\r"
expect {
    -re {Alien.*tests.*#\s*$} { }
    timeout { abort_run "ERROR: cannot enter /tests" 4 }
}
send -- "./dbfs_perf /tests\r"
expect {
    -re {DBFS2 性能基准完成} { }
    timeout { abort_run "ERROR: FAT32 benchmark did not complete" 5 }
}
send -- "./dbfs_perf /dbfs\r"
expect {
    -re {DBFS2 性能基准完成} { }
    timeout { abort_run "ERROR: DBFS2 benchmark did not complete" 6 }
}
send -- "\x01x"
expect eof
EXPECT_EOF

# Preserve the raw serial log and provide a compact machine-readable extract.
grep -E 'PERF,|HEAPSTATS,' "$LOG_PATH" > "$OUT_DIR/metrics.txt" || true
printf 'Raw serial log: %s\nMetrics: %s\nMetadata: %s\n' \
    "$LOG_PATH" "$OUT_DIR/metrics.txt" "$OUT_DIR/metadata.txt"
