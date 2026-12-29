# M4 pjdfstest 正式重跑结果

日期：2026-12-29  
目标：DBFS2 FUSE3 适配层挂载点  
测试源码：`pjd/pjdfstest`  
固定提交：`85a8aea9e685999ef0540392fd80535f873d7ff7`

## 运行方式

适配器以 WSL root 启动，挂载点位于 Linux 文件系统路径：

```text
/home/pinxiu/tmp/m4-fuse3/pjdfstest-root/mnt
```

本次 POSIX 回归使用：

```text
dbfs2-fuse3-adapter --image .../dbfs2.jammdb \
  --mount-point .../mnt --no-snapshot
prove -r -v /mnt/d/Codex/tools/pjdfstest/tests
```

`--no-snapshot` 只关闭每次变更后的镜像同步，用于隔离 POSIX 接口语义和减少测试时间。它不提供持久性证据。默认模式的镜像快照和重启持久性结果仍以 `M4_FUSE3_SMOKE_20261230.md` 为准。

## 结果

| 项目 | 数值 |
| --- | ---: |
| 测试文件 | 238 |
| 总断言 | 8798 |
| 通过 | 5448 |
| 失败 | 3350 |
| 通过率 | 61.93% |
| TAP 结果 | FAIL |

原始日志见 [`pjdfstest-full-dbfs2-fuse3-nosnapshot.log`](pjdfstest-full-dbfs2-fuse3-nosnapshot.log)。`open` 子套件单独日志见 [`pjdfstest-open-dbfs2-fuse3-nosnapshot.log`](pjdfstest-open-dbfs2-fuse3-nosnapshot.log)，其中 337 项通过 232 项，失败 105 项。

## 失败解释

失败主要集中在权限切换、truncate、rename、unlink、symlink、时间戳和边界语义。它们是当前 DBFS2 FUSE3 适配层的真实兼容性缺口，不能归类为“pjdfstest 全套通过”。本次运行没有使用 ext4 对照结果替代 DBFS2 结果。

本次重跑还修复了两个适配问题：

1. DBFS2 `readdir` 缓冲区在清空后使用 `len()`，导致页容量为零。
2. FUSE 适配层没有按返回游标跳过已消费目录项，导致 Linux 客户端重复读取同一项。

修复后完整套件能够结束并输出统计，但 POSIX 全量仍未通过。
