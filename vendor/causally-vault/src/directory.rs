//! 第 4 节钥匙目录：结构、旧代的链、打开时的核对、本机记住的名单。

use crate::envelope::Opener;
use crate::error::{Error, Result};
use crate::json::*;
use crate::key::{Key, Pair};
use crate::suite::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Sayit,
    Jellit,
}

impl Product {
    pub const ALL: [Product; 2] = [Product::Sayit, Product::Jellit];
    pub fn name(self) -> &'static str {
        match self {
            Product::Sayit => "sayit",
            Product::Jellit => "jellit",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
    /// 位置 `o` 属于哪个产品
    pub fn of(o: &str) -> Option<Self> {
        Self::from_name(o.split_once('/')?.0)
    }
}

/// 一代根钥匙与它派生出的全部钥匙。
#[derive(Clone)]
pub(crate) struct Root {
    pub r: Secret,
    libs: [Pair; 2],
    pub chain: Pair,
    pub dir: Secret,
    pub author: Secret,
}

impl Root {
    pub fn new(r: Secret) -> Self {
        let pair = |label| Pair::derive(&*derive(&*r, label));
        let (libs, chain) = ([pair("lib/sayit"), pair("lib/jellit")], pair("chain"));
        let (dir, author) = (derive(&*r, "dir"), derive(&*r, "author"));
        Root { r, libs, chain, dir, author }
    }
    pub fn lib(&self, product: Product) -> &Pair {
        &self.libs[product as usize]
    }
    pub fn publics(&self) -> [[u8; PUB]; 2] {
        [self.libs[0].public, self.libs[1].public]
    }
}

/// 旧代的链里的一条：第 `gen` 代的根，由下一代的根派生的钥匙封着。写进去就不再变。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Past {
    #[serde(rename = "gen")]
    pub generation: u64,
    pub n: String,
    pub c: String,
}

impl Past {
    fn read(v: &Value) -> Option<Self> {
        let x = v.as_object()?;
        x.bytes::<NONCE>("n")?;
        x.bytes::<WRAPPED>("c")?;
        Some(Past { generation: x.uint("gen").filter(|g| *g > 0)?, n: x.text("n")?.into(), c: x.text("c")?.into() })
    }
}

/// 服务器或文件给的旧代的链。坏的不要，那一代就当没有。
pub fn read_past(list: &Value) -> Vec<Past> {
    list.as_array().into_iter().flatten().filter_map(Past::read).collect()
}

/// 手里的进度，从本机存着的目录取出。`chain` 由根唯一决定，核对它等于核对根钥匙，而根钥匙不必落盘。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    pub generation: u64,
    pub seq: u64,
    pub chain: String,
}

impl Held {
    pub fn of(d: &Object) -> Self {
        Held { generation: generation(d), seq: number(d, "seq"), chain: str_of(d, "chain").into() }
    }
    pub fn at(&self) -> (u64, u64) {
        (self.generation, self.seq)
    }
}

// 下面几个只用在 `parse` 查过的目录上
pub(crate) fn number(d: &Object, key: &str) -> u64 {
    d.uint(key).expect("parse 查过")
}
pub(crate) fn generation(d: &Object) -> u64 {
    number(d, "gen")
}
pub(crate) fn str_of<'a>(d: &'a Object, key: &str) -> &'a str {
    d.text(key).expect("parse 查过")
}
pub(crate) fn items<'a>(d: &'a Object, key: &str) -> impl DoubleEndedIterator<Item = &'a Object> + Clone {
    d.list(key).expect("parse 查过").iter().map(|x| x.as_object().expect("parse 查过"))
}
pub(crate) fn texts(d: &Object, key: &str) -> Vec<String> {
    d.list(key).expect("parse 查过").iter().map(|x| x.as_str().expect("parse 查过").into()).collect()
}
pub(crate) fn public_of(x: &Object) -> [u8; PUB] {
    x.bytes("pub").expect("parse 查过")
}
pub(crate) fn product_of(x: &Object) -> Product {
    x.text("product").and_then(Product::from_name).expect("parse 查过")
}
/// 读者按产品加公钥认
pub(crate) fn reader_key(r: &Object) -> String {
    format!("{}|{}", str_of(r, "product"), str_of(r, "pub"))
}
pub(crate) fn is_device(w: &Object) -> bool {
    w.text("kind") == Some("device")
}

/// 编号会拼进 `o` 与 `info`
pub(crate) fn id_ok(id: &str) -> bool {
    !id.is_empty() && !id.contains('|')
}

fn well_formed(d: &Object) -> Option<()> {
    let generation = d.uint("gen").filter(|g| *g > 0)?;
    d.uint("seq").filter(|s| *s > 0)?;
    let libs = d.map("libs")?;
    for p in Product::ALL {
        libs.bytes::<PUB>(p.name())?;
    }
    d.bytes::<PUB>("chain")?;
    d.bytes::<32>("mac")?;
    let prev = d.get("prev")?;
    if generation == 1 { prev.is_null() } else { Past::read(prev)?.generation == generation - 1 }.then_some(())?;
    let sealed = |x: &Object| Some((x.bytes::<PUB>("e")?, x.bytes::<WRAPPED>("w")?));
    let id = |x: &Object| x.text("id").filter(|id| id_ok(id)).map(|_| ());
    for w in d.list("wraps")? {
        let w = w.as_object()?;
        // 编号重复、种类不认识、公钥不在曲线上的，打开时容得下，换代时剔掉
        id(w)?;
        w.text("kind")?;
        w.bytes::<PUB>("pub")?;
        sealed(w)?;
        w.map("label")?;
        w.uint("at")?;
        w.get("os").is_none_or(Value::is_string).then_some(())?;
        w.get("sync").is_none_or(Value::is_boolean).then_some(())?;
        w.get("until").is_none_or(|t| uint(t).is_some()).then_some(())?;
        w.get("unsaved").is_none_or(|u| *u == true).then_some(())?;
        if let Some(a) = w.get("anchor") {
            let a = a.as_object()?;
            a.uint("gen")?;
            a.bytes::<32>("t")?;
        }
    }
    for a in d.list("adopted")? {
        let a = a.as_object()?;
        Product::from_name(a.text("product")?)?;
        a.bytes::<16>("kid")?;
        sealed(a)?;
    }
    for r in d.list("readers")? {
        let r = r.as_object()?;
        id(r)?;
        Product::from_name(r.text("product")?)?;
        r.bytes::<PUB>("pub")?;
        r.map("scope")?;
        r.uint("at")?;
        for n in r.get("next").map_or(Some(&vec![]), Value::as_array)? {
            let n = n.as_object()?;
            n.uint("gen")?;
            n.bytes::<PUB>("e")?;
            n.bytes::<{ PUB + TAG }>("w")?;
        }
    }
    for kid in d.list("retired")? {
        unb64_exact::<16>(kid.as_str()?)?;
    }
    let rekey = d.get("rekey")?;
    if !rekey.is_null() {
        let rekey = rekey.as_object()?;
        rekey.uint("gen").filter(|g| *g > 0)?;
        rekey.uint("at")?;
        let by = rekey.get("by")?;
        (by.is_null() || by.as_str().is_some_and(id_ok)).then_some(())?;
        for m in rekey.list("removed")? {
            let m = m.as_object()?;
            id(m)?;
            m.text("kind")?;
            m.map("label")?;
        }
    }
    Some(())
}

/// 只查结构；`v` 不认识答 `unsupported_suite`，其余不合法答 `directory_tampered`。
pub(crate) fn parse(directory: &Value) -> Result<&Object> {
    let d = directory.as_object().ok_or(Error::DirectoryTampered)?;
    let v = d.get("v").filter(|v| is_integer(v)).ok_or(Error::DirectoryTampered)?;
    if uint(v) != Some(1) {
        return Err(Error::UnsupportedSuite);
    }
    well_formed(d).ok_or(Error::DirectoryTampered)?;
    Ok(d)
}

pub(crate) fn mac_input(directory: &Object) -> Vec<u8> {
    let mut d = directory.clone();
    d.remove("mac");
    jcs(&d)
}
/// 填上 `mac`
pub(crate) fn finish(mut directory: Object, root: &Root) -> Object {
    let mac = hmac(&*root.dir, &[&mac_input(&directory)]);
    directory.insert("mac".into(), b64(&mac).into());
    directory
}

fn root_info(sub: &str, generation: u64, id: &str) -> Vec<u8> {
    format!("causally-vault/1|root|{sub}|{generation}|{id}").into_bytes()
}
fn past_place(sub: &str, generation: u64) -> Vec<u8> {
    format!("causally-vault/1|prev|{sub}|{generation}").into_bytes()
}
fn adopt_info(sub: &str, product: &str, kid: &str) -> Vec<u8> {
    format!("causally-vault/1|adopt|{sub}|{product}|{kid}").into_bytes()
}
pub(crate) fn label_place(id: &str) -> String {
    format!("vault/device/{id}/label")
}
pub(crate) fn scope_place(id: &str) -> String {
    format!("vault/reader/{id}/scope")
}

/// 得 `{e, w}` 两个字段
fn seal_secret(to: &[u8; PUB], info: &[u8], secret: &Secret) -> Result<(Value, Value)> {
    let (e, w) = hpke_seal(&mut system(), to, info, secret).ok_or(Error::BadRequest)?;
    Ok((b64(&e).into(), b64(&w).into()))
}
fn open_secret(sk: &PrivateKey, info: &[u8], sealed: &Object) -> Option<Secret> {
    hpke_open(sk, info, &sealed.bytes::<PUB>("e")?, &sealed.bytes::<WRAPPED>("w")?)
}

/// 把这一代的根封给一个收件人，填进它的 `e`、`w`
pub(crate) fn seal_root(sub: &str, generation: u64, root: &Root, wrap: &mut Object) -> Result<()> {
    let (e, w) = seal_secret(&public_of(wrap), &root_info(sub, generation, str_of(wrap, "id")), &root.r)?;
    wrap.insert("e".into(), e);
    wrap.insert("w".into(), w);
    Ok(())
}

/// 收养来的一把库钥匙
#[derive(Clone)]
pub(crate) struct Adopted {
    pub product: Product,
    pub kid: String,
    pub pair: Pair,
}

impl Adopted {
    pub fn seal(&self, sub: &str, root: &Root) -> Result<Object> {
        let product = self.product.name();
        let (e, w) = seal_secret(&root.lib(self.product).public, &adopt_info(sub, product, &self.kid), &private_bytes(&self.pair.sk))?;
        Ok(map(json!({ "product": product, "kid": self.kid, "e": e, "w": w })))
    }
    fn open(sub: &str, a: &Object, root: &Root) -> Option<Self> {
        let (product, kid) = (product_of(a), str_of(a, "kid"));
        let sk = open_secret(&root.lib(product).sk, &adopt_info(sub, product.name(), kid), a)?;
        let pair = Pair::from_private(&*sk).filter(|p| b64(&p.kid) == kid)?;
        Some(Adopted { product, kid: kid.into(), pair })
    }
    /// 打得开的，一把只留一条，照见到的先后排
    pub fn all(sub: &str, d: &Object, root: &Root, seen: &[String]) -> Vec<Self> {
        let mut out: Vec<Self> = vec![];
        for a in items(d, "adopted") {
            if !out.iter().any(|x| x.kid == str_of(a, "kid")) {
                out.extend(Self::open(sub, a, root));
            }
        }
        by_order(&mut out, |x| x.kid.clone(), seen);
        out
    }
}

pub(crate) fn map(v: Value) -> Object {
    match v {
        Value::Object(o) => o,
        _ => unreachable!("只用在写成对象的地方"),
    }
}

/// 照见到的先后排，没见过的在后
pub(crate) fn by_order<T>(list: &mut [T], key: impl Fn(&T) -> String, seen: &[String]) {
    list.sort_by_cached_key(|x| {
        let k = key(x);
        seen.iter().position(|s| *s == k).unwrap_or(seen.len())
    });
}

/// 从当前代往回，一代代解得开的根。到哪一代断了，更早的就读不到，那之后的照常。
/// 封着它的钥匙只有下一代的根派生得出，所以解得开的那一条就是真的。
#[derive(Clone)]
pub(crate) struct Line {
    pub generation: u64,
    roots: BTreeMap<u64, Root>,
    /// 解得开的那几条，从新到旧，代数连着
    pub past: Vec<Past>,
}

fn past_key(r: &Secret) -> Secret {
    derive(&**r, "prev")
}

impl Line {
    /// `found` 里同一代可以有几条，解得开的才用
    pub fn walk(sub: &str, generation: u64, current: Root, found: &[Past]) -> Self {
        let (mut past, mut roots, mut r) = (vec![], BTreeMap::new(), current.r.clone());
        roots.insert(generation, current);
        for g in (1..generation).rev() {
            let key = past_key(&r);
            let hit = found.iter().filter(|p| p.generation == g).find_map(|p| {
                let raw = aes_open(&key, &unb64_exact(&p.n)?, &past_place(sub, g), &unb64(&p.c)?)?;
                Some((p, secret(&raw)?))
            });
            let Some((p, raw)) = hit else { break };
            past.push(p.clone());
            roots.insert(g, Root::new(raw.clone()));
            r = raw;
        }
        Line { generation, roots, past }
    }
    /// 换到 `next` 这一代
    pub fn extend(&self, sub: &str, next: Root) -> Self {
        let n = random::<NONCE>(&mut system());
        let c = aes_seal(&past_key(&next.r), &n, &past_place(sub, self.generation), &*self.current().r);
        let mut out = self.clone();
        out.past.insert(0, Past { generation: self.generation, n: b64(&*n), c: b64(&c) });
        out.generation += 1;
        out.roots.insert(out.generation, next);
        out
    }
    pub fn current(&self) -> &Root {
        &self.roots[&self.generation]
    }
    pub fn root(&self, generation: u64) -> Option<&Root> {
        self.roots.get(&generation)
    }
    pub fn chain_at(&self, generation: u64) -> Option<String> {
        self.root(generation).map(|r| b64(&r.chain.public))
    }
    /// 一直解得回第一代
    pub fn whole(&self) -> bool {
        self.past.len() as u64 == self.generation - 1
    }
    /// 从新到旧
    pub fn roots(&self) -> impl Iterator<Item = (u64, &Root)> {
        self.roots.iter().rev().map(|(g, r)| (*g, r))
    }
}

/// 照见到的先后排的名单，存成 JSON 对象
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Known(pub Vec<(String, Object)>);

impl Serialize for Known {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().map(|(k, x)| (k, x)))
    }
}
impl<'de> Deserialize<'de> for Known {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct InOrder;
        impl<'de> serde::de::Visitor<'de> for InOrder {
            type Value = Known;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("名单")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> std::result::Result<Known, A::Error> {
                let mut out = Known::default();
                while let Some((k, x)) = map.next_entry::<String, Object>()? {
                    out.set(&k, x);
                }
                Ok(out)
            }
        }
        d.deserialize_map(InOrder)
    }
}

impl Known {
    pub fn get(&self, key: &str) -> Option<&Object> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, x)| x)
    }
    pub fn set(&mut self, key: &str, x: Object) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some((_, old)) => *old = x,
            None => self.0.push((key.into(), x)),
        }
    }
    pub fn forget(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }
    pub fn keys(&self) -> Vec<String> {
        self.0.iter().map(|(k, _)| k.clone()).collect()
    }
    /// 编号照旧、公钥换了：头一次见到时，这个编号已经是另一把公钥的
    pub fn usurps(&self, key: &str, id: &str) -> bool {
        match self.get(key) {
            Some(first) => first.contains_key("usurps"),
            None => self.0.iter().any(|(_, x)| x.text("id") == Some(id)),
        }
    }
}

/// 本机记住的名单：每一项第一次见到的样子。被偷的设备改得了目录，改不了这一份。认人只看公钥：
/// `wraps` 的键是公钥，`readers` 的键是 `reader_key`。`seeds`：见过的种子的公钥编号，自己写的排在前。
/// `dead`：目录的 `retired` 里见过的。`adopted`：收养来的编号，照见到的先后。
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Memory {
    pub wraps: Known,
    pub readers: Known,
    pub seeds: Vec<String>,
    pub dead: Vec<String>,
    pub adopted: Vec<String>,
}

/// 收件人名单，一把公钥只有一项。种类、时间、`until` 照本机记住的；自己一定是设备。设备没有锚，写了也不看。
/// `unsaved` 只有恢复码才有，见它存好过的也不看。编号是目录里现在写的。
pub(crate) fn listed(d: &Object, me: &str, os: Option<&str>, memory: &Memory) -> Vec<Object> {
    let mut once: Vec<&Object> = vec![];
    for w in items(d, "wraps") {
        let (key, id) = (str_of(w, "pub"), w.get("id"));
        match once.iter_mut().find(|x| str_of(x, "pub") == key) {
            None => once.push(w),
            Some(x) if memory.wraps.get(key).is_some_and(|m| m.get("id") == id) => *x = w,
            Some(_) => {}
        }
    }
    let fix = |w: &Object| {
        let (key, mut out) = (str_of(w, "pub"), w.clone());
        let first = memory.wraps.get(key);
        let mine = os.filter(|_| key == me);
        if let Some(first) = first {
            out.insert("at".into(), first["at"].clone());
            out.insert("kind".into(), first["kind"].clone());
            match first.get("until") {
                Some(until) => out.insert("until".into(), until.clone()),
                None => out.remove("until"),
            };
        }
        if let Some(os) = mine {
            out.insert("kind".into(), "device".into());
            out.insert("os".into(), os.into());
        }
        if is_device(&out) {
            out.remove("anchor");
        }
        if out.text("kind") != Some("recovery") || first.is_some_and(|f| !f.contains_key("unsaved")) {
            out.remove("unsaved");
        }
        out
    };
    once.into_iter().map(fix).collect()
}

/// 打开目录之前手里已有的东西。
#[derive(Clone, Default)]
pub(crate) struct Opening<'a> {
    /// 更早几代的链：本机存着的与服务器给的，混在一起也行
    pub past: Vec<Past>,
    pub held: Option<Held>,
    /// 第一次拿根时可信的 `T`：来自比过的短码，或核对过的扫码标记
    pub trust: Option<[u8; PUB]>,
    pub os: Option<&'a str>,
}

/// 打开目录，得到根与旧代的链。检查次序照合同第 4 节。
pub(crate) fn open_root(key: &Key, sub: &str, directory: &Value, x: &Opening) -> Result<(Line, String)> {
    if !id_ok(sub) || !key.kind().wraps() {
        return Err(Error::BadRequest);
    }
    let d = parse(directory)?;
    let (me, now) = (b64(key.public()), Held::of(d));
    // 同一把公钥可能被塞进几项，坏的排在前面：哪一项解得开就用哪一项
    let mut wraps = items(d, "wraps").filter(|w| str_of(w, "pub") == me).peekable();
    let first = *wraps.peek().ok_or(if key.has_anchor() { Error::WrongKey } else { Error::Locked })?;
    let root = wraps.find_map(|w| open_secret(&key.pair.sk, &root_info(sub, now.generation, str_of(w, "id")), w)).ok_or(Error::WrongKey)?;
    let root = Root::new(root);
    if !plain(directory) {
        return Err(Error::Tampered);
    }
    let libs = d.map("libs").expect("parse 查过");
    let genuine = hmac_ok(&*root.dir, &[&mac_input(d)], &d.bytes::<32>("mac").expect("parse 查过"))
        && now.chain == b64(&root.chain.public)
        && Product::ALL.iter().all(|p| libs.bytes(p.name()) == Some(root.lib(*p).public));
    if !genuine {
        return Err(Error::DirectoryTampered);
    }
    if let Some(held) = &x.held {
        // 同一代却是另一把根：两边各自换过，不是旧的，传回去也接不上
        if now.generation == held.generation && now.chain != held.chain {
            return Err(Error::DirectoryTampered);
        }
        if now.at() < held.at() {
            return Err(Error::DirectoryRolledBack);
        }
    }
    let found: Vec<Past> = Past::read(&d["prev"]).into_iter().chain(x.past.iter().cloned()).collect();
    let line = Line::walk(sub, now.generation, root, &found);
    let proven = x.held.as_ref().is_none_or(|h| line.chain_at(h.generation).as_ref() == Some(&h.chain))
        && x.trust.is_none_or(|t| line.roots().any(|(_, r)| r.chain.public == t))
        && (!key.has_anchor() || anchored(key, sub, first, &line))
        && (x.held.is_some() || x.trust.is_some() || key.has_anchor());
    if proven { Ok((line, me)) } else { Err(Error::DirectoryTampered) }
}

fn anchored(key: &Key, sub: &str, wrap: &Object, line: &Line) -> bool {
    let parts = || {
        let a = wrap.map("anchor")?;
        let (generation, t) = (a.uint("gen")?, a.bytes::<32>("t")?);
        Some(key.anchor_ok(sub, generation, &line.root(generation)?.chain.public, &t))
    };
    parts().unwrap_or(false)
}

/// 找得到库私钥的一组：先各代，再收养来的
pub(crate) struct Libraries<'a> {
    pub line: &'a Line,
    pub adopted: &'a [Adopted],
}

impl Libraries<'_> {
    /// 编号属于哪一代，收养来的算第 0 代
    pub fn generation_of(&self, kid: &[u8; 16]) -> Option<u64> {
        let own = self.line.roots().find(|(_, r)| Product::ALL.iter().any(|p| r.lib(*p).kid == *kid)).map(|(g, _)| g);
        own.or_else(|| self.adopted.iter().any(|a| a.pair.kid == *kid).then_some(0))
    }
}

impl Opener for Libraries<'_> {
    fn private(&self, kid: &[u8; 16]) -> Option<&PrivateKey> {
        let own = self.line.roots().flat_map(|(_, r)| Product::ALL.map(|p| r.lib(p))).find(|l| l.kid == *kid);
        own.or_else(|| self.adopted.iter().map(|a| &a.pair).find(|p| p.kid == *kid)).map(|p| &*p.sk)
    }
}
