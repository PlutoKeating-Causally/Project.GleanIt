//! 打开了的钥匙目录：读写内容、名单，与各种改动。每种改动都只算出新的一份，何时写、何时换用由 `session` 管。

use crate::directory::*;
use crate::envelope::{Envelope, Opener, seal_value};
use crate::error::{Error, Result};
use crate::file::FileReader;
use crate::json::*;
use crate::key::{Key, Kind, kid};
use crate::link::{NEXTS, seal_next};
use crate::suite::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use zeroize::Zeroizing;

/// 版本号的上限，与一次最多多出多少。挡住被撤设备与云端串通一步跳到顶
pub(crate) const MAX_REV: u64 = (1 << 31) - 1;
pub(crate) const MAX_STEP: u64 = 1 << 20;
const NAME: usize = 256;
const SCOPE: usize = 4096;
const ADOPTED: usize = 64;
const RETIRED: usize = 256;
const REMOVED: usize = 40;
const ID: usize = 64;
/// 与服务器的上限相同，超过就写不进去
const WRAPS: usize = 40;
const READERS: usize = 20;
const BYTES: usize = 128 * 1024;
const OS: [&str; 8] = ["ios", "macos", "watchos", "android", "wearos", "windows", "linux", "web"];

pub struct Content {
    pub d: Value,
    /// 对照表信封的引用；设备写的为 `null`
    pub r: Value,
    pub rev: Option<u64>,
    /// 信封属于第几代，收养来的为 0
    pub generation: u64,
    /// 是用户自己的设备写的。为假的一律当作云端加工的结果，只能新增
    pub author: bool,
}

/// `d` 是内容的规范 JSON
fn mark_parts<T>(o: &str, rev: u64, d: &[u8], f: impl FnOnce(&[&[u8]]) -> T) -> T {
    f(&[b"causally-vault/1|author|", o.as_bytes(), b"|", rev.to_string().as_bytes(), b"|", &sha256(&[d])])
}
pub(crate) fn mark(author: &Secret, o: &str, rev: u64, d: &[u8]) -> String {
    b64(&mark_parts(o, rev, d, |p| hmac(&**author, p)))
}
fn mark_ok(author: &Secret, o: &str, rev: u64, d: &[u8], a: &[u8; 32]) -> bool {
    rev <= MAX_REV && mark_parts(o, rev, d, |p| hmac_ok(&**author, p, a))
}
/// 先比代数，同一代再比版本号。两边都是 `(代数, rev)`
pub(crate) fn supersedes(next: (u64, u64), before: (u64, u64)) -> bool {
    next.0 > before.0 || next.0 == before.0 && next.1 > before.1 && next.1 - before.1 <= MAX_STEP
}

pub(crate) fn new_id() -> String {
    b64(&*random::<16>(&mut system()))
}
fn id_len(id: &str) -> usize {
    id.encode_utf16().count()
}
fn lasting<'a>(wraps: impl IntoIterator<Item = &'a Object>) -> bool {
    wraps.into_iter().any(|w| !w.contains_key("until"))
}
fn known_kind(w: &Object) -> bool {
    w.text("kind").and_then(Kind::from_name).is_some_and(Kind::wraps)
}
/// 过期的临时收件人的公钥，不含自己
pub(crate) fn expired(wraps: &[Object], me: Option<&str>, now: u64) -> Vec<String> {
    let gone = |w: &&Object| w.uint("until").is_some_and(|t| t <= now) && w.text("pub") != me;
    wraps.iter().filter(gone).filter_map(|w| w.text("pub")).map(Into::into).collect()
}
/// 撤 `without` 这几把公钥会剩下谁、连带作废哪些种子。`lost`：丢了、不可信，种子全部作废，哪怕要撤的已经不在名单里。
/// 不是 `lost`：只换掉点名的种子，点到设备答 `bad_request`。
pub(crate) fn plan_revoke(members: &[Object], me: Option<&str>, without: &[String], lost: bool) -> Result<(Vec<Object>, Vec<Object>)> {
    let named = |m: &Object| m.text("pub").is_some_and(|p| without.iter().any(|w| w == p));
    let device = |m: &Object| m.text("kind") == Some("device");
    if without.iter().any(|p| !members.iter().any(|m| m.text("pub") == Some(p) && (lost || !device(m)))) {
        return Err(Error::BadRequest);
    }
    let drops = |m: &Object| named(m) || (m.contains_key("until") && m.text("pub") != me) || (!device(m) && lost);
    if members.iter().any(|m| m.text("pub") == me && drops(m)) {
        return Err(Error::BadRequest);
    }
    let (gone, left): (Vec<Object>, Vec<Object>) = members.iter().cloned().partition(drops);
    if !lasting(&left) {
        return Err(Error::BadRequest);
    }
    Ok((left, gone.into_iter().filter(|m| !device(m)).collect()))
}

/// 一份名单的明文样子。打不开的名字、范围是 `null`。
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(crate) struct Roll {
    #[serde(rename = "gen", default)]
    pub generation: u64,
    pub wraps: Vec<Object>,
    pub readers: Vec<Object>,
}

impl Roll {
    /// 给用户看的那份名单的摘要。撤的时候重算一遍，不同就是名单变过
    pub fn view(&self) -> String {
        b64(&sha256(&[&jcs(self)]))
    }
}

/// 名单怎么变了，只按公钥认。`what`：`added`、`changed`、`renamed`、`removed`，或 `restored`（服务器缺了旧代的链、收养来的钥匙，已用本机的补回）。
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Difference {
    pub what: String,
    /// 收件人的种类，或 `reader`、`prev`、`adopted`
    pub kind: String,
    pub id: String,
    #[serde(rename = "pub", default, skip_serializing_if = "Option::is_none")]
    pub public: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
}

impl Difference {
    fn restored(kind: &str, id: String) -> Self {
        Difference { what: "restored".into(), kind: kind.into(), id, public: None, product: None }
    }
    pub(crate) fn key(&self) -> Option<String> {
        let public = self.public.as_ref()?;
        Some(self.product.as_ref().map_or_else(|| public.clone(), |p| format!("{p}|{public}")))
    }
}

/// `first`：本机第一次见到的样子。改回这个样子不提醒；临时的走了不提醒。
pub(crate) fn compare_rolls(first: &Roll, before: &Roll, after: &Roll) -> Vec<Difference> {
    let mut out = vec![];
    let like = |x: &Object, list: &[Object]| list.iter().find(|y| y.get("pub") == x.get("pub") && y.get("product") == x.get("product")).cloned();
    let rest = |x: &Object| {
        let mut x = x.clone();
        if !x.contains_key("product") {
            for k in ["os", "name", "unsaved"] {
                x.remove(k);
            }
        }
        jcs(&x)
    };
    let unsaved = |x: &Object| x.contains_key("unsaved");
    for (first, before, after) in [(&first.wraps, &before.wraps, &after.wraps), (&first.readers, &before.readers, &after.readers)] {
        let mut tell = |what: &str, x: &Object, one: &Object| {
            let text = |x: &Object, k: &str| x.text(k).map(Into::into);
            let kind = if x.contains_key("product") { "reader".into() } else { text(one, "kind").unwrap_or_default() };
            out.push(Difference { what: what.into(), kind, id: text(x, "id").unwrap_or_default(), public: text(x, "pub"), product: text(x, "product") });
        };
        for x in after {
            // 少过又回来的，还是本机记得的那个，与记住的比
            let Some(one) = like(x, first).or_else(|| like(x, before)) else {
                tell("added", x, x);
                continue;
            };
            let was = like(x, before).unwrap_or_else(|| one.clone());
            if rest(x) != rest(&was) && rest(x) != rest(&one) || unsaved(x) && !(unsaved(&was) && unsaved(&one)) {
                tell("changed", x, &one);
            }
            if x.get("name") != was.get("name") && x.get("name") != one.get("name") {
                tell("renamed", x, &one);
            }
        }
        for x in before {
            let one = like(x, first).unwrap_or_else(|| x.clone());
            if like(x, after).is_none() && !one.contains_key("until") {
                tell("removed", x, &one);
            }
        }
    }
    out
}

/// 换代后的 `retired`：`gone` 是这次作废的；`seen` 是名单里见过的，不在新名单里就算作废。装不下时先留这两样，再留目录里写的。
pub(crate) fn retired_after(gone: &[String], seen: &[String], listed: &[String], left: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for k in gone.iter().chain(seen).chain(listed) {
        if out.len() < RETIRED && !left.contains(k) && !out.contains(k) {
            out.push(k.clone());
        }
    }
    out
}

/// 换代时剔掉的坏条目。收养来的写 `kid`。
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Dropped {
    pub what: &'static str,
    pub id: String,
}

fn kid_of(w: &Object) -> String {
    b64(&kid(&public_of(w)))
}
fn kids_of<'a>(wraps: impl IntoIterator<Item = &'a Object>) -> Vec<String> {
    wraps.into_iter().map(kid_of).collect()
}
/// 名单里全部种子的公钥编号
pub(crate) fn seeds_of<'a>(wraps: impl IntoIterator<Item = &'a Object>) -> Vec<String> {
    kids_of(wraps.into_iter().filter(|w| !is_device(w)))
}
fn tidy(x: &Object) -> bool {
    id_len(str_of(x, "id")) <= ID && known_kind(x)
}
/// 太大的信封本机不记、不抄：名字、范围本来就有上限，大的一定是塞的。打不开就当没有。
pub(crate) fn small(e: &Value, max: usize) -> Value {
    if text(e).len() <= max { e.clone() } else { json!({}) }
}
fn nameable(label: &str) -> Result<&str> {
    if label.len() <= NAME { Ok(label) } else { Err(Error::BadRequest) }
}
fn retain_keys(x: &Object, keys: &[&str]) -> Object {
    keys.iter().filter_map(|k| Some(((*k).to_owned(), x.get(*k)?.clone()))).collect()
}

pub(crate) struct Rotation<'a> {
    /// 丢了、要撤：种子全部作废。剔掉过收件人的，也按丢了办
    pub lost: bool,
    pub at: u64,
    /// 按丢了办，或作废了恢复码时，当场放进的一把新的
    pub recovery: Option<(&'a Key, &'a str)>,
}
pub(crate) struct Rotated {
    pub vault: Vault,
    pub retired: Vec<Object>,
    pub dropped: Vec<Dropped>,
    /// 新恢复码的公钥
    pub recovery: Option<String>,
}
/// 能封进新目录的那些：收件人与名字、读者与范围
struct Good {
    wraps: Vec<(Object, String)>,
    readers: Vec<(Object, Value)>,
    adopted: Vec<Adopted>,
    dropped: Vec<Dropped>,
}

#[derive(Clone)]
pub struct Vault {
    sub: Arc<str>,
    directory: Object,
    line: Arc<Line>,
    /// 打开它的人的公钥
    me: String,
    /// 打开它的是设备时，它的系统
    os: Option<String>,
    memory: Memory,
    /// 照本机记住的改正过的收件人名单，见 `listed`
    wraps: Vec<Object>,
    adopted: Vec<Adopted>,
}

impl Vault {
    pub(crate) fn open(key: &Key, sub: &str, directory: &Value, how: &Opening, memory: Memory) -> Result<Self> {
        let (line, me) = open_root(key, sub, directory, how)?;
        let d = parse(directory)?.clone();
        let own = items(&d, "wraps").find(|w| str_of(w, "pub") == me).and_then(|w| w.text("os")).map(Into::into);
        let os = (!key.has_anchor()).then(|| how.os.map(Into::into).or(own).unwrap_or_else(|| "web".into()));
        Ok(Self::build(sub.into(), d, line.into(), me, os, memory))
    }
    fn build(sub: Arc<str>, directory: Object, line: Arc<Line>, me: String, os: Option<String>, memory: Memory) -> Self {
        let wraps = listed(&directory, &me, os.as_deref(), &memory);
        let adopted = Adopted::all(&sub, &directory, line.current(), &memory.adopted);
        Vault { sub, directory, line, me, os, memory, wraps, adopted }
    }
    fn with(&self, directory: Object, line: Arc<Line>) -> Self {
        Self::build(self.sub.clone(), directory, line, self.me.clone(), self.os.clone(), self.memory.clone())
    }
    pub(crate) fn remember(self, memory: Memory) -> Self {
        Self::build(self.sub, self.directory, self.line, self.me, self.os, memory)
    }

    /// 首建。只在确认账号从没用过保险箱之后调。
    pub(crate) fn create(key: &Key, sub: &str, os: &str, label: &str, at: u64) -> Result<Self> {
        if key.kind() != Kind::Device || !id_ok(sub) || !OS.contains(&os) {
            return Err(Error::BadRequest);
        }
        let root = Root::new(random_secret(&mut system()));
        let me = b64(key.public());
        let wrap = seal_wrap(sub, 1, &root, map(json!({ "id": new_id(), "kind": "device", "os": os, "pub": me, "at": at })), nameable(label)?)?;
        let directory = map(json!({
            "v": 1, "gen": 1, "seq": 1, "libs": libs_of(&root), "chain": b64(&root.chain.public),
            "prev": null, "wraps": [wrap], "adopted": [], "readers": [], "retired": [], "rekey": null,
        }));
        let directory = finish(directory, &root);
        Ok(Self::build(sub.into(), directory, Line::walk(sub, 1, root, &[]).into(), me, Some(os.into()), Memory::default()))
    }

    pub fn sub(&self) -> &str {
        &self.sub
    }
    pub(crate) fn fields(&self) -> &Object {
        &self.directory
    }
    pub(crate) fn line(&self) -> &Line {
        &self.line
    }
    pub(crate) fn wraps(&self) -> &[Object] {
        &self.wraps
    }
    pub fn generation(&self) -> u64 {
        self.line.generation
    }
    pub fn seq(&self) -> u64 {
        number(&self.directory, "seq")
    }
    pub(crate) fn mac(&self) -> &str {
        str_of(&self.directory, "mac")
    }
    pub(crate) fn held(&self) -> Held {
        Held::of(&self.directory)
    }
    pub(crate) fn etag(&self) -> String {
        format!("\"{}.{}\"", self.generation(), self.seq())
    }
    /// 当前的 `T`
    pub fn chain(&self) -> &[u8; PUB] {
        &self.current().chain.public
    }
    pub fn library(&self, product: Product) -> &[u8; PUB] {
        &self.current().lib(product).public
    }
    fn current(&self) -> &Root {
        self.line.current()
    }
    fn libraries(&self) -> Libraries<'_> {
        Libraries { line: &self.line, adopted: &self.adopted }
    }
    /// 打开它的人在目录里的那一项
    pub(crate) fn own(&self) -> Option<&Object> {
        self.wraps.iter().find(|w| str_of(w, "pub") == self.me)
    }

    // ---------- 内容 ----------

    fn unseal(&self, o: &str, envelope: &Value) -> Result<(Zeroizing<Vec<u8>>, u64)> {
        let libraries = self.libraries();
        let object = envelope.as_object().ok_or(Error::Tampered)?;
        let (pt, kid) = Envelope::read(o, object.clone())?.open(&libraries, o)?;
        Ok((pt, libraries.generation_of(&kid).expect("能解开就在名单里")))
    }

    /// 本机写的内容：带作者标记，封给 `o` 所属产品的库。
    pub fn write(&self, o: &str, d: &Value, rev: u64) -> Result<Value> {
        let product = Product::of(o).ok_or(Error::BadRequest)?;
        if rev > MAX_REV || !plain(d) {
            return Err(Error::BadRequest);
        }
        let a = mark(&self.current().author, o, rev, &jcs(d));
        seal_value(o, &Zeroizing::new(jcs(&json!({ "d": d, "r": null, "rev": rev, "a": a }))), &[*self.library(product)])
    }
    /// 明文的字节必须就是规范 JSON，否则答 `tampered`。
    pub fn read(&self, o: &str, envelope: &Value) -> Result<Content> {
        let (pt, generation) = self.unseal(o, envelope)?;
        let mut body = canonical(&pt).ok_or(Error::Tampered)?;
        let d = body.remove("d").ok_or(Error::Tampered)?;
        let (r, rev) = (body.remove("r").unwrap_or_default(), body.uint("rev"));
        let author = r.is_null()
            && self.line.root(generation).zip(rev).zip(body.bytes::<32>("a")).is_some_and(|((root, rev), a)| mark_ok(&root.author, o, rev, &jcs(&d), &a));
        Ok(Content { d, r, rev, generation, author })
    }
    #[cfg(test)]
    pub(crate) fn plaintext(&self, o: &str, envelope: &Value) -> Result<(Zeroizing<Vec<u8>>, u64)> {
        self.unseal(o, envelope)
    }
    /// `next` 能不能覆盖第 `generation` 代、版本号 `rev` 的原件。不能时答 `tampered`，保留原件。
    pub fn read_replacement(&self, o: &str, generation: u64, rev: u64, next: &Value) -> Result<Content> {
        let next = self.read(o, next)?;
        let newer = next.rev.is_some_and(|r| supersedes((next.generation, r), (generation, rev)));
        if next.author && newer { Ok(next) } else { Err(Error::Tampered) }
    }
    /// 大文件的开头一段。`o` 由调用方按文件所在的位置算出。
    pub fn open_file(&self, o: &str, start: &[u8]) -> Result<FileReader> {
        FileReader::start(&self.libraries(), o, start, None)
    }

    // ---------- 名单 ----------

    fn label(&self, id: &str, label: &Value) -> Option<String> {
        let (pt, _) = self.unseal(&label_place(id), label).ok()?;
        String::from_utf8(pt.to_vec()).ok()
    }
    /// 太长、打不开的名字是 `None`
    pub(crate) fn short_label(&self, w: &Object) -> Option<String> {
        self.label(w.text("id")?, w.get("label")?).filter(|l| l.len() <= NAME)
    }
    /// 太长、打不开、写不成规范 JSON 的范围是 `None`
    pub(crate) fn short_scope(&self, r: &Object) -> Option<Value> {
        let (pt, _) = self.unseal(&scope_place(r.text("id")?), r.get("scope")?).ok()?;
        serde_json::from_slice(&pt).ok().filter(|s| pt.len() <= SCOPE && plain(s))
    }
    fn plain_wrap(&self, w: &Object) -> Object {
        let mut out = retain_keys(w, &["id", "kind", "pub", "at", "os", "until", "unsaved", "anchor"]);
        out.insert("name".into(), self.short_label(w).into());
        out
    }
    fn plain_reader(&self, r: &Object) -> Object {
        let mut out = retain_keys(r, &["id", "product", "pub", "at"]);
        out.insert("scope".into(), self.short_scope(r).unwrap_or_default());
        out
    }
    /// 目录里现在写的，一样不改
    pub(crate) fn roll(&self) -> Roll {
        Roll {
            generation: self.generation(),
            wraps: items(&self.directory, "wraps").map(|w| self.plain_wrap(w)).collect(),
            readers: items(&self.directory, "readers").map(|r| self.plain_reader(r)).collect(),
        }
    }
    /// 本机第一次见到的样子
    pub(crate) fn first(&self) -> Roll {
        let wrap = |(key, w): &(String, Object)| {
            let mut out = self.plain_wrap(w);
            out.insert("pub".into(), key.as_str().into());
            out
        };
        Roll { generation: 0, wraps: self.memory.wraps.0.iter().map(wrap).collect(), readers: self.memory.readers.0.iter().map(|(_, r)| self.plain_reader(r)).collect() }
    }
    /// 给界面列名单。坏条目也列。`label` 是本机第一次见到的名字；`renamed` 是目录里现在写的、与它不同的名字。
    pub(crate) fn members(&self) -> Vec<Value> {
        let one = |w: &Object| {
            let now = self.short_label(w);
            let label = self.memory.wraps.get(str_of(w, "pub")).and_then(|m| self.short_label(m)).or_else(|| now.clone());
            let mut out = retain_keys(w, &["id", "pub", "kind", "at", "os", "until", "unsaved"]);
            if now.is_some() && now != label {
                out.insert("renamed".into(), now.into());
            }
            out.insert("label".into(), label.into());
            out.insert("self".into(), (str_of(w, "pub") == self.me).into());
            out.into()
        };
        self.wraps.iter().map(one).collect()
    }
    /// 读者的公钥、范围，`rescoped` 是被改成的范围
    pub(crate) fn readers(&self) -> Vec<Value> {
        let one = |r: &Object| {
            let mut out = self.plain_reader(r);
            let first = self.memory.readers.get(&reader_key(r)).and_then(|m| self.short_scope(m));
            if let Some(first) = first.filter(|f| *f != out["scope"]) {
                out.insert("rescoped".into(), out["scope"].clone());
                out.insert("scope".into(), first);
            }
            out.into()
        };
        items(&self.directory, "readers").map(one).collect()
    }
    /// 撤掉 `without` 之后留下谁、作废哪些种子
    pub fn preview_revoke(&self, without: &[String]) -> Result<(Vec<Object>, Vec<Object>)> {
        plan_revoke(&self.wraps, Some(&self.me), without, true)
    }

    // ---------- 与另一份的关系 ----------

    /// 手里那份 `old` 与这份什么关系。`opened` 是打开了的 `old`；它的代数更高又打不开时，只能当作这份更旧。
    pub(crate) fn relation(&self, old: &Held, opened: Option<&Vault>) -> Relation {
        let now = self.held();
        if now.generation < old.generation {
            return if opened.is_none_or(|o| o.line.chain_at(now.generation).as_ref() == Some(&now.chain)) { Relation::Behind } else { Relation::Apart };
        }
        if self.line.chain_at(old.generation).as_ref() != Some(&old.chain) {
            return Relation::Apart;
        }
        if now.at() < old.at() { Relation::Behind } else { Relation::Follows }
    }
    /// `directory` 是不是这条链上更早的一份。旧到里面还没有自己时，打不开也认得出来。
    pub(crate) fn outdates(&self, directory: &Value) -> bool {
        let older = || {
            let d = parse(directory).ok()?;
            let at = Held::of(d).at();
            let root = self.line.root(at.0).filter(|_| at < (self.generation(), self.seq()) && plain(directory))?;
            Some(hmac_ok(&*root.dir, &[&mac_input(d)], &d.bytes::<32>("mac")?))
        };
        older().unwrap_or(false)
    }

    // ---------- 算出改过的目录 ----------

    fn edited(&self, wraps: Vec<Object>, change: Vec<(&str, Value)>) -> Self {
        let mut d = self.directory.clone();
        // 同一把公钥写了几项的并成一项。别人那几项哪个是好的看不出来，根钥匙在手里，重新封一次
        let one = |mut w: Object| {
            if items(&self.directory, "wraps").filter(|x| x.get("pub") == w.get("pub")).count() > 1 {
                // 公钥不在曲线上就封不了，留着原样，换代时剔掉
                let _ = seal_root(&self.sub, self.generation(), self.current(), &mut w);
            }
            Value::Object(w)
        };
        d.insert("wraps".into(), wraps.into_iter().map(one).collect::<Vec<_>>().into());
        d.insert("seq".into(), (self.seq() + 1).into());
        for (key, value) in change {
            d.insert(key.into(), value);
        }
        self.with(finish(d, self.current()), self.line.clone())
    }

    /// 作废过的，或本机见过、现在又不在名单里的种子
    fn dead(&self, public: &[u8; PUB]) -> bool {
        let (k, me) = (b64(&kid(public)), b64(public));
        texts(&self.directory, "retired").contains(&k) || self.memory.dead.contains(&k) || (self.memory.seeds.contains(&k) && !self.wraps.iter().any(|w| str_of(w, "pub") == me))
    }
    /// `m`：种类、公钥与别的字段，没有编号。同一把公钥再来就沿用原来那一项的编号；同一把公钥换了种类不行。
    fn admit(&self, mut m: Object, label: &str) -> Result<Self> {
        let at = self.wraps.iter().position(|w| w.get("pub") == m.get("pub"));
        let before = at.map(|i| &self.wraps[i]);
        if before.is_some_and(|w| w.get("kind") != m.get("kind")) || (!is_device(&m) && self.dead(&public_of(&m))) {
            return Err(Error::BadRequest);
        }
        m.insert("id".into(), before.map_or_else(|| new_id().into(), |w| w["id"].clone()));
        let wrap = seal_wrap(&self.sub, self.generation(), self.current(), m, nameable(label)?)?;
        let mut wraps = self.wraps.clone();
        match at {
            Some(i) => wraps[i] = wrap,
            None => wraps.push(wrap),
        }
        Ok(self.edited(wraps, vec![]))
    }
    /// 放行一台设备。`public` 必须先经短码核对，或就是本机。
    pub(crate) fn add_device(&self, public: &[u8; PUB], os: &str, label: &str, at: u64) -> Result<Self> {
        if !OS.contains(&os) {
            return Err(Error::BadRequest);
        }
        self.admit(map(json!({ "kind": "device", "os": os, "pub": b64(public), "at": at })), label)
    }
    fn seed_member(&self, key: &Key, generation: u64, chain: &[u8; PUB], at: u64) -> Object {
        let anchor = json!({ "gen": generation, "t": b64(&key.anchor(&self.sub, generation, chain)) });
        map(json!({ "kind": key.kind().name(), "pub": b64(key.public()), "at": at, "anchor": anchor }))
    }
    /// 加一把恢复码，替掉还没存好的那些。
    pub(crate) fn add_recovery(&self, key: &Key, label: &str, at: u64) -> Result<Self> {
        let mut m = self.seed_member(key, self.generation(), self.chain(), at);
        if self.wraps.iter().any(|w| w.get("pub") == m.get("pub")) {
            return Ok(self.clone());
        }
        m.insert("id".into(), new_id().into());
        m.insert("unsaved".into(), true.into());
        let (stale, mut wraps): (Vec<Object>, Vec<Object>) = self.wraps.iter().cloned().partition(|w| w.contains_key("unsaved"));
        wraps.push(seal_wrap(&self.sub, self.generation(), self.current(), m, nameable(label)?)?);
        let retired = retired_after(&kids_of(&stale), &[], &texts(&self.directory, "retired"), &[]);
        Ok(self.edited(wraps, vec![("retired", retired.into())]))
    }
    /// 用户确认存好了
    pub(crate) fn recovery_saved(&self, id: &str) -> Result<Self> {
        let i = self.wraps.iter().position(|w| str_of(w, "id") == id && w.text("kind") == Some("recovery")).ok_or(Error::BadRequest)?;
        let mut wraps = self.wraps.clone();
        Ok(if wraps[i].remove("unsaved").is_some() { self.edited(wraps, vec![]) } else { self.clone() })
    }
    /// 自己那一项与自己记得的不同就改正，名字也算
    pub(crate) fn correct_self(&self) -> Self {
        let fix = || {
            self.os.as_ref()?;
            let i = self.wraps.iter().position(|w| str_of(w, "pub") == self.me)?;
            let mut mine = self.wraps[i].clone();
            let raw = items(&self.directory, "wraps").find(|w| str_of(w, "pub") == self.me && w.get("id") == mine.get("id"))?;
            let name = self.memory.wraps.get(&self.me).and_then(|m| self.short_label(m)).filter(|n| self.short_label(raw).as_ref() != Some(n));
            if let Some(name) = name {
                mine.insert("label".into(), seal_value(&label_place(str_of(raw, "id")), name.as_bytes(), &self.current().publics()).ok()?);
            }
            if *raw == mine {
                return None;
            }
            let mut wraps = self.wraps.clone();
            wraps[i] = mine;
            Some(self.edited(wraps, vec![]))
        };
        fix().unwrap_or_else(|| self.clone())
    }
    /// 去掉过期的临时收件人，不换代；没有就原样返回
    pub(crate) fn sweep(&self, now: u64) -> Self {
        let gone = expired(&self.wraps, Some(&self.me), now);
        if gone.is_empty() {
            return self.clone();
        }
        self.edited(self.wraps.iter().filter(|w| !gone.iter().any(|g| g == str_of(w, "pub"))).cloned().collect(), vec![])
    }
    /// 退出登录：去掉本机，不换代。本机是最后一个收件人时答 `bad_request`。
    pub(crate) fn leave(&self) -> Result<Self> {
        let wraps: Vec<Object> = self.wraps.iter().filter(|w| str_of(w, "pub") != self.me).cloned().collect();
        if !self.own().is_some_and(is_device) || !lasting(&wraps) {
            return Err(Error::BadRequest);
        }
        Ok(self.edited(wraps, vec![]))
    }

    /// 手里那份 `old` 有的收养来的钥匙，这份要一条不少；少了就补回来。`hole`：服务器缺了这一代的链，要借这次写入补上。
    /// 补的时候照换代的规矩重封整份。先确认这份接在 `old` 后面再调。没少就是 `None`。
    pub(crate) fn mend(&self, old: &Vault, hole: Option<u64>) -> Result<Option<(Self, Vec<Difference>)>> {
        let mut restored: Vec<Difference> = hole.into_iter().map(|g| Difference::restored("prev", g.to_string())).collect();
        let mine = Adopted::all(&self.sub, &old.directory, old.current(), &self.memory.adopted);
        let lost: Vec<Adopted> = mine.into_iter().filter(|x| !self.adopted.iter().any(|y| y.kid == x.kid)).collect();
        let mut kept: Vec<Adopted> = self.adopted.iter().chain(&lost).cloned().collect();
        by_order(&mut kept, |x| x.kid.clone(), &self.memory.adopted);
        kept.truncate(ADOPTED);
        restored.extend(lost.iter().filter(|x| kept.iter().any(|y| y.kid == x.kid)).map(|x| Difference::restored("adopted", x.kid.clone())));
        if restored.is_empty() {
            return Ok(None);
        }
        let mut good = self.prune();
        good.adopted = kept;
        let left: Vec<Object> = good.wraps.iter().map(|(w, _)| w.clone()).collect();
        let mut base = self.directory.clone();
        base.insert("seq".into(), (self.seq() + 1).into());
        base.insert("retired".into(), retired_after(&[], &self.memory.seeds, &texts(&self.directory, "retired"), &seeds_of(&left)).into());
        if let Some(k) = self.directory.map("rekey") {
            let mut removed: Vec<Value> = items(k, "removed").filter(|x| tidy(x)).map(|x| json!({ "id": x["id"], "kind": x["kind"], "label": small(&x["label"], 2048) })).collect();
            removed.drain(..removed.len().saturating_sub(REMOVED));
            base.insert("rekey".into(), json!({ "gen": k["gen"], "by": k["by"], "at": k["at"], "removed": removed }));
        }
        let (directory, _) = self.remake(self.current(), &mut good, left, base, None)?;
        Ok(Some((self.with(directory, self.line.clone()), restored)))
    }

    /// 用 `root` 把名单、读者、收养来的钥匙重封成一份目录，只写认得的字段。编号用记住的，重复、太长的另发一个。
    /// 超过服务器的上限时，从最晚见到的读者、设备开始不带，记进 `good.dropped`。
    fn remake(&self, root: &Root, good: &mut Good, mut left: Vec<Object>, mut base: Object, extra: Option<Object>) -> Result<(Object, Vec<(String, String)>)> {
        fn id_for(used: &mut Vec<String>, first: Option<&Object>, now: &str) -> String {
            let fits = |id: &&str| id_len(id) <= ID && !used.iter().any(|u| u == id);
            let id = first.and_then(|f| f.text("id")).into_iter().chain([now]).find(fits).map_or_else(new_id, Into::into);
            used.push(id.clone());
            id
        }
        let generation = generation(&base);
        let fresh = generation != self.generation();
        let mut order: Vec<Object> = left.iter().filter(|w| str_of(w, "pub") != self.me).cloned().collect();
        by_order(&mut order, |w| str_of(w, "pub").into(), &self.memory.wraps.keys());
        let room = WRAPS - 1 - usize::from(extra.is_some());
        for w in order.split_off(room.min(order.len())) {
            good.dropped.push(Dropped { what: "wrap", id: str_of(&w, "id").into() });
            left.retain(|x| x.get("pub") != w.get("pub"));
        }
        let (mut used, mut ids) = (vec![], vec![]);
        for w in left.iter().filter(|w| str_of(w, "pub") == self.me).chain(&order) {
            let key = str_of(w, "pub");
            ids.push((key.to_owned(), id_for(&mut used, self.memory.wraps.get(key), str_of(w, "id"))));
        }
        let mut wraps = vec![];
        for w in &left {
            let key = str_of(w, "pub");
            let mut m = retain_keys(w, &["kind", "pub", "at", "sync", "until", "unsaved"]);
            m.insert("id".into(), ids.iter().find(|(k, _)| k == key).expect("刚排过").1.as_str().into());
            if let Some(os) = w.text("os").filter(|os| OS.contains(os)) {
                m.insert("os".into(), os.into());
            }
            if let Some(a) = w.map("anchor") {
                m.insert("anchor".into(), json!({ "gen": a["gen"], "t": a["t"] }));
            }
            let name = &good.wraps.iter().find(|(x, _)| x.get("pub") == w.get("pub")).expect("都从这里挑的").1;
            wraps.push(seal_wrap(&self.sub, generation, root, m, name)?);
        }
        wraps.extend(extra);
        let adopted = good.adopted.iter().map(|a| a.seal(&self.sub, root)).collect::<Result<Vec<_>>>()?;
        used.clear();
        by_order(&mut good.readers, |(r, _)| reader_key(r), &self.memory.readers.keys());
        let mut readers = vec![];
        for (r, scope) in &good.readers {
            let product = product_of(r);
            let id = id_for(&mut used, self.memory.readers.get(&reader_key(r)), str_of(r, "id"));
            let mut out = retain_keys(r, &["product", "pub", "at"]);
            if let Some(next) = r.list("next") {
                let mut next: Vec<Value> = next.iter().map(|h| json!({ "gen": h["gen"], "e": h["e"], "w": h["w"] })).collect();
                if fresh {
                    let old = &self.current().lib(product).sk;
                    next.push(seal_next(&self.sub, product, self.generation(), old, &public_of(r), &root.lib(product).public).ok_or(Error::BadRequest)?);
                }
                next.drain(..next.len().saturating_sub(NEXTS));
                out.insert("next".into(), next.into());
            }
            out.insert("scope".into(), seal_value(&scope_place(&id), &jcs(scope), &[root.lib(product).public])?);
            out.insert("id".into(), id.into());
            readers.push(out);
        }
        base.retain(|k, _| ["v", "gen", "seq", "libs", "chain", "prev", "retired", "rekey"].contains(&k.as_str()));
        if let Some(p) = base.map("prev").map(|p| json!({ "gen": p["gen"], "n": p["n"], "c": p["c"] })) {
            base.insert("prev".into(), p);
        }
        base.insert("wraps".into(), wraps.into_iter().map(Value::Object).collect::<Vec<_>>().into());
        base.insert("adopted".into(), adopted.into_iter().map(Value::Object).collect::<Vec<_>>().into());
        loop {
            base.insert("readers".into(), readers.iter().cloned().map(Value::Object).collect::<Vec<_>>().into());
            if readers.len() <= READERS && jcs(&base).len() + 64 <= BYTES {
                break;
            }
            let Some(last) = readers.pop() else { break };
            good.dropped.push(Dropped { what: "reader", id: str_of(&last, "id").into() });
        }
        Ok((finish(base, root), ids))
    }

        #[cfg(test)]
    pub(crate) fn dropped(&self) -> (Vec<Dropped>, usize) {
        let good = self.prune();
        (good.dropped, good.wraps.len() + good.readers.len() + good.adopted.len())
    }
    /// 拿着这几代根钥匙、名单是空的保险箱
    #[cfg(test)]
    pub(crate) fn holding(roots: Vec<Secret>) -> Self {
        let sub = "u";
        let mut roots = roots.into_iter().map(Root::new);
        let mut line = Line::walk(sub, 1, roots.next().unwrap(), &[]);
        for r in roots {
            line = line.extend(sub, r);
        }
        let (g, root) = (line.generation, line.current().clone());
        let d = map(json!({ "v": 1, "gen": g, "seq": g, "libs": libs_of(&root), "chain": b64(&root.chain.public), "prev": line.past.first(), "wraps": [], "adopted": [], "readers": [], "retired": [], "rekey": null }));
        Self::build(sub.into(), finish(d, &root), line.into(), String::new(), None, Memory::default())
    }

    /// 挑出能封进新目录的，坏的列进 `dropped`。被偷的设备会往目录里塞坏数据，想让换代做不成。
    fn prune(&self) -> Good {
        let (d, mut good) = (&self.directory, Good { wraps: vec![], readers: vec![], adopted: self.adopted.clone(), dropped: vec![] });
        let mut drop = |what, x: &Object| good.dropped.push(Dropped { what, id: str_of(x, if what == "adopted" { "kid" } else { "id" }).into() });
        for w in &self.wraps {
            let (key, label) = (str_of(w, "pub"), self.name(w));
            let first = self.memory.wraps.get(key);
            let swapped = self.memory.wraps.usurps(key, str_of(w, "id")) || first.is_some_and(|f| !is_device(w) && f.get("anchor") != w.get("anchor"));
            match label {
                _ if key == self.me => good.wraps.push((w.clone(), label.unwrap_or_default())),
                Some(label) if !swapped && known_kind(w) && on_curve(&public_of(w)) => good.wraps.push((w.clone(), label)),
                _ => drop("wrap", w),
            }
        }
        for w in items(d, "wraps").filter(|w| !self.wraps.iter().any(|x| x.get("pub") == w.get("pub") && x.get("id") == w.get("id"))) {
            drop("wrap", w);
        }
        for r in items(d, "readers") {
            let key = reader_key(r);
            let scope = self.memory.readers.get(&key).and_then(|m| self.short_scope(m)).or_else(|| self.short_scope(r));
            let once = !good.readers.iter().any(|(x, _)| reader_key(x) == key);
            match scope {
                Some(scope) if once && !self.memory.readers.usurps(&key, str_of(r, "id")) && on_curve(&public_of(r)) => good.readers.push((r.clone(), scope)),
                _ => drop("reader", r),
            }
        }
        good.adopted.truncate(ADOPTED);
        let mut left: Vec<&str> = good.adopted.iter().map(|a| a.kid.as_str()).collect();
        for a in items(d, "adopted") {
            match left.iter().position(|k| *k == str_of(a, "kid")) {
                Some(i) => drop_at(&mut left, i),
                None => good.dropped.push(Dropped { what: "adopted", id: str_of(a, "kid").into() }),
            }
        }
        good
    }
    /// 本机记住的名字；没记住就用目录里写的
    fn name(&self, w: &Object) -> Option<String> {
        self.memory.wraps.get(str_of(w, "pub")).and_then(|m| self.short_label(m)).or_else(|| self.short_label(w))
    }

    /// 撤掉 `pubs` 这几把公钥并换一代根。旧内容不重封。已经不在名单里、本机还记得的也可以点名：记进 `rekey.removed`。
    pub(crate) fn rotate(&self, pubs: &[String], how: &Rotation) -> Result<Rotated> {
        let old = &self.directory;
        let name = how.recovery.map(|(_, label)| nameable(label)).transpose()?;
        let mut good = self.prune();
        let unsafe_ = how.lost || good.dropped.iter().any(|x| x.what == "wrap");
        let here = |key: &String| self.wraps.iter().any(|w| str_of(w, "pub") == key);
        let (vanished, without): (Vec<String>, Vec<String>) = pubs.iter().cloned().partition(|key| self.memory.wraps.get(key).is_some() && !here(key));
        let (left, planned) = plan_revoke(&self.wraps, Some(&self.me), &without, unsafe_)?;
        let is_in = |list: &[Object], w: &Object| list.iter().any(|x| x.get("pub") == w.get("pub"));
        let fit: Vec<Object> = good.wraps.iter().map(|(w, _)| w.clone()).collect();
        let left: Vec<Object> = left.into_iter().filter(|w| is_in(&fit, w)).collect();
        if !lasting(&left) {
            return Err(Error::BadRequest);
        }
        let retired: Vec<Object> = self.wraps.iter().filter(|w| !is_device(w) && !is_in(&left, w)).cloned().collect();
        let (generation, root) = (self.generation() + 1, Root::new(random_secret(&mut system())));
        let line = self.line.extend(&self.sub, root.clone());

        // 撤掉了谁：上次没换完的，这次去掉的，已经先消失的。临时的只有点了名才算
        let named = |x: &Object, name: Option<String>| (if id_len(str_of(x, "id")) <= ID { str_of(x, "id").into() } else { new_id() }, x["kind"].clone(), name.unwrap_or_default());
        let counts = |w: &&Object| !is_in(&left, w) && known_kind(w) && (!w.contains_key("until") || without.iter().any(|p| p == str_of(w, "pub")));
        let mut gone: Vec<(String, Value, String)> = self.wraps.iter().filter(counts).map(|w| named(w, self.name(w))).collect();
        gone.extend(vanished.iter().filter_map(|key| self.memory.wraps.get(key)).map(|w| named(w, self.short_label(w))));
        let mut removed: Vec<_> = old.map("rekey").into_iter().flat_map(|k| items(k, "removed")).filter(|x| tidy(x) && !gone.iter().any(|(id, ..)| id == str_of(x, "id"))).map(|x| named(x, self.short_label(x))).collect();
        removed.extend(gone);
        removed.drain(..removed.len().saturating_sub(REMOVED));
        let removed = removed.iter().map(|(id, kind, name)| Ok(json!({ "id": id, "kind": kind, "label": seal_value(&label_place(id), name.as_bytes(), &root.publics())? }))).collect::<Result<Vec<_>>>()?;

        let code = how.recovery.filter(|_| unsafe_ || planned.iter().any(|w| w.text("kind") == Some("recovery")));
        let extra = code.map(|(key, _)| {
            let mut m = self.seed_member(key, generation, &root.chain.public, how.at);
            m.insert("id".into(), new_id().into());
            m.insert("unsaved".into(), true.into());
            seal_wrap(&self.sub, generation, &root, m, name.expect("与恢复码一起给"))
        });
        let listed: Vec<String> = texts(old, "retired").into_iter().chain(self.memory.dead.iter().cloned()).collect();
        let rekey = (unsafe_ || !removed.is_empty()).then(|| json!({ "gen": generation, "by": null, "at": how.at, "removed": removed }));
        let base = map(json!({
            "v": 1, "gen": generation, "seq": self.seq() + 1, "libs": libs_of(&root), "chain": b64(&root.chain.public), "prev": line.past[0],
            "retired": retired_after(&kids_of(&retired), &self.memory.seeds, &listed, &seeds_of(&left)), "rekey": rekey,
        }));
        let (directory, _) = self.remake(&root, &mut good, left, base, extra.transpose()?)?;
        Ok(Rotated { vault: self.with(directory, line.into()), retired, dropped: good.dropped, recovery: code.map(|(key, _)| b64(key.public())) })
    }
}

fn drop_at(list: &mut Vec<&str>, i: usize) {
    list.remove(i);
}
fn libs_of(root: &Root) -> Value {
    json!({ "sayit": b64(&root.lib(Product::Sayit).public), "jellit": b64(&root.lib(Product::Jellit).public) })
}
/// 给一项收件人填上封好的根与名字
fn seal_wrap(sub: &str, generation: u64, root: &Root, mut m: Object, label: &str) -> Result<Object> {
    seal_root(sub, generation, root, &mut m)?;
    let label = seal_value(&label_place(str_of(&m, "id")), label.as_bytes(), &root.publics())?;
    m.insert("label".into(), label);
    Ok(m)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Relation {
    /// 这份接在手里那份后面
    Follows,
    /// 这份更旧
    Behind,
    /// 接不上
    Apart,
}

impl Opener for Vault {
    fn private(&self, kid: &[u8; 16]) -> Option<&PrivateKey> {
        let own = self.line.roots().flat_map(|(_, r)| Product::ALL.map(|p| r.lib(p))).find(|l| l.kid == *kid);
        own.or_else(|| self.adopted.iter().map(|a| &a.pair).find(|p| p.kid == *kid)).map(|p| &*p.sk)
    }
}
