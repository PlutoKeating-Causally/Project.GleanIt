use crate::error::{Error, Result};
use crate::json::b64;
use crate::suite::*;
use rand_core::CryptoRng;
use std::sync::Arc;
use zeroize::Zeroizing;

/// 公钥与它的编号
pub(crate) fn kid(public: &[u8; PUB]) -> [u8; 16] {
    sha256(&[public])[..16].try_into().expect("取前 16 字节")
}

/// 一对 P-256 钥匙。私钥离开作用域即清零。
#[derive(Clone)]
pub(crate) struct Pair {
    pub sk: Arc<PrivateKey>,
    pub public: [u8; PUB],
    pub kid: [u8; 16],
}

impl Pair {
    fn new((sk, public): (Arc<PrivateKey>, [u8; PUB])) -> Self {
        Pair { sk, public, kid: kid(&public) }
    }
    pub fn derive(ikm: &[u8]) -> Self {
        Self::new(derive_key_pair(ikm))
    }
    pub fn from_private(sk: &[u8]) -> Option<Self> {
        private_key(sk).map(Self::new)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Device,
    Apple,
    Passkey,
    Recovery,
    /// 读者：GleanIt、Obsidian，或由只读令牌派生
    Reader,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Device => "device",
            Kind::Apple => "apple",
            Kind::Passkey => "passkey",
            Kind::Recovery => "recovery",
            Kind::Reader => "reader",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        [Kind::Device, Kind::Apple, Kind::Passkey, Kind::Recovery, Kind::Reader].into_iter().find(|k| k.name() == name)
    }
    /// 能不能做钥匙目录的收件人
    pub(crate) fn wraps(self) -> bool {
        self != Kind::Reader
    }
}

/// 设备、备用钥匙或读者手里的那把钥匙。
pub struct Key {
    kind: Kind,
    /// 设备、读者、iCloud 是 32 字节随机种子，通行密钥是 PRF 输出，恢复码是 20 个原始字节，令牌是整串令牌
    seed: Zeroizing<Vec<u8>>,
    pub(crate) pair: Pair,
}

impl Key {
    /// 设备或读者的新钥匙
    pub fn generate(kind: Kind) -> Result<Self> {
        match kind {
            Kind::Device | Kind::Apple | Kind::Reader => Self::from_seed(kind, &*random_secret(&mut system())),
            Kind::Passkey | Kind::Recovery => Err(Error::BadRequest),
        }
    }

    /// 从保存下来的种子恢复
    pub fn from_seed(kind: Kind, seed: &[u8]) -> Result<Self> {
        if seed.len() != if kind == Kind::Recovery { 20 } else { 32 } {
            return Err(Error::BadRequest);
        }
        let pair = match kind {
            Kind::Device | Kind::Apple | Kind::Reader => Pair::derive(seed),
            Kind::Passkey => Pair::derive(&*derive(seed, "wrap/passkey")),
            Kind::Recovery => Pair::derive(&*derive(seed, "wrap/recovery")),
        };
        Ok(Key { kind, seed: Zeroizing::new(seed.to_vec()), pair })
    }

    /// 只读令牌 → 交给服务器的认证段与自己的钥匙
    pub fn from_token(token: &str) -> (Secret, Self) {
        let seed = derive(token.as_bytes(), "reader");
        let pair = Pair::derive(&*seed);
        (derive(token.as_bytes(), "auth"), Key { kind: Kind::Reader, seed: Zeroizing::new(seed.to_vec()), pair })
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn public(&self) -> &[u8; PUB] {
        &self.pair.public
    }
    pub fn kid(&self) -> String {
        b64(&self.pair.kid)
    }
    /// 要存进系统保护的存储里的种子
    pub fn seed(&self) -> &[u8] {
        &self.seed
    }

    /// 种子能给一代目录作证的三种
    pub(crate) fn has_anchor(&self) -> bool {
        matches!(self.kind, Kind::Apple | Kind::Passkey | Kind::Recovery)
    }

    pub(crate) fn anchor(&self, sub: &str, generation: u64, chain: &[u8; PUB]) -> [u8; 32] {
        hmac(&*derive(&self.seed, "wrap/anchor"), &anchored(sub, &generation.to_string(), chain))
    }
    pub(crate) fn anchor_ok(&self, sub: &str, generation: u64, chain: &[u8; PUB], tag: &[u8; 32]) -> bool {
        hmac_ok(&*derive(&self.seed, "wrap/anchor"), &anchored(sub, &generation.to_string(), chain), tag)
    }
}

fn anchored<'a>(sub: &'a str, generation: &'a str, chain: &'a [u8; PUB]) -> [&'a [u8]; 5] {
    [sub.as_bytes(), b"|", generation.as_bytes(), b"|", chain]
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn checksum(raw: &[u8]) -> [u8; 2] {
    let h = sha256(&[b"causally-vault/1|recovery|", raw]);
    [CROCKFORD[usize::from(h[0] >> 3)], CROCKFORD[usize::from((h[0] & 7) << 2 | h[1] >> 6)]]
}

/// 新的恢复码与它的钥匙。34 个字符，分组显示由界面做。
pub fn make_recovery_code() -> (Zeroizing<String>, Key) {
    recovery_code(&mut system())
}

fn recovery_code(rng: &mut impl CryptoRng) -> (Zeroizing<String>, Key) {
    let raw = random::<20>(rng);
    let key = Key::from_seed(Kind::Recovery, &*raw).expect("20 字节");
    (encode_recovery(&raw), key)
}

pub(crate) fn encode_recovery(raw: &[u8; 20]) -> Zeroizing<String> {
    let mut code = Zeroizing::new(String::with_capacity(34));
    for five in raw.as_chunks::<5>().0 {
        let n = five.iter().fold(0u64, |n, b| n << 8 | u64::from(*b));
        for i in (0..8).rev() {
            code.push(char::from(CROCKFORD[(n >> (5 * i) & 31) as usize]));
        }
    }
    for c in checksum(raw) {
        code.push(char::from(c));
    }
    code
}

/// 用户抄回来的恢复码 → 钥匙。
pub fn use_recovery_code(code: &str) -> Result<Key> {
    let mut digits = Zeroizing::new(Vec::with_capacity(code.len()));
    for c in code.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let value = CROCKFORD.iter().position(|d| char::from(*d) == c).ok_or(Error::BadCode)?;
        digits.push(value as u8);
    }
    if digits.len() != 34 {
        return Err(Error::BadCode);
    }
    let mut raw = Zeroizing::new([0u8; 20]);
    for (eight, out) in digits.as_chunks::<8>().0.iter().zip(raw.as_chunks_mut::<5>().0) {
        let n = eight.iter().fold(0u64, |n, d| n << 5 | u64::from(*d));
        out.copy_from_slice(&n.to_be_bytes()[3..]);
    }
    if checksum(&*raw) != [CROCKFORD[usize::from(digits[32])], CROCKFORD[usize::from(digits[33])]] {
        return Err(Error::BadCode);
    }
    Key::from_seed(Kind::Recovery, &*raw)
}
