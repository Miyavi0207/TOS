# M4 DBFS2 FUSE3 适配层补充材料

日期：2026-12-30  
实现版本：`dbfs2-fuse3-adapter 0.1.0`  
适配对象：本仓库 `source/Alien-main/_dbfs2_alien/dbfs2` 快照

## 已补充的材料

源码位于 [`m4-fuse3-adapter/`](m4-fuse3-adapter/)。这是一个独立的 Linux 用户态 FUSE3 适配层，不修改 Alien 内核工作区。它把 FUSE 请求转换到 DBFS2 的公共接口，包括以下路径。

已在 WSL Linux 上完成 `cargo build --release --offline`。可执行文件归档在 [`m4-fuse3-adapter/bin/dbfs2-fuse3-adapter-linux-x86_64`](m4-fuse3-adapter/bin/dbfs2-fuse3-adapter-linux-x86_64)，SHA256 为 `66c2d77ee3955a157205ca4c40da995b1afb4e361a252fe5b729aab60b18e007`。构建输出和 Cargo 缓存均位于 D 盘。

本组材料的独立清单见 [`m4-fuse3-adapter/SHA256SUMS`](m4-fuse3-adapter/SHA256SUMS)。

实际挂载、基本 POSIX 操作和卸载后重启持久性结果见 [`M4_FUSE3_SMOKE_20261230.md`](M4_FUSE3_SMOKE_20261230.md)。

- `lookup`、`getattr`、`access`
- `create`、`mkdir`、`mknod`、`open`、`read`、`write`
- `unlink`、`rmdir`、`rename`、`symlink`、`readlink`
- `readdir`、`setattr`、`statfs`
- `flush`、`fsync`

每个成功的变更请求都会把 JammDB 内存后端快照写入临时文件，完成 `sync_all` 后原子替换 `--image` 文件。这样可用于重启后持久性和 M4 的普通 POSIX 回归。该快照层不等价于真实块设备掉电模型，也不把多个 syscall 合并成应用级事务。

## 固定版本和依赖

| 项目 | 固定值 |
| --- | --- |
| DBFS2 版本 | 仓库源码快照，`dbfs2/Cargo.toml` version `0.2.0` |
| FUSE 适配层 | `dbfs2-fuse3-adapter 0.1.0` |
| FUSE Rust crate | `fuser = 0.14.0` |
| libc crate | `0.2.192` |
| JammDB | 仓库 `vendor/jammdb-patched` |
| DBFS2 初始化 | `init_dbfs_mem` + `dbfs_common_root_inode` |
| 初始数据库容量字段 | `16 MiB`，由 `init_dbfs_with` 写入 `super_blk.disk_size` |

## Linux/WSL 启动

以下路径全部位于 D 盘。先确认 Linux 环境有 `/dev/fuse` 和 `fusermount3`。完整权限测试需要 root-capable VM，普通 WSL 用户只能执行不涉及 `mknod` 和跨 uid/gid 的子集。

```bash
export ROOT=/mnt/d/Codex/2026-12-16/acm-transactions-on-storage-tos/github-tos
export CARGO_HOME=/mnt/d/Codex/cargo-home
export CARGO_TARGET_DIR=/mnt/d/Codex/cargo-target/tos-m4-fuse3
mkdir -p "$CARGO_HOME" "$CARGO_TARGET_DIR" "$ROOT/work/m4-fuse3"

cargo build --release \
  --manifest-path "$ROOT/research/wp2_write_gate_delivery/m4-fuse3-adapter/Cargo.toml"

mkdir -p "$ROOT/work/m4-fuse3/mnt"
"$CARGO_TARGET_DIR/release/dbfs2-fuse3-adapter" \
  --image "$ROOT/work/m4-fuse3/dbfs2-m4.jammdb" \
  --mount-point "$ROOT/work/m4-fuse3/mnt"
```

POSIX 兼容性回归可以使用 `--no-snapshot`。该模式关闭每个变更请求的镜像同步，只用于加速内存语义测试，不能用于持久性结论。默认模式仍然在成功变更和 `fsync` 后同步镜像。

另一终端执行基本检查：

```bash
MNT=/mnt/d/Codex/2026-12-16/acm-transactions-on-storage-tos/github-tos/work/m4-fuse3/mnt
printf 'dbfs2-m4\n' > "$MNT/hello.txt"
cat "$MNT/hello.txt"
mkdir "$MNT/d"
mv "$MNT/hello.txt" "$MNT/d/hello.txt"
sync
fusermount3 -u "$MNT"
```

再次用同一个 `--image` 启动后，`$MNT/d/hello.txt` 应继续存在。这个检查验证的是适配层的镜像重启持久性，不能替代 C4–C7 的 QEMU durable-shadow 故障模型。

## pjdfstest 使用边界

适配层源码已经补齐，因此 M4 的第一个阻塞点已解除。下一步应在挂载点运行不依赖特权的 `open`、`read`、`write`、`rename`、`mkdir`、`unlink` 和 `readdir` 子集，再在 root-capable Linux VM 中运行 `chown`、`mknod`、uid/gid 切换用例。当前 WSL 的权限模型不能把这些失败解释成 DBFS2/FUSE 兼容性失败。

## 已知限制

1. 当前适配层先覆盖常用 POSIX 路径，xattr、copy-file-range 和完整锁语义仍未接入。hard-link 已接入基础路径，但需要单独回归 nlink 语义。
2. `--allow-other` 需要 Linux 的 `/etc/fuse.conf` 启用 `user_allow_other`。不需要共享挂载时不要加这个选项。
3. 完整 pjdfstest 结果、root 权限结果和第三方对照数据尚未生成。源码补充不等于 M4 已通过。

