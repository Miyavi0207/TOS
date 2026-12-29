//! DBFS2 -> Linux FUSE3 adapter used by the M4 compatibility experiment.
//!
//! The DBFS2 core is deliberately kept behind its common operation interface.
//! The adapter owns only path resolution, POSIX/FUSE argument conversion and a
//! small atomic image snapshot layer around JammDB's memory backend.
//!
//! The image is copied to a temporary file and renamed after each successful
//! mutating FUSE request. A crash before the rename therefore leaves the last
//! completed image intact. This is a test adapter and does not claim to model
//! physical power loss or provide multi-syscall application transactions.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dbfs2::{
    dbfs_common_access, dbfs_common_attr, dbfs_common_chmod, dbfs_common_chown,
    dbfs_common_create, dbfs_common_fsync_ino, dbfs_common_link, dbfs_common_lookup,
    dbfs_common_read, dbfs_common_readdir, dbfs_common_readlink, dbfs_common_rename,
    dbfs_common_rmdir, dbfs_common_root_inode, dbfs_common_statfs, dbfs_common_truncate,
    dbfs_common_unlink, dbfs_common_utimens, dbfs_common_write, init_dbfs_mem, DbfsAttr,
    DbfsDirEntry, DbfsError, DbfsFileType, DbfsPermission, DbfsTimeSpec,
};
use fuser::{
    FileAttr, FileType, Filesystem, MountOption, ReplyAttr, ReplyCreate, ReplyData,
    ReplyDirectory, ReplyEmpty, ReplyEntry, ReplyOpen, ReplyStatfs, ReplyWrite, Request,
    TimeOrNow,
};
use jammdb::memfile::{MemoryFile, FILE_S};

const TTL: Duration = Duration::from_secs(1);
const DBFS_IMAGE_KEY: &str = "m4-dbfs2-image";
static IMAGE_SNAPSHOT_LOCK: Mutex<()> = Mutex::new(());

fn errno(err: DbfsError) -> i32 {
    match err {
        DbfsError::PermissionDenied | DbfsError::AccessError => libc::EACCES,
        DbfsError::NotFound | DbfsError::NoData => libc::ENOENT,
        DbfsError::FileExists => libc::EEXIST,
        DbfsError::InvalidArgument => libc::EINVAL,
        DbfsError::NoSpace => libc::ENOSPC,
        DbfsError::NameTooLong => libc::ENAMETOOLONG,
        DbfsError::NotEmpty => libc::ENOTEMPTY,
        DbfsError::NotSupported | DbfsError::NoSys => libc::ENOTSUP,
        DbfsError::RangeError => libc::ERANGE,
        DbfsError::Io
        | DbfsError::CommitOutcomeUnknown
        | DbfsError::FsyncIncomplete
        | DbfsError::FsyncBusy
        | DbfsError::StaleDbHandle
        | DbfsError::Other => libc::EIO,
    }
}

fn now() -> DbfsTimeSpec {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    DbfsTimeSpec {
        sec: d.as_secs(),
        nsec: d.subsec_nanos(),
    }
}

fn time_or_now(t: Option<TimeOrNow>) -> Option<DbfsTimeSpec> {
    match t {
        None => None,
        Some(TimeOrNow::Now) => Some(now()),
        Some(TimeOrNow::SpecificTime(t)) => {
            let d = t.duration_since(UNIX_EPOCH).unwrap_or_default();
            Some(DbfsTimeSpec { sec: d.as_secs(), nsec: d.subsec_nanos() })
        }
    }
}

fn kind(k: DbfsFileType) -> FileType {
    match k {
        DbfsFileType::Directory => FileType::Directory,
        DbfsFileType::Symlink => FileType::Symlink,
        DbfsFileType::RegularFile => FileType::RegularFile,
        DbfsFileType::NamedPipe => FileType::NamedPipe,
        DbfsFileType::CharDevice => FileType::CharDevice,
        DbfsFileType::BlockDevice => FileType::BlockDevice,
        DbfsFileType::Socket => FileType::Socket,
    }
}

fn attr(a: &DbfsAttr) -> FileAttr {
    FileAttr {
        ino: a.ino as u64,
        size: a.size as u64,
        blocks: a.blocks as u64,
        atime: UNIX_EPOCH + Duration::new(a.atime.sec, a.atime.nsec as u32),
        mtime: UNIX_EPOCH + Duration::new(a.mtime.sec, a.mtime.nsec as u32),
        ctime: UNIX_EPOCH + Duration::new(a.ctime.sec, a.ctime.nsec as u32),
        crtime: UNIX_EPOCH,
        kind: kind(a.kind),
        perm: a.perm & 0o7777,
        nlink: a.nlink,
        uid: a.uid,
        gid: a.gid,
        rdev: a.rdev,
        flags: 0,
        blksize: a.blksize,
    }
}

fn mode(kind: DbfsPermission, mode: u32) -> DbfsPermission {
    DbfsPermission::from_bits_truncate(kind.bits() | (mode as u16 & 0o7777))
}

fn image_init(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut f = File::open(path).map_err(|e| format!("open image: {e}"))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)
        .map_err(|e| format!("read image: {e}"))?;
    if bytes.is_empty() {
        return Ok(());
    }

    // FILE_S is part of the vendored JammDB backend and its fields are public.
    // Allocate with the same 4096-byte alignment expected by the page mapper.
    let mut m = MemoryFile {
        name: DBFS_IMAGE_KEY.to_string(),
        pos: 0,
        data: Vec::new(),
        addr: 0,
        size: bytes.len(),
    };
    let layout = std::alloc::Layout::from_size_align(bytes.len(), 4096)
        .map_err(|e| format!("image layout: {e}"))?;
    let ptr = unsafe { std::alloc::alloc(layout) };
    if ptr.is_null() {
        return Err("image allocation failed".to_string());
    }
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len()) };
    m.addr = ptr as usize;
    FILE_S.lock().insert(DBFS_IMAGE_KEY.to_string(), m);
    Ok(())
}

fn image_snapshot(path: &Path) -> Result<(), String> {
    let _guard = IMAGE_SNAPSHOT_LOCK
        .lock()
        .map_err(|_| "image snapshot lock poisoned".to_string())?;
    let Some(m) = FILE_S.lock().get(DBFS_IMAGE_KEY).cloned() else {
        return Ok(());
    };
    let bytes = if m.size == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(m.addr as *const u8, m.size).to_vec() }
    };
    let tmp = path.with_extension("tmp");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create image dir: {e}"))?;
    }
    let mut f = File::create(&tmp).map_err(|e| format!("create image temp: {e}"))?;
    f.write_all(&bytes).map_err(|e| format!("write image: {e}"))?;
    f.sync_all().map_err(|e| format!("sync image: {e}"))?;
    fs::rename(tmp, path).map_err(|e| format!("replace image: {e}"))
}

struct DbfsFuse {
    image: PathBuf,
    persist: bool,
}

impl DbfsFuse {
    fn lookup_name(&self, parent: u64, name: &OsStr) -> Result<DbfsAttr, DbfsError> {
        let s = name.to_str().ok_or(DbfsError::InvalidArgument)?;
        dbfs_common_lookup(parent as usize, s)
    }

    fn finish<T>(&self, result: Result<T, DbfsError>) -> Result<T, i32> {
        let value = result.map_err(errno)?;
        if self.persist {
            image_snapshot(&self.image).map_err(|_| libc::EIO)?;
        }
        Ok(value)
    }
}

impl Filesystem for DbfsFuse {
    fn lookup(&mut self, _r: &Request<'_>, parent: u64, name: &OsStr, reply: ReplyEntry) {
        match self.lookup_name(parent, name) {
            Ok(a) => reply.entry(&TTL, &attr(&a), 0),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn getattr(&mut self, _r: &Request<'_>, ino: u64, reply: ReplyAttr) {
        match dbfs_common_attr(ino as usize) {
            Ok(a) => reply.attr(&TTL, &attr(&a)),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn access(&mut self, r: &Request<'_>, ino: u64, mask: i32, reply: ReplyEmpty) {
        match dbfs_common_access(r.uid(), r.gid(), ino as usize, mask) {
            Ok(true) => reply.ok(),
            Ok(false) => reply.error(libc::EACCES),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn mkdir(&mut self, r: &Request<'_>, parent: u64, name: &OsStr, mode_bits: u32, _umask: u32, reply: ReplyEntry) {
        let Some(name) = name.to_str() else { reply.error(libc::EINVAL); return; };
        let p = DbfsPermission::S_IFDIR;
        let result = dbfs_common_create(parent as usize, name, r.uid(), r.gid(), now(), mode(p, mode_bits), None, None);
        match self.finish(result) {
            Ok(a) => reply.entry(&TTL, &attr(&a), 0),
            Err(e) => reply.error(e),
        }
    }

    fn mknod(&mut self, r: &Request<'_>, parent: u64, name: &OsStr, mode_bits: u32, _umask: u32, rdev: u32, reply: ReplyEntry) {
        let Some(name) = name.to_str() else { reply.error(libc::EINVAL); return; };
        let file_kind = match mode_bits & libc::S_IFMT as u32 {
            x if x == libc::S_IFCHR as u32 => DbfsPermission::S_IFCHR,
            x if x == libc::S_IFBLK as u32 => DbfsPermission::S_IFBLK,
            x if x == libc::S_IFIFO as u32 => DbfsPermission::S_IFIFO,
            x if x == libc::S_IFSOCK as u32 => DbfsPermission::S_IFSOCK,
            _ => DbfsPermission::S_IFREG,
        };
        let result = dbfs_common_create(parent as usize, name, r.uid(), r.gid(), now(), mode(file_kind, mode_bits), None, Some(rdev));
        match self.finish(result) { Ok(a) => reply.entry(&TTL, &attr(&a), 0), Err(e) => reply.error(e) }
    }

    fn create(&mut self, r: &Request<'_>, parent: u64, name: &OsStr, mode_bits: u32, _umask: u32, _flags: i32, reply: ReplyCreate) {
        let Some(name) = name.to_str() else { reply.error(libc::EINVAL); return; };
        let result = dbfs_common_create(parent as usize, name, r.uid(), r.gid(), now(), mode(DbfsPermission::S_IFREG, mode_bits), None, None);
        match self.finish(result) {
            Ok(a) => reply.created(&TTL, &attr(&a), 0, a.ino as u64, 0),
            Err(e) => reply.error(e),
        }
    }

    fn open(&mut self, r: &Request<'_>, ino: u64, flags: i32, reply: ReplyOpen) {
        let access = match flags & libc::O_ACCMODE {
            libc::O_RDONLY => 4,
            libc::O_WRONLY => 2,
            _ => 6,
        };
        match dbfs2::dbfs_common_open(ino as usize, r.uid(), r.gid(), access) {
            Ok(()) => reply.opened(ino, 0),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn read(&mut self, _r: &Request<'_>, ino: u64, _fh: u64, offset: i64, size: u32, _flags: i32, _lock_owner: Option<u64>, reply: ReplyData) {
        if offset < 0 { reply.error(libc::EINVAL); return; }
        let mut buf = vec![0u8; size as usize];
        match dbfs_common_read(ino as usize, &mut buf, offset as u64) {
            Ok(n) => reply.data(&buf[..n]),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn write(&mut self, _r: &Request<'_>, ino: u64, _fh: u64, offset: i64, data: &[u8], _write_flags: u32, _flags: i32, _lock_owner: Option<u64>, reply: ReplyWrite) {
        if offset < 0 { reply.error(libc::EINVAL); return; }
        match self.finish(dbfs_common_write(ino as usize, data, offset as u64)) {
            Ok(n) => reply.written(n as u32),
            Err(e) => reply.error(e),
        }
    }

    fn flush(&mut self, _r: &Request<'_>, _ino: u64, _fh: u64, _lock_owner: u64, reply: ReplyEmpty) { reply.ok(); }

    fn fsync(&mut self, _r: &Request<'_>, ino: u64, _fh: u64, _datasync: bool, reply: ReplyEmpty) {
        match dbfs_common_fsync_ino(ino as usize) {
            Ok(()) if !self.persist => reply.ok(),
            Ok(()) => match image_snapshot(&self.image) { Ok(()) => reply.ok(), Err(_) => reply.error(libc::EIO) },
            Err(e) => reply.error(errno(e)),
        }
    }

    fn unlink(&mut self, r: &Request<'_>, parent: u64, name: &OsStr, reply: ReplyEmpty) {
        let Some(name) = name.to_str() else { reply.error(libc::EINVAL); return; };
        let result = dbfs_common_unlink(r.uid(), r.gid(), parent as usize, name, None, now());
        match self.finish(result) { Ok(()) => reply.ok(), Err(e) => reply.error(e) }
    }

    fn rmdir(&mut self, r: &Request<'_>, parent: u64, name: &OsStr, reply: ReplyEmpty) {
        let Some(name) = name.to_str() else { reply.error(libc::EINVAL); return; };
        let result = dbfs_common_rmdir(r.uid(), r.gid(), parent as usize, name, now());
        match self.finish(result) { Ok(()) => reply.ok(), Err(e) => reply.error(e) }
    }

    fn rename(&mut self, r: &Request<'_>, parent: u64, name: &OsStr, newparent: u64, newname: &OsStr, _flags: u32, reply: ReplyEmpty) {
        let (Some(name), Some(newname)) = (name.to_str(), newname.to_str()) else { reply.error(libc::EINVAL); return; };
        let result = dbfs_common_rename(r.uid(), r.gid(), parent as usize, name, newparent as usize, newname, 0, now());
        match self.finish(result) { Ok(()) => reply.ok(), Err(e) => reply.error(e) }
    }

    fn link(&mut self, r: &Request<'_>, ino: u64, newparent: u64, newname: &OsStr, reply: ReplyEntry) {
        let Some(newname) = newname.to_str() else { reply.error(libc::EINVAL); return; };
        let result = dbfs_common_link(r.uid(), r.gid(), ino as usize, newparent as usize, newname, now())
            .and_then(|_| dbfs_common_attr(ino as usize));
        match self.finish(result) { Ok(a) => reply.entry(&TTL, &attr(&a), 0), Err(e) => reply.error(e) }
    }

    fn readlink(&mut self, _r: &Request<'_>, ino: u64, reply: fuser::ReplyData) {
        let mut buf = vec![0u8; libc::PATH_MAX as usize];
        match dbfs_common_readlink(ino as usize, &mut buf) {
            Ok(n) => reply.data(&buf[..n]),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn symlink(&mut self, r: &Request<'_>, parent: u64, name: &OsStr, link: &Path, reply: ReplyEntry) {
        let (Some(name), Some(link)) = (name.to_str(), link.to_str()) else { reply.error(libc::EINVAL); return; };
        let result = dbfs_common_create(parent as usize, name, r.uid(), r.gid(), now(), mode(DbfsPermission::S_IFLNK, 0o777), Some(link), None);
        match self.finish(result) { Ok(a) => reply.entry(&TTL, &attr(&a), 0), Err(e) => reply.error(e) }
    }

    fn readdir(&mut self, _r: &Request<'_>, ino: u64, _fh: u64, offset: i64, mut reply: ReplyDirectory) {
        if offset < 0 { reply.error(libc::EINVAL); return; }
        let mut entries = vec![DbfsDirEntry::default(); 4096];
        // The DBFS2 common helper exposes a page whose entries are indexed
        // from zero. FUSE passes back the previous cookie. Re-read the page
        // from zero and skip the already returned entries so small directories
        // do not repeat the first entry forever.
        match dbfs_common_readdir(ino as usize, &mut entries, 0, false) {
            Ok(n) => {
                for (index, e) in entries.into_iter().take(n).enumerate().skip(offset as usize) {
                    let cookie = (index as u64).saturating_add(1);
                    if reply.add(e.ino, cookie as i64, kind(e.kind), OsString::from(e.name)) { break; }
                }
                reply.ok();
            }
            Err(e) => reply.error(errno(e)),
        }
    }

    fn setattr(&mut self, r: &Request<'_>, ino: u64, mode_bits: Option<u32>, uid: Option<u32>, gid: Option<u32>, size: Option<u64>, atime: Option<TimeOrNow>, mtime: Option<TimeOrNow>, _ctime: Option<SystemTime>, _fh: Option<u64>, _crtime: Option<SystemTime>, _chgtime: Option<SystemTime>, _bkuptime: Option<SystemTime>, _flags: Option<u32>, reply: ReplyAttr) {
        let result = (|| -> Result<DbfsAttr, DbfsError> {
            let mut a = dbfs_common_attr(ino as usize)?;
            if uid.is_some() || gid.is_some() { a = dbfs_common_chown(r.uid(), r.gid(), ino as usize, uid, gid, now())?; }
            if let Some(m) = mode_bits { a = dbfs_common_chmod(r.uid(), r.gid(), ino as usize, m as u16, now())?; }
            if let Some(size) = size { a = dbfs_common_truncate(r.uid(), r.gid(), ino as usize, now(), size as usize)?; }
            if atime.is_some() || mtime.is_some() {
                a = dbfs_common_utimens(r.uid(), r.gid(), ino as usize, time_or_now(atime), time_or_now(mtime), now())?;
            }
            Ok(a)
        })();
        match self.finish(result) { Ok(a) => reply.attr(&TTL, &attr(&a)), Err(e) => reply.error(e) }
    }

    fn statfs(&mut self, _r: &Request<'_>, _ino: u64, reply: ReplyStatfs) {
        match dbfs_common_statfs(None, None, None) {
            Ok(s) => reply.statfs(s.f_blocks, s.f_bfree, s.f_bavail, s.f_files, s.f_ffree, s.f_bsize as u32, s.f_namemax as u32, s.f_frsize as u32),
            Err(e) => reply.error(errno(e)),
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut image = PathBuf::from("./dbfs2.m4.jammdb");
    let mut mount = None;
    let mut persist = true;
    // Do not request auto-unmount by default. fuser 0.14 implements that
    // option through an allow-other mount, which requires a system-wide
    // /etc/fuse.conf change. The M4 harness unmounts explicitly with
    // fusermount3 -u.
    let mut options = vec![MountOption::FSName("dbfs2-m4".to_string())];
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_string_lossy().as_ref() {
            "--image" => image = PathBuf::from(args.next().ok_or("--image needs a path")?),
            "--mount-point" => mount = Some(PathBuf::from(args.next().ok_or("--mount-point needs a path")?)),
            "--no-snapshot" => persist = false,
            "--allow-other" => options.push(MountOption::AllowOther),
            "--help" | "-h" => {
                println!("dbfs2-fuse3-adapter --image PATH --mount-point DIR [--allow-other] [--no-snapshot]");
                return Ok(())
            }
            _ => return Err(format!("unknown argument: {:?}", arg).into()),
        }
    }
    let mount = mount.ok_or("--mount-point is required")?;
    image_init(&image)?;
    init_dbfs_mem(DBFS_IMAGE_KEY).map_err(|e| format!("init DBFS2: {e:?}"))?;
    dbfs_common_root_inode(0, 0, now()).map_err(|e| format!("init root: {e:?}"))?;
    if persist {
        image_snapshot(&image)?;
    }
    fs::create_dir_all(&mount)?;
    eprintln!("DBFS2 FUSE3 adapter 0.1.0, image={}, mount={}", image.display(), mount.display());
    fuser::mount2(DbfsFuse { image, persist }, mount, &options)?;
    Ok(())
}

