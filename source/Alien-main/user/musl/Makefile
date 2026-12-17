# === DBFS2 toolchain PATH injection ===
export CARGO_HOME := $(HOME)/.cargo
export RUSTUP_HOME := $(HOME)/.rustup
export PATH := $(HOME)/.cargo/bin:$(HOME)/.local/dbfs-tools-q722/usr/bin:$(HOME)/.local/dbfs-tools-musl/bin:$(HOME)/.local/bin:$(PATH)
export LD_LIBRARY_PATH := $(HOME)/.local/dbfs-tools-q722/usr/lib/x86_64-linux-gnu:$(LD_LIBRARY_PATH)
# === end toolchain injection ===

TARGET = riscv64gc-unknown-linux-musl
compile := cargo build --release -Z build-std=core,std,panic_abort
mode := release
target := ../../target/$(TARGET)/$(mode)/
FSMOUNT := ../../diskfs



all:build
	@echo "Moving apps to ../diskfs/bin"
	@$(foreach dir, $(BUILD_CRATES), (sudo cp $(target)$(dir) $(FSMOUNT)/$(dir););)


build:
	@echo "Building apps"
	$(foreach dir, $(BUILD_CRATES), ($(compile) -p $(dir));)


BUILD_CRATES := \
	hello \
	async_test \
	ftest