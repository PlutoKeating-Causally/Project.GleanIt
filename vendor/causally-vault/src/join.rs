//! 第 4.1 节的计算：承诺、短码、口信、标记与限次。次序由 `session` 把住。

use crate::error::{Error, Result};
use crate::json::*;
use crate::suite::*;
use zeroize::Zeroizing;

pub(crate) const WINDOW: u64 = 10 * 60 * 1000;
const TRIES: usize = 3;

/// 还算数的那几次。时钟被往回拨时，记录在将来的当作现在，所以最多再等 10 分钟
pub(crate) fn recent(log: &[u64], now: u64) -> Vec<u64> {
    log.iter().map(|at| *at.min(&now)).filter(|at| now - at < WINDOW).collect()
}

/// 理一遍记录；还能再试就记上这一次，答真
pub(crate) fn count(log: &mut Vec<u64>, now: u64) -> bool {
    *log = recent(log, now);
    let allowed = log.len() < TRIES;
    if allowed {
        log.push(now);
    }
    allowed
}

pub(crate) fn commitment(pk: &[u8; PUB], a: &[u8; 32]) -> [u8; 32] {
    sha256(&[pk, a])
}

pub(crate) fn short_code(sub: &str, pk: &[u8; PUB], a: &[u8; 32], b: &[u8; 32], t: &[u8; PUB]) -> String {
    digits(a, b, &[b"sas/1", sub.as_bytes(), pk, t])
}

pub(crate) fn digits(a: &[u8; 32], b: &[u8; 32], parts: &[&[u8]]) -> String {
    let h = hmac(&Zeroizing::new([*a, *b].concat()), parts);
    format!("{:06}", u32::from_be_bytes([h[0], h[1], h[2], h[3]]) % 1_000_000)
}

/// `prefix` 分得开加设备的 `v=` 与接读者的 `r=`
pub(crate) fn message(prefix: &str, pk: &[u8; PUB], q: &[u8; 32]) -> String {
    format!("{prefix}{}.{}", b64(&sha256(&[pk])), b64(q))
}

/// 口信与 `pk` 对得上才给出 `q`
#[cfg(test)]
pub(crate) fn read_message(message: &str, pk: &[u8; PUB]) -> Result<Secret> {
    read_code("v=", message, pk)
}

#[cfg(test)]
pub(crate) fn read_code(prefix: &str, message: &str, pk: &[u8; PUB]) -> Result<Secret> {
    let parts = || {
        let (digest, q) = message.strip_prefix(prefix)?.split_once('.')?;
        (unb64_exact::<32>(digest)? == sha256(&[pk])).then_some(())?;
        unb64_exact::<32>(q).and_then(|q| secret(&q))
    };
    parts().ok_or(Error::Tampered)
}

#[cfg(test)]
fn tag_parts<'a>(sub: &'a str, pk: &'a [u8; PUB], t: &'a [u8; PUB]) -> [&'a [u8]; 4] {
    [b"join/1", sub.as_bytes(), pk, t]
}

#[cfg(test)]
pub(crate) fn tag(q: &Secret, sub: &str, pk: &[u8; PUB], t: &[u8; PUB]) -> [u8; 32] {
    hmac(&**q, &tag_parts(sub, pk, t))
}

#[cfg(test)]
pub(crate) fn check_tag(q: &Secret, sub: &str, pk: &[u8; PUB], t: &[u8; PUB], tag: &[u8]) -> Result<()> {
    if hmac_ok(&**q, &tag_parts(sub, pk, t), tag) { Ok(()) } else { Err(Error::DirectoryTampered) }
}

pub(crate) fn check_commitment(c: &[u8; 32], pk: &[u8; PUB], a: &[u8; 32]) -> Result<()> {
    if same(&commitment(pk, a), c) { Ok(()) } else { Err(Error::Tampered) }
}
