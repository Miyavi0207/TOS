use crate::fs::{DbFile, File, FileExt, IOResult, MemoryMap, MetaData, OpenOption, PathLike};
use alloc::alloc::{realloc, Layout};
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Add;
use alloc::alloc::alloc;

use crate::{IndexByPageID};
use core2::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use hashbrown::HashMap;
use lazy_static::lazy_static;
use spin::Mutex;

lazy_static! {
    pub static ref FILE_S: Mutex<HashMap<String, MemoryFile>> = Mutex::new(HashMap::new());
}

#[derive(Debug, Clone)]
pub struct MemoryFile {
    pub name: String,
    pub pos: usize,
    pub data: Vec<u8>,
    pub addr: usize,
    pub size: usize,
}

impl Seek for MemoryFile {
    /// seek
    fn seek(&mut self, pos: SeekFrom) -> IOResult<u64> {
        //info!("seek: {:?}", pos);
        match pos {
            SeekFrom::Start(l) => self.pos = l as usize,
            SeekFrom::Current(l) => self.pos += l as usize,
            SeekFrom::End(l) => {
                if l.unsigned_abs() as usize > self.size {
                    return Err(core2::io::Error::new(ErrorKind::Other, "seek error"));
                } else {
                    self.pos += l as usize;
                }
            }
        };
        FILE_S.lock().get_mut(self.name.as_str()).unwrap().pos = self.pos;
        Ok(self.pos as u64)
    }
}

impl Read for MemoryFile {
    /// read
    fn read(&mut self, buf: &mut [u8]) -> IOResult<usize> {
        //info!("read buf len: {}", buf.len());
        let act_size = self.size.saturating_sub(self.pos);
        let act_size = if act_size > buf.len() {
            buf.len()
        } else {
            act_size
        };
        let addr = unsafe { (self.addr as *const u8).add(self.pos) };
        unsafe {
            core::ptr::copy(addr, buf.as_mut_ptr(), act_size);
        }
        self.pos += act_size;
        FILE_S.lock().get_mut(self.name.as_str()).unwrap().pos = self.pos;
        Ok(act_size)
    }
}

impl Write for MemoryFile {
    /// write
    fn write(&mut self, buf: &[u8]) -> IOResult<usize> {
        //info!("write buf len: {}", buf.len());
        let act_size = buf.len() + self.pos;
        if act_size > self.size {
            let r = unsafe {
                realloc(
                    self.addr as *mut u8,
                    Layout::from_size_align(self.size, 4096).unwrap(),
                    act_size,
                )
            };
            self.addr = r as usize;
            self.size = act_size;
        }
        let data = unsafe { core::slice::from_raw_parts_mut(self.addr as *mut u8, act_size) };
        data[self.pos..act_size].copy_from_slice(buf);
        self.pos += buf.len();
        FILE_S.lock().insert(self.name.clone(), self.clone());
        Ok(buf.len())
    }
    /// flush
    fn flush(&mut self) -> IOResult<()> {
        Ok(())
    }
}

#[allow(unused)]
/// 文件读取
pub struct FileOpenOptions;

impl OpenOption for FileOpenOptions {
    /// new
    fn new() -> Self {
        FileOpenOptions
    }
    /// set the read
    fn read(&mut self, _: bool) -> &mut Self {
        self
    }
    /// set the write
    fn write(&mut self, _: bool) -> &mut Self {
        self
    }
    /// open file
    fn open<T: ToString + PathLike>(&mut self, path: &T) -> IOResult<File> {
        let file = MemoryFile::open(path);

        match file {
            Some(f) => Ok(File::new(Box::new(f))),
            None => Err(core2::io::Error::new(ErrorKind::Other, "open file error")),
        }
    }
    /// create file
    fn create(&mut self, _: bool) -> &mut Self {
        self
    }
}

impl MemoryFile {
    /// create or get file
    pub fn open<T: PathLike + ToString>(name: &T) -> Option<Self> {
        //info!("open file {}", name);
        if FILE_S.lock().get(&name.to_string()).is_some() {
            let mut file = FILE_S.lock().get(&name.to_string()).unwrap().clone();
            file.pos = 0;
            FILE_S.lock().insert(name.to_string(), file.clone());
            return Some(file);
        }
        let file = Self {
            name: name.to_string(),
            pos: 0,
            data: Vec::new(),
            addr: 0,
            size: 0,
        };
        FILE_S.lock().insert(name.to_string(), file.clone());
        Some(file)
    }
}

impl FileExt for MemoryFile {
    /// lock file
    fn lock_exclusive(&self) -> IOResult<()> {
        Ok(())
    }
    /// 扩展大小
    fn allocate(&mut self, new_size: u64) -> IOResult<()> {
        if self.size > new_size as usize {
            return Ok(());
        }
        let r = unsafe {
            if self.addr == 0{
                alloc(Layout::from_size_align(new_size as usize, 4096).unwrap())
            }
            else {
                realloc(
                    self.addr as *mut u8,
                    Layout::from_size_align(self.size, 4096).unwrap(),
                    new_size as usize,
                )
            }
        };
        self.size = new_size as usize;
        self.addr = r as usize;

        FILE_S.lock().insert(self.name.clone(), self.clone());
        Ok(())
    }
    fn unlock(&self) -> IOResult<()> {
        Ok(())
    }

    /// get the metadata
    fn metadata(&self) -> IOResult<MetaData> {
        let data = MetaData {
            len: self.size as u64,
        };
        Ok(data)
    }

    /// sync all
    fn sync_all(&self) -> IOResult<()> {
        Ok(())
    }

    fn size(&self) -> usize {
        self.size
    }

    fn addr(&self) -> usize {
        self.addr
    }
}

impl DbFile for MemoryFile {}

impl PathLike for &str {
    fn exists(&self) -> core2::io::Result<bool> {
        // 纯内存查表：不存在 I/O，故不可能失败 ⇒ `Ok(false)` 明确是「键不存在」。
        Ok(FILE_S.lock().contains_key(self.to_string().as_str()))
    }
}

impl PathLike for &String {
    fn exists(&self) -> core2::io::Result<bool> {
        Ok(FILE_S.lock().contains_key(self.as_str()))
    }
}

/// memory map
#[derive(Clone)]
pub struct FakeMap;

impl MemoryMap for FakeMap {
    fn do_map(&self, file: &mut File) -> IOResult<Arc<dyn IndexByPageID>> {
        let t = IndexByPageIDImpl {
            size: file.size(),
            addr: file.addr(),
        };
        Ok(Arc::new(t))
    }
}

struct IndexByPageIDImpl {
    size: usize,
    addr: usize,
}

impl IndexByPageID for IndexByPageIDImpl {
    fn index(&self, page_id: u64, page_size: usize) -> IOResult<&[u8]> {
        if (page_size * page_id as usize) > self.size {
            panic!("index is out of range");
        }
        let addr = self.addr.add(page_id as usize * page_size);
        let data = unsafe { core::slice::from_raw_parts(addr as *const u8, page_size) };
        Ok(data)
    }

    fn len(&self) -> usize {
        self.size
    }
}
