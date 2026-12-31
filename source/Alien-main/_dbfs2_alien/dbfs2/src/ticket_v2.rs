//! Durable v2 decision records. Identity is provisioned from a trusted
//! 128-bit random UUID before the first group commit on a fresh database.
use alloc::{collections::BTreeSet, vec::Vec};
use spin::Mutex;
use crate::{DbfsError, DbfsResult};

static SEED: Mutex<Option<[u8; 16]>> = Mutex::new(None);
const LIMIT: u64 = (1u64 << 40) - 1;

pub(crate) fn provision(uuid: [u8; 16]) -> DbfsResult<()> {
    if uuid.iter().all(|b| *b == 0) || (uuid[0] == 0 && uuid[1] == 0 && uuid[2] & 0xfe == 0) {
        return Err(DbfsError::InvalidArgument);
    }
    let mut seed = SEED.lock();
    if let Some(old) = *seed {
        if old != uuid { return Err(DbfsError::InvalidArgument); }
    } else { *seed = Some(uuid); }
    Ok(())
}

fn tag(uuid: &[u8; 16]) -> u64 {
    ((uuid[0] as u64) << 15) | ((uuid[1] as u64) << 7) | ((uuid[2] as u64) >> 1)
}

fn uuid_from(bytes: &[u8]) -> DbfsResult<[u8; 16]> {
    let id: [u8; 16] = bytes.try_into().map_err(|_| DbfsError::Io)?;
    if tag(&id) == 0 { return Err(DbfsError::Io); }
    Ok(id)
}

pub(crate) fn write_record(tx: &jammdb::Tx<'_>, pairs: &[(u64, u64)]) -> DbfsResult<u64> {
    let meta = tx.get_or_create_bucket(&b"ce_meta"[..]).map_err(DbfsError::from)?;
    let was_initialized = meta.get_kv(&b"fs_uuid"[..]).is_some();
    let uuid = match meta.get_kv(&b"fs_uuid"[..]) {
        Some(kv) => {
            let id = uuid_from(kv.value())?;
            if let Some(seed) = *SEED.lock() { if seed != id { return Err(DbfsError::InvalidArgument); } }
            id
        }
        None => {
            if meta.get_kv(&b"next_ticket"[..]).is_some() { return Err(DbfsError::Io); }
            let id = SEED.lock().ok_or(DbfsError::NoData)?;
            meta.put(&b"fs_uuid"[..], id.to_vec()).map_err(DbfsError::from)?;
            id
        }
    };
    let counter = match meta.get_kv(&b"next_ticket"[..]) {
        Some(kv) => u64::from_be_bytes(kv.value().try_into().map_err(|_| DbfsError::Io)?),
        None => {
            if was_initialized {
                return Err(DbfsError::Io);
            }
            1
        }
    };
    if counter == 0 || counter > LIMIT { return Err(DbfsError::Io); }
    let ticket = (tag(&uuid) << 40) | counter;
    meta.put(&b"next_ticket"[..], (counter + 1).to_be_bytes().to_vec()).map_err(DbfsError::from)?;
    let decisions = tx.get_or_create_bucket(&b"ce_group_commits_v2"[..]).map_err(DbfsError::from)?;
    if decisions.get_kv(ticket.to_be_bytes().as_slice()).is_some() { return Err(DbfsError::Io); }
    let mut record = Vec::new();
    record.push(2);
    record.extend_from_slice(&uuid);
    for &(ino, seq) in pairs {
        record.extend_from_slice(&ino.to_be_bytes());
        record.extend_from_slice(&seq.to_be_bytes());
    }
    decisions.put(ticket.to_be_bytes().to_vec(), record).map_err(DbfsError::from)?;
    Ok(ticket)
}

pub(crate) fn status(tx: &jammdb::Tx<'_>, ticket: u64, members: Option<&[u64]>) -> DbfsResult<bool> {
    if ticket == 0 || ticket > i64::MAX as u64 { return Err(DbfsError::InvalidArgument); }
    let bucket = match tx.get_bucket(&b"ce_group_commits_v2"[..]) {
        Ok(b) => b,
        Err(jammdb::Error::BucketMissing) => {
            return match tx.get_bucket(&b"ce_group_commits_v1"[..]) {
                Ok(b) if b.get_kv(ticket.to_be_bytes().as_slice()).is_some() => Err(DbfsError::InvalidArgument),
                Ok(_) | Err(jammdb::Error::BucketMissing) => Ok(false),
                Err(e) => Err(DbfsError::from(e)),
            };
        }
        Err(e) => return Err(DbfsError::from(e)),
    };
    let kv = match bucket.get_kv(ticket.to_be_bytes().as_slice()) {
        Some(kv) => kv,
        None => return match tx.get_bucket(&b"ce_group_commits_v1"[..]) {
            Ok(b) if b.get_kv(ticket.to_be_bytes().as_slice()).is_some() => Err(DbfsError::InvalidArgument),
            Ok(_) | Err(jammdb::Error::BucketMissing) => Ok(false),
            Err(e) => Err(DbfsError::from(e)),
        },
    };
    let record = kv.value();
    if record.len() < 33 || (record.len() - 17) % 16 != 0 { return Err(DbfsError::Io); }
    if record[0] != 2 { return Err(DbfsError::Io); }
    let id = uuid_from(&record[1..17])?;
    let meta = tx.get_bucket(&b"ce_meta"[..]).map_err(|_| DbfsError::Io)?;
    let stored = meta.get_kv(&b"fs_uuid"[..]).ok_or(DbfsError::Io)?;
    let stored = uuid_from(stored.value())?;
    let next = meta.get_kv(&b"next_ticket"[..]).ok_or(DbfsError::Io)?;
    let next = u64::from_be_bytes(next.value().try_into().map_err(|_| DbfsError::Io)?);
    if next == 0 || next > LIMIT + 1 || (ticket & LIMIT) == 0 || (ticket & LIMIT) >= next {
        return Err(DbfsError::Io);
    }
    if id != stored || tag(&id) != ticket >> 40 { return Err(DbfsError::InvalidArgument); }
    let mut actual = BTreeSet::new();
    for pair in record[17..].chunks_exact(16) {
        let ino = u64::from_be_bytes(pair[..8].try_into().unwrap());
        let seq = u64::from_be_bytes(pair[8..].try_into().unwrap());
        if seq == 0 || !actual.insert(ino) { return Err(DbfsError::Io); }
    }
    if let Some(members) = members {
        if actual != members.iter().copied().collect() { return Err(DbfsError::InvalidArgument); }
    }
    Ok(true)
}
