//! 第 3.2 节：大文件。一片一片地封与开，不把整份文件放进内存。

use crate::envelope::{Opener, place_ok, recipients, unwrap, wrap};
use crate::error::{Error, Result};
use crate::json::*;
use crate::suite::*;
use rand_core::CryptoRng;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use zeroize::Zeroizing;

pub const CHUNK: u64 = 8_388_608;
const MAGIC: &[u8; 4] = b"CVLT";
/// 头长之前的部分
const PREFIX: usize = 10;

struct Chunks {
    o: String,
    key: Secret,
    size: u64,
    /// 每片明文的摘要，封好或标签过了才记，所以坏了的片重下就行。`size` 没有认证，不按它预留。只在记的一瞬间锁住，几片可以同时解
    seen: Mutex<BTreeMap<u64, [u8; 32]>>,
}

impl Chunks {
    fn new(o: &str, dek: &Secret, size: u64) -> Self {
        Chunks { o: o.into(), key: hkdf32(&**dek, &[], b"chunk"), size, seen: Mutex::default() }
    }
    /// 0 字节的文件也有一片
    fn count(&self) -> u64 {
        self.size.div_ceil(CHUNK).max(1)
    }
    fn len(&self, i: u64) -> Option<usize> {
        let last = self.count() - 1;
        (i <= last).then(|| if i == last { self.size - last * CHUNK } else { CHUNK } as usize)
    }
    fn nonce(i: u64) -> [u8; NONCE] {
        let mut n = [0; NONCE];
        n[4..].copy_from_slice(&i.to_be_bytes());
        n
    }
    fn aad(&self, i: u64) -> Vec<u8> {
        format!("causally-vault/1|chunk|{}|{i}|{}", self.o, u8::from(i + 1 == self.count())).into_bytes()
    }
    fn seen(&self) -> MutexGuard<'_, BTreeMap<u64, [u8; 32]>> {
        self.seen.lock().expect("持锁时不会恐慌")
    }
    /// 写进记录 `d.sha` 的摘要；还有片没经过时为 `None`
    fn sha(&self) -> Option<[u8; 32]> {
        let seen = self.seen();
        (seen.len() as u64 == self.count()).then(|| {
            let parts: Vec<&[u8]> = seen.values().map(|h| h.as_slice()).collect();
            sha256(&parts)
        })
    }
}

fn mime_aad(o: &str) -> Vec<u8> {
    ["causally-vault/1|mime|", o].concat().into_bytes()
}

/// 顺序写，一片只封一次：同一个 nonce 不会封两段话。重传用封好的密文，内容变了就新开一个。
pub struct FileWriter(Chunks);

impl FileWriter {
    /// 返回文件开头要写的字节，后面依次接每一片。
    pub fn start(o: &str, mime: &str, size: u64, to: &[[u8; PUB]]) -> Result<(Self, Vec<u8>)> {
        let mut rng = system();
        let dek = random_secret(&mut rng);
        Self::start_with(&mut rng, o, &dek, mime, size, to)
    }

    pub(crate) fn start_with(rng: &mut impl CryptoRng, o: &str, dek: &Secret, mime: &str, size: u64, to: &[[u8; PUB]]) -> Result<(Self, Vec<u8>)> {
        place_ok(o).map_err(|_| Error::BadRequest)?;
        let to = to.iter().map(|public| wrap(rng, o, dek, public)).collect::<Result<Vec<_>>>()?;
        let mime = aes_seal(&hkdf32(&**dek, &[], b"mime"), &[0; NONCE], &mime_aad(o), mime.as_bytes());
        let head = jcs(&json!({ "o": o, "to": to, "chunk": CHUNK, "size": size, "mime_sealed": b64(&mime) }));
        let len = u32::try_from(head.len()).map_err(|_| Error::BadRequest)?;
        let bytes = [MAGIC.as_slice(), &[1, 1], &len.to_be_bytes(), &head].concat();
        Ok((FileWriter(Chunks::new(o, dek, size)), bytes))
    }

    pub fn chunks(&self) -> u64 {
        self.0.count()
    }

    /// 封下一片。除末片外都是 8 MiB；0 字节的文件写一片空的。
    pub fn write(&mut self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let c = &self.0;
        let i = c.seen().len() as u64;
        if c.len(i) != Some(plaintext.len()) {
            return Err(Error::BadRequest);
        }
        c.seen().insert(i, sha256(&[plaintext]));
        Ok(aes_seal(&c.key, &Chunks::nonce(i), &c.aad(i), plaintext))
    }

    /// 全部写完后，写进引用它的记录的 `sha`。
    pub fn finish(&self) -> Result<String> {
        self.0.sha().map(|h| b64(&h)).ok_or(Error::BadRequest)
    }
}

pub struct FileReader {
    chunks: Chunks,
    mime: Zeroizing<Vec<u8>>,
    offset: u64,
    /// 同一片见过两种内容，整份不再认
    forged: AtomicBool,
}

/// 从文件开头 10 个字节算出整个头有多长，好知道先取多少。
pub fn head_len(prefix: &[u8]) -> Result<u64> {
    if prefix.len() < PREFIX || !prefix.starts_with(MAGIC) {
        return Err(Error::Tampered);
    }
    if prefix[4] != 1 {
        return Err(Error::UnsupportedSuite);
    }
    let len = u32::from_be_bytes(prefix[6..PREFIX].try_into().expect("4 字节"));
    Ok(PREFIX as u64 + u64::from(len))
}

impl FileReader {
    /// `start` 是文件开头的字节，至少含整个头。`wraps` 是数据库 `file_wraps` 里另存的收件人（JSON 数组）。
    pub fn start(who: &(impl Opener + ?Sized), o: &str, start: &[u8], wraps: Option<&[u8]>) -> Result<Self> {
        let offset = head_len(start)?;
        let end = usize::try_from(offset).map_err(|_| Error::Tampered)?;
        let head = start.get(PREFIX..end).and_then(object).ok_or(Error::Tampered)?;
        let parts = || {
            let at = head.text("o").filter(|o| place_ok(o).is_ok())?;
            let to = recipients(head.list("to")?)?;
            head.uint("chunk").filter(|c| *c == CHUNK)?;
            let mime = unb64(head.text("mime_sealed")?).filter(|m| m.len() >= TAG)?;
            Some((at == o, to, head.uint("size")?, mime))
        };
        let (place, mut to, size, mime) = parts().ok_or(Error::Tampered)?;
        if let Some(more) = wraps {
            let more: Vec<Value> = serde_json::from_slice(more).map_err(|_| Error::Tampered)?;
            to.extend(recipients(&more).ok_or(Error::Tampered)?);
        }
        if start[5] != 1 {
            return Err(Error::UnsupportedSuite);
        }
        if !place {
            return Err(Error::Misplaced);
        }
        let (dek, _) = unwrap(who, o, &to)?;
        let mime = aes_open(&hkdf32(&*dek, &[], b"mime"), &[0; NONCE], &mime_aad(o), &mime).ok_or(Error::Tampered)?;
        std::str::from_utf8(&mime).map_err(|_| Error::Tampered)?;
        Ok(FileReader { chunks: Chunks::new(o, &dek, size), mime, offset, forged: AtomicBool::new(false) })
    }

    pub fn mime(&self) -> &str {
        std::str::from_utf8(&self.mime).expect("start 查过")
    }
    /// 头里写的大小，没有认证；`finish` 之前不能当真
    pub fn size(&self) -> u64 {
        self.chunks.size
    }
    pub fn chunks(&self) -> u64 {
        self.chunks.count()
    }
    /// 第 0 片从文件的哪个字节开始
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// 标签过了才交出明文，可以边下边放、跳着取、几片同时解；坏了的重下再来。
    pub fn chunk(&self, i: u64, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let c = &self.chunks;
        if c.len(i).map(|n| n + TAG) != Some(ciphertext.len()) {
            return Err(Error::Tampered);
        }
        let pt = aes_open(&c.key, &Chunks::nonce(i), &c.aad(i), ciphertext).ok_or(Error::Tampered)?;
        let sum = sha256(&[&pt]);
        // 同一片两次内容不同：有人借过这个文件的钥匙，造了一片假的。整份从此不认
        if *c.seen().entry(i).or_insert(sum) != sum {
            self.forged.store(true, Relaxed);
        }
        if self.forged.load(Relaxed) { Err(Error::Tampered) } else { Ok(pt) }
    }

    /// 读完必须调用：核对记录里写的 `{size, sha}`，整份文件被替换只有这一步看得出。少读一片、大小或摘要不符都答 `tampered`。
    pub fn finish(&self, size: u64, sha: &str) -> Result<()> {
        let want = unb64_exact::<32>(sha).ok_or(Error::Tampered)?;
        let ok = !self.forged.load(Relaxed) && size == self.chunks.size && self.chunks.sha() == Some(want);
        if ok { Ok(()) } else { Err(Error::Tampered) }
    }
}
