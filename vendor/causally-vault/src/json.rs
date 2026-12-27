//! base64url、JSON 取值与 JCS。

use base64ct::{Base64UrlUnpadded, Encoding};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

/// 双精度能准确表示的最大整数，2^53 − 1
pub(crate) const SAFE: u64 = (1 << 53) - 1;

pub(crate) fn b64(bytes: &[u8]) -> String {
    Base64UrlUnpadded::encode_string(bytes)
}

/// 带填充、末尾多余位不为 0 的一律不收。
pub(crate) fn unb64(text: &str) -> Option<Vec<u8>> {
    Base64UrlUnpadded::decode_vec(text).ok()
}

pub(crate) fn unb64_exact<const N: usize>(text: &str) -> Option<[u8; N]> {
    Zeroizing::new(unb64(text)?).as_slice().try_into().ok()
}

pub(crate) type Object = Map<String, Value>;

pub(crate) fn object(bytes: &[u8]) -> Option<Object> {
    match serde_json::from_slice(bytes).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// `1.0` 也是整数：JSON 不分整数与小数。
pub(crate) fn is_integer(v: &Value) -> bool {
    v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0)
}

pub(crate) fn uint(v: &Value) -> Option<u64> {
    let n = v.as_u64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && *f >= 0.0 && *f <= SAFE as f64).map(|f| f as u64))?;
    (n <= SAFE).then_some(n)
}

pub(crate) trait Fields {
    fn text(&self, key: &str) -> Option<&str>;
    fn uint(&self, key: &str) -> Option<u64>;
    fn bytes<const N: usize>(&self, key: &str) -> Option<[u8; N]>;
    fn list(&self, key: &str) -> Option<&Vec<Value>>;
    fn map(&self, key: &str) -> Option<&Object>;
}

impl Fields for Object {
    fn text(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }
    fn uint(&self, key: &str) -> Option<u64> {
        uint(self.get(key)?)
    }
    fn bytes<const N: usize>(&self, key: &str) -> Option<[u8; N]> {
        unb64_exact(self.text(key)?)
    }
    fn list(&self, key: &str) -> Option<&Vec<Value>> {
        self.get(key)?.as_array()
    }
    fn map(&self, key: &str) -> Option<&Object> {
        self.get(key)?.as_object()
    }
}

/// RFC 8785
pub(crate) fn jcs(v: &impl serde::Serialize) -> Vec<u8> {
    serde_json_canonicalizer::to_vec(v).expect("serde_json::Value 里没有非数与无穷")
}

/// 嵌套最多几层。各语言的解析器在不同的深度上失败
const DEPTH: usize = 100;

/// 写得成规范 JSON：整数的绝对值都在 2^53 − 1 以内，嵌套不超过 100 层
pub(crate) fn plain(v: &Value) -> bool {
    fn at(v: &Value, depth: usize) -> bool {
        depth <= DEPTH
            && match v {
                Value::Number(n) => n.as_f64().is_some_and(|f| f.fract() != 0.0 || f.abs() <= SAFE as f64),
                Value::Array(a) => a.iter().all(|v| at(v, depth + 1)),
                Value::Object(o) => o.values().all(|v| at(v, depth + 1)),
                _ => true,
            }
    }
    at(v, 0)
}

/// 只收规范 JSON 写的对象：照 JCS 再写一遍，与原字节相同
pub(crate) fn canonical(bytes: &[u8]) -> Option<Object> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    if !plain(&v) || *zeroize::Zeroizing::new(jcs(&v)) != bytes {
        return None;
    }
    match v {
        Value::Object(o) => Some(o),
        _ => None,
    }
}

pub(crate) fn text(v: &impl serde::Serialize) -> Vec<u8> {
    serde_json::to_vec(v).expect("serde_json::Value 总能写成 JSON")
}
