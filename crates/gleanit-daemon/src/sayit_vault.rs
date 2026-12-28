//! SayIt 账号加密之后（`causally.vault.v1`，SayIt 的 `docs/READ_API.md` §3.8）：本机作为用户的一台设备加入，自己打开。
//!
//! 是不是加密的只看快照自己怎么写。设备钥匙在本机生成，和产品令牌一样只以本设备能开的密文落盘；
//! 目录逐代核对，云端换不掉。本机只读目录，放行与移走都由用户在自己的设备上做。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::{Duration, Instant};

use causally_vault::{
    Condition, Error as VaultError, Fault, Key, Kind, Past, Remote, Served, Session, State, Store,
    Vault, read_past,
};
use gleanit_fabric::sayit::{KeyJoin, SayItClient};
use gleanit_redact::{Redactor, TABLE_VERSION, Table};
use gleanit_spine::{AtomicPrivateBlobStore, MaterializedStore};
use gleanit_types::{AgentId, GleanItError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::daemon::{DaemonMutableState, SharedDaemonCore, write_private_file_atomic};
use crate::product_connections::{Purpose, SayItContext};
use crate::product_tokens::ProductTokenVault;

/// 快照 `meta.sealed` 的值。
const SEALED: &str = "causally.vault.v1";
/// 目录的本机副本：全是密文、公钥与摘要。
const SAVED_FILE: &str = "sayit/vault.json";
/// 有这个文件：账号加密了，本机还打不开，等用户核对。
const LOCKED_FILE: &str = "sayit/locked";
const PURPOSE: Purpose = Purpose::GleanItStructure;
/// 与一次加入的有效期相同。
const PATIENCE: Duration = Duration::from_secs(600);
const PAUSE: Duration = Duration::from_millis(1500);
/// 等人的时候网络断几下不算数。
const MISSES: u32 = 5;
const MARK: &str = "vlt1:";
/// 代号的对照表封在这个位置：用户的设备写的，带作者标记。
const MAP: &str = "sayit/redaction/account/map";
const UUID_LEN: usize = 36;

fn denied(detail: &str) -> GleanItError {
    GleanItError::PermissionDenied {
        detail: String::from(detail),
    }
}

fn unreadable() -> GleanItError {
    GleanItError::IntegrityViolation {
        detail: String::from("本机打开 SayIt 用的钥匙读不出来"),
    }
}

fn still_locked() -> GleanItError {
    denied(
        "SayIt 的内容加密了，这台设备还打不开。在控制台「连接」里核对六位数，或运行 glit sayit link",
    )
}

pub(crate) fn locked(home: &Path) -> bool {
    home.join(LOCKED_FILE).exists()
}

/// 已经加入成一台设备。
pub(crate) fn joined(home: &Path) -> bool {
    home.join(SAVED_FILE).exists()
}

pub(crate) fn set_locked(home: &Path, on: bool) -> Result<()> {
    if on {
        write_private_file_atomic(&home.join(LOCKED_FILE), b"")
    } else {
        remove(&home.join(LOCKED_FILE))
    }
}

fn remove(file: &Path) -> Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(GleanItError::StorageError {
            detail: format!("删不掉 {}: {e}", file.display()),
        }),
        _ => Ok(()),
    }
}

#[derive(Serialize, Deserialize)]
struct DeviceRecord {
    version: u32,
    /// 用户在账号服务里的编号。
    sub: String,
    seed: Zeroizing<Vec<u8>>,
}

fn blob_name(agent: AgentId) -> String {
    format!("product-device/v1/{agent}/sayit")
}

impl DaemonMutableState {
    /// 本机在这个账号里的设备钥匙，没有就生成。
    fn sayit_device(&mut self, sub: &str) -> Result<Key> {
        let agent = self.kernel.spine().agent_id();
        let device = self.kernel.spine().local_device().clone();
        let name = blob_name(agent);
        let store = self.kernel.spine_mut().store_mut();
        if let Some(sealed) = store.get_private_blob(&name)? {
            let raw = ProductTokenVault::new(store, agent, &device).open_json(&name, &sealed)?;
            let record: DeviceRecord = serde_json::from_slice(&raw).map_err(|_| unreadable())?;
            if record.sub == sub {
                return Key::from_seed(Kind::Device, &record.seed).map_err(|_| unreadable());
            }
        }
        let key = Key::generate(Kind::Device).map_err(|_| unreadable())?;
        let record = DeviceRecord {
            version: 1,
            sub: String::from(sub),
            seed: Zeroizing::new(key.seed().to_vec()),
        };
        let raw = Zeroizing::new(serde_json::to_vec(&record).map_err(|_| unreadable())?);
        let sealed = ProductTokenVault::new(store, agent, &device).seal_json(&name, &raw)?;
        store.put_private_blobs_atomically(&[(&name, &sealed)])?;
        Ok(key)
    }

    /// 放下这把钥匙与目录的副本；再要读，就得重新核对一次。
    pub(crate) fn forget_sayit_device(&mut self, home: &Path) -> Result<()> {
        let name = blob_name(self.kernel.spine().agent_id());
        self.kernel
            .spine_mut()
            .store_mut()
            .delete_private_blob(&name)?;
        remove(&home.join(SAVED_FILE))?;
        set_locked(home, false)
    }
}

/// 一次拉取或一次加入里，对着 SayIt 说话要用的几样。
#[derive(Clone, Copy)]
pub(crate) struct Line<'a> {
    pub core: &'a SharedDaemonCore,
    pub context: &'a SayItContext,
    pub rt: &'a tokio::runtime::Runtime,
    pub client: &'a SayItClient,
}

impl Line<'_> {
    fn ask<T>(&self, request: impl Future<Output = Result<T>>) -> Result<T> {
        self.core.product_request(self.context, self.rt, request)
    }
}

impl Remote for Line<'_> {
    type Error = GleanItError;

    fn get(&mut self, _device: Option<&str>, after: u64) -> Result<Served> {
        let served = self.ask(self.client.key_directory(after))?;
        Ok(Served {
            etag: Some(format!(
                "\"{}.{}\"",
                served.directory["gen"], served.directory["seq"]
            )),
            directory: served.directory,
            never_used: false,
            past: read_past(&served.past),
        })
    }

    /// 目录只在用户自己的设备上改。
    fn put(
        &mut self,
        _directory: &Value,
        _condition: &Condition,
        _device: Option<&str>,
        _past: Option<&[Past]>,
    ) -> Result<bool> {
        Err(denied("本机只读 SayIt 的钥匙目录"))
    }
}

struct SavedFile(PathBuf);

impl Store for SavedFile {
    type Error = GleanItError;

    fn write(&mut self, saved: Option<&[u8]>) -> Result<()> {
        match saved {
            Some(bytes) => write_private_file_atomic(&self.0, bytes),
            None => remove(&self.0),
        }
    }
}

type Door<'a> = Session<Line<'a>, SavedFile>;

fn enter<'a>(line: Line<'a>) -> Result<Door<'a>> {
    let home = &line.core.config.gleanit_home;
    let sub = line.ask(line.client.key_directory(0))?.sub;
    // 目录要是这位用户自己的：编号的摘要与登录时确认过的一致。
    if !line.context.owned_by(&Sha256::digest(sub.as_bytes())) {
        return Err(denied("SayIt 给的钥匙目录不是你的账号，没有打开"));
    }
    let key = {
        let mut state = line.core.state.lock().map_err(|_| unreadable())?;
        line.core.product_fence(&mut state, line.context)?;
        state.sayit_device(&sub)?
    };
    let file = home.join(SAVED_FILE);
    let saved = match fs::read(&file) {
        Ok(raw) => Some(raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err(unreadable()),
    };
    Session::start(
        key,
        &sub,
        std::env::consts::OS,
        saved.as_deref(),
        line,
        SavedFile(file),
    )
    .map_err(|_| unreadable())
}

/// 取一次最新的目录。打不开、对不上都算锁着；网络的错照原样交回去。
fn refresh(door: &mut Door<'_>) -> Result<bool> {
    match door.load() {
        Ok(state) => Ok(state == State::Open),
        Err(Fault::Vault(_)) => Ok(false),
        Err(Fault::Outside(error)) => Err(error),
    }
}

/// 一次拉取里打开加密快照的那一头。没有遇到加密的就什么都不问。
pub(crate) struct Reading<'a> {
    line: Line<'a>,
    door: Option<Door<'a>>,
}

impl<'a> Reading<'a> {
    pub(crate) fn new(line: Line<'a>) -> Self {
        Self { line, door: None }
    }

    /// 加密的快照换回原来的样子；没加密的原样交回。有一处打不开就整份不要。
    pub(crate) fn open(&mut self, sha: &str, mut raw: Value) -> Result<Value> {
        match raw["meta"].get("sealed") {
            None | Some(Value::Null) => return Ok(raw),
            Some(kind) if kind == SEALED => {}
            Some(_) => {
                return Err(denied(
                    "SayIt 换了新的加密方式，要先把 GleanIt 升级到最新版",
                ));
            }
        }
        let words = self.line.ask(self.line.client.snapshot_words(sha))?;
        let read = self.read(&words)?;
        put_words(&mut raw, &read)?;
        without_vectors(&mut raw);
        Ok(raw)
    }

    fn read(&mut self, words: &Map<String, Value>) -> Result<HashMap<String, Vec<String>>> {
        let home = &self.line.core.config.gleanit_home;
        // 正在核对：目录的副本由那边在写。
        if self.line.core.opening(PURPOSE) {
            return Err(still_locked());
        }
        let door = match &mut self.door {
            Some(door) => door,
            none => none.insert(enter(self.line)?),
        };
        if let Some(read) = open_words(door, words) {
            return Ok(read);
        }
        // 换过钥匙之后封的，取了新的目录再开一次。
        if refresh(door)? {
            return open_words(door, words).ok_or_else(|| GleanItError::IntegrityViolation {
                detail: String::from("SayIt 有一条加密的内容打不开，先不收"),
            });
        }
        set_locked(home, true)?;
        Err(still_locked())
    }
}

/// 字里的代号按这张表换回来。只认用户自己的设备写的表；打不开就是 `None`。
fn open_map(vault: &Vault, envelope: &Value) -> Option<Redactor> {
    let content = vault.read(MAP, envelope).ok().filter(|map| map.author)?;
    let table: Table = serde_json::from_value(content.d).ok()?;
    (table.v == TABLE_VERSION).then(|| Redactor::resume([], table))
}

/// 每个信封打开成几段字；有一个打不开就是 `None`。
///
/// 文字离开用户的设备之前，认得出本人的部分换成了代号：在这里换回原文，连凭据一起，只存在本机。
/// 对照表打不开时代号原样留着，这一条照收。
fn open_words(door: &Door<'_>, words: &Map<String, Value>) -> Option<HashMap<String, Vec<String>>> {
    let vault = door.vault().ok()?;
    let mut maps: HashMap<String, Option<Redactor>> = HashMap::new();
    words
        .iter()
        .map(|(id, envelope)| {
            let content = vault.read(&format!("sayit/words/{id}"), envelope).ok()?;
            let mut texts: Vec<String> = serde_json::from_value(content.d).ok()?;
            if !content.r.is_null() {
                let map = maps
                    .entry(content.r.to_string())
                    .or_insert_with(|| open_map(&vault, &content.r));
                if let Some(map) = map {
                    for text in &mut texts {
                        *text = map.restore_with_secrets(text);
                    }
                }
            }
            Some((id.clone(), texts))
        })
        .collect()
}

/// 文字开头的标记 `vlt1:<uuid>#<n>;`：信封编号、第几段、标记之后剩下的。
fn mark(text: &str) -> Option<(&str, usize, &str)> {
    let rest = text.strip_prefix(MARK)?;
    let id = rest.get(..UUID_LEN)?;
    uuid::Uuid::parse_str(id).ok()?;
    let (n, rest) = rest.get(UUID_LEN..)?.strip_prefix('#')?.split_once(';')?;
    Some((id, n.parse().ok()?, rest))
}

/// 标记换回字。
fn put_words(value: &mut Value, words: &HashMap<String, Vec<String>>) -> Result<()> {
    match value {
        Value::String(text) if text.contains(MARK) => {
            let mut out = String::new();
            let mut rest = text.as_str();
            while let Some(at) = rest.find(MARK) {
                out.push_str(&rest[..at]);
                rest = &rest[at..];
                if let Some((id, n, after)) = mark(rest) {
                    let said = words
                        .get(id)
                        .and_then(|texts| texts.get(n))
                        .ok_or_else(|| GleanItError::IntegrityViolation {
                            detail: String::from("SayIt 加密的内容少了一段，先不收"),
                        })?;
                    out.push_str(said);
                    rest = after;
                } else {
                    // 用户自己写的字里碰巧有这几个字符。
                    out.push_str(MARK);
                    rest = &rest[MARK.len()..];
                }
            }
            out.push_str(rest);
            *text = out;
        }
        Value::Array(list) => list.iter_mut().try_for_each(|v| put_words(v, words))?,
        Value::Object(map) => map.values_mut().try_for_each(|v| put_words(v, words))?,
        _ => {}
    }
    Ok(())
}

/// 加密的快照不带向量，每处写着占位的 `[1]`：全部拿掉，并进来的时候由本机按字重算。
fn without_vectors(raw: &mut Value) {
    for node in raw["nodes"].as_array_mut().into_iter().flatten() {
        for key in ["embedding", "centroid", "ls", "ss"] {
            node.as_object_mut().map(|node| node.remove(key));
        }
    }
    raw["meta"]["emb_model_id"] = SEALED.into();
    raw["meta"]["emb_dim"] = 8.into();
}

/// 请用户放行这台设备，直到打得开。`Ok(false)`：用户在这边不等了。
pub(crate) fn join(weak: &Weak<SharedDaemonCore>, id: uuid::Uuid) -> Result<bool> {
    let Some(core) = weak.upgrade() else {
        return Ok(false);
    };
    let context = {
        let mut state = core.state.lock().map_err(|_| unreadable())?;
        core.sayit_context(&mut state)?
            .ok_or_else(|| denied("还没有接上 SayIt"))?
    };
    let client = core.sayit_client(context.token.expose())?;
    let rt = crate::sayit_pull::runtime()?;
    let line = Line {
        core: &core,
        context: &context,
        rt: &rt,
        client: &client,
    };
    let home = &core.config.gleanit_home;
    let mut door = enter(line)?;
    match door.load() {
        Ok(State::Open) => return set_locked(home, false).map(|()| true),
        Ok(_) => {}
        Err(Fault::Outside(error)) => return Err(error),
        // 用户清空重来过，旧目录接不上新的：旧钥匙放下，换一把新的重新核对。
        Err(Fault::Vault(_)) => {
            {
                let mut state = core.state.lock().map_err(|_| unreadable())?;
                core.product_fence(&mut state, &context)?;
                state.forget_sayit_device(home)?;
            }
            set_locked(home, true)?;
            door = enter(line)?;
        }
    }
    let mut request = door.request_join().map_err(|fault| match fault {
        Fault::Outside(error) => error,
        Fault::Vault(VaultError::TooManyJoins) => denied("十分钟里已经试过三次，过一会儿再来"),
        Fault::Vault(_) => unreadable(),
    })?;
    let ours = line.ask(client.key_join(&request.commit(), DEVICE_NAME))?;
    let deny = || {
        let _ = line.ask(client.key_deny(&ours));
    };
    let waiting = Waiting {
        line,
        id,
        ours: &ours,
        until: Instant::now() + PATIENCE,
    };
    let Some(met) = waiting.past(&["requested"])? else {
        deny();
        return Ok(false);
    };
    let (Some(b), Some(t)) = (met.b, met.t) else {
        return Err(gone());
    };
    let shown = request.reveal(&b, &t).map_err(|_| gone())?;
    line.ask(client.key_reveal(&ours, &shown.public, &shown.a))?;
    core.show_code(PURPOSE, id, shown.code)?;
    let same = loop {
        match core.answered(PURPOSE, id) {
            None => {
                deny();
                return Ok(false);
            }
            Some(Some(same)) => break same,
            Some(None) if Instant::now() > waiting.until => {
                deny();
                return Err(gone());
            }
            Some(None) => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    if !same {
        deny();
        return Err(denied("数不一样，没有打开。重新核对会换一组数。"));
    }
    if let Err(Fault::Outside(error)) = door.confirm_join(request) {
        return Err(error);
    }
    if waiting.past(&["nonced", "revealed"])?.is_none() {
        return Ok(false);
    }
    if !refresh(&mut door)? {
        return Err(gone());
    }
    set_locked(home, false)?;
    Ok(true)
}

fn gone() -> GleanItError {
    denied("SayIt 那边没有放行，这一次作废。要打开再核对一次。")
}

/// 显示在用户的设备上，认得出是哪一台就够。
const DEVICE_NAME: &str = if cfg!(windows) {
    "GleanIt（Windows）"
} else if cfg!(target_os = "macos") {
    "GleanIt（Mac）"
} else {
    "GleanIt（Linux）"
};

struct Waiting<'a> {
    line: Line<'a>,
    id: uuid::Uuid,
    ours: &'a str,
    until: Instant,
}

impl Waiting<'_> {
    /// 等到离开这几步。用户在这边不等了就是 `None`；过期、被拒绝答错。
    fn past(&self, steps: &[&str]) -> Result<Option<KeyJoin>> {
        let mut missed = 0;
        while self.line.core.current(PURPOSE, self.id) {
            match self.line.ask(self.line.client.key_joins()) {
                Ok(joins) => {
                    missed = 0;
                    let now = joins
                        .into_iter()
                        .find(|join| join.id == self.ours && join.state != "denied")
                        .ok_or_else(gone)?;
                    if !steps.contains(&now.state.as_str()) {
                        return Ok(Some(now));
                    }
                }
                Err(GleanItError::StorageError { .. }) if missed < MISSES => missed += 1,
                Err(error) => return Err(error),
            }
            if Instant::now() > self.until {
                return Err(gone());
            }
            std::thread::sleep(PAUSE);
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const ID: &str = "0f0e0d0c-0b0a-4908-8706-050403020100";

    #[test]
    fn marks_turn_back_into_words_and_a_missing_one_refuses_the_whole() {
        let words = HashMap::from([(
            String::from(ID),
            vec![String::from("周末"), String::from("出摊")],
        )]);
        let mut value = serde_json::json!({
            "nodes": [{ "text": format!("{MARK}{ID}#0;去{MARK}{ID}#1;。") }],
            "said": "我写了 vlt1: 这几个字",
        });
        put_words(&mut value, &words).unwrap();
        assert_eq!(value["nodes"][0]["text"], "周末去出摊。");
        assert_eq!(value["said"], "我写了 vlt1: 这几个字");

        let mut short = Value::from(format!("{MARK}{ID}#2;"));
        assert!(put_words(&mut short, &words).is_err());
    }
}
