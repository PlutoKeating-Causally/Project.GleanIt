//! 保险箱合同 `causally.vault.v1` 的 Rust 实现，照第六稿。规则正本是仓库的 `spec/vault.md`，写法与 `ts/src` 逐段对应。
//!
//! 库自己不联网、不落盘、不写日志；错误只有名字。私钥、根钥匙与 `DEK` 离开作用域即清零。
//! 有的：目录、加入与放行、恢复码、撤销、内容、大文件、读者那一侧。没有的：小秘密、通行密钥与 iCloud 的添加、扫码、接读者的设备侧。

mod directory;
mod envelope;
mod error;
mod file;
mod join;
mod json;
mod key;
mod link;
mod session;
mod suite;
mod vault;

#[cfg(test)]
mod tests;

pub use directory::{Past, Product, read_past};
pub use envelope::{Opener, add_recipients, lend, open, seal, share};
pub use error::{Error, Result};
pub use file::{CHUNK, FileReader, FileWriter, head_len};
pub use key::{Key, Kind, use_recovery_code};
pub use link::{Linking, Pin};
pub use session::{Condition, Fault, JoinApproval, JoinRequest, Recovery, RecoveryFile, Remote, Revealed, Revoked, Served, Session, State, Store, read_recovery_file};
pub use suite::{NONCE, PUB, Secret, TAG, WRAPPED, aes_open, aes_seal, ecdh_p256, generate_pair_key, hkdf, random_bytes, restore_pair_key};
pub use vault::{Content, Difference, Dropped, Vault};
