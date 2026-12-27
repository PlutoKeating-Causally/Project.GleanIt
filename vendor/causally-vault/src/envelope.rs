//! 第 3.1 节：小对象信封。

use crate::error::{Error, Result};
use crate::json::*;
use crate::key::{Key, Pair, kid};
use crate::suite::*;
use rand_core::CryptoRng;
use serde_json::{Value, json};
use zeroize::Zeroizing;

/// 按编号找得到私钥的地方：一把钥匙，或整个保险箱。
pub trait Opener {
    #[doc(hidden)]
    fn private(&self, kid: &[u8; 16]) -> Option<&PrivateKey>;
}

impl Opener for Key {
    fn private(&self, kid: &[u8; 16]) -> Option<&PrivateKey> {
        (self.pair.kid == *kid).then_some(&self.pair.sk)
    }
}

impl Opener for Pair {
    fn private(&self, kid: &[u8; 16]) -> Option<&PrivateKey> {
        (self.kid == *kid).then_some(&self.sk)
    }
}

pub(crate) struct Recipient {
    pub kid: [u8; 16],
    e: [u8; PUB],
    w: [u8; WRAPPED],
}

fn info(o: &str) -> Vec<u8> {
    ["causally-vault/1|dek|", o].concat().into_bytes()
}

fn aad(o: &str) -> Vec<u8> {
    ["causally-vault/1|obj|", o].concat().into_bytes()
}

pub(crate) fn place_ok(o: &str) -> Result<()> {
    if o.is_empty() || o.contains('|') { Err(Error::Tampered) } else { Ok(()) }
}

/// 把 `DEK` 封给一把公钥，得 `to` 里的一项。公钥不在曲线上答 `bad_request`。
pub(crate) fn wrap(rng: &mut impl CryptoRng, o: &str, dek: &Secret, public: &[u8; PUB]) -> Result<Value> {
    let (e, w) = hpke_seal(rng, public, &info(o), dek).ok_or(Error::BadRequest)?;
    Ok(json!({ "k": b64(&kid(public)), "e": b64(&e), "w": b64(&w) }))
}

pub(crate) fn recipients(to: &[Value]) -> Option<Vec<Recipient>> {
    to.iter()
        .map(|r| {
            let r = r.as_object()?;
            Some(Recipient { kid: r.bytes("k")?, e: r.bytes("e")?, w: r.bytes("w")? })
        })
        .collect()
}

/// 解出 `DEK`，并说明用的是哪把钥匙。
pub(crate) fn unwrap(who: &(impl Opener + ?Sized), o: &str, to: &[Recipient]) -> Result<(Secret, [u8; 16])> {
    let (r, sk) = to.iter().find_map(|r| Some((r, who.private(&r.kid)?))).ok_or(Error::WrongKey)?;
    let dek = hpke_open(sk, &info(o), &r.e, &r.w).ok_or(Error::WrongKey)?;
    Ok((dek, r.kid))
}

pub(crate) struct Envelope {
    object: Object,
    to: Vec<Recipient>,
    n: [u8; NONCE],
    c: Vec<u8>,
}

impl Envelope {
    /// 次序照合同：`v` → 其余结构 → 套件 → `o`。
    pub fn parse(o: &str, bytes: &[u8]) -> Result<Self> {
        Self::read(o, object(bytes).ok_or(Error::Tampered)?)
    }
    pub fn read(o: &str, object: Object) -> Result<Self> {
        let v = object.get("v").filter(|v| is_integer(v)).ok_or(Error::Tampered)?;
        if uint(v) != Some(1) {
            return Err(Error::UnsupportedSuite);
        }
        let parts = || {
            let s = object.get("s").filter(|s| is_integer(s))?;
            let at = object.text("o").filter(|o| place_ok(o).is_ok())?;
            let to = recipients(object.list("to")?)?;
            let c = unb64(object.text("c")?).filter(|c| c.len() >= TAG)?;
            Some((uint(s) == Some(1), at == o, to, object.bytes("n")?, c))
        };
        let (suite, place, to, n, c) = parts().ok_or(Error::Tampered)?;
        if !suite {
            return Err(Error::UnsupportedSuite);
        }
        if !place {
            return Err(Error::Misplaced);
        }
        Ok(Envelope { object, to, n, c })
    }

    pub fn open(&self, who: &(impl Opener + ?Sized), o: &str) -> Result<(Zeroizing<Vec<u8>>, [u8; 16])> {
        let (dek, kid) = unwrap(who, o, &self.to)?;
        let pt = aes_open(&dek, &self.n, &aad(o), &self.c).ok_or(Error::Tampered)?;
        Ok((pt, kid))
    }
}

pub(crate) fn seal_parts(rng: &mut impl CryptoRng, o: &str, dek: &Secret, nonce: &[u8; NONCE], pt: &[u8], to: &[[u8; PUB]]) -> Result<Value> {
    place_ok(o).map_err(|_| Error::BadRequest)?;
    let to = to.iter().map(|public| wrap(rng, o, dek, public)).collect::<Result<Vec<_>>>()?;
    Ok(json!({ "v": 1, "s": 1, "o": o, "to": to, "n": b64(nonce), "c": b64(&aes_seal(dek, nonce, &aad(o), pt)) }))
}

pub(crate) fn seal_value(o: &str, pt: &[u8], to: &[[u8; PUB]]) -> Result<Value> {
    let mut rng = system();
    let dek = random_secret(&mut rng);
    let nonce = random::<NONCE>(&mut rng);
    seal_parts(&mut rng, o, &dek, &nonce, pt, to)
}

/// 封给几把公钥。只要有公钥就能封，未放行的设备也能写。
pub fn seal(o: &str, plaintext: &[u8], to: &[[u8; PUB]]) -> Result<Vec<u8>> {
    seal_value(o, plaintext, to).map(|v| text(&v))
}

/// `o` 由调用方按信封所在的位置算出。
pub fn open(who: &(impl Opener + ?Sized), o: &str, envelope: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    Envelope::parse(o, envelope)?.open(who, o).map(|(pt, _)| pt)
}

/// 给已有信封加几个收件人，正文不重写。已经有的跳过。
pub fn add_recipients(who: &(impl Opener + ?Sized), o: &str, envelope: &[u8], publics: &[[u8; PUB]]) -> Result<Vec<u8>> {
    let mut e = Envelope::parse(o, envelope)?;
    // 连正文一起验过才加，免得把坏信封再传给别人
    e.open(who, o)?;
    let (dek, _) = unwrap(who, o, &e.to)?;
    let mut have: Vec<_> = e.to.iter().map(|r| r.kid).collect();
    let to = e.object["to"].as_array_mut().expect("parse 查过");
    for public in publics {
        if !have.contains(&kid(public)) {
            to.push(wrap(&mut system(), o, &dek, public)?);
            have.push(kid(public));
        }
    }
    Ok(text(&e.object))
}

fn parse_to(to: &[u8]) -> Result<Vec<Recipient>> {
    let list: Vec<Value> = serde_json::from_slice(to).map_err(|_| Error::Tampered)?;
    recipients(&list).ok_or(Error::Tampered)
}

/// 收件人另存在 `file_wraps` 的大文件：由现有的 `to` 得出给 `public` 的一项。
pub fn share(who: &(impl Opener + ?Sized), o: &str, to: &[u8], public: &[u8; PUB]) -> Result<Vec<u8>> {
    place_ok(o)?;
    let (dek, _) = unwrap(who, o, &parse_to(to)?)?;
    wrap(&mut system(), o, &dek, public).map(|v| text(&v))
}

/// 这一个对象自己的钥匙，加工台借文件时用（第 5.4 节）。
pub fn lend(who: &(impl Opener + ?Sized), o: &str, to: &[u8]) -> Result<Secret> {
    place_ok(o)?;
    unwrap(who, o, &parse_to(to)?).map(|(dek, _)| dek)
}
