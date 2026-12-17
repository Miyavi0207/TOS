#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
W="${M33_WORK_DIR:-$ROOT/work/m33_crash_matrix}"
mkdir -p "$W/logs"
GUEST="$ROOT/tools/m33_crash_guest.expect"
DBFS="$W/dbfs.img"
SHADOW="$W/shadow.img"
VSHADOW="$W/verify-shadow.img"

for tool in expect mkfs.vfat truncate sha256sum cmp; do
    command -v "$tool" >/dev/null || { echo "missing required tool: $tool" >&2; exit 2; }
done
test -f kernel-qemu || { echo "build kernel-qemu with qemu,talloc,fat,dbfs_persist,fsync_test first" >&2; exit 2; }
test -f tools/initrd/initramfs.cpio.gz || { echo "missing tools/initrd/initramfs.cpio.gz" >&2; exit 2; }

make_selector_disk() {
    local mib="$1" img="$W/selector-${1}.img"
    rm -f -- "$img"
    truncate -s "${mib}M" "$img"
    mkfs.vfat -I -F 32 "$img" >/dev/null
}
for mib in {36..43} {70..79} {97..113}; do make_selector_disk "$mib"; done

fresh_pair() {
    rm -f -- "$DBFS" "$SHADOW" "$VSHADOW"
    truncate -s 16M "$DBFS"
    truncate -s 16M "$SHADOW"
    truncate -s 16M "$VSHADOW"
}
run_guest() {
    local mode="$1" marker="$2" mib="$3" logfile="$4"
    expect "$GUEST" "$mode" "$marker" "$W/selector-${mib}.img" "$DBFS" \
        "$([[ "$mode" == crash ]] && echo "$SHADOW" || echo "$VSHADOW")" \
        "$W/logs/$logfile"
}
run_ce_crash_case() {
    local name="$1" crash_selector="$2" verify_selector="$3" expected="$4" marker="$5"
    echo "[m33] CASE=$name reset=isolated-16MiB"
    fresh_pair
    run_guest crash "$marker" "$crash_selector" "$name-crash.log"
    sha256sum "$DBFS" "$SHADOW" > "$W/logs/$name-before-restore.sha256"
    cp "$SHADOW" "$DBFS"
    cmp -s "$DBFS" "$SHADOW"
    run_guest verify "READONLY_NO_WRITE=1 EXPECT=${expected} ACTUAL=${expected} VERDICT=PASS" \
        "$verify_selector" "$name-verify.log"
    echo "[m33] CASE=$name RESULT=PASS expected=$expected durable_shadow_restored=1"
}

# CE-ON power-cut matrix: uncommitted epoch, data durable before new meta,
# and commit barrier durable. Reboot always uses a read-only OLD/NEW oracle.
run_ce_crash_case ce_unsynced 70 71 OLD '\[ce-crash\] WAIT_UNSYNCED .*expect=OLD'
run_ce_crash_case ce_pre_flush 76 77 OLD '\[crash\] FAULT_INJECT_PRE_FLUSH site=DATA .*spinning'
run_ce_crash_case ce_pre_barrier 72 73 OLD '\[crash\] FAULT_INJECT .* -> spinning'
run_ce_crash_case ce_commit_pre_flush 78 79 OLD '\[crash\] FAULT_INJECT_PRE_FLUSH site=META .*spinning'
run_ce_crash_case ce_commit_barrier 74 75 NEW '\[crash\] FAULT_INJECT .* -> spinning'

# Existing CE transactional error/recovery cases are also executed on fresh
# persistent images. These are in-boot outcome-unknown probes, not hard cuts.
for mib in 36 37 38 39 40 41 43; do
    echo "[m33] CASE=ce_recovery_selector_${mib} reset=isolated-16MiB"
    fresh_pair
    run_guest verify '\[rec\] VERDICT=PASS' "$mib" "ce-recovery-${mib}.log"
    echo "[m33] CASE=ce_recovery_selector_${mib} RESULT=PASS"
    if [[ "$mib" == 40 ]]; then
        run_guest verify '\[rec\] REBOOT_VERDICT=PASS' 42 "ce-recovery-42-reboot.log"
        echo "[m33] CASE=ce_recovery_selector_42 RESULT=PASS"
    fi
done

run_tx_matrix_case() {
    local name="$1" crash_selector="$2" verify_selector="$3" expected="$4" marker="$5"
    echo "[m33] CASE=$name seed=committed-old-pair"
    fresh_pair
    run_guest crash '\[tx-matrix\] SEED=OLD_PAIR COMMIT=RETURNED VERDICT=PASS' 97 "$name-seed.log"
    cmp -s "$DBFS" "$SHADOW" || { echo "[m33] CASE=$name FAIL=seed-not-durable"; return 1; }
    run_guest crash "$marker" "$crash_selector" "$name-crash.log"
    sha256sum "$DBFS" "$SHADOW" > "$W/logs/$name-before-restore.sha256"
    cp "$SHADOW" "$DBFS"
    cmp -s "$DBFS" "$SHADOW"
    run_guest verify "\[tx-matrix\] VERIFY tag=.*state=.* expected=${expected} VERDICT=PASS" \
        "$verify_selector" "$name-verify.log"
    echo "[m33] CASE=$name RESULT=PASS expected=$expected restored=durable-shadow"
}

# Multi-key atomicity: a single JammDB transaction replaces two 8 KiB values.
# Any mixed, malformed or missing pair fails the independent reboot oracle.
run_tx_matrix_case tx_uncommitted 98 99 OLD_PAIR '\[tx-matrix\] WAIT_BEFORE_COMMIT pair=NEW expect=OLD'
run_tx_matrix_case tx_pre_data_flush 100 101 OLD_PAIR '\[crash\] FAULT_INJECT_PRE_FLUSH site=DATA .*spinning'
run_tx_matrix_case tx_data_barrier 102 103 OLD_PAIR '\[crash\] FAULT_INJECT seq=.* -> spinning'
run_tx_matrix_case tx_commit_barrier 104 105 NEW_PAIR '\[crash\] FAULT_INJECT seq=.* -> spinning'
run_tx_matrix_case tx_commit_returned 106 107 NEW_PAIR '\[tx-matrix\] COMMIT_RETURNED=OK pair=NEW -> spinning'

echo "[m33] CASE=ce_group_commit durable-ticket"
fresh_pair
run_guest verify '\[ce-group\].*VERDICT=PASS' 108 "ce-group-commit.log"
run_guest verify '\[ce-group\] AFTER_REBOOT.*VERDICT=PASS' 109 "ce-group-reboot.log"
echo "[m33] CASE=ce_group_commit RESULT=PASS ticket=durable"

run_group_crash_case() {
    local name="$1" crash_selector="$2" verify_selector="$3" expected="$4" marker="$5"
    echo "[m33] CASE=$name reset=isolated-16MiB"
    fresh_pair
    run_guest crash "$marker" "$crash_selector" "$name-crash.log"
    sha256sum "$DBFS" "$SHADOW" > "$W/logs/$name-before-restore.sha256"
    cp "$SHADOW" "$DBFS"
    cmp -s "$DBFS" "$SHADOW"
    run_guest verify "\[ce-group-crash\] VERIFY tag=.*expect=${expected} VERDICT=PASS" \
        "$verify_selector" "$name-verify.log"
    echo "[m33] CASE=$name RESULT=PASS expected=$expected restored=durable-shadow"
}

run_group_crash_case cross_inode_data_barrier 110 111 OLD+NO_TICKET '\[crash\] FAULT_INJECT seq=.* -> spinning'
run_group_crash_case cross_inode_commit_barrier 112 113 NEW+TICKET '\[crash\] FAULT_INJECT seq=.* -> spinning'

echo "[m33] SUMMARY ce_power_cut=5/5 ce_recovery=8/8 tx_atomicity=5/5 cross_inode_group=1/1 cross_inode_crash=2/2 RESULT=PASS"
echo "logs=$W/logs"

