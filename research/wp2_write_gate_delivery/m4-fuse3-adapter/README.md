# dbfs2-fuse3-adapter

独立的 DBFS2 Linux FUSE3 用户态适配层，供 M4 第三方兼容性实验使用。

```text
fuser/FUSE3 -> this crate -> dbfs_common_* -> DBFS2 -> JammDB memory image
```

实现细节和固定版本见仓库根目录的 [`M4_FUSE3_ADAPTER.md`](../M4_FUSE3_ADAPTER.md)。

编译和运行：

```bash
cargo build --release --manifest-path research/wp2_write_gate_delivery/m4-fuse3-adapter/Cargo.toml
./target/release/dbfs2-fuse3-adapter \
  --image work/m4-fuse3/dbfs2-m4.jammdb \
  --mount-point work/m4-fuse3/mnt
```

不要把 C 盘的 `target` 或 `CARGO_HOME` 用于本实验。推荐通过 `CARGO_HOME` 和 `CARGO_TARGET_DIR` 把构建缓存固定在 D 盘。

