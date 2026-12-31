# P0-4 U-mode E2E final result

日期：2026-12-30

## 实际链路

```text
U-mode runner
  -> create/write two DBFS files
  -> fstat obtains inode IDs [3, 4]
  -> syscall 2010 reserve
  -> syscall 2011 commit
  -> syscall 2013 validate
```

## Final result

The clean kernel and a fresh persistent DBFS image produced:

```text
[0] [ce-default] enabled=true
DBFS_GROUP_SYSCALL_E2E PASS reserve=0 commit=0 validate=1
[0] Init process exit with code 0
```

The final QEMU log is `qemu_umode_fresh_dbfs.log`.

## Artifact hashes

```text
kernel-qemu       c5ddf9d5ae35638ab14a2ee9bf8144e9a20a32f98879a70aa9a3a70bc2609411
initramfs.cpio.gz 25f73aa511037cfe84e98237878c47a848b0b1e54165b5d9b632271ab2a0f2ee
dbfs-e2e.img      ccc6c6dcc99610cedee989341ea209a110505a9228276d737a006aa86d5fbf8d
runner            0c001d5ad6a687370f81dc152b65f3d49b8caf109281b9ed7e2157c4cecdf009
```

## Debugging note

An earlier run returned `members=[0, 0]` because the pointer-copy path added a
page offset twice. The kernel fix now uses the physical address returned for the
queried virtual cursor. The final clean run was repeated after removing the
temporary syscall diagnostic prints and after switching to a fresh DBFS image.
