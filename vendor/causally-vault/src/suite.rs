//! 合同第 1 节的算法，全部交给现成的库。

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hmac::{Hmac, Mac};
use hpke::aead::AesGcm256;
use hpke::kdf::HkdfSha256;
use hpke::kem::DhP256HkdfSha256;
use hpke::{Deserializable, Kem, OpModeR, OpModeS, Serializable};
use rand_core::{CryptoRng, Rng, UnwrapErr};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

/// 32 字节的秘密。一直待在堆上，传来传去只搬指针，不在栈上留影；用完清零。
#[derive(Default)]
pub struct Secret(Box<[u8; 32]>);

impl Secret {
    fn filled(fill: impl FnOnce(&mut [u8; 32])) -> Self {
        let mut out = Self::default();
        fill(&mut out.0);
        out
    }
}

impl std::ops::Deref for Secret {
    type Target = [u8; 32];
    fn deref(&self) -> &[u8; 32] {
        &self.0
    }
}

impl Clone for Secret {
    fn clone(&self) -> Self {
        Self::filled(|out| out.copy_from_slice(&**self))
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

pub(crate) type PrivateKey = <DhP256HkdfSha256 as Kem>::PrivateKey;

pub const PUB: usize = 65;
pub const WRAPPED: usize = 48;
pub const NONCE: usize = 12;
pub const TAG: usize = 16;
pub(crate) const SALT: &[u8] = b"causally-vault/1";

/// 计算时私钥会在寄存器与栈之间搬动，Rust 不清搬走后的旧位置，把这段栈盖掉。
#[inline(never)]
pub(crate) fn wipe_stack() {
    let mut used = [0u8; 64 * 1024];
    used.zeroize();
    std::hint::black_box(&used);
}

/// 经手钥匙的运算都在这里面做，做完就盖栈；带出去的秘密都放在堆上。留到返回调用方时再盖不够：
/// 后面的代码会把栈上没初始化的空位连同残片一起抄进堆里。
pub(crate) fn clean<T>(f: impl FnOnce() -> T) -> T {
    #[inline(never)]
    fn apart<T>(f: impl FnOnce() -> T) -> T {
        f()
    }
    let out = apart(f);
    wipe_stack();
    out
}

pub(crate) fn system() -> impl CryptoRng {
    UnwrapErr(getrandom::SysRng)
}

pub(crate) fn random<const N: usize>(rng: &mut impl CryptoRng) -> Zeroizing<[u8; N]> {
    let mut out = Zeroizing::new([0; N]);
    rng.fill_bytes(&mut *out);
    out
}

pub(crate) fn random_secret(rng: &mut impl CryptoRng) -> Secret {
    Secret::filled(|out| rng.fill_bytes(out))
}

/// 长度对得上才给出 32 字节的秘密。
pub(crate) fn secret(bytes: &[u8]) -> Option<Secret> {
    (bytes.len() == 32).then(|| Secret::filled(|out| out.copy_from_slice(bytes)))
}

pub(crate) fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for part in parts {
        h.update(part);
    }
    h.finalize().into()
}

fn mac(key: &[u8], parts: &[&[u8]]) -> Hmac<Sha256> {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC 接受任何长度的钥匙");
    for part in parts {
        m.update(part);
    }
    m
}

pub(crate) fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    clean(|| mac(key, parts).finalize().into_bytes().into())
}

pub(crate) fn hmac_ok(key: &[u8], parts: &[&[u8]], tag: &[u8]) -> bool {
    clean(|| mac(key, parts).verify_slice(tag).is_ok())
}

pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

/// `len` 超过 255 × 32 时为 `None`。
pub fn hkdf(ikm: &[u8], salt: &[u8], info: &[u8], len: usize) -> Option<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(vec![0; len]);
    clean(|| hkdf::Hkdf::<Sha256>::new(Some(salt), ikm).expand(info, &mut out)).ok()?;
    Some(out)
}

pub(crate) fn hkdf32(ikm: &[u8], salt: &[u8], info: &[u8]) -> Secret {
    clean(|| Secret::filled(|out| hkdf::Hkdf::<Sha256>::new(Some(salt), ikm).expand(info, out).expect("32 字节在上限之内")))
}

/// 第 2 节的 `K(label)`，`ikm` 也可以是种子、恢复码或令牌。
pub(crate) fn derive(ikm: &[u8], info: &str) -> Secret {
    hkdf32(ikm, SALT, info.as_bytes())
}

pub fn aes_seal(key: &[u8; 32], nonce: &[u8; NONCE], aad: &[u8], pt: &[u8]) -> Vec<u8> {
    clean(|| Aes256Gcm::new(key.into()).encrypt(&Nonce::from(*nonce), Payload { msg: pt, aad })).expect("明文长度在 AES-GCM 上限之内")
}

pub fn aes_open(key: &[u8; 32], nonce: &[u8; NONCE], aad: &[u8], ct: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    clean(|| Aes256Gcm::new(key.into()).decrypt(&Nonce::from(*nonce), Payload { msg: ct, aad })).ok().map(Zeroizing::new)
}

/// RFC 9180 §7.1.3 `DeriveKeyPair`
pub(crate) fn derive_key_pair(ikm: &[u8]) -> (Arc<PrivateKey>, [u8; PUB]) {
    clean(|| {
        let (sk, pk) = DhP256HkdfSha256::derive_keypair(ikm);
        (Arc::new(sk), pk.to_bytes().into())
    })
}

pub(crate) fn private_key(bytes: &[u8]) -> Option<(Arc<PrivateKey>, [u8; PUB])> {
    clean(|| {
        let sk = PrivateKey::from_bytes(bytes).ok()?;
        let pk = DhP256HkdfSha256::sk_to_pk(&sk).to_bytes().into();
        Some((Arc::new(sk), pk))
    })
}

pub(crate) fn private_bytes(sk: &PrivateKey) -> Secret {
    clean(|| Secret::filled(|out| sk.write_exact(out)))
}

/// HPKE Base 模式，`aad` 为空。公钥不在曲线上时为 `None`。
pub(crate) fn hpke_seal(rng: &mut impl CryptoRng, pk: &[u8], info: &[u8], secret: &[u8; 32]) -> Option<([u8; PUB], Vec<u8>)> {
    let pk = <DhP256HkdfSha256 as Kem>::PublicKey::from_bytes(pk).ok()?;
    let (enc, ct) =
        clean(|| hpke::single_shot_seal_with_rng::<AesGcm256, HkdfSha256, DhP256HkdfSha256>(&OpModeS::Base, &pk, info, secret, &[], rng)).ok()?;
    Some((enc.to_bytes().into(), ct))
}

pub(crate) fn hpke_open(sk: &PrivateKey, info: &[u8], enc: &[u8], ct: &[u8]) -> Option<Secret> {
    let enc = <DhP256HkdfSha256 as Kem>::EncappedKey::from_bytes(enc).ok()?;
    let pt = clean(|| hpke::single_shot_open::<AesGcm256, HkdfSha256, DhP256HkdfSha256>(&OpModeR::Base, sk, &enc, info, ct, &[])).ok()?;
    secret(&Zeroizing::new(pt))
}

/// 同一套件的 Auth 模式：收的人用 `from` 的公钥核对是谁封的
pub(crate) fn auth_seal(rng: &mut impl CryptoRng, from: &PrivateKey, pk: &[u8], info: &[u8], pt: &[u8]) -> Option<([u8; PUB], Vec<u8>)> {
    let pk = <DhP256HkdfSha256 as Kem>::PublicKey::from_bytes(pk).ok()?;
    let (enc, ct) = clean(|| {
        let mode = OpModeS::Auth((from.clone(), DhP256HkdfSha256::sk_to_pk(from)));
        hpke::single_shot_seal_with_rng::<AesGcm256, HkdfSha256, DhP256HkdfSha256>(&mode, &pk, info, pt, &[], rng)
    })
    .ok()?;
    Some((enc.to_bytes().into(), ct))
}

pub(crate) fn auth_open(sk: &PrivateKey, from: &[u8], info: &[u8], enc: &[u8], ct: &[u8]) -> Option<Vec<u8>> {
    let from = <DhP256HkdfSha256 as Kem>::PublicKey::from_bytes(from).ok()?;
    let enc = <DhP256HkdfSha256 as Kem>::EncappedKey::from_bytes(enc).ok()?;
    clean(|| hpke::single_shot_open::<AesGcm256, HkdfSha256, DhP256HkdfSha256>(&OpModeR::Auth(from), sk, &enc, info, ct, &[])).ok()
}

pub(crate) fn on_curve(pk: &[u8]) -> bool {
    p256::PublicKey::from_sec1_bytes(pk).is_ok_and(|_| pk.len() == PUB)
}

pub fn random_bytes(out: &mut [u8]) {
    system().fill_bytes(out);
}

/// 新的 P-256 密钥对，供「我和你」用；与设备自己的钥匙无关
pub fn generate_pair_key() -> (Secret, [u8; PUB]) {
    let (sk, public) = derive_key_pair(&*random_secret(&mut system()));
    (private_bytes(&sk), public)
}

/// 从存下的私钥算回公钥。不在 1 到阶减 1 之间时为 `None`。
pub fn restore_pair_key(sk: &[u8]) -> Option<[u8; PUB]> {
    private_key(sk).map(|(_, public)| public)
}

/// 共享点的 x 坐标，只能拿去做 HKDF 的输入。私钥不在范围内或对方公钥不在曲线上时为 `None`。
pub fn ecdh_p256(sk: &[u8], pk: &[u8]) -> Option<Secret> {
    let sk = p256::SecretKey::from_slice(sk).ok().filter(|_| sk.len() == 32)?;
    let pk = p256::PublicKey::from_sec1_bytes(pk).ok().filter(|_| pk.len() == PUB)?;
    clean(|| secret(p256::ecdh::diffie_hellman(sk.to_nonzero_scalar(), pk.as_affine()).raw_secret_bytes()))
}
