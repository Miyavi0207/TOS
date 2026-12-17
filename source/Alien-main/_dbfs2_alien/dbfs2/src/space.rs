//! 空间记账（M2.2 修复项）。
//!
//! ## 为什么不能沿用旧的记账
//! 旧实现只在 `truncate` 里按**逻辑长度差**记账（扩展扣 `new-old`，缩短退
//! `(current_block-start)*SLICE_SIZE`），而真正的写路径分配切片时**一分钱都不记**。
//! 结果是"写了 32 KiB 免费"，账目与磁盘实际占用脱节。
//!
//! ## 现在的口径
//! * 记账单位 = **已分配的数据切片**（`zdata:*` 键），每片 `SLICE_SIZE` 字节；
//! * `super_blk.disk_size` 定为**剩余字节**（沿用旧字段含义：分配减、释放加）；
//! * 每个 inode 的已计费字节存在自己的 bucket 里（`alloc_bytes`），用于算增量；
//! * 每次写提交 / 截断提交后**全量重算**该 inode 的切片数，再按差值调整全局剩余空间。
//!   重算是幂等的：重复 truncate、重复提交都不会重复扣/重复退。
//!
//! 全量重算在 M2.2 是为了把账先做对；M2.3 再考虑换成增量记账（当前每 inode 的键数很小）。

use crate::{DbfsError, DbfsResult, SLICE_SIZE};

/// 数据切片键前缀（`generate_data_key_with_number` 生成）。
const DATA_PREFIX: &[u8] = b"zdata:";

/// inode bucket 里记录"已计费字节"的键。
const ALLOC_KEY: &str = "alloc_bytes";

fn read_u64(kv: Option<jammdb::KVPair<'_, '_>>) -> u64 {
    match kv {
        Some(kv) => u64::from_be_bytes(kv.value().try_into().unwrap()),
        None => 0,
    }
}

/// 数一个 inode bucket 里实际存在的切片数。
pub fn count_slices(bucket: &jammdb::Bucket<'_, '_>) -> u64 {
    let mut n = 0u64;
    for kv in bucket.kv_pairs() {
        if kv.key().starts_with(DATA_PREFIX) {
            n += 1;
        }
    }
    n
}

/// 读取全局剩余字节。
pub fn free_bytes(tx: &jammdb::Tx<'_>) -> DbfsResult<u64> {
    let sb = tx.get_bucket("super_blk".as_bytes())?;
    Ok(read_u64(sb.get_kv("disk_size")))
}

/// 读取某个 inode 的已计费字节。
pub fn inode_alloc(tx: &jammdb::Tx<'_>, ino: usize) -> DbfsResult<u64> {
    let bucket = tx.get_bucket(ino.to_be_bytes())?;
    Ok(read_u64(bucket.get_kv(ALLOC_KEY)))
}

/// 把某个 inode 的记账与"实际切片数"对齐，并按差值调整全局剩余空间。
///
/// 调用点：直接写提交前、CE 提交前、truncate 提交前。
/// 幂等：`new_alloc == old_alloc` 时什么都不做。
pub fn settle(tx: &jammdb::Tx<'_>, ino: usize) -> DbfsResult<()> {
    let bucket = match tx.get_bucket(ino.to_be_bytes()) {
        Ok(b) => b,
        Err(_) => return Ok(()), // 目录/已删除的 inode 不记账
    };
    let new_alloc = count_slices(&bucket) * SLICE_SIZE as u64;
    let old_alloc = read_u64(bucket.get_kv(ALLOC_KEY));
    if new_alloc == old_alloc {
        return Ok(());
    }

    let sb = tx.get_bucket("super_blk".as_bytes())?;
    let free = read_u64(sb.get_kv("disk_size"));
    if new_alloc > old_alloc {
        let need = new_alloc - old_alloc;
        if free < need {
            return Err(DbfsError::NoSpace);
        }
        sb.put("disk_size", (free - need).to_be_bytes())?;
    } else {
        sb.put("disk_size", (free + (old_alloc - new_alloc)).to_be_bytes())?;
    }
    bucket.put(ALLOC_KEY, new_alloc.to_be_bytes())?;
    log::warn!(
        "[space] settle ino={} alloc {} -> {} free={}",
        ino,
        old_alloc,
        new_alloc,
        if new_alloc > old_alloc {
            free - (new_alloc - old_alloc)
        } else {
            free + (old_alloc - new_alloc)
        }
    );
    Ok(())
}

/// 删除整个 inode 之前，把它占用的空间退还给全局剩余空间。
///
/// 调用点：`unlink` 里 `delete_bucket` 之前（bucket 一删，切片键就没了，事后无法再数）。
pub fn release_all(tx: &jammdb::Tx<'_>, ino: usize) -> DbfsResult<()> {
    let bucket = match tx.get_bucket(ino.to_be_bytes()) {
        Ok(b) => b,
        Err(_) => return Ok(()),
    };
    let old_alloc = read_u64(bucket.get_kv(ALLOC_KEY));
    if old_alloc == 0 {
        return Ok(());
    }
    let sb = tx.get_bucket("super_blk".as_bytes())?;
    let free = read_u64(sb.get_kv("disk_size"));
    sb.put("disk_size", (free + old_alloc).to_be_bytes())?;
    log::warn!("[space] release ino={} bytes={} free={}", ino, old_alloc, free + old_alloc);
    Ok(())
}
