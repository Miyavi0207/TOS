#!/usr/bin/env bash
set -u
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="$ROOT/work/d15-phase-repeats"
mkdir -p "$W/logs"
cp target/riscv64gc-unknown-none-elf/release/kernel kernel-qemu

run_one() {
    local name="$1" selector_mib="$2" expected="$3"
    local selector="$W/${name}-selector.img"
    local dbfs="$W/${name}-dbfs.img"
    local shadow="$W/${name}-shadow.img"
    local log="$W/logs/${name}.log"
    rm -f -- "$selector" "$dbfs" "$shadow" "$log"
    truncate -s "${selector_mib}M" "$selector"
    truncate -s 16M "$dbfs" "$shadow"
    mkfs.vfat -I -F 32 "$selector" >/dev/null
    timeout --signal=TERM 180s expect tools/m33_crash_guest_smp.expect verify \
        "\\[d09\\].*${expected}.*VERDICT=PASS" \
        "$selector" "$dbfs" "$shadow" "$log" 2 >/dev/null 2>&1
    rc=$?
    if grep -q '\[d09\].*VERDICT=PASS' "$log"; then
        grep '\[d09\]' "$log" | tail -n 1
    else
        echo "[d15] name=$name status=FAIL rc=$rc"
        tail -n 8 "$log"
    fi
    pkill -TERM -f "${name}-selector.img" >/dev/null 2>&1 || true
    sleep 1
}

for i in 1 2 3 4 5; do run_one "ce_group_r${i}" 136 CE_GROUP; done
for i in 1 2 3 4 5; do run_one "ce_per_inode_r${i}" 135 CE_PER_INODE; done
echo '[d15] SUMMARY'
grep '\[d09\]' "$W"/logs/*.log || true
