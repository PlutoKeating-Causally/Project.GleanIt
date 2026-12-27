use std::fmt;

/// 合同第 5.5 节的错误名。`BadRequest` 是调用方传错了参数或弄乱了次序，不会由收到的数据引起。
/// 只有名字，不带明文与钥匙。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Error {
    WrongKey = 1,
    Tampered = 2,
    Misplaced = 3,
    UnsupportedSuite = 4,
    DirectoryTampered = 5,
    DirectoryRolledBack = 6,
    Locked = 7,
    BadCode = 8,
    BadRequest = 9,
    TooManyJoins = 10,
    /// 别的写入一直抢先，或名单变了要用户再看一遍；这次什么都没写成
    DirectoryMoved = 11,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub const ALL: [Error; 11] = [
        Error::WrongKey,
        Error::Tampered,
        Error::Misplaced,
        Error::UnsupportedSuite,
        Error::DirectoryTampered,
        Error::DirectoryRolledBack,
        Error::Locked,
        Error::BadCode,
        Error::BadRequest,
        Error::TooManyJoins,
        Error::DirectoryMoved,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Error::WrongKey => "wrong_key",
            Error::Tampered => "tampered",
            Error::Misplaced => "misplaced",
            Error::UnsupportedSuite => "unsupported_suite",
            Error::DirectoryTampered => "directory_tampered",
            Error::DirectoryRolledBack => "directory_rolled_back",
            Error::Locked => "locked",
            Error::BadCode => "bad_code",
            Error::BadRequest => "bad_request",
            Error::TooManyJoins => "too_many_joins",
            Error::DirectoryMoved => "directory_moved",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl std::error::Error for Error {}
