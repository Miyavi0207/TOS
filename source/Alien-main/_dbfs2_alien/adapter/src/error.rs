//! DbfsError -> VfsError 映射（见适配分析.md §4-风险5）
use dbfs2::{DbfsError, DbfsResult};
use vfscore::error::VfsError;
use vfscore::VfsResult;

/// DBFS2 错误 -> 新版 VfsError。
/// VfsError 无 Other/NoData/RangeError/NotSupported 成员，按语义裁断（见注释）。
pub fn dbfs_err_to_vfs(e: DbfsError) -> VfsError {
    match e {
        // M32-21：文件权限拒绝应映射为 EACCES(-13)，而非 EPERM(-1)。
        // `PermissionDenied`（=1 → EPERM）与 `Access`（=13 → EACCES）在 VfsError 中是不同的
        // 成员：POSIX 语义下「进程对文件无权限」是 EACCES，EPERM 仅用于「即使有权限也被禁止」
        // 的少数场景。dbfs2 的 `PermissionDenied` 产生点均为权限检查，归 EACCES 更准确。
        DbfsError::PermissionDenied => VfsError::Access,
        DbfsError::NotFound => VfsError::NoEntry,
        DbfsError::AccessError => VfsError::Access,
        DbfsError::FileExists => VfsError::EExist,
        DbfsError::InvalidArgument => VfsError::Invalid,
        DbfsError::NoSpace => VfsError::NoSpace,
        DbfsError::NameTooLong => VfsError::NameTooLong,
        DbfsError::NoSys => VfsError::NoSys,
        DbfsError::NotEmpty => VfsError::NotEmpty,
        DbfsError::Io => VfsError::IoError,
        // —— 缺口（VfsError 无对应成员，裁断）——
        DbfsError::NoData => VfsError::IoError, // 无数据：当作 IO 错
        DbfsError::RangeError => VfsError::RangeError, // ERANGE：结果/缓冲区范围不足
        DbfsError::NotSupported => VfsError::NotSupported, // EOPNOTSUPP：操作不支持
        // M2.2.4：提交结果不确定 —— 上层必须当失败处理（绝不能当成成功），
        // 语义上不是普通 IO 错，但 VfsError 没有更贴切的成员，这里按 IO 错上报，
        // 由 CE 层的 `CommitOutcomeUnknown` 状态负责"冻结 + 恢复判定"。
        DbfsError::CommitOutcomeUnknown => VfsError::IoError,
        // M2.2.5：fsync 没能排空目标序号之前的写（轮数上限）——按 IO 错上报，绝不返回成功。
        DbfsError::FsyncIncomplete => VfsError::IoError,
        // Write-gate or inode contention is transient and must remain EBUSY through VFS.
        DbfsError::FsyncBusy => VfsError::EBUSY,
        // M2.2.5 F1：句柄代际过期。磁盘未被写，重试即可；但调用方必须看到失败。
        DbfsError::StaleDbHandle => VfsError::IoError,
        DbfsError::Other => VfsError::IoError,    // 兜底：当作 IO 错
    }
}

/// DbfsResult<T> -> VfsResult<T>
pub fn map_res<T>(r: DbfsResult<T>) -> VfsResult<T> {
    r.map_err(dbfs_err_to_vfs)
}
