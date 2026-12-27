//! 第 4.3 节：会写回的读者怎么认准库公钥。接上时与设备双向确认，换代后靠旧一代的库私钥作证。

use crate::error::{Error, Result};
use crate::join::{self, digits};
use crate::json::*;
use crate::key::Key;
use crate::suite::*;
use crate::directory::Product;
use serde_json::{Value, json};
use std::sync::Arc;

/// 每个读者最多留几条
pub(crate) const NEXTS: usize = 8;

/// 读者存在本机、以后只封给它的那把库公钥
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub sub: String,
    pub product: Product,
    pub generation: u64,
    pub library: [u8; PUB],
}

impl Pin {
    fn signed<T>(&self, prefix: &str, pk: &[u8; PUB], f: impl FnOnce(&[&[u8]]) -> T) -> T {
        let head = format!("{prefix}|{}|{}|{}|", self.sub, self.product.name(), self.generation);
        f(&[head.as_bytes(), pk, &self.library])
    }

    pub fn short_code(&self, pk: &[u8; PUB], a: &[u8; 32], b: &[u8; 32]) -> String {
        self.signed("sas/reader/1", pk, |p| digits(a, b, p))
    }
    /// 存在读者本机的样子：`{sub, product, gen, pub}`
    pub fn to_json(&self) -> Value {
        json!({ "sub": self.sub, "product": self.product.name(), "gen": self.generation, "pub": b64(&self.library) })
    }
    pub fn from_json(bytes: &[u8]) -> Result<Pin> {
        let p = object(bytes).ok_or(Error::BadRequest)?;
        let parts = || Some(Pin { sub: p.text("sub")?.into(), product: Product::from_name(p.text("product")?)?, generation: p.uint("gen")?, library: p.bytes("pub")? });
        parts().ok_or(Error::BadRequest)
    }
    #[cfg(test)]
    pub(crate) fn tag(&self, q: &Secret, pk: &[u8; PUB]) -> [u8; 32] {
        self.signed("reader/1", pk, |p| hmac(&**q, p))
    }
    pub(crate) fn check_tag(&self, q: &Secret, pk: &[u8; PUB], tag: &[u8]) -> Result<()> {
        if self.signed("reader/1", pk, |p| hmac_ok(&**q, p, tag)) { Ok(()) } else { Err(Error::DirectoryTampered) }
    }

    /// 与服务器答的 `{product, gen, pub, next}` 比。代数更高就从手里这把起逐条验过去，全过才给出新的。
    /// 答 `directory_tampered` 时读者要停写，并把「已停」存在本机。
    pub fn follow(&self, reader: &Key, answer: &[u8]) -> Result<Pin> {
        let a = object(answer).ok_or(Error::DirectoryTampered)?;
        let parts = || Some((a.text("product")?, a.uint("gen")?, a.bytes::<PUB>("pub")?, a.list("next")?));
        let (product, generation, library, next) = parts().ok_or(Error::DirectoryTampered)?;
        if product != self.product.name() {
            return Err(Error::DirectoryTampered);
        }
        if generation < self.generation {
            return Err(Error::DirectoryRolledBack);
        }
        let mut now = self.clone();
        while now.generation < generation {
            now.library = now.step(reader, next).ok_or(Error::DirectoryTampered)?;
            now.generation += 1;
        }
        if now.library == library { Ok(now) } else { Err(Error::DirectoryTampered) }
    }

    fn step(&self, reader: &Key, next: &[Value]) -> Option<[u8; PUB]> {
        let n = next.iter().filter_map(Value::as_object).find(|n| n.uint("gen") == Some(self.generation))?;
        let info = next_info(&self.sub, self.product, self.generation);
        auth_open(&reader.pair.sk, &self.library, &info, &n.bytes::<PUB>("e")?, &unb64(n.text("w")?)?)?.try_into().ok()
    }
}

#[cfg(test)]
pub(crate) fn read_link_scan(message: &str, pk: &[u8; PUB]) -> Result<Secret> {
    join::read_code("r=", message, pk)
}

fn next_info(sub: &str, product: Product, generation: u64) -> Vec<u8> {
    format!("causally-vault/1|next|{sub}|{}|{generation}", product.name()).into_bytes()
}

/// 用第 `generation` 代的库私钥，把下一代的库公钥封给读者
pub(crate) fn seal_next(sub: &str, product: Product, generation: u64, old: &PrivateKey, reader: &[u8; PUB], library: &[u8; PUB]) -> Option<Value> {
    let (e, w) = auth_seal(&mut system(), old, reader, &next_info(sub, product, generation), library)?;
    Some(json!({ "gen": generation, "e": b64(&e), "w": b64(&w) }))
}

enum Step {
    /// 亮出了承诺，等 `b` 与库公钥
    Asked { a: Secret },
    /// 短码在屏幕上，等用户点「一样」
    Shown { pin: Pin },
    /// 二维码在屏幕上
    Scanned { q: Secret },
    Done,
}

/// 读者一侧接上一次。限次的记录由读者自己存，写法是时刻的 JSON 数组。
pub struct Linking {
    key: Arc<Key>,
    sub: String,
    product: Product,
    step: Step,
}

impl Linking {
    /// 返回承诺。`log` 会记上这一次，先存它再发；答 `too_many_joins` 时也要存。
    pub fn request(key: Arc<Key>, sub: &str, product: Product, log: &mut Vec<u64>, now: u64) -> Result<(Self, [u8; 32])> {
        if !join::count(log, now) {
            return Err(Error::TooManyJoins);
        }
        let a = random_secret(&mut system());
        let commit = join::commitment(key.public(), &a);
        Ok((Linking { key, sub: sub.into(), product, step: Step::Asked { a } }, commit))
    }

    /// 放进二维码的口信
    pub fn scan(key: Arc<Key>, sub: &str, product: Product) -> (Self, String) {
        let q = random_secret(&mut system());
        let message = join::message("r=", key.public(), &q);
        (Linking { key, sub: sub.into(), product, step: Step::Scanned { q } }, message)
    }

    fn pin(&self, generation: u64, library: &[u8; PUB]) -> Pin {
        Pin { sub: self.sub.clone(), product: self.product, generation, library: *library }
    }

    /// 收到 `b` 与库公钥之后才亮出 `a`，只有一次。返回 `a` 与短码。
    pub fn reveal(&mut self, b: &[u8; 32], generation: u64, library: &[u8; PUB]) -> Result<(Secret, String)> {
        let Step::Asked { a } = std::mem::replace(&mut self.step, Step::Done) else { return Err(Error::BadRequest) };
        let pin = self.pin(generation, library);
        let code = pin.short_code(self.key.public(), &a, b);
        self.step = Step::Shown { pin };
        Ok((a, code))
    }

    /// 用户点了「一样」。存下它，以后只封给它。
    pub fn confirm(&mut self) -> Result<Pin> {
        let Step::Shown { pin } = std::mem::replace(&mut self.step, Step::Done) else { return Err(Error::BadRequest) };
        Ok(pin)
    }

    pub fn check(&mut self, tag: &[u8], generation: u64, library: &[u8; PUB]) -> Result<Pin> {
        let Step::Scanned { q } = std::mem::replace(&mut self.step, Step::Done) else { return Err(Error::BadRequest) };
        let pin = self.pin(generation, library);
        pin.check_tag(&q, self.key.public(), tag)?;
        Ok(pin)
    }
}
