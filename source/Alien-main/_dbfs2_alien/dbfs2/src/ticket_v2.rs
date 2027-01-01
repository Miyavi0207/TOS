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

#[cfg(test)]
mod record_tests {
    use super::*;
    use alloc::sync::Arc;
    use jammdb::DB;

    fn database() -> DB {
        DB::open::<jammdb::memfile::FileOpenOptions, _>(
            Arc::new(jammdb::memfile::FakeMap), "wp2-ticket-record-test"
        ).unwrap()
    }

    fn put(db: &DB, bucket: &[u8], key: &[u8], value: &[u8]) {
        let tx = db.tx(true).unwrap();
        tx.get_or_create_bucket(bucket).unwrap().put(key, value).unwrap();
        tx.commit().unwrap();
    }

    #[test]
    fn ticket_record_corruption_and_legacy_rejection() {
        let db = database();
        let id = [0x42u8; 16];
        provision(id).unwrap();
        let tx = db.tx(true).unwrap();
        let ticket = write_record(&tx, &[(7, 1), (9, 2)]).unwrap();
        tx.commit().unwrap();
        let key = ticket.to_be_bytes();
        {
            let tx = db.tx(false).unwrap();
            assert!(matches!(status(&tx, ticket, Some(&[7, 9])), Ok(true)));
            assert!(matches!(status(&tx, ticket, Some(&[7])), Err(DbfsError::InvalidArgument)));
        }
        let mut record = alloc::vec![2];
        record.extend_from_slice(&id);
        record.extend_from_slice(&7u64.to_be_bytes());
        record.extend_from_slice(&1u64.to_be_bytes());
        let good = record.clone();
        record[0] = 1;
        put(&db, b"ce_group_commits_v2", &key, &record);
        assert!(matches!(status(&db.tx(false).unwrap(), ticket, None), Err(DbfsError::Io)));
        put(&db, b"ce_group_commits_v2", &key, &good[..20]);
        assert!(matches!(status(&db.tx(false).unwrap(), ticket, None), Err(DbfsError::Io)));
        let mut duplicate = good.clone();
        duplicate.extend_from_slice(&good[17..]);
        put(&db, b"ce_group_commits_v2", &key, &duplicate);
        assert!(matches!(status(&db.tx(false).unwrap(), ticket, None), Err(DbfsError::Io)));
        let mut zero_seq = good.clone();
        zero_seq[25..33].fill(0);
        put(&db, b"ce_group_commits_v2", &key, &zero_seq);
        assert!(matches!(status(&db.tx(false).unwrap(), ticket, None), Err(DbfsError::Io)));
        put(&db, b"ce_group_commits_v2", &key, &good);
        put(&db, b"ce_meta", b"next_ticket", &[0u8; 8]);
        assert!(matches!(status(&db.tx(false).unwrap(), ticket, None), Err(DbfsError::Io)));
        let legacy = (ticket + 1).to_be_bytes();
        put(&db, b"ce_group_commits_v1", &legacy, b"legacy");
        assert!(matches!(status(&db.tx(false).unwrap(), ticket + 1, None), Err(DbfsError::InvalidArgument)));
    }
}
