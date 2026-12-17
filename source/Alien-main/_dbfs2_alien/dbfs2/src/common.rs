#![allow(unused)]
use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};
use core::{
    fmt::{Debug, Display, Formatter},
    ops::Deref,
};

use bitflags::bitflags;
use onlyerror::Error;
use rvfs_old::dentry::DirentType;
use spin::{Once, RwLock};

use crate::{u32, u64};

pub const FMODE_EXEC: i32 = 0x20;
pub const MAX_PATH_LEN: usize = 255;

pub const ACCESS_R_OK: u16 = 4;
pub const ACCESS_F_OK: u16 = 0;
pub const ACCESS_W_OK: u16 = 2;
pub const ACCESS_X_OK: u16 = 1;

pub const RENAME_EXCHANGE: u32 = 0x2;

#[derive(Default, Clone)]
pub struct DbfsDirEntry {
    pub ino: u64,
    pub offset: u64,
    pub kind: DbfsFileType,
    pub name: String,
    /// for readdir plus
    pub attr: Option<DbfsAttr>,
}

impl Debug for DbfsDirEntry {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DbfsDirEntry")
            .field("ino", &self.ino)
            .field("offset", &self.offset)
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("attr", &self.attr.is_some())
            .finish()
    }
}

#[derive(Error, Debug)]
pub enum DbfsError {
    #[error("DbfsError::PermissionDenied")]
    PermissionDenied = 1,
    #[error("DbfsError::NotFound")]
    NotFound = 2,
    #[error("DbfsError::AccessError")]
    AccessError = 13,
    #[error("DbfsError::FileExists")]
    FileExists = 17,
    #[error("DbfsError::InvalidArgument")]
    InvalidArgument = 22,
    #[error("DbfsError::NoSpace")]
    NoSpace = 28,
    #[error("DbfsError::RangeError")]
    RangeError = 34,
    #[error("DbfsError::NameTooLong")]
    NameTooLong = 36,
    #[error("DbfsError::NoSys")]
    NoSys = 38,
    #[error("DbfsError::NotEmpty")]
    NotEmpty = 39,
    #[error("DbfsError::Io")]
    Io = 5,
    #[error("DbfsError::NotSupported")]
    NotSupported = 95,
    #[error("DbfsError::NoData")]
    NoData = 61,
    #[error("DbfsError::CommitOutcomeUnknown")]
    /// 提交结果不确定：设备可能已持久化，也可能没有。必须先做恢复判定才能继续。
    CommitOutcomeUnknown = 117,
    #[error("DbfsError::FsyncIncomplete")]
    /// `fsync` 在轮数上限内没有把目标序号之前的写全部提交。**绝不能**当成功。
    FsyncIncomplete = 118,
    #[error("DbfsError::FsyncBusy")]
    /// 该 inode 有提交在飞，本次 `fsync` 不摘取也不等待（L1 重入场景）。
    /// **明确失败**，不是成功的替代结果。
    FsyncBusy = 119,
    #[error("DbfsError::StaleDbHandle")]
    /// F1：提交入口拿到的 DB 句柄属于旧代际（恢复已经换过句柄）。
    /// 磁盘**未被写**，这一代可以安全重试；但绝不允许用旧句柄提交。
    StaleDbHandle = 120,
    #[error("DbfsError::Other")]
    Other = 999,
}

pub type DbfsResult<T> = Result<T, DbfsError>;

impl From<jammdb::Error> for DbfsError {
    fn from(value: jammdb::Error) -> Self {
        // M2.2.4：**先**按"失败发生在提交路径的哪一步"分类，再退化到错误码文本。
        // 这一步决定了调用方能否原地重试，绝不能靠字符串猜。
        if value.outcome_unknown() {
            return DbfsError::CommitOutcomeUnknown;
        }
        match value {
            jammdb::Error::BucketExists => DbfsError::FileExists,
            jammdb::Error::BucketMissing => DbfsError::NoData,
            jammdb::Error::KeyValueMissing => DbfsError::NoData,
            jammdb::Error::IncompatibleValue => DbfsError::InvalidArgument,
            jammdb::Error::ReadOnlyTx => DbfsError::AccessError,
            jammdb::Error::Io(e) if e.kind() == core2::io::ErrorKind::StorageFull => {
                DbfsError::NoSpace
            }
            jammdb::Error::Io(_) => DbfsError::Io,
            jammdb::Error::Sync(_) => DbfsError::Io,
            jammdb::Error::InvalidDB(_) => DbfsError::Other,
            // 到这里只剩"确定未提交"的失败（PRE 屏障 / PRE 注入）。
            jammdb::Error::PreBarrier(_)
            | jammdb::Error::MetaWrite(_)
            | jammdb::Error::CommitBarrier(_)
            | jammdb::Error::Injected(_, _) => DbfsError::Io,
        }
    }
}

bitflags! {
    pub struct DbfsPermission: u16 {
        const S_IFMT = 0o17_0000;
        const S_IFSOCK = 0o14_0000;
        const S_IFLNK = 0o12_0000;
        const S_IFREG = 0o10_0000;
        const S_IFBLK = 0o06_0000;
        const S_IFDIR = 0o04_0000;
        const S_IFCHR = 0o020000;
        const S_IFIFO = 0o010000;
        const S_ISUID = 0o004000;
        const S_ISGID = 0o002000;
        const S_ISVTX = 0o001000;
        const S_IRWXU = 0o700;
        const S_IRUSR = 0o400;
        const S_IWUSR = 0o200;
        const S_IXUSR = 0o100;
        const S_IRWXG = 0o070;
        const S_IRGRP = 0o040;
        const S_IWGRP = 0o020;
        const S_IXGRP = 0o010;
        const S_IRWXO = 0o007;
        const S_IROTH = 0o004;
        const S_IWOTH = 0o002;
        const S_IXOTH = 0o001;
    }
}

impl DbfsPermission {
    /// True only when the S_IFMT field equals S_IFDIR. `contains(S_IFDIR)`
    /// is wrong for S_IFBLK (0o060000) and S_IFSOCK (0o140000), whose type
    /// bits also include the 0o040000 bit.
    #[inline]
    pub fn is_dir(self) -> bool {
        (self.bits() & Self::S_IFMT.bits()) == Self::S_IFDIR.bits()
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum DbfsFileType {
    NamedPipe,
    /// Character device (S_IFCHR)
    CharDevice,
    /// Block device (S_IFBLK)
    BlockDevice,
    /// Directory (S_IFDIR)
    Directory,
    /// Regular file (S_IFREG)
    RegularFile,
    /// Symbolic link (S_IFLNK)
    Symlink,
    /// Unix domain socket (S_IFSOCK)
    Socket,
}

impl Into<DirentType> for DbfsFileType {
    fn into(self) -> DirentType {
        match self {
            DbfsFileType::NamedPipe => DirentType::DT_UNKNOWN,
            DbfsFileType::CharDevice => DirentType::DT_UNKNOWN,
            DbfsFileType::BlockDevice => DirentType::DT_UNKNOWN,
            DbfsFileType::Directory => DirentType::DT_DIR,
            DbfsFileType::RegularFile => DirentType::DT_REG,
            DbfsFileType::Symlink => DirentType::DT_LNK,
            DbfsFileType::Socket => DirentType::DT_UNKNOWN,
        }
    }
}

impl Default for DbfsFileType {
    fn default() -> Self {
        DbfsFileType::RegularFile
    }
}

impl From<DbfsPermission> for DbfsFileType {
    fn from(value: DbfsPermission) -> Self {
        if value.contains(DbfsPermission::S_IFSOCK) {
            DbfsFileType::Socket
        } else if value.contains(DbfsPermission::S_IFLNK) {
            DbfsFileType::Symlink
        } else if value.contains(DbfsPermission::S_IFREG) {
            DbfsFileType::RegularFile
        } else if value.contains(DbfsPermission::S_IFBLK) {
            DbfsFileType::BlockDevice
        } else if value.is_dir() {
            DbfsFileType::Directory
        } else if value.contains(DbfsPermission::S_IFCHR) {
            DbfsFileType::CharDevice
        } else if value.contains(DbfsPermission::S_IFIFO) {
            DbfsFileType::NamedPipe
        } else {
            panic!("Invalid file type");
        }
    }
}

impl From<&[u8]> for DbfsFileType {
    fn from(value: &[u8]) -> Self {
        match value {
            b"p" => DbfsFileType::NamedPipe,
            b"c" => DbfsFileType::CharDevice,
            b"b" => DbfsFileType::BlockDevice,
            b"d" => DbfsFileType::Directory,
            b"f" => DbfsFileType::RegularFile,
            b"l" => DbfsFileType::Symlink,
            b"s" => DbfsFileType::Socket,
            _ => panic!("Invalid file type"),
        }
    }
}

#[derive(Debug)]
pub enum XattrNamespace {
    Security,
    System,
    Trusted,
    User,
}

#[derive(Debug, Copy, Clone, Default)]
pub struct DbfsTimeSpec {
    pub sec: u64,
    pub nsec: u32,
}

impl Display for DbfsTimeSpec {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}.{}", self.sec, self.nsec)
    }
}

impl DbfsTimeSpec {
    pub fn to_be_bytes(&self) -> Vec<u8> {
        let mut buf = vec![];
        buf.extend_from_slice(self.sec.to_be_bytes().as_ref());
        buf.extend_from_slice(self.nsec.to_be_bytes().as_ref());
        buf
    }
}

impl Into<Vec<u8>> for DbfsTimeSpec {
    fn into(self) -> Vec<u8> {
        let mut buf = vec![];
        buf.extend_from_slice(self.sec.to_be_bytes().as_ref());
        buf.extend_from_slice(self.nsec.to_be_bytes().as_ref());
        buf
    }
}

impl From<Vec<u8>> for DbfsTimeSpec {
    fn from(value: Vec<u8>) -> Self {
        let sec = u64!(value[0..8]);
        let nsec = u32!(value[8..12]);
        Self { sec, nsec }
    }
}

impl From<&[u8]> for DbfsTimeSpec {
    fn from(value: &[u8]) -> Self {
        let sec = u64!(value[0..8]);
        let nsec = u32!(value[8..12]);
        Self { sec, nsec }
    }
}

impl DbfsTimeSpec {
    #[allow(unused)]
    pub fn new(sec: u64, nsec: u32) -> Self {
        Self { sec, nsec }
    }
}

#[derive(Debug, Default, Clone)]
pub struct DbfsAttr {
    /// Inode number
    pub ino: usize,
    /// Size in bytes
    pub size: usize,
    /// Size in blocks
    pub blocks: usize,
    /// Time of last access
    pub atime: DbfsTimeSpec,
    /// Time of last modification
    pub mtime: DbfsTimeSpec,
    /// Time of last change
    pub ctime: DbfsTimeSpec,
    /// Time of creation (macOS only)
    pub crtime: DbfsTimeSpec,
    /// Kind of file (directory, file, pipe, etc)
    pub kind: DbfsFileType,
    /// Permissions, it does not include the file type
    pub perm: u16,
    /// Number of hard links
    pub nlink: u32,
    /// User id
    pub uid: u32,
    /// Group id
    pub gid: u32,
    /// Rdev
    pub rdev: u32,
    /// Block size
    pub blksize: u32,
    /// Padding
    pub padding: u32,
    /// Flags (macOS only, see chflags(2))
    pub flags: u32,
}

#[derive(Debug)]
#[repr(C)]
pub struct DbfsFsStat {
    pub f_bsize: u64,
    pub f_frsize: u64,
    pub f_blocks: u64,
    pub f_bfree: u64,
    pub f_bavail: u64,
    pub f_files: u64,
    pub f_ffree: u64,
    pub f_favail: u64,
    pub f_fsid: u64,
    pub f_flag: u64,
    pub f_namemax: u64,
    pub name: [u8; 32],
}

pub fn generate_data_key_with_number(num: u32) -> Vec<u8> {
    let mut datakey = b"zdata:".to_vec();
    datakey.extend_from_slice(&num.to_be_bytes());
    datakey
}

pub fn generate_data_key(value: &str) -> String {
    format!("data:{}", value)
}

#[derive(Debug, Clone)]
pub struct ReadDirInfo {
    pub offset: usize,
    pub key: String,
}

impl ReadDirInfo {
    pub fn new(offset: usize, key: String) -> Self {
        Self { offset, key }
    }
}

/// When readdir firstly, we need to store the offset and key for the ino so that
/// we can continue to read the directory when the fuse call readdir again.
pub static GLOBAL_READDIR_TABLE: RwLock<BTreeMap<usize, ReadDirInfo>> =
    RwLock::new(BTreeMap::new());

pub fn push_readdir_table(ino: usize, info: ReadDirInfo) {
    let mut table = GLOBAL_READDIR_TABLE.write();
    table.insert(ino, info);
}

pub fn pop_readdir_table(ino: usize) -> Option<ReadDirInfo> {
    let mut table = GLOBAL_READDIR_TABLE.write();
    table.remove(&ino)
}

/// This function will be called when the fuse call readdir.
pub fn get_readdir_table(ino: usize) -> Option<ReadDirInfo> {
    let table = GLOBAL_READDIR_TABLE.read();
    table.get(&ino).cloned()
}

#[cfg(feature = "rvfs")]
mod impl_rvfs {
    use rvfs_old::{inode::InodeMode, superblock::StatFs};

    use crate::common::{DbfsFileType, DbfsFsStat};

    impl From<DbfsFileType> for InodeMode {
        fn from(value: DbfsFileType) -> Self {
            match value {
                DbfsFileType::Directory => InodeMode::S_DIR,
                DbfsFileType::RegularFile => InodeMode::S_FILE,
                DbfsFileType::Symlink => InodeMode::S_SYMLINK,
                _ => panic!("Invalid file type"),
            }
        }
    }
    impl From<DbfsFsStat> for StatFs {
        fn from(value: DbfsFsStat) -> Self {
            StatFs {
                fs_type: value.f_fsid as u32,
                block_size: value.f_bsize,
                total_blocks: value.f_blocks,
                free_blocks: value.f_bfree,
                total_inodes: value.f_files,
                name_len: value.f_namemax as u32,
                name: value.name,
            }
        }
    }
}
