//! 文件接口定义
//!
//! jammdb依赖操作系统的文件系统接口，在no_std环境下无法直接使用，
//! 因此这里自定义了文件接口，以便在no_std环境下使用。
pub mod memfile;

use alloc::boxed::Box;
use alloc::string::ToString;
use alloc::sync::Arc;
use core::fmt::{Debug, Display};
use core::ops::{Deref, DerefMut};
use core2::io::{Read, Seek, Write};
use downcast::{downcast, Any};

pub type IOResult<T> = core2::io::Result<T>;

pub struct File {
    pub file: Box<dyn DbFile>,
}

impl File {
    pub fn new(file: Box<dyn DbFile>) -> Self {
        Self { file }
    }
}

impl Deref for File {
    type Target = dyn DbFile;
    fn deref(&self) -> &Self::Target {
        self.file.as_ref()
    }
}

impl DerefMut for File {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.file.as_mut()
    }
}

/// include the file len
pub struct MetaData {
    pub len: u64,
}

impl MetaData {
    /// get the file len
    pub fn len(&self) -> u64 {
        self.len
    }
}

pub trait FileExt {
    fn lock_exclusive(&self) -> IOResult<()>;
    fn allocate(&mut self, new_size: u64) -> IOResult<()>;
    fn unlock(&self) -> IOResult<()>;
    fn metadata(&self) -> IOResult<MetaData>;
    fn sync_all(&self) -> IOResult<()>;
    fn size(&self) -> usize;
    fn addr(&self) -> usize;
}
/// fake trait
pub trait OpenOption {
    fn new() -> Self;
    fn read(&mut self, read: bool) -> &mut Self;
    fn write(&mut self, write: bool) -> &mut Self;
    fn open<T: ToString + PathLike>(&mut self, path: &T) -> IOResult<File>;
    fn create(&mut self, create: bool) -> &mut Self;
}

pub trait PathLike: Display + Debug {
    /// A2（M3-3 前置）：**三态化** —— 必须区分「不存在」（`Ok(false)`）与
    ///「读失败 / 短读 / 状态未知」（`Err`）。
    ///
    /// 原签名 `-> bool` 迫使实现把 I/O 错误折成 `false`；`DB::open` 一旦见到
    /// `false` 就进入 `init_file`，于是**一次瞬时读错误会把已有库重新格式化**
    /// （A2 selector 94 实测：`open_err=0 writes=1`）。
    ///
    /// 约束（评审禁止项）：调用点**不得**用 `unwrap_or(false)` / `.ok().unwrap_or(false)`
    /// / `matches!(…, Ok(true))` 把 `Err` 重新折回布尔——那等于把洞重新打开。
    fn exists(&self) -> core2::io::Result<bool>;
}

pub trait DbFile: Seek + Write + Read + FileExt + Any {}

downcast!(dyn DbFile);

pub trait MemoryMap {
    fn do_map(&self, file: &mut File) -> IOResult<Arc<dyn IndexByPageID>>;
}

pub trait IndexByPageID {
    fn index(&self, page_id: u64, page_size: usize) -> IOResult<&[u8]>;
    fn len(&self) -> usize;
}

pub struct Mmap {
    pub size: usize,
    pub addr: usize,
}

impl Deref for Mmap {
    type Target = [u8];

    #[inline]
    fn deref(&self) -> &[u8] {
        unsafe { core::slice::from_raw_parts(self.addr as *const u8, self.size) }
    }
}
