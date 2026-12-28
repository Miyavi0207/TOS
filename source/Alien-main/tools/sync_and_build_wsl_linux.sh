#!/usr/bin/env bash
set -euo pipefail

# The canonical checkout stays on D:.  The Linux-side copy is on the
# D-backed WSL ext4 disk at D:\\wsl\\Ubuntu\\ext4.vhdx, so cargo avoids
# metadata-heavy access through /mnt/d without consuming the C drive.
SOURCE_ROOT="${SOURCE_ROOT:-/mnt/d/Codex/2026-12-16/acm-transactions-on-storage-tos/github-tos}"
LINUX_ROOT="${LINUX_ROOT:-/home/pinxiu/tos-build}"
TARGET_ROOT="${CARGO_TARGET_DIR:-/home/pinxiu/tos-target}"
TMP_ROOT="${TMPDIR:-/home/pinxiu/tmp}"

mkdir -p "$LINUX_ROOT" "$TARGET_ROOT" "$TMP_ROOT"
rsync -a --delete --exclude=.git --exclude=target "$SOURCE_ROOT/" "$LINUX_ROOT/"

export TMPDIR="$TMP_ROOT"
export CARGO_TARGET_DIR="$TARGET_ROOT"
export BUILD_C_APPS="${BUILD_C_APPS:-n}"
export BUILD_MUSL_APPS="${BUILD_MUSL_APPS:-n}"
export FEATURES="${FEATURES:-qemu,talloc,fat,dbfs_persist,fsync_test}"

make -C "$LINUX_ROOT/source/Alien-main" FEATURES="$FEATURES" compile
printf 'Linux build copy: %s\n' "$LINUX_ROOT"
printf 'Cargo target: %s\n' "$TARGET_ROOT"
