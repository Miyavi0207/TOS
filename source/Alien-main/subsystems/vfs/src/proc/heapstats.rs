use alloc::sync::Arc;
use core::{cmp::min, fmt, fmt::Write};

use vfscore::{
    error::VfsError,
    file::VfsFile,
    inode::{InodeAttr, VfsInode},
    superblock::VfsSuperBlock,
    utils::{VfsFileStat, VfsNodePerm, VfsNodeType},
    VfsResult,
};

pub struct HeapStatsFile;

struct StatsText {
    bytes: [u8; 384],
    len: usize,
}

impl StatsText {
    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl fmt::Write for StatsText {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len.checked_add(text.len()).ok_or(fmt::Error)?;
        if end > self.bytes.len() {
            return Err(fmt::Error);
        }
        self.bytes[self.len..end].copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

fn contents() -> StatsText {
    let s = mem::heap_stats();
    let mut text = StatsText {
        bytes: [0; 384],
        len: 0,
    };
    write!(
        &mut text,
        "scope=global_allocator_requested_bytes\nbaseline_bytes={}\nlive_bytes={}\npeak_bytes={}\npeak_extra_bytes={}\nalloc_calls_since_reset={}\nfree_calls_since_reset={}\nfailed_allocs_since_reset={}\n",
        s.baseline_bytes,
        s.live_bytes,
        s.peak_bytes,
        s.peak_bytes.saturating_sub(s.baseline_bytes),
        s.alloc_calls,
        s.free_calls,
        s.failed_allocs
    )
    .expect("heapstats output buffer too small");
    text
}

impl VfsFile for HeapStatsFile {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> VfsResult<usize> {
        let data = contents();
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        if start >= data.len {
            return Ok(0);
        }
        let n = min(buf.len(), data.len - start);
        buf[..n].copy_from_slice(&data.as_bytes()[start..start + n]);
        Ok(n)
    }

    fn write_at(&self, _offset: u64, buf: &[u8]) -> VfsResult<usize> {
        let command = core::str::from_utf8(buf).map_err(|_| VfsError::Invalid)?;
        if command.trim() != "reset" {
            return Err(VfsError::Invalid);
        }
        mem::reset_peak_window();
        Ok(buf.len())
    }
}

impl VfsInode for HeapStatsFile {
    fn get_super_block(&self) -> VfsResult<Arc<dyn VfsSuperBlock>> {
        Err(VfsError::NoSys)
    }

    fn node_perm(&self) -> VfsNodePerm {
        VfsNodePerm::empty()
    }

    fn set_attr(&self, _attr: InodeAttr) -> VfsResult<()> {
        Ok(())
    }

    fn get_attr(&self) -> VfsResult<VfsFileStat> {
        Ok(VfsFileStat {
            st_size: contents().len as u64,
            ..Default::default()
        })
    }

    fn inode_type(&self) -> VfsNodeType {
        VfsNodeType::File
    }
}
