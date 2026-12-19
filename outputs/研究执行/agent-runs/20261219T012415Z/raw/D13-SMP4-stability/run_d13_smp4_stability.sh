#!/usr/bin/env bash
set -u
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="$ROOT/work/d13-smp4-stability"
mkdir -p "$W/logs"
for i in 1 2 3; do
    name="smp4_r${i}"
    selector="$W/${name}-selector.img" dbfs="$W/${name}-dbfs.img" shadow="$W/${name}-shadow.img" log="$W/logs/${name}.log"
    rm -f -- "$selector" "$dbfs" "$shadow" "$log"
    truncate -s 145M "$selector"
    truncate -s 16M "$dbfs" "$shadow"
    mkfs.vfat -I -F 32 "$selector" >/dev/null
    touch "$log"
    timeout --signal=TERM 70s expect tools/m33_crash_guest_smp.expect verify '\[d12\].*VERDICT=PASS' "$selector" "$dbfs" "$shadow" "$log" 4 >/dev/null 2>&1
    rc=$?
    if grep -q '\[d12\].*VERDICT=PASS' "$log"; then
        echo "[smp4] run=$i status=PASS"
        grep '\[d12\] mode=.*workers' "$log"
    else
        echo "[smp4] run=$i status=STARTUP_OR_TIMEOUT rc=$rc"
        tail -n 4 "$log"
    fi
    pkill -TERM -f "work/d13-smp4-stability/${name}-" >/dev/null 2>&1 || true
    sleep 1
done
