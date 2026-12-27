//! 一台设备上的保险箱。写目录只有经过这里：先存待确认，写成了才换用；没写成一律答错。
//!
//! 联网与存盘由调用方给出（`Remote`、`Store`），在调用的线程上等它做完。同一时刻只有一个在改，靠 `&mut self` 保证；
//! 读写内容不必等它，用 `vault()` 拿到的那一份就行。

use crate::directory::*;
use crate::envelope::seal_value;
use crate::error::{Error, Result as Pure};
use crate::join;
use crate::json::*;
use crate::key::{Key, Kind, make_recovery_code};
use crate::suite::*;
use crate::vault::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use zeroize::Zeroizing;

/// `Outside`：联网、存盘那边给的错，原样带出去。写目录时得到它，说不准写没写成，下次 `load` 会认出来。
#[derive(Debug)]
pub enum Fault<E> {
    Vault(Error),
    Outside(E),
}
impl<E> From<Error> for Fault<E> {
    fn from(e: Error) -> Self {
        Fault::Vault(e)
    }
}
type Done<T, E> = Result<T, Fault<E>>;

/// 服务器那一面。`device` 是该放进 `Vault-Device` 的收件人编号。要自己带时限，别让它一直等。
pub trait Remote {
    type Error;
    /// `after`：只要代数大于它的旧代，分页的话取完再答
    fn get(&mut self, device: Option<&str>, after: u64) -> Result<Served, Self::Error>;
    /// 写成答 `true`，412 答 `false`；说不准写没写成就答错。`past` 有值时走「传回去」的口子。
    fn put(&mut self, directory: &Value, condition: &Condition, device: Option<&str>, past: Option<&[Past]>) -> Result<bool, Self::Error>;
}
pub struct Served {
    /// 没有目录时是 `null`
    pub directory: Value,
    pub etag: Option<String>,
    /// 陆吾与两款产品都答这个账号从没用过保险箱
    pub never_used: bool,
    pub past: Vec<Past>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// `If-None-Match: *`
    New,
    /// `If-Match`
    Match(String),
}
/// 本机记录：全是密文、公钥与摘要。要么整份写成，要么原样不动。`None` 是清掉。
pub trait Store {
    type Error;
    fn write(&mut self, saved: Option<&[u8]>) -> Result<(), Self::Error>;
}

/// `Unknown`：还没问过服务器，或没问成。`None`：问明白了，从没用过，可以首建。`Locked`：目录里没有这台，或本机这份打不开。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Unknown,
    None,
    Locked,
    Open,
}
impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Unknown => "unknown",
            State::None => "none",
            State::Locked => "locked",
            State::Open => "open",
        }
    }
}

/// `file` 是恢复码文件的内容
pub struct Recovery {
    pub id: String,
    pub code: Zeroizing<String>,
    pub file: Vec<u8>,
}
/// `recovery_gone`：换代写成了，刚发的恢复码却已经被别人拿掉。名单里还有一台不可信的，要请用户看过新名单再撤一次。
pub struct Revoked {
    pub generation: u64,
    pub retired: Vec<Value>,
    pub dropped: Vec<Dropped>,
    pub recovery: Option<Recovery>,
    pub recovery_gone: bool,
}

/// 用户还没看过的一条变动。`now` 是变动那一刻目录里写的样子。
#[derive(Clone, Debug, Deserialize, Serialize)]
struct Change {
    no: u64,
    at: u64,
    #[serde(flatten)]
    what: Difference,
    /// 本机记住的编号与名字
    named: Option<Object>,
    now: Option<Object>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
struct Copy {
    directory: Value,
    past: Vec<Past>,
}
/// 一个账号的本机记录
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Saved {
    current: Option<Value>,
    past: Vec<Past>,
    pending: Option<Value>,
    trust: Option<String>,
    memory: Memory,
    kept: Vec<Copy>,
    joins: Vec<u64>,
    changes: Vec<Change>,
}

const TRIES: usize = 5;
const KEEP_CHANGES: usize = 200;
const KEEP_SEEDS: usize = 1024;
const MAX_PAST: usize = 256;

#[cfg(test)]
thread_local! {
    pub(crate) static CLOCK: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}
pub(crate) fn now() -> u64 {
    #[cfg(test)]
    if let Some(at) = CLOCK.get() {
        return at;
    }
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
}
fn mac_of(d: &Value) -> Option<&str> {
    d.get("mac")?.as_str()
}
fn held_of(d: Option<&Value>) -> Option<Held> {
    d.and_then(|d| parse(d).ok()).map(Held::of)
}

/// 写上去时服务器还缺的旧代，从新到旧。目录自己带着上一代那一条。
fn lacking(generation: u64, past: &[Past], served: &Served, after: u64) -> Vec<Past> {
    let base = served.directory.as_object().map(self::generation);
    let need = |p: &&Past| match base {
        Some(base) if p.generation < base => p.generation > after && !served.past.iter().any(|x| x.generation == p.generation),
        _ => p.generation + 1 < generation,
    };
    past.iter().filter(need).cloned().collect()
}
/// 平常的口子写不写得进：接着服务器那份写一次、最多多一代、旧代一条不缺。写不进就走「传回去」，答要一起交的。
pub(crate) fn route(at: (u64, u64), past: &[Past], served: &Served, after: u64) -> Option<Vec<Past>> {
    let mut lack = lacking(at.0, past, served, after);
    let plain = match served.directory.as_object().map(Held::of) {
        Some(base) => at.1 == base.seq + 1 && at.0 <= base.generation + 1,
        None => at == (1, 1),
    };
    if lack.is_empty() && plain {
        return None;
    }
    lack.truncate(MAX_PAST);
    Some(lack)
}

fn pick(x: &Object, keys: &[&str]) -> Object {
    keys.iter().filter_map(|k| Some(((*k).to_owned(), x.get(*k)?.clone()))).collect()
}
fn sealed(x: &Object, key: &str) -> Value {
    small(&x[key], if key == "scope" { 8192 } else { 2048 })
}
/// 变动那一刻的样子
fn shown(x: &Object) -> Object {
    let mut out = pick(x, &["id", "at", "until", "unsaved"]);
    let key = if x.contains_key("product") { "scope" } else { "label" };
    out.insert(key.into(), sealed(x, key));
    out
}
/// 要记住的样子
fn noted(x: &Object) -> Object {
    if x.contains_key("product") {
        let mut out = pick(x, &["id", "product", "pub", "at"]);
        out.insert("scope".into(), sealed(x, "scope"));
        return out;
    }
    let mut out = pick(x, &["id", "kind", "at", "until"]);
    out.insert("label".into(), sealed(x, "label"));
    if x.text("kind") == Some("recovery") {
        out.extend(pick(x, &["unsaved"]));
    }
    if !is_device(x) {
        out.extend(pick(x, &["anchor"]));
    }
    out
}
fn first_of(lists: &[&[String]], max: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for x in lists.iter().copied().flatten() {
        if out.len() < max && !out.contains(x) {
            out.push(x.clone());
        }
    }
    out
}

/// 头一次见到的记下来，见过的不改。`own`：这台自己写的，改了哪一项就照写的记，自己去掉的马上忘掉。
/// 拿 `listed` 比，它是写之前归并、照记住的改正过的名单：顺手改正别人的不算改了他。
fn keep(known: &Known, old: &[(String, Object)], now: &[(String, Object)], own: bool, pending: &[String]) -> Known {
    let mut all = known.clone();
    let find = |list: &[(String, Object)], key: &str| list.iter().find(|(k, _)| k == key).map(|(_, x)| x.clone());
    if own {
        for (k, _) in old.iter().filter(|(k, _)| find(now, k).is_none()) {
            all.forget(k);
        }
    }
    for (k, x) in now {
        let (first, was) = (all.get(k).cloned(), find(old, k));
        let taken = known.0.iter().any(|(y, z)| y != k && z.get("id") == x.get("id"));
        if if own { was.as_ref() != Some(x) } else { first.is_none() } {
            let mut x = x.clone();
            if !own && taken {
                x.insert("usurps".into(), true.into());
            }
            all.set(k, x);
        } else if let Some(mut first) = first {
            // 占过别人编号的，去掉之后又以自己的编号回来：是哪台设备重新放行的
            if first.contains_key("usurps") && was.is_none() && !taken {
                first.remove("usurps");
                first.insert("id".into(), x["id"].clone());
                all.set(k, first);
            } else if first.contains_key("unsaved") && !x.contains_key("unsaved") {
                first.remove("unsaved");
                all.set(k, first);
            }
        }
    }
    still_known(all, &now.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(), pending)
}
/// 名单里没有、也没有待看提醒的不再留
fn still_known(mut known: Known, here: &[String], pending: &[String]) -> Known {
    known.0.retain(|(k, _)| here.contains(k) || pending.contains(k));
    known
}
fn wrap_notes<'a>(wraps: impl IntoIterator<Item = &'a Object>) -> Vec<(String, Object)> {
    // 同一把公钥写了几项时后面的盖前面的，位置仍是头一次
    let mut out = Known::default();
    wraps.into_iter().for_each(|w| out.set(str_of(w, "pub"), noted(w)));
    out.0
}
fn reader_notes(d: &Object) -> Vec<(String, Object)> {
    let mut out = Known::default();
    items(d, "readers").for_each(|r| out.set(&reader_key(r), noted(r)));
    out.0
}
pub(crate) fn remember(m: &Memory, was: Option<&Object>, listed: &[Object], d: &Object, seeds: &[String], own: bool, pending: &[String]) -> Memory {
    let old = |key: &str| was.map(|w| texts(w, key)).unwrap_or_default();
    let kids = |d: &Object| items(d, "adopted").map(|a| str_of(a, "kid").into()).collect::<Vec<String>>();
    let (before, read) = if was.is_some() { (wrap_notes(listed), was.map(reader_notes).unwrap_or_default()) } else { Default::default() };
    Memory {
        wraps: keep(&m.wraps, &before, &wrap_notes(items(d, "wraps")), own, pending),
        readers: keep(&m.readers, &read, &reader_notes(d), own, pending),
        // 自己写的排在前：小偷一批批往名单里灌，也挤不掉
        seeds: if own { first_of(&[seeds, &m.seeds], KEEP_SEEDS) } else { first_of(&[&m.seeds, seeds], KEEP_SEEDS) },
        dead: first_of(&[&m.dead, &old("retired"), &texts(d, "retired")], 256),
        adopted: first_of(&[&m.adopted, &was.map(kids).unwrap_or_default(), &kids(d)], 256),
    }
}

/// 还作不作数：关掉界面、开了新的会话、对不上、过了 10 分钟，都不作数。
struct Exchange {
    turn: Arc<AtomicU64>,
    mine: u64,
    since: u64,
}
impl Exchange {
    fn alive(&self) -> Pure<()> {
        if self.turn.load(Ordering::Relaxed) == self.mine && now().saturating_sub(self.since) < join::WINDOW { Ok(()) } else { Err(Error::Tampered) }
    }
    fn end(&self) {
        let _ = self.turn.compare_exchange(self.mine, self.mine + 1, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// 新设备这一边。底只亮一次；用户点「一样」之前没有可信的 `T`。
pub struct JoinRequest {
    exchange: Exchange,
    sub: String,
    public: [u8; PUB],
    a: Secret,
    shown: Option<[u8; PUB]>,
}
impl JoinRequest {
    pub fn commit(&self) -> String {
        b64(&join::commitment(&self.public, &self.a))
    }
    /// 收到另一台的 `b`、`T` 之后才亮出 `pk`、`a`，并给出要显示的六位数字
    pub fn reveal(&mut self, b: &str, t: &str) -> Pure<Revealed> {
        self.exchange.alive()?;
        if self.shown.is_some() {
            self.exchange.end();
            return Err(Error::Tampered);
        }
        let b = unb64_exact::<32>(b).ok_or(Error::Tampered)?;
        let t = unb64_exact::<PUB>(t).filter(|t| on_curve(t)).ok_or(Error::Tampered)?;
        self.shown = Some(t);
        Ok(Revealed { public: b64(&self.public), a: b64(&*self.a), code: join::short_code(&self.sub, &self.public, &self.a, &b, &t) })
    }
}
pub struct Revealed {
    pub public: String,
    pub a: String,
    pub code: String,
}

/// 老设备这一边。用户点开请求之后才有。
pub struct JoinApproval {
    exchange: Exchange,
    sub: String,
    commit: [u8; 32],
    b: Secret,
    t: [u8; PUB],
    revealed: Option<[u8; PUB]>,
    tried: bool,
    confirmed: bool,
}
impl JoinApproval {
    /// 交给新设备的 `(b, T)`
    pub fn reply(&self) -> (String, String) {
        (b64(&*self.b), b64(&self.t))
    }
    /// 核对亮底，返回要显示的数字。只有一次机会。
    pub fn verify(&mut self, public: &str, a: &str) -> Pure<String> {
        self.exchange.alive()?;
        let once = !std::mem::replace(&mut self.tried, true);
        let parts = || Some((unb64_exact::<PUB>(public).filter(|p| on_curve(p))?, secret(&unb64_exact::<32>(a)?)?));
        let hit = parts().filter(|(public, a)| once && join::check_commitment(&self.commit, public, a).is_ok());
        let Some((public, a)) = hit else {
            self.exchange.end();
            return Err(Error::Tampered);
        };
        self.revealed = Some(public);
        Ok(join::short_code(&self.sub, &public, &a, &self.b, &self.t))
    }
    /// 用户亲手点了「一样」才调。之后才能放行。
    pub fn confirm(&mut self) -> Pure<()> {
        self.exchange.alive()?;
        self.revealed.ok_or(Error::Tampered)?;
        self.confirmed = true;
        Ok(())
    }
    pub fn cancel(&self) {
        self.exchange.end();
    }
    fn approved(&self) -> Pure<[u8; PUB]> {
        self.exchange.alive()?;
        self.revealed.filter(|_| self.confirmed).ok_or(Error::Tampered)
    }
}

/// 说不准写没写成的撤销。再做同一件事时先认它，已经写成的照样交回那一份恢复码。
struct Unsure {
    what: Vec<u8>,
    code: Zeroizing<String>,
    key: Key,
    made: Vec<Rotated>,
}

pub struct Session<R, S> {
    sub: String,
    key: Key,
    os: String,
    remote: R,
    store: S,
    saved: Saved,
    vault: Option<Arc<Vault>>,
    state: State,
    /// 起来之后至少整条核对过一遍，服务器那边一条不缺：之后只取新的几代
    whole: bool,
    unsure: Option<Unsure>,
    turn: Arc<AtomicU64>,
    /// 别处改了名单，还没说出去
    news: bool,
}

impl<E, R: Remote<Error = E>, S: Store<Error = E>> Session<R, S> {
    /// 先只用本机存着的那份，不联网也能读。本机那份打不开时照样起得来，状态是 `Locked`。
    pub fn start(key: Key, sub: &str, os: &str, saved: Option<&[u8]>, remote: R, store: S) -> Pure<Self> {
        if key.kind() != Kind::Device || !id_ok(sub) {
            return Err(Error::BadRequest);
        }
        let saved: Saved = saved.and_then(|s| serde_json::from_slice(s).ok()).unwrap_or_default();
        let (sub, os) = (sub.into(), os.into());
        let mut s = Session { sub, key, os, remote, store, saved, vault: None, state: State::Unknown, whole: false, unsure: None, turn: Arc::default(), news: false };
        if let Some(current) = s.saved.current.clone() {
            match s.reopen(&current, &[]) {
                Ok(v) => s.adopt(v),
                Err(_) => s.state = State::Locked,
            }
        }
        Ok(s)
    }

    pub fn state(&self) -> State {
        self.state
    }
    /// 读写内容用的那一份，可以拿到别的线程去用。换代后要重新拿。
    pub fn vault(&self) -> Pure<Arc<Vault>> {
        self.vault.clone().filter(|_| self.state == State::Open).ok_or(Error::Locked)
    }
    pub fn remote(&mut self) -> &mut R {
        &mut self.remote
    }
    /// 上次问过之后，别处有没有改过名单
    pub fn take_news(&mut self) -> bool {
        std::mem::take(&mut self.news)
    }

    // ---------- 联网与存盘 ----------

    fn get(&mut self, device: Option<&str>, after: u64) -> Done<Served, E> {
        self.remote.get(device, after).map_err(Fault::Outside)
    }
    /// 没等到答复就再读一次：服务器上正是这一份，就是写成了；读不到或不是，照原来的错答。
    fn put(&mut self, d: &Object, condition: Condition, device: Option<&str>, past: Option<Vec<Past>>) -> Done<bool, E> {
        let (generation, d) = (generation(d), Value::Object(d.clone()));
        self.remote.put(&d, &condition, device, past.as_deref()).or_else(|e| match self.remote.get(device, generation - 1) {
            Ok(now) if mac_of(&now.directory) == mac_of(&d) => Ok(true),
            _ => Err(Fault::Outside(e)),
        })
    }
    fn write(&mut self, change: impl FnOnce(&mut Saved)) -> Done<(), E> {
        let mut next = self.saved.clone();
        change(&mut next);
        self.store.write(Some(&text(&next))).map_err(Fault::Outside)?;
        self.saved = next;
        Ok(())
    }

    // ---------- 打开与换用 ----------

    fn own_id(&self) -> Option<String> {
        self.vault.as_ref()?.own()?.text("id").map(Into::into)
    }
    /// 写 `d` 时报的收件人编号：报 `d` 里自己那一项的
    fn id_in(&self, d: &Object) -> Option<String> {
        let me = b64(self.key.public());
        items(d, "wraps").find(|w| str_of(w, "pub") == me).map(|w| str_of(w, "id").into()).or_else(|| self.own_id())
    }
    fn open(&self, directory: &Value, held: Option<Held>, trust: Option<[u8; PUB]>, past: &[Past]) -> Pure<Vault> {
        let past = self.saved.past.iter().chain(past).cloned().collect();
        Vault::open(&self.key, &self.sub, directory, &Opening { past, held, trust, os: Some(&self.os) }, self.saved.memory.clone())
    }
    /// 本机自己存着的，拿它自己当进度
    fn reopen(&self, d: &Value, past: &[Past]) -> Pure<Vault> {
        self.open(d, held_of(Some(d)), None, past)
    }
    fn adopt(&mut self, vault: Vault) {
        self.vault = Some(Arc::new(vault));
        self.state = State::Open;
    }

    /// 先用待确认的，再用原来的进度，都接不上才用用户核对过的 `T`。答真表示接不上原来的，旧的要留成副本。
    fn matched(&self, served: &Served) -> Pure<(Vault, bool)> {
        let Saved { current, pending, trust, .. } = &self.saved;
        let broken = current.is_some() && held_of(current.as_ref()).is_none();
        if self.vault.as_ref().is_some_and(|v| v.outdates(&served.directory)) {
            return Err(Error::DirectoryRolledBack);
        }
        let mut refused = None;
        for held in [held_of(pending.as_ref()), held_of(current.as_ref())].into_iter().flatten() {
            match self.open(&served.directory, Some(held), None, &served.past) {
                Ok(v) => return Ok((v, broken)),
                Err(e @ (Error::DirectoryTampered | Error::DirectoryRolledBack)) => refused = Some(e),
                Err(e) => return Err(e),
            }
        }
        match (trust, refused) {
            (None, Some(e)) => Err(e),
            (None, None) => Ok((self.open(&served.directory, None, None, &served.past)?, broken)),
            (Some(t), _) => {
                let vault = self.open(&served.directory, None, Some(unb64_exact(t).ok_or(Error::Tampered)?), &served.past)?;
                let replace = self.breaks(&vault)?;
                Ok((vault, replace))
            }
        }
    }
    /// 新的一份接不接得上本机原来的。更旧就答 `directory_rolled_back`。
    fn breaks(&self, vault: &Vault) -> Pure<bool> {
        let Some(current) = &self.saved.current else { return Ok(false) };
        let Some(old) = held_of(Some(current)) else { return Ok(true) };
        match vault.relation(&old, self.reopen(current, &[]).ok().as_ref()) {
            Relation::Behind => Err(Error::DirectoryRolledBack),
            r => Ok(r == Relation::Apart),
        }
    }
    /// 本机存着的那一份，拿来比对。被踢出去时 `vault` 已经清掉，这里仍打得开。
    fn mine(&self) -> Option<Arc<Vault>> {
        let current = self.saved.current.as_ref()?;
        self.vault.clone().filter(|v| Some(v.mac()) == mac_of(current)).or_else(|| self.reopen(current, &[]).ok().map(Arc::new))
    }

    /// `own`：自己写的，不必提醒，照写的记住。`restored`：补回来的旧钥匙。
    fn accept(&mut self, vault: Vault, own: bool, replace: bool, restored: Vec<Difference>) -> Done<(), E> {
        let d = vault.fields().clone();
        let was = self.saved.current.as_ref().filter(|_| !replace).and_then(|w| parse(w).ok()).cloned();
        let before = was.as_ref().and_then(|_| self.mine());
        let listed = before.as_ref().map(|b| b.wraps().to_vec()).unwrap_or_default();
        let mut seeds = was.as_ref().map(|w| seeds_of(items(w, "wraps"))).unwrap_or_default();
        seeds.extend(seeds_of(items(&d, "wraps")));
        let mut found = restored;
        if let Some(before) = before.filter(|_| !own) {
            let me = b64(self.key.public());
            let others = |v: &Vault| {
                let mut roll = v.roll();
                roll.wraps.retain(|w| w.text("pub") != Some(&me));
                roll
            };
            found.extend(compare_rolls(&before.first(), &others(&before), &others(&vault)));
        }
        let at = now();
        let known = self.saved.memory.wraps.clone();
        let told = !found.is_empty();
        self.write(|s| {
            let last = s.changes.iter().map(|x| x.no).max().unwrap_or(0);
            let note = |(i, x): (usize, Difference)| {
                let list = if x.product.is_some() { "readers" } else { "wraps" };
                let now = items(&d, list).find(|y| y.text("pub") == x.public.as_deref() && y.text("id") == Some(&x.id) && y.text("product") == x.product.as_deref()).map(shown);
                let named = |w: &Object| pick(w, &["id", "label"]);
                let first = x.public.as_ref().filter(|_| x.product.is_none()).and_then(|p| {
                    known.get(p).map(named).or_else(|| items(was.as_ref()?, "wraps").find(|w| str_of(w, "pub") == p).map(named))
                });
                let named = first.or_else(|| now.as_ref().filter(|n| n.contains_key("label")).map(named));
                Change { no: last + 1 + i as u64, at, what: x, named, now }
            };
            let mut news: Vec<Change> = found.into_iter().enumerate().map(note).collect();
            let back = |x: &Change| {
                x.what.what == "removed" && items(&d, if x.what.product.is_some() { "readers" } else { "wraps" }).any(|y| y.text("pub") == x.what.public.as_deref() && y.text("product") == x.what.product.as_deref())
            };
            let key = |x: &Change| x.what.key().unwrap_or_else(|| x.what.id.clone());
            let again = |x: &Change, news: &[Change]| news.iter().any(|y| y.what.what == x.what.what && key(y) == key(x) && y.what.kind == x.what.kind);
            let mut changes = if replace { vec![] } else { std::mem::take(&mut s.changes) };
            changes.retain(|x| !back(x) && !again(x, &news));
            changes.append(&mut news);
            changes.drain(..changes.len().saturating_sub(KEEP_CHANGES));
            let pending: Vec<String> = changes.iter().filter_map(|x| x.what.key()).collect();
            let memory = if replace { Memory::default() } else { std::mem::take(&mut s.memory) };
            s.memory = remember(&memory, was.as_ref(), &listed, &d, &seeds, own, &pending);
            let past = std::mem::replace(&mut s.past, vault.line().past.clone());
            if let Some(old) = s.current.replace(Value::Object(d.clone())).filter(|_| replace) {
                s.kept.push(Copy { directory: old, past });
            }
            (s.pending, s.trust, s.changes) = (None, None, changes);
        })?;
        self.adopt(vault.remember(self.saved.memory.clone()));
        self.news |= told;
        Ok(())
    }

    fn after(&self) -> u64 {
        match &self.vault {
            Some(v) if self.whole && self.saved.trust.is_none() && v.line().whole() => v.generation() - 1,
            _ => 0,
        }
    }

    fn look(&mut self) -> Done<State, E> {
        if self.state == State::None {
            self.state = State::Unknown;
        }
        let mut mended = vec![];
        for _ in 0..TRIES {
            let (after, id) = (self.after(), self.own_id());
            let served = self.get(id.as_deref(), after)?;
            if served.directory.is_null() {
                if self.saved.current.is_some() {
                    return Err(Error::DirectoryRolledBack.into());
                }
                self.state = if served.never_used { State::None } else { State::Locked };
                return Ok(self.state);
            }
            match self.take(&served, after, &mut mended) {
                Ok(true) => return Ok(self.state),
                Ok(false) => {}
                Err(e) => {
                    let out = matches!(e, Fault::Vault(Error::Locked));
                    if out || self.vault.is_none() {
                        self.vault = None;
                        self.state = State::Locked;
                    }
                    return if out { Ok(self.state) } else { Err(e) };
                }
            }
        }
        Err(Error::DirectoryMoved.into())
    }
    /// 换用取来的一份；缺了旧钥匙就先补上。没补成答假，要重新取。
    fn take(&mut self, served: &Served, after: u64, mended: &mut Vec<Difference>) -> Done<bool, E> {
        let own = self.saved.pending.as_ref().is_some_and(|p| mac_of(p) == mac_of(&served.directory));
        let (mut vault, replace) = self.matched(served)?;
        let lack = lacking(vault.generation(), &vault.line().past, served, after);
        let mine = if replace || own { None } else { self.mine() };
        let mut allowed = 0;
        if let Some((whole, restored)) = mine.map(|m| vault.mend(&m, lack.first().map(|p| p.generation))).transpose()?.flatten() {
            // 不存成待确认：里面有别人改的，下次认成自己写的就不会提醒了
            *mended = restored;
            let (condition, id) = (Condition::Match(vault.etag()), self.id_in(whole.fields()));
            let past = route((whole.generation(), whole.seq()), &whole.line().past, served, after);
            if !self.put(whole.fields(), condition, id.as_deref(), past)? {
                return Ok(false);
            }
            vault = whole;
            allowed = MAX_PAST;
        }
        self.whole = lack.len() <= allowed;
        self.accept(vault, own, replace, std::mem::take(mended))?;
        Ok(true)
    }

    /// 取服务器上的目录并换用。答 `Locked`：目录里没有这台，还没放行，或被撤了。服务器答没有而本机存着目录时答
    /// `directory_rolled_back`，照样能读，可由用户点一下 `restore`。
    pub fn load(&mut self) -> Done<State, E> {
        if self.look()? == State::Open {
            // 没写成也不要紧，下次取目录再改；别的设备照自己记住的显示
            let _ = self.update(|v| Ok(v.correct_self()));
        }
        Ok(self.state)
    }

    /// 首建。只在 `load` 答了 `None` 之后可以。被别的设备抢先，答 `Locked`。
    pub fn create(&mut self, label: &str) -> Done<State, E> {
        if self.state == State::Open {
            return Ok(self.state);
        }
        if self.state != State::None {
            return Err(Error::Locked.into());
        }
        if self.saved.pending.is_none() {
            let fresh = Vault::create(&self.key, &self.sub, &self.os, label, now())?;
            self.write(|s| s.pending = Some(Value::Object(fresh.fields().clone())))?;
        }
        let vault = self.reopen(self.saved.pending.as_ref().expect("刚存下"), &[])?;
        let id = self.id_in(vault.fields());
        if !self.put(vault.fields(), Condition::New, id.as_deref(), None)? {
            return self.look();
        }
        self.accept(vault, true, false, vec![])?;
        Ok(self.state)
    }

    /// 改目录。`change` 可能被调多次：别的设备抢先写了，就换用它的，再在上面重算；`mac` 没变表示不用写。
    pub(crate) fn update(&mut self, mut change: impl FnMut(&Vault) -> Pure<Vault>) -> Done<(), E> {
        if self.saved.pending.is_some() {
            self.look()?;
        }
        for _ in 0..TRIES {
            let before = self.vault()?;
            let next = change(&before)?;
            if next.mac() == before.mac() {
                return Ok(());
            }
            self.write(|s| s.pending = Some(Value::Object(next.fields().clone())))?;
            let id = self.id_in(next.fields());
            if self.put(next.fields(), Condition::Match(before.etag()), id.as_deref(), None)? {
                return self.accept(next, true, false, vec![]);
            }
            self.look()?;
            // 早先那次其实写成了
            if self.vault.as_ref().is_some_and(|v| v.mac() == next.mac()) {
                return Ok(());
            }
        }
        Err(Error::DirectoryMoved.into())
    }

    /// 服务器上的目录没了或变旧了，由用户点一下，把本机这份连同服务器缺的旧代原样传回去。服务器那份打不开时不覆盖，照样答错。
    pub fn restore(&mut self) -> Done<(), E> {
        let kept = self.mine().ok_or(Error::Locked)?;
        for _ in 0..TRIES {
            let id = self.own_id();
            let served = self.get(id.as_deref(), 0)?;
            let mut condition = Condition::New;
            if !served.directory.is_null() {
                match (self.matched(&served), &served.etag) {
                    (Ok((vault, replace)), _) => return self.accept(vault, false, replace, vec![]),
                    (Err(Error::DirectoryRolledBack), Some(etag)) => condition = Condition::Match(etag.clone()),
                    (Err(e), _) => return Err(e.into()),
                }
            }
            // 缺的旧代一次传不完的，下次取目录时接着补
            self.whole = false;
            let (id, past) = (self.id_in(kept.fields()), route((kept.generation(), kept.seq()), &kept.line().past, &served, 0));
            if self.put(kept.fields(), condition, id.as_deref(), past)? {
                return Ok(());
            }
        }
        Err(Error::DirectoryMoved.into())
    }

    /// 用恢复码（或别的种子）进来，并把本机加成设备。`file` 是恢复码文件：服务器那份比它旧或没了，就用它的；接不上答 `directory_tampered`。
    pub fn enter(&mut self, seed: &Key, label: &str, file: Option<&RecoveryFile>) -> Done<(), E> {
        if !seed.has_anchor() {
            return Err(Error::BadRequest.into());
        }
        let written: Vec<Past> = self.saved.past.iter().chain(file.iter().flat_map(|f| &f.past)).cloned().collect();
        let open = |s: &Self, d: &Value, past: &[Past]| Vault::open(seed, &s.sub, d, &Opening { past: written.iter().chain(past).cloned().collect(), ..Default::default() }, Memory::default());
        let paper = file.map(|f| open(self, &f.directory, &[])).transpose()?;
        let old = held_of(self.saved.current.as_ref());
        let mine = self.saved.current.as_ref().and_then(|d| open(self, d, &[]).ok());
        for _ in 0..TRIES {
            let served = self.get(None, 0)?;
            let older = [&paper, &mine].iter().any(|v| v.as_ref().is_some_and(|v| v.outdates(&served.directory)));
            let mut from = if served.directory.is_null() || older { None } else { Some(open(self, &served.directory, &served.past)?) };
            let mut replace = self.saved.current.is_some() && old.is_none();
            for (held, copy, is_paper) in [(paper.as_ref().map(Vault::held), &paper, true), (old.clone(), &mine, false)] {
                let Some(held) = held else { continue };
                match from.as_ref().map_or(Relation::Behind, |f| f.relation(&held, copy.as_ref())) {
                    Relation::Behind if copy.is_some() => from = copy.clone(),
                    Relation::Behind if from.is_some() => return Err(Error::DirectoryRolledBack.into()),
                    Relation::Apart if is_paper => return Err(Error::DirectoryTampered.into()),
                    Relation::Apart => replace = true,
                    _ => {}
                }
            }
            let mut base = from.ok_or(Error::Locked)?;
            for copy in [paper.as_ref(), mine.as_ref().filter(|_| !replace)].into_iter().flatten() {
                if copy.mac() != base.mac() {
                    if let Some((whole, _)) = base.mend(copy, None)? {
                        base = whole;
                    }
                }
            }
            let next = base.add_device(self.key.public(), &self.os, label, now())?;
            let me = b64(self.key.public());
            self.write(|s| {
                s.pending = Some(Value::Object(next.fields().clone()));
                s.memory.wraps.forget(&me);
            })?;
            let condition = if served.directory.is_null() { Condition::New } else { Condition::Match(served.etag.clone().unwrap_or_default()) };
            let (id, past) = (self.id_in(next.fields()), route((next.generation(), next.seq()), &next.line().past, &served, 0));
            if !self.put(next.fields(), condition, id.as_deref(), past)? {
                continue;
            }
            let vault = self.open(&Value::Object(next.fields().clone()), Some(next.held()), None, &next.line().past)?;
            return self.accept(vault, false, replace, vec![]);
        }
        Err(Error::DirectoryMoved.into())
    }

    /// 退出登录：从目录里去掉本机，清掉本机这份。调用方随后删设备私钥。本机是最后一个收件人时答 `bad_request`，什么都不动。
    pub fn leave(&mut self) -> Done<(), E> {
        if self.saved.current.is_none() {
            return Err(Error::Locked.into());
        }
        for _ in 0..TRIES {
            // 上次写成了、没来得及清本机就断电，或已经被撤：目录里没有这台了
            if self.look()? == State::Locked {
                return self.forget();
            }
            let before = self.vault()?;
            let next = before.leave()?;
            let id = self.own_id();
            if self.put(next.fields(), Condition::Match(before.etag()), id.as_deref(), None)? {
                return self.forget();
            }
        }
        Err(Error::DirectoryMoved.into())
    }
    /// 只删本机这份，目录不动
    pub fn forget(&mut self) -> Done<(), E> {
        self.store.write(None).map_err(Fault::Outside)?;
        (self.saved, self.vault, self.state) = (Saved::default(), None, State::Unknown);
        Ok(())
    }

    // ---------- 名单 ----------

    /// 给用户看的名单 `{view, members, readers, changes}`。`view` 是它的凭证，撤的时候交回来。
    pub fn roster(&self) -> Pure<Value> {
        let vault = self.vault()?;
        Ok(json!({ "view": vault.roll().view(), "members": vault.members(), "readers": vault.readers(), "changes": self.changes() }))
    }
    /// 别处改了名单，用户还没看过的 `[{no, at, what, kind, id, pub?, product?, label, now?: {label?, until?, unsaved?, scope?}}]`
    pub fn changes(&self) -> Vec<Value> {
        let vault = self.vault.as_deref();
        let one = |x: &Change| {
            let mut out = map(serde_json::to_value(&x.what).expect("都是文字"));
            out.insert("no".into(), x.no.into());
            out.insert("at".into(), x.at.into());
            out.insert("label".into(), x.named.as_ref().and_then(|n| vault?.short_label(n)).into());
            if let (Some(now), Some(vault)) = (&x.now, vault) {
                let mut then = pick(now, &["until", "unsaved"]);
                if now.contains_key("label") {
                    then.insert("label".into(), vault.short_label(now).into());
                }
                if now.contains_key("scope") {
                    then.insert("scope".into(), vault.short_scope(now).unwrap_or_default());
                }
                out.insert("now".into(), then.into());
            }
            out.into()
        };
        self.saved.changes.iter().map(one).collect()
    }
    /// 用户点了「知道了」。只清界面上显示过的这几条，并把显示过的名字、`until`、加入时间、范围记成新样子；之后又变过的不记。
    /// 公钥、锚与种类永远照第一次见到的；已经过期的 `until` 不认；存好过的恢复码不会变回没存好。
    pub fn dismiss(&mut self, shown: &[u64]) -> Done<(), E> {
        let (mut wraps, mut readers) = (self.saved.memory.wraps.clone(), self.saved.memory.readers.clone());
        if let Some(vault) = &self.vault {
            for x in self.saved.changes.iter().filter(|x| shown.contains(&x.no) && ["changed", "renamed"].contains(&&*x.what.what)) {
                let known = if x.what.product.is_some() { &mut readers } else { &mut wraps };
                if let Some((key, first)) = learn(vault, x, known) {
                    known.set(&key, first);
                }
            }
        }
        self.write(|s| {
            s.changes.retain(|x| !shown.contains(&x.no));
            let left: Vec<String> = s.changes.iter().filter_map(|x| x.what.key()).collect();
            let d = s.current.as_ref().and_then(|d| parse(d).ok());
            let here = |list: &str, key: &dyn Fn(&Object) -> String| d.map(|d| items(d, list).map(key).collect::<Vec<_>>()).unwrap_or_default();
            s.memory.wraps = still_known(wraps, &here("wraps", &|w| str_of(w, "pub").into()), &left);
            s.memory.readers = still_known(readers, &here("readers", &|r| reader_key(r)), &left);
        })?;
        if let Some(v) = self.vault.take() {
            self.vault = Some(Arc::new(Vault::clone(&v).remember(self.saved.memory.clone())));
        }
        Ok(())
    }
    /// 只读的旧副本：接不上新目录而留下的；被撤或还没重新放行时，还有本机原来那份
    pub fn kept(&self) -> Vec<Vault> {
        let own = self.saved.current.as_ref().filter(|_| self.state == State::Locked).map(|d| Copy { directory: d.clone(), past: self.saved.past.clone() });
        own.iter().chain(&self.saved.kept).filter_map(|c| self.reopen(&c.directory, &c.past).ok()).collect()
    }

    // ---------- 撤销与恢复码 ----------

    /// 撤掉丢了的、不认识的，换一代。`pubs` 是名单上那几项的 `pub`。种子全部作废，恢复码一定重发，名字用 `label`。
    /// `view` 来自给用户看的那份 `roster()`；写的那一刻名单与它不同，答 `directory_moved`，什么都没写，请用户看过新的再撤。
    /// 断网、超时会答错，说不准写没写成：用同样的 `pubs`、`view` 再调一次，写成了就当成功，恢复码还是那一把。
    pub fn revoke(&mut self, pubs: &[String], view: &str, label: &str) -> Done<Revoked, E> {
        self.rotate(pubs, view, label, true)
    }
    /// 只换掉恢复码、通行密钥或 iCloud 种子，手里什么都没丢。只作废点名的；给空的就只换一代。
    pub fn retire(&mut self, pubs: &[String], view: &str, label: &str) -> Done<Revoked, E> {
        self.rotate(pubs, view, label, false)
    }
    fn rotate(&mut self, pubs: &[String], view: &str, label: &str, lost: bool) -> Done<Revoked, E> {
        let mut sorted = pubs.to_vec();
        sorted.sort();
        let what = jcs(&json!([lost, view, sorted]));
        let mut mine = self.unsure.take().filter(|u| u.what == what).unwrap_or_else(|| {
            let (code, key) = make_recovery_code();
            Unsure { what, code, key, made: vec![] }
        });
        let mut done = None;
        let r = self.update(|v| {
            // 早先那次其实写成了，别的设备可能又接着写过。撤掉的又回来了，就要看过新的再撤
            for (i, m) in mine.made.iter().enumerate() {
                if v.relation(&m.vault.held(), Some(&m.vault)) == Relation::Follows {
                    if items(v.fields(), "wraps").any(|w| pubs.iter().any(|p| p == str_of(w, "pub"))) {
                        return Err(Error::DirectoryMoved);
                    }
                    done = Some(i);
                    return Ok(v.clone());
                }
            }
            if v.roll().view() != view {
                return Err(Error::DirectoryMoved);
            }
            mine.made.push(v.rotate(pubs, &Rotation { lost, at: now(), recovery: Some((&mine.key, label)) })?);
            done = Some(mine.made.len() - 1);
            Ok(mine.made.last().expect("刚放进去").vault.clone())
        });
        if let Err(e) = r {
            self.unsure = Some(mine);
            return Err(e);
        }
        let Rotated { retired, dropped, recovery, .. } = mine.made.swap_remove(done.expect("写成了才到这里"));
        let vault = self.vault()?;
        let id = recovery.as_ref().and_then(|p| items(vault.fields(), "wraps").find(|w| str_of(w, "pub") == p)).map(|w| str_of(w, "id").to_owned());
        let recovery_gone = recovery.is_some() && id.is_none();
        let recovery = id.map(|id| Recovery { id, file: recovery_file(&vault, &mine.code), code: mine.code });
        Ok(Revoked { generation: vault.generation(), retired: retired.into_iter().map(Value::Object).collect(), dropped, recovery, recovery_gone })
    }

    /// 加一把恢复码，替掉还没存好的那些。写成了才把码交出来；用户确认存好后调 `recovery_saved`。
    pub fn add_recovery(&mut self, label: &str) -> Done<Recovery, E> {
        let ((code, key), at) = (make_recovery_code(), now());
        self.update(|v| v.add_recovery(&key, label, at))?;
        let (vault, public) = (self.vault()?, b64(key.public()));
        let id = items(vault.fields(), "wraps").find(|w| str_of(w, "pub") == public).map(|w| str_of(w, "id").to_owned()).ok_or(Error::DirectoryMoved)?;
        Ok(Recovery { id, file: recovery_file(&vault, &code), code })
    }
    pub fn recovery_saved(&mut self, id: &str) -> Done<(), E> {
        self.update(|v| v.recovery_saved(id))
    }
    /// 清掉过期的临时收件人。每次 `load` 之后调。
    pub fn sweep(&mut self) -> Done<(), E> {
        self.update(|v| Ok(v.sweep(now())))
    }

    // ---------- 加设备 ----------

    /// 同时只有一个会话。先记次数、存好，才把会话交出去；断电也赖不掉。
    fn exchange(&mut self) -> Done<Exchange, E> {
        let mine = self.turn.fetch_add(1, Ordering::Relaxed) + 1;
        let (mut log, since) = (self.saved.joins.clone(), now());
        let allowed = join::count(&mut log, since);
        self.write(|s| s.joins = log)?;
        if allowed { Ok(Exchange { turn: self.turn.clone(), mine, since }) } else { Err(Error::TooManyJoins.into()) }
    }
    /// 新设备：用户点了「加入」。显示数字后等用户点「一样」，再 `confirm_join`。
    pub fn request_join(&mut self) -> Done<JoinRequest, E> {
        let exchange = self.exchange()?;
        Ok(JoinRequest { exchange, sub: self.sub.clone(), public: *self.key.public(), a: random_secret(&mut system()), shown: None })
    }
    /// 新设备：用户亲手点了「一样」才调。答 `Locked` 表示另一台还没放行，之后照常 `load`，断网、重启都不丢。
    pub fn confirm_join(&mut self, join: JoinRequest) -> Done<State, E> {
        join.exchange.alive()?;
        let t = join.shown.ok_or(Error::Tampered)?;
        join.exchange.end();
        let me = b64(self.key.public());
        self.write(|s| {
            s.trust = Some(b64(&t));
            s.memory.wraps.forget(&me);
        })?;
        self.load()
    }
    /// 老设备：用户点开了那个请求才调。
    pub fn answer_join(&mut self, commit: &str) -> Done<JoinApproval, E> {
        let t = *self.vault()?.chain();
        let exchange = self.exchange()?;
        let commit = unb64_exact::<32>(commit).ok_or(Error::Tampered)?;
        Ok(JoinApproval { exchange, sub: self.sub.clone(), commit, b: random_secret(&mut system()), t, revealed: None, tried: false, confirmed: false })
    }
    /// 老设备：用户点了「一样」（`join.confirm()`）之后放行
    pub fn approve(&mut self, join: &JoinApproval, os: &str, label: &str) -> Done<(), E> {
        let at = now();
        self.update(|v| v.add_device(&join.approved()?, os, label, at))
    }
}

/// 点「知道了」之后该记成的新样子。之后又变过的不记。
fn learn(vault: &Vault, x: &Change, known: &Known) -> Option<(String, Object)> {
    let (now, key) = (x.now.as_ref()?, x.what.key()?);
    let mut first = known.get(&key)?.clone();
    if x.what.product.is_some() {
        let here = items(vault.fields(), "readers").find(|r| reader_key(r) == key)?;
        let scope = vault.short_scope(now)?;
        if vault.short_scope(here).unwrap_or_default() != scope {
            return None;
        }
        first.insert("at".into(), now["at"].clone());
        first.insert("scope".into(), seal_value(&scope_place(str_of(&first, "id")), &jcs(&scope), &[*vault.library(product_of(here))]).ok()?);
        return Some((key, first));
    }
    let here = items(vault.fields(), "wraps").find(|w| str_of(w, "pub") == key && w.get("id") == now.get("id"))?;
    if x.what.what == "changed" {
        if here.get("until") != now.get("until") || here.get("at") != now.get("at") {
            return None;
        }
        first.insert("at".into(), now["at"].clone());
        match now.uint("until") {
            Some(until) if until <= self::now() => {}
            Some(until) => drop(first.insert("until".into(), until.into())),
            None => drop(first.remove("until")),
        }
        return Some((key, first));
    }
    let name = vault.short_label(now)?;
    if vault.short_label(here).as_ref() != Some(&name) {
        return None;
    }
    let to = Product::ALL.map(|p| *vault.library(p));
    first.insert("label".into(), seal_value(&label_place(str_of(&first, "id")), name.as_bytes(), &to).ok()?);
    Some((key, first))
}

/// 恢复码文件：恢复码加当时的整份目录与旧代的链。服务器上的目录没了，用它能回到存它的那一代。
fn recovery_file(vault: &Vault, code: &str) -> Vec<u8> {
    jcs(&json!({ "v": 1, "sub": vault.sub(), "code": code, "directory": vault.fields(), "past": vault.line().past, "at": now() }))
}
pub struct RecoveryFile {
    pub sub: String,
    pub code: Zeroizing<String>,
    /// 打开时才核对
    pub directory: Value,
    pub past: Vec<Past>,
}
/// 不是恢复码文件答 `bad_code`
pub fn read_recovery_file(input: &str) -> Pure<RecoveryFile> {
    let f = object(input.trim().as_bytes()).ok_or(Error::BadCode)?;
    let parts = || {
        (f.uint("v") == Some(1)).then_some(())?;
        Some(RecoveryFile {
            sub: f.text("sub")?.into(),
            code: Zeroizing::new(f.text("code")?.into()),
            directory: f.get("directory").cloned().unwrap_or_default(),
            past: f.get("past").map(read_past).unwrap_or_default(),
        })
    };
    parts().ok_or(Error::BadCode)
}
