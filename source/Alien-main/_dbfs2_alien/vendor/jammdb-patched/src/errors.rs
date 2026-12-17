use alloc::string::String;
use core::error::Error as StdError;
use core::fmt;
pub(crate) type Result<T> = core::result::Result<T, Error>;
/// Possible database errors
#[derive(Debug)]
pub enum Error {
    /// Tried to create a bucket that already exists
    BucketExists,
    /// Tried to get a bucket that does not exist
    BucketMissing,
    /// Tried to delete a key / value pair that does not exist
    KeyValueMissing,
    /// Tried to get a bucket but found a key / value pair instead, or tried to put a key / value pair but found an existing bucket
    IncompatibleValue,
    /// Tried to write to a read only transaction
    ReadOnlyTx,
    /// Wrapper around a [`std::io::Error`] that occurred while opening the file or writing to it
    Io(core2::io::Error),
    /// Wrapper around a [`PoisonError`]
    Sync(&'static str),
    /// Error returned when the DB is found to be in an invalid state
    InvalidDB(String),
    /// PRE-COMMIT 屏障失败：meta **尚未**写出，磁盘状态一定是旧的，可安全重试。
    PreBarrier(core2::io::Error),
    /// meta 页写入失败：可能只写了一部分（校验必然失败 → 旧 meta 仍有效），
    /// 但也可能整页已写出而错误发生在之后 —— 无法从错误码区分，**保守按不确定处理**。
    MetaWrite(core2::io::Error),
    /// COMMIT 屏障失败：设备可能已经完成写入，只是完成状态没有返回 —— 结果不确定。
    CommitBarrier(core2::io::Error),
    /// 故障注入命中：`(site, model)`。
    Injected(u8, u8),
}

impl StdError for Error {}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::BucketExists => write!(f, "Bucket already exists"),
            Error::BucketMissing => write!(f, "Bucket does not exist"),
            Error::KeyValueMissing => write!(f, "Key / Value pair does not exist"),
            Error::IncompatibleValue => write!(f, "Value not compatible"),
            Error::ReadOnlyTx => write!(f, "Cannot write in a read-only transaction"),
            Error::Io(e) => write!(f, "IO Error: {e}"),
            Error::Sync(s) => write!(f, "Sync Error: {s}"),
            Error::InvalidDB(s) => write!(f, "Invalid DB: {s}"),
            Error::PreBarrier(e) => write!(f, "PRE barrier failed: {e}"),
            Error::MetaWrite(e) => write!(f, "meta write failed: {e}"),
            Error::CommitBarrier(e) => write!(f, "COMMIT barrier failed: {e}"),
            Error::Injected(site, model) => {
                write!(f, "injected failure at site={site} model={model}")
            }
        }
    }
}

impl From<core2::io::Error> for Error {
    fn from(err: core2::io::Error) -> Error {
        Error::Io(err)
    }
}

impl Error {
    /// 这次失败是否**不能**判定提交结果（必须走恢复判定）。
    ///
    /// 判据只依赖"失败发生在哪一步"，不依赖错误码文本：
    /// * PRE 失败 → meta 未写 → 磁盘一定还是旧状态 → `false`（可重试）；
    /// * meta 写入失败 → 可能整页已写出、也可能撕裂 → 无法区分 → `true`；
    /// * COMMIT 失败 → 设备可能已完成 → `true`；
    /// * 注入：能否判定**取决于模型**，这是 M2.2.4 的核心区分 —
    ///   - `PRE`：两种模型 meta 都没写 → `false`；
    ///   - `META.Before`：写操作根本没发生 → `false`（旧 meta 完整）；
    ///   - `META.LostAck`：写了但没屏障 → `true`；
    ///   - `COMMIT`：两种模型都可能已落盘 → `true`。
    pub fn outcome_unknown(&self) -> bool {
        match self {
            Error::PreBarrier(_) => false,
            Error::MetaWrite(_) | Error::CommitBarrier(_) => true,
            // META.Before（model=0）确定没写 → 可重试；
            // META.LostAck / WriteLost（model≠0）调用方无法判定 → 不确定。
            Error::Injected(site, model) => *site == 2 || (*site == 1 && *model != 0),
            _ => false,
        }
    }
}

impl PartialEq for Error {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Error::BucketExists, Error::BucketExists) => true,
            (Error::BucketMissing, Error::BucketMissing) => true,
            (Error::KeyValueMissing, Error::KeyValueMissing) => true,
            (Error::IncompatibleValue, Error::IncompatibleValue) => true,
            (Error::ReadOnlyTx, Error::ReadOnlyTx) => true,
            (Error::Sync(s1), Error::Sync(s2)) => s1 == s2,
            (Error::InvalidDB(s1), Error::InvalidDB(s2)) => s1 == s2,
            (Error::Injected(a1, b1), Error::Injected(a2, b2)) => a1 == a2 && b1 == b2,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;

    #[test]
    fn test_error_display() {
        assert_eq!(format!("{}", Error::BucketExists), "Bucket already exists");
        assert_eq!(format!("{}", Error::BucketMissing), "Bucket does not exist");
        assert_eq!(
            format!("{}", Error::KeyValueMissing),
            "Key / Value pair does not exist"
        );
        assert_eq!(
            format!("{}", Error::IncompatibleValue),
            "Value not compatible"
        );
        assert_eq!(
            format!("{}", Error::ReadOnlyTx),
            "Cannot write in a read-only transaction"
        );

        assert_eq!(
            format!(
                "{}",
                Error::Io(core2::io::Error::new(
                    core2::io::ErrorKind::NotFound,
                    "oopsie"
                ))
            ),
            "IO Error: oopsie"
        );
        assert_eq!(format!("{}", Error::Sync("abc")), "Sync Error: abc");
        assert_eq!(
            format!("{}", Error::InvalidDB(String::from("uh oh"))),
            "Invalid DB: uh oh"
        );
    }
}
