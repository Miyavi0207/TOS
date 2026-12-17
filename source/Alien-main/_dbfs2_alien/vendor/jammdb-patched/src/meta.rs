use alloc::vec::Vec;
use sha3::{Digest, Sha3_256};

use crate::bucket::BucketMeta;
use crate::page::PageID;

#[repr(C)]
#[derive(Debug, Clone)]
pub(crate) struct Meta {
    pub(crate) meta_page: u32,
    pub(crate) magic: u32,
    pub(crate) version: u32,
    pub(crate) pagesize: u64,
    pub(crate) root: BucketMeta,
    pub(crate) num_pages: PageID,
    pub(crate) freelist_page: PageID,
    pub(crate) tx_id: u64,
    pub(crate) hash: [u8; 32],
}

/// 只读探测用：从一页原始字节里解析出 Meta 的关键字段。
///
/// 存在的理由（M2.2.4）：恢复判定必须能直接读**设备页**，
/// 而不能依赖 `BlockDevFile.data` 这个内存镜像，也不能另写一套 Meta 布局。
#[derive(Clone, Copy, Debug)]
pub struct MetaProbe {
    pub slot: u8,
    pub page_type: u8,
    pub valid: bool,
    pub tx_id: u64,
    pub magic: u32,
    pub version: u32,
    pub pagesize: u64,
    pub root_page: u64,
    pub num_pages: u64,
    pub freelist_page: u64,
}

/// 解析 `pagesize` 字节的原始页（`slot` 仅用于回填来源槽位）。
pub fn probe_meta(buf: &[u8], slot: u8) -> Option<MetaProbe> {
    let need = crate::page::META_OFFSET + core::mem::size_of::<Meta>();
    if buf.len() < need {
        return None;
    }
    let page_type = buf[8];
    #[allow(clippy::cast_ptr_alignment)]
    let m = unsafe { &*(buf.as_ptr().add(crate::page::META_OFFSET) as *const Meta) };
    Some(MetaProbe {
        slot,
        page_type,
        valid: page_type == 0x03 && m.valid(),
        tx_id: m.tx_id,
        magic: m.magic,
        version: m.version,
        pagesize: m.pagesize,
        root_page: m.root.root_page,
        num_pages: m.num_pages,
        freelist_page: m.freelist_page,
    })
}

impl Meta {
    pub(crate) fn valid(&self) -> bool {
        self.hash == self.hash_self()
    }

    pub(crate) fn hash_self(&self) -> [u8; 32] {
        let mut hash_result: [u8; 32] = [0; 32];
        let mut hasher = Sha3_256::new();
        hasher.update(self.bytes());
        let hash = hasher.finalize();
        assert_eq!(hash.len(), 32);
        hash_result.copy_from_slice(&hash[..]);
        hash_result
    }

    fn bytes(&self) -> Vec<u8> {
        // let buf = bytes::BytesMut::new();
        // let mut w = buf.writer();
        // let _ = w.write(&self.meta_page.to_be_bytes());
        // let _ = w.write(&self.magic.to_be_bytes());
        // let _ = w.write(&self.version.to_be_bytes());
        // let _ = w.write(&self.pagesize.to_be_bytes());
        // let _ = w.write(&self.root.root_page.to_be_bytes());
        // let _ = w.write(&self.root.next_int.to_be_bytes());
        // let _ = w.write(&self.num_pages.to_be_bytes());
        // let _ = w.write(&self.freelist_page.to_be_bytes());
        // let _ = w.write(&self.tx_id.to_be_bytes());
        //
        // w.into_inner().freeze()
        let mut buf = Vec::new();
        buf.extend_from_slice(&self.meta_page.to_be_bytes());
        buf.extend_from_slice(&self.magic.to_be_bytes());
        buf.extend_from_slice(&self.version.to_be_bytes());
        buf.extend_from_slice(&self.pagesize.to_be_bytes());
        buf.extend_from_slice(&self.root.root_page.to_be_bytes());
        buf.extend_from_slice(&self.root.next_int.to_be_bytes());
        buf.extend_from_slice(&self.num_pages.to_be_bytes());
        buf.extend_from_slice(&self.freelist_page.to_be_bytes());
        buf.extend_from_slice(&self.tx_id.to_be_bytes());
        buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let mut meta = Meta {
            meta_page: 1,
            magic: 1_234_567_890,
            version: 987_654_321,
            pagesize: 4096,
            root: BucketMeta {
                root_page: 2,
                next_int: 2020,
            },
            num_pages: 13,
            freelist_page: 3,
            tx_id: 8,
            hash: [0; 32],
        };

        assert!(!meta.valid());
        meta.hash = meta.hash_self();
        assert!(meta.valid());
        assert_eq!(meta.hash, meta.hash_self());
        // modify the last property before the hash
        // to change the hash
        meta.tx_id = 88;
        assert_ne!(meta.hash, meta.hash_self());
        // reset hash and make sure it is still valid
        meta.hash = meta.hash_self();
        assert!(meta.valid());
        assert_eq!(meta.hash, meta.hash_self());
    }
}
