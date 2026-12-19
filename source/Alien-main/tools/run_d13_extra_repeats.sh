#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="$ROOT/work/d13-concurrent-baseline"
run_one() {
    local name="$1" selector_mib="$2"
    local selector="$W/${name}-selector.img" dbfs="$W/${name}-dbfs.img" shadow="$W/${name}-shadow.img" log="$W/logs/${name}.log"
    rm -f -- "$selector" "$dbfs" "$shadow" "$log"
    truncate -s "${selector_mib}M" "$selector"
    truncate -s 16M "$dbfs" "$shadow"
    mkfs.vfat -I -F 32 "$selector" >/dev/null
    expect tools/m33_crash_guest_smp.expect verify '\[d12\].*VERDICT=PASS' "$selector" "$dbfs" "$shadow" "$log" 2
    grep '\[d12\] mode=.*workers' "$log"
}
for i in 4 5; do run_one "ce_group_disjoint_r${i}" 145; done
for i in 4 5; do run_one "ce_per_inode_disjoint_r${i}" 146; done
