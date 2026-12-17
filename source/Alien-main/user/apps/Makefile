# === DBFS2 toolchain PATH injection ===
export CARGO_HOME := $(HOME)/.cargo
export RUSTUP_HOME := $(HOME)/.rustup
export PATH := $(HOME)/.cargo/bin:$(HOME)/.local/dbfs-tools-q722/usr/bin:$(HOME)/.local/dbfs-tools-musl/bin:$(HOME)/.local/bin:$(PATH)
export LD_LIBRARY_PATH := $(HOME)/.local/dbfs-tools-q722/usr/lib/x86_64-linux-gnu:$(LD_LIBRARY_PATH)
# === end toolchain injection ===

APPS := $(shell ls -d */)
compile := cargo build --release --target riscv64gc-unknown-none-elf
mode := release
target := ../../target/riscv64gc-unknown-none-elf/$(mode)/
APPS_NAME := $(shell ls -d */ | cut -d '/' -f 1)
GUI ?=n
FSMOUNT := ../../diskfs
LD_SCRIPT := user/apps/linker.ld

export RUSTFLAGS := ${RUSTFLAGS} -C link-arg=-T$(LD_SCRIPT)

all:build
	@echo "Moving apps to ../diskfs/bin"
	@$(foreach dir, $(BUILD_CRATES), (sudo cp $(target)$(dir) $(FSMOUNT)/$(dir););)


build:
	@echo "Building apps"
	@$(foreach dir, $(BUILD_CRATES), (cd $(dir) && $(compile) && cd ..);)


BUILD_CRATES := \
	init \
	run_test \
	tests \
	sleep \
	socket_test \
	final_test \
	dbfs_final_test \
	dbfs_functest \
	m32c_errno_test \
	m32c_enospc_test \
	dbfs_perf \
	fsx_rs \
	fuzz_rs \
	crash_write \
	crash_verify \
#	shell \
	print \

ifeq ($(GUI),y)
	BUILD_CRATES += sysinfo \
					todo \
					slint \
					memory-game \
					printdemo
endif
