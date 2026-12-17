//! DbfsSuperBlock：新版 VfsSuperBlock 适配实现（见 §4-风险6）。
use alloc::sync::Arc;
use spin::Once;

use vfscore::fstype::VfsFsType;
use vfscore::inode::VfsInode;
use vfscore::superblock::{SuperType, VfsSuperBlock};
use vfscore::utils::VfsFsStat;
use vfscore::VfsResult;

use dbfs2::dbfs_common_statfs;

use crate::convert::*;
use crate::error::dbfs_err_to_vfs;
use crate::inode::DbfsInode;

/// 全局唯一的 DBFS 超级块（mount 时建立，get_super_block 复用）。
pub static DBFS_SB: Once<Arc<DbfsSuperBlock>> = Once::new();

pub struct DbfsSuperBlock {
    root_ino: usize,
    fs: Arc<dyn VfsFsType>,
}

impl DbfsSuperBlock {
    pub fn new(root_ino: usize, fs: Arc<dyn VfsFsType>) -> Self {
        Self { root_ino, fs }
    }
}

impl VfsSuperBlock for DbfsSuperBlock {
    /// 文件系统级同步（`syncfs(fd)` / `sync()` 的落点）。
    ///
    /// 与 `fsync(fd)` 的区别只在**对象范围**：这里代表"整个 DBFS 实例"，
    /// 当前实现里两者落到同一个设备屏障（DBFS2 只有一个存储后端、且无待提交事务）。
    /// 语义上必须分开实现，否则把 `syncfs` 和 `fsync` 混为一谈。
    fn sync_fs(&self, _wait: bool) -> VfsResult<()> {
        // CE：逐 inode 提交（D3），不做跨 inode 合并。
        dbfs2::dbfs_common_syncfs().map_err(dbfs_err_to_vfs)
    }

    fn stat_fs(&self) -> VfsResult<VfsFsStat> {
        let s = dbfs_common_statfs(None, None, None).map_err(dbfs_err_to_vfs)?;
        Ok(dbfs_fsstat_to_vfs_fsstat(&s))
    }

    fn super_type(&self) -> SuperType {
        SuperType::Independent
    }

    fn fs_type(&self) -> Arc<dyn VfsFsType> {
        self.fs.clone()
    }

    fn root_inode(&self) -> VfsResult<Arc<dyn VfsInode>> {
        Ok(Arc::new(DbfsInode::new(self.root_ino)))
    }
}
