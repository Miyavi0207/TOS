# === DBFS2 toolchain PATH injection ===
export CARGO_HOME := $(HOME)/.cargo
export RUSTUP_HOME := $(HOME)/.rustup
export PATH := $(HOME)/.cargo/bin:$(HOME)/.local/dbfs-tools-q722/usr/bin:$(HOME)/.local/dbfs-tools-musl/bin:$(HOME)/.local/bin:$(PATH)
export LD_LIBRARY_PATH := $(HOME)/.local/dbfs-tools-q722/usr/lib/x86_64-linux-gnu:$(LD_LIBRARY_PATH)
# === end toolchain injection ===

TRACE_EXE  	:= trace_exe
EXTMKFS	:= lwext4-mkfs
TARGET      := riscv64gc-unknown-none-elf
OUTPUT := target/$(TARGET)/release
# Keep the copy step aligned with Cargo when a shared target directory is used.
# Without this, `CARGO_TARGET_DIR=/mnt/d/...` builds a fresh kernel but the
# recipe copies a stale `./target/.../kernel` into kernel-qemu.
KERNEL_FILE := $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR)/$(TARGET)/release/kernel,$(OUTPUT)/kernel)
DEBUG_FILE  ?= $(KERNEL_FILE)
KERNEL_ENTRY_PA := 0x80200000
OBJDUMP     := rust-objdump --arch-name=riscv64
OBJCOPY     := rust-objcopy --binary-architecture=riscv64
BOOTLOADER  := ./boot/rustsbi-qemu.bin
BOOTLOADER  := default
KERNEL_BIN  := $(KERNEL_FILE).bin
IMG := tools/sdcard.img
FSMOUNT := ./diskfs
TFTPBOOT := /home/godones/projects/tftpboot/
SMP ?= 1
GUI ?=n
NET ?=y
#IMG1 := tools/fs1.img

VF2 ?=n
UNMATCHED ?=n
FEATURES :=
QEMU_ARGS :=
MEMORY_SIZE := 1024M
SLAB ?=n
TALLOC ?=y
BUDDY ?=n
FS ?=fat
INITRD ?=y
# Optional applications not needed by the Rust storage benchmarks. Set either
# to n when the matching RISC-V musl C toolchain is unavailable.
BUILD_C_APPS ?=y
BUILD_MUSL_APPS ?=y
QEMU := qemu-system-riscv64
# OpenSBI 固件目录(qemu-system-data 提供), 供 -bios default 查找 opensbi-*-fw_dynamic.bin
QEMU_FWDIR := $(HOME)/.local/dbfs-tools-q722/usr/share/qemu
comma:= ,
empty:=
space:= $(empty) $(empty)


ifeq ($(GUI),y)
QEMU_ARGS += -device virtio-gpu-device \
			 -device virtio-tablet-device \
			 -device virtio-keyboard-device
else
QEMU_ARGS += -nographic
endif


ifeq ($(VF2),y)
FEATURES += vf2 ramdisk
else ifeq ($(UNMATCHED),y)
FEATURES += hifive ramdisk
else
FEATURES += qemu
endif

ifeq ($(SLAB),y)
FEATURES += slab
else ifeq ($(TALLOC),y)
FEATURES += talloc
else ifeq ($(BUDDY),y)
FEATURES += buddy
endif

ifeq ($(FS),fat)
FEATURES += fat
else ifeq ($(FS),ext)
FEATURES += ext
endif

# DBFS2 自检（事务性 + 增删改查）：boot 时在 /dbfs 上跑一遍并打印
#   [dbfs-tx]      事务回滚 / 提交演示
#   [dbfs-selftest] 文件与目录的 增 删 改 查
# 演示时保持 y；不想要这些日志就 make SELFTEST=n
SELFTEST ?=y
ifeq ($(SELFTEST),y)
FEATURES += dbfs_selftest
endif

# DBFS2 持久化后端：/dev/dbfs 从 RAMDISK 换成第二块 virtio-blk 盘（tools/dbfs.img）。
# 开启后 DBFS2 数据真正落盘，是崩溃一致性测试（M6）的前提。
#   make DBFS_PERSIST=y  → 持久化模式（qemu 会挂第二块 virtio-blk）
#   make                 → 默认 RAMDISK 模式（演示/功能测试用）
#
# 持久性实验使用 cache=directsync：绕过宿主机 page cache，并同步每次写入。
# 这减少 QEMU/宿主页缓存带来的歧义，但并不模拟宿主机突然掉电或设备易失缓存。
DBFS_PERSIST ?=n
DBFS_IMG ?= tools/dbfs.img
DBFS_CRASH_SHADOW ?=
ifeq ($(DBFS_PERSIST),y)
FEATURES += dbfs_persist
QEMU_ARGS += -drive file=$(DBFS_IMG),if=none,format=raw,id=x1,cache=directsync \
			 -device virtio-blk-device,drive=x1
endif

# M3-3 QEMU crash-consistency harness only: a third virtio disk stores the
# durable-sector shadow used by drivers::crash. Leave unset for normal runs.
ifneq ($(DBFS_CRASH_SHADOW),)
QEMU_ARGS += -drive file=$(DBFS_CRASH_SHADOW),if=none,format=raw,id=x2,cache=directsync \
			 -device virtio-blk-device,drive=x2
endif


ifeq ($(NET),y)
QEMU_ARGS += -device virtio-net-device,netdev=net0 \
			 -netdev user,id=net0,hostfwd=tcp::5555-:5555,hostfwd=udp::5555-:5555
endif


ifeq ($(INITRD),y)
#FEATURES += initrd
QEMU_ARGS += -initrd tools/initrd/initramfs.cpio.gz
QEMU_ARGS += -append "rdinit=/init"
endif


FEATURES := $(subst $(space),$(comma),$(FEATURES))

define boot_qemu
	$(QEMU) \
        -M virt $(1)\
        -bios $(BOOTLOADER) \
        -L $(QEMU_FWDIR) \
        -drive file=$(IMG),if=none,format=raw,id=x0 \
        -device virtio-blk-device,drive=x0 \
        -kernel  kernel-qemu\
        -$(QEMU_ARGS) \
        -smp $(SMP) -m $(MEMORY_SIZE) \
        -serial mon:stdio
endef

all:

install:
	@# 注意: make 的 shell 函数拿不到本 Makefile 里 export 的 PATH, 不能用它探测 (且注释里也不能写美元括号, 会被展开).
	@# 改用 recipe shell (会继承 export PATH) + 绝对路径兜底, 幂等, 已装则跳过.
	@if [ -x "$$HOME/.cargo/bin/$(TRACE_EXE)" ] || command -v $(TRACE_EXE) >/dev/null 2>&1; then \
		echo "elfinfo has been installed"; \
	else \
		echo "installing elfinfo -> $(TRACE_EXE)"; \
		cargo install --git https://github.com/os-module/elfinfo --force; \
	fi


build:install  compile

compile:
	cargo build --release -p kernel --target $(TARGET) --features $(FEATURES)
	(nm -n ${KERNEL_FILE} | $(TRACE_EXE) > subsystems/unwinder/src/kernel_symbol.S)
	cargo build --release -p kernel --target $(TARGET) --features $(FEATURES)
	@#$(OBJCOPY) $(KERNEL_FILE) --strip-all -O binary $(KERNEL_BIN)
	cp $(KERNEL_FILE) ./kernel-qemu

initramfs:
	make -C tools/initrd

user:
	@echo "Building user apps"
	@make all -C ./user/apps
	@if [ "$(BUILD_C_APPS)" = "y" ]; then make all -C ./user/c_apps ARCH=riscv64; else echo "Skipping optional RISC-V C apps"; fi
	@if [ "$(BUILD_MUSL_APPS)" = "y" ]; then make all -C ./user/musl; else echo "Skipping optional Linux-musl apps"; fi
	@echo "Building user apps done"

sdcard:$(FS) mount testelf user initramfs
	@sudo umount $(FSMOUNT)
	@rm -rf $(FSMOUNT)

run:sdcard install compile
	@echo qemu booot $(SMP)
	$(call boot_qemu)
	@#rm ./kernel-qemu

fake_run:
	$(call boot_qemu)

board:install compile
	@rust-objcopy --strip-all $(KERNEL_FILE) -O binary $(OUTPUT)/testos.bin
	@cp $(OUTPUT)/testos.bin  $(TFTPBOOT)
	@cp $(OUTPUT)/testos.bin ./alien.bin

qemu:
	@rust-objcopy --strip-all $(OUTPUT)/boot -O binary $(OUTPUT)/testos.bin
	@cp $(OUTPUT)/testos.bin  $(TFTPBOOT)
	@cp $(OUTPUT)/testos.bin ./alien.bin

vf2:board
	@mkimage -f ./tools/vf2.its ./alien-vf2.itb
	@rm ./kernel-qemu
	@cp ./alien-vf2.itb $(TFTPBOOT)


unmatched:board
	@mkimage -f ./tools/fu740.its ./alien-unmatched.itb
	@rm ./kernel-qemu
	@cp ./alien-unmatched.itb $(TFTPBOOT)

f_test:
	qemu-system-riscv64 \
		-machine virt \
		-L $(QEMU_FWDIR) \
		-kernel kernel-qemu \
		-m 128M \
		-nographic \
		-smp 2 \
	    -drive file=./tools/sdcard.img,if=none,format=raw,id=x0  \
	    -device virtio-blk-device,drive=x0,bus=virtio-mmio-bus.0 \
	    -device virtio-net-device,netdev=net -netdev user,id=net

testelf:
	@echo "copying test elf"
	@if [ -d "tests/testbin-second-stage" ]; then \
		sudo cp tests/testbin-second-stage/* $(FSMOUNT) -r; \
		sed "s:/code/lmbench/bin/riscv64/:/tests/:g" tests/testbin-second-stage/hello | sudo tee $(FSMOUNT)/hello; \
	fi
	@echo "copying test elf done"

dtb:
	$(call boot_qemu, -machine dumpdtb=riscv.dtb)
	@dtc -I dtb -O dts -o riscv.dts riscv.dtb
	@rm riscv.dtb

jh7110:
	@dtc -I dtb -o dts -o jh7110.dts ./tools/jh7110-visionfive-v2.dtb

fat:
	dd if=/dev/zero of=$(IMG) bs=1M count=72;
	@mkfs.fat -F 32 $(IMG)

ext:
	@if [ `ls -l $(IMG) | awk '{print $$5}' ` -lt 2147483648 ]; then \
		echo "resize img to 2G"; \
		dd if=/dev/zero bs=1M count=2048 >> $(IMG); \
	fi
	@mkfs.ext4 $(IMG)

mount:
	@echo "Mounting $(IMG) to $(FSMOUNT)"
	@-sudo umount $(FSMOUNT);
	@sudo rm -rf $(FSMOUNT)
	@-mkdir $(FSMOUNT)
	@sudo mount $(IMG) $(FSMOUNT)
	@sudo rm -rf $(FSMOUNT)/*
	@sudo cp tools/f1.txt $(FSMOUNT)
	@sudo mkdir $(FSMOUNT)/folder
	@sudo cp tools/f1.txt $(FSMOUNT)/folder

img-hex:
	@hexdump $(IMG) > test.hex
	@cat test.hex

gdb-server: sdcard install compile
	@qemu-system-riscv64 \
            -M virt\
            -bios $(BOOTLOADER) \
            -device loader,file=kernel-qemu,addr=$(KERNEL_ENTRY_PA) \
            -drive file=$(IMG),if=none,format=raw,id=x0 \
            -device virtio-blk-device,drive=x0 \
			-$(QEMU_ARGS) \
            -kernel  kernel-qemu\
            -smp $(SMP) -m 1024M \
            -s -S

gdb-client:
	@riscv64-unknown-elf-gdb -ex 'file kernel-qemu' -ex 'set arch riscv:rv64' -ex 'target remote localhost:1234'

kernel_asm:
	@riscv64-unknown-elf-objdump -d target/riscv64gc-unknown-none-elf/release/kernel > kernel.asm
	@vim kernel.asm
	@rm kernel.asm

docs:
	cargo doc --open -p  kernel --target riscv64gc-unknown-none-elf --features $(FEATURES)

clean:
	@cargo clean
	@-rm kernel-qemu
	@-rm alien-*
	@-sudo umount $(FSMOUNT)
	@-rm -rf $(FSMOUNT)
	@make clean -C tools/initrd


check:
	cargo check --target riscv64gc-unknown-none-elf --features $(FEATURES)


help:
	@echo "Usage: make [target]"
	@echo "  run [SMP=?] [GUI=?] [FS=?] [LOG=?]: build kernel and run qemu"
	@echo "  	 SMP: number of cores, default 1, max 8"
	@echo "  	 GUI: enable gui, default n"
	@echo "  	 FS: file system, default fat, options: fat, ext"
	@echo "  	 LOG: enable log, default n, options: TRACE, DEBUG, INFO, WARN, ERROR"
	@echo "  build [SMP=?] [LOG=?]: build kernel"
	@echo "  sdcard [GUI=?] [FS=?]: build sdcard"
	@echo "  	 GUI: enable gui, it's available only when running qemu"
	@echo "  	 FS: file system, for vf2 or unmatched, only fat is available"
	@echo "  fake_run [SMP=?] [GUI=?]: run kernel without building, the SMP should same as build"
	@echo "  vf2 [SMP=?] [LOG=?] [VF2=y]: build starfive2 board image"
	@echo "      SMP: number of cores, must >= 2"
	@echo "      VF2: must be y"
	@echo "  unmatched [SMP=?] [LOG=?] [UNMATCHED=y]: build unmatched board image"
	@echo "      SMP: number of cores, must >= 2"
	@echo "      UNMATCHED: must be y"
	@echo "  dtb: generate dtb"
	@echo "  gdb-server: run gdb server"
	@echo "  gdb-client: run gdb client"
	@echo "  kernel_asm: disassemble kernel"
	@echo "  docs: generate docs"
	@echo "  clean: clean"
	@echo "  check: check"
	@echo "  help: help"

.PHONY: all install build run clean fake_run sdcard vf2 unmatched gdb-client gdb-server kernel_asm docs user initramfs
