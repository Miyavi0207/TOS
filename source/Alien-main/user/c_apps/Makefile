# === DBFS2 toolchain PATH injection ===
export CARGO_HOME := $(HOME)/.cargo
export RUSTUP_HOME := $(HOME)/.rustup
export PATH := $(HOME)/.cargo/bin:$(HOME)/.local/dbfs-tools-q722/usr/bin:$(HOME)/.local/dbfs-tools-musl/bin:$(HOME)/.local/bin:$(PATH)
export LD_LIBRARY_PATH := $(HOME)/.local/dbfs-tools-q722/usr/lib/x86_64-linux-gnu:$(LD_LIBRARY_PATH)
# === end toolchain injection ===

ifeq ($(ARCH), x86_64)
	CROSS_COMPILE=x86_64-linux-musl-
else ifeq ($(ARCH), riscv64)
	CROSS_COMPILE=riscv64-linux-musl-
endif


FSMOUNT := ../../diskfs
CC=$(CROSS_COMPILE)gcc


all:build
	@$(foreach file, $(BUILD_LIST), (sudo cp $(file) $(FSMOUNT)/$(dir););)

build:
	@echo "Building C apps"
	$(foreach file, $(BUILD_LIST), $(CC) -static -o $(file) $(file).c;)

clean:
	$(foreach file, $(BUILD_LIST), rm $(file);)

BUILD_LIST := \
	eventfd_test \


.PHONY: install clean all