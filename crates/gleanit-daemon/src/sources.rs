//! 用户自己接上的外部资料：本机的 Markdown 目录、订阅或站点地图、Notion 页面。
//!
//! 只读。定期读一遍，在本机建索引，主动查往事时一并查，标明来源，只当参考。内容不写进海，
//! 也不同步到别的设备；移除时索引与令牌一并删掉。

mod index;
mod markup;
mod read;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use gleanit_fabric::public_web::{PublicWeb, check_url, host_of};
use gleanit_spine::{AtomicPrivateBlobStore as _, MaterializedStore as _};
use gleanit_types::{GleanItError, Result};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::daemon::{DaemonMutableState, SharedDaemonCore, now_unix_ms, write_private_file_atomic};
use crate::local_ipc::IpcResponse;
use crate::product_tokens::ProductTokenVault;
use crate::sea_governance::from_error;
use index::Passage;
use read::{Gathered, Reader};

const LIST: &str = "sources/list.json";
const MAX_SOURCES: usize = 20;
/// 查一次往事最多带上几段外部资料。
const MAX_FOUND: usize = 5;
const MINUTE_MS: u64 = 60 * 1_000;
/// 接上或要求重读时，最多等这么久就先答复；没读完的在后台接着读。
const ANSWER_WITHIN: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Folder,
    Feed,
    Notion,
}

impl SourceKind {
    /// 隔多久重读一次。
    const fn every_ms(self) -> u64 {
        match self {
            Self::Folder => 15 * MINUTE_MS,
            Self::Feed | Self::Notion => 6 * 60 * MINUTE_MS,
        }
    }
}

/// 读这处资料用的令牌。调试输出里看不到它。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SourceToken(String);

impl SourceToken {
    #[must_use]
    pub const fn new(token: String) -> Self {
        Self(token)
    }
}

impl std::fmt::Debug for SourceToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SourceToken")
    }
}

/// 给界面与命令行看的一处资料。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceView {
    pub id: String,
    pub kind: SourceKind,
    pub name: String,
    pub location: String,
    /// 读到了几篇。
    pub items: usize,
    pub last_read_ms: Option<u64>,
    /// 上次没读成、或没读全的原因。
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcesView {
    pub sources: Vec<SourceView>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Source {
    #[serde(flatten)]
    view: SourceView,
    tried_ms: u64,
    mark: Option<String>,
}

/// 清单与索引文件同一时间只由一处读写。
static FILES: Mutex<()> = Mutex::new(());
/// 同一时间只重建一份索引。重建很慢，不能占着 `FILES`，否则查往事要跟着等。
static BUILDING: Mutex<()> = Mutex::new(());

fn files() -> MutexGuard<'static, ()> {
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 抹掉认得出的密码与密钥，别的原样留着。
fn without_secrets(text: &str) -> String {
    let mut redactor = gleanit_redact::Redactor::default();
    let hidden = redactor.redact(&without_listed_secrets(text));
    redactor.restore(&hidden)
}

const SECRET_WORDS: &[&str] = &[
    "密码", "口令", "密钥", "令牌", "password", "passwd", "secret", "token", "api key", "apikey",
];
const GONE: &str = "（密码已抹掉）";

/// 笔记里常把密码写成表格、列表或另起一行，单看那一行认不出来。
/// 说到密码的那一行、它下面紧挨着的几行、以及它做标题的那一节，里面像密码的一串都抹掉。
fn without_listed_secrets(text: &str) -> String {
    // 标题那一节管到下一个标题，别的管到空行；紧跟在后面的一个空行不算完。
    let (mut in_section, mut near, mut fresh) = (false, false, false);
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let lower = line.to_lowercase();
        let names_one = SECRET_WORDS.iter().any(|word| lower.contains(word));
        if line.trim_start().starts_with('#') {
            in_section = names_one;
            near = false;
        } else if line.trim().is_empty() {
            near &= fresh;
            fresh = false;
        }
        if names_one {
            (near, fresh) = (true, true);
        } else if !line.trim().is_empty() {
            fresh = false;
        }
        if in_section || near {
            hide_secret_like(line, &mut out);
        } else {
            out.push_str(line);
        }
    }
    out
}

/// 一串连着的 ASCII 字符里，又有字母又有数字且满 6 位的，或满 6 位的纯数字，当作密码。网址、日期、版本号留着。
fn hide_secret_like(line: &str, out: &mut String) {
    let ends = |c: char| !c.is_ascii() || c.is_ascii_whitespace() || "|`\"',;()[]<>".contains(c);
    for piece in line.split_inclusive(ends) {
        let word = piece.trim_end_matches(ends);
        let has = |wanted: fn(&char) -> bool| word.chars().any(|c| wanted(&c));
        let dated = has(char::is_ascii_punctuation) && !has(char::is_ascii_alphabetic);
        let secret =
            word.len() >= 6 && has(char::is_ascii_digit) && !dated && !word.contains("://");
        if secret {
            out.push_str(GONE);
            out.push_str(&piece[word.len()..]);
        } else {
            out.push_str(piece);
        }
    }
}

fn failed(detail: impl Into<String>) -> GleanItError {
    GleanItError::StorageError {
        detail: detail.into(),
    }
}

fn load(home: &Path) -> Result<Vec<Source>> {
    match fs::read(home.join(LIST)) {
        Ok(raw) => serde_json::from_slice(&raw).map_err(|_| failed("外部资料的清单读不懂")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(failed(format!("读不到外部资料的清单: {e}"))),
    }
}

fn save(home: &Path, sources: &[Source]) -> Result<()> {
    let raw = serde_json::to_vec_pretty(sources).map_err(|e| failed(e.to_string()))?;
    write_private_file_atomic(&home.join(LIST), &raw)
}

fn index_path(home: &Path, id: &str) -> PathBuf {
    home.join(format!("sources/{id}.db"))
}

fn view(home: &Path) -> Result<SourcesView> {
    let _held = files();
    Ok(SourcesView {
        sources: load(home)?.into_iter().map(|one| one.view).collect(),
    })
}

/// 核对地址，写成规整的样子；同时给出还没读到之前用的名字。
fn settle_location(kind: SourceKind, location: &str) -> Result<(String, String)> {
    let location = location.trim();
    match kind {
        SourceKind::Folder => {
            let path = location
                .strip_prefix("~/")
                .and_then(|rest| Some(std::env::home_dir()?.join(rest)))
                .unwrap_or_else(|| PathBuf::from(location));
            let path = fs::canonicalize(&path)
                .ok()
                .filter(|full| path.is_absolute() && full.is_dir())
                .ok_or_else(|| failed("找不到这个目录，要写完整的路径"))?;
            let name = path.file_name().unwrap_or(path.as_os_str());
            Ok((path.to_string_lossy().into(), name.to_string_lossy().into()))
        }
        SourceKind::Feed => {
            let url = check_url(location)?;
            let name = host_of(&url).unwrap_or_default();
            Ok((url, name))
        }
        SourceKind::Notion => {
            let id = read::notion_page_id(location)
                .ok_or_else(|| failed("这不是一个 Notion 页面地址"))?;
            Ok((
                format!("https://www.notion.so/{id}"),
                String::from("Notion"),
            ))
        }
    }
}

/// 登记一处；同一处再接一次就是原来那一处。返回它的编号。
fn register(home: &Path, kind: SourceKind, location: &str) -> Result<String> {
    let (location, name) = settle_location(kind, location)?;
    let _held = files();
    let mut sources = load(home)?;
    if let Some(known) = sources
        .iter()
        .find(|one| one.view.kind == kind && one.view.location == location)
    {
        return Ok(known.view.id.clone());
    }
    if sources.len() >= MAX_SOURCES {
        return Err(failed(format!("最多接 {MAX_SOURCES} 处，先移除用不上的")));
    }
    let id = format!("src-{}", uuid::Uuid::new_v4().simple());
    sources.push(Source {
        view: SourceView {
            id: id.clone(),
            kind,
            name,
            location,
            items: 0,
            last_read_ms: None,
            problem: None,
        },
        tried_ms: 0,
        mark: None,
    });
    save(home, &sources)?;
    Ok(id)
}

/// 把读到的写进索引。读的途中被移除了，就什么都不写。
fn keep(
    home: &Path,
    id: &str,
    got: Result<Option<Gathered>>,
    now_ms: u64,
    stop: &AtomicBool,
) -> Result<()> {
    let path = index_path(home, id);
    let _building = BUILDING.lock().unwrap_or_else(PoisonError::into_inner);
    let got = got.and_then(|got| {
        if let Some(got) = &got {
            index::build(&path, &got.passages, stop)?;
        }
        Ok(got)
    });
    let kept = if stop.load(Ordering::Relaxed) {
        Ok(())
    } else {
        settle(home, id, got, now_ms)
    };
    // 换上去之后这里已经没有文件；没换上的不留。
    let _ = fs::remove_file(index::fresh_path(&path));
    kept
}

fn settle(home: &Path, id: &str, got: Result<Option<Gathered>>, now_ms: u64) -> Result<()> {
    let _held = files();
    let mut sources = load(home)?;
    let Some(source) = sources.iter_mut().find(|one| one.view.id == id) else {
        return Ok(());
    };
    source.tried_ms = now_ms;
    let kept = got.and_then(|got| {
        if let Some(got) = got {
            index::swap_in(&index_path(home, id))?;
            source.view.items = got.items;
            source.view.name = got.name.unwrap_or_else(|| source.view.name.clone());
            source.view.problem = got.note;
            source.mark = got.mark;
        }
        source.view.last_read_ms = Some(now_ms);
        Ok(())
    });
    // 这次没读成时，上次读到的还在，仍然查得到。
    if let Err(error) = kept {
        source.view.problem = Some(error.detail().unwrap_or("没有读成").into());
        source.mark = None;
    }
    save(home, &sources)
}

/// 在全部外部资料里查。写成一行一段，标明来源；什么都没查到时为空。
pub(crate) fn recall_lines(home: &Path, phrasings: &[&str], limit: usize) -> Vec<String> {
    let _held = files();
    let mut sources = load(home).unwrap_or_else(|error| {
        eprintln!("gleanitd sources: {error}");
        Vec::new()
    });
    let mut broken = false;
    let mut found: Vec<(f64, String, Passage)> = Vec::new();
    for source in &mut sources {
        let path = index_path(home, &source.view.id);
        if !path.exists() {
            continue;
        }
        match index::search(&path, phrasings, MAX_FOUND) {
            Ok(hits) => found.extend(
                hits.into_iter()
                    .map(|(score, passage)| (score, source.view.name.clone(), passage)),
            ),
            Err(error) => {
                eprintln!("gleanitd sources: {error}");
                // 索引坏了：下一轮从头重读。
                source.mark = None;
                source.tried_ms = 0;
                source.view.problem = Some(String::from("索引坏了，正在重建"));
                broken = true;
            }
        }
    }
    if broken && let Err(error) = save(home, &sources) {
        eprintln!("gleanitd sources: {error}");
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.truncate(limit.min(MAX_FOUND));
    // 标题与正文合起来再抹一次：标题写着「密码」、正文只有密码的，分开就认不出。
    let one_line = |text: &str| {
        let kept = without_secrets(text);
        kept.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    found
        .into_iter()
        .map(|(_, name, Passage { title, place, text })| {
            format!(
                "[外部资料 {} · {}] {}",
                one_line(&name),
                one_line(&place),
                one_line(&format!("{title}：{text}"))
            )
        })
        .collect()
}

/// 正在读的都从这里得知后台程序要停了。
#[derive(Debug, Default)]
pub(crate) struct Stop(AtomicBool);

impl Stop {
    pub(crate) fn now(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl DaemonMutableState {
    fn source_token_name(&self, id: &str) -> String {
        format!(
            "knowledge-source/v1/{}/{id}",
            self.kernel.spine().agent_id()
        )
    }

    fn save_source_token(&mut self, id: &str, token: &SourceToken) -> Result<()> {
        let agent = self.kernel.spine().agent_id();
        let device = self.kernel.spine().local_device().clone();
        let name = self.source_token_name(id);
        let raw = Zeroizing::new(serde_json::to_vec(token).map_err(|e| failed(e.to_string()))?);
        let store = self.kernel.spine_mut().store_mut();
        let sealed = ProductTokenVault::new(store, agent, &device).seal_json(&name, &raw)?;
        store.put_private_blobs_atomically(&[(&name, &sealed)])
    }

    fn source_token(&mut self, id: &str) -> Result<Zeroizing<String>> {
        let agent = self.kernel.spine().agent_id();
        let device = self.kernel.spine().local_device().clone();
        let name = self.source_token_name(id);
        let store = self.kernel.spine_mut().store_mut();
        let missing = || failed("本机没有存着它的令牌，再添加一次");
        let sealed = store.get_private_blob(&name)?.ok_or_else(missing)?;
        let raw = ProductTokenVault::new(store, agent, &device).open_json(&name, &sealed)?;
        serde_json::from_slice(&raw)
            .map(Zeroizing::new)
            .map_err(|_| missing())
    }

    fn drop_source_token(&mut self, id: &str) -> Result<()> {
        let name = self.source_token_name(id);
        self.kernel
            .spine_mut()
            .store_mut()
            .delete_private_blob(&name)
    }
}

impl SharedDaemonCore {
    fn on_state<T>(&self, act: impl FnOnce(&mut DaemonMutableState) -> Result<T>) -> Result<T> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| failed("后台程序状态锁异常"))?;
        act(&mut guard)
    }

    fn public_web(&self) -> Result<PublicWeb> {
        #[cfg(feature = "product-test-support")]
        if let Some(addr) = self.config.product_test_origin {
            return PublicWeb::for_loopback(addr);
        }
        PublicWeb::new()
    }

    /// 读一处，写进索引。没读成的原因记在清单里，由界面与命令行说给用户听。
    fn read_source(&self, id: &str) -> Result<()> {
        let home = &self.config.gleanit_home;
        let source = {
            let _held = files();
            load(home)?.into_iter().find(|one| one.view.id == id)
        };
        let Some(Source { view, mark, .. }) = source else {
            return Ok(());
        };
        let online = |token: Option<Zeroizing<String>>| {
            let reader = Reader::new(self.public_web()?, &self.sources_stop.0);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| failed(format!("网络任务没有启动: {e}")))?;
            runtime.block_on(async {
                match &token {
                    Some(token) => reader.notion(&view.location, token).await,
                    None => reader.feed(&view.location).await,
                }
            })
        };
        let got = match view.kind {
            SourceKind::Folder => read::folder(
                Path::new(&view.location),
                mark.as_deref(),
                &self.sources_stop.0,
            ),
            SourceKind::Feed => online(None).map(Some),
            SourceKind::Notion => self
                .on_state(|state| state.source_token(id))
                .and_then(|token| online(Some(token)).map(Some)),
        };
        if self.sources_stop.0.load(Ordering::Relaxed) {
            return Ok(());
        }
        keep(home, id, got, now_unix_ms(), &self.sources_stop.0)
    }

    /// 到时候了的各读一遍。
    pub(crate) fn read_due_sources(&self) -> Result<()> {
        let now_ms = now_unix_ms();
        let due: Vec<String> = {
            let _held = files();
            load(&self.config.gleanit_home)?
                .into_iter()
                .filter(|one| now_ms.saturating_sub(one.tried_ms) >= one.view.kind.every_ms())
                .map(|one| one.view.id)
                .collect()
        };
        due.iter().try_for_each(|id| self.read_source(id))
    }

    /// 马上读一遍；读得久的先答复，在后台接着读完。
    fn read_source_now(self: &Arc<Self>, id: &str) -> Result<()> {
        let (done, waiting) = mpsc::channel();
        let (core, id) = (Arc::clone(self), String::from(id));
        std::thread::Builder::new()
            .name(String::from("gleanit-source-read"))
            .spawn(move || {
                let read = core.read_source(&id);
                drop(core);
                if let Err(mpsc::SendError(Err(error))) = done.send(read) {
                    eprintln!("gleanitd sources: {error}");
                }
            })
            .map_err(|e| failed(format!("没能开始读: {e}")))?;
        waiting.recv_timeout(ANSWER_WITHIN).unwrap_or(Ok(()))
    }

    fn sources_reply(&self, done: Result<()>) -> IpcResponse {
        match done.and_then(|()| view(&self.config.gleanit_home)) {
            Ok(view) => IpcResponse::SeaSources(view),
            Err(error) => from_error(&error),
        }
    }

    pub(crate) fn sea_sources(&self) -> IpcResponse {
        self.sources_reply(Ok(()))
    }

    pub(crate) fn sea_source_add(
        self: &Arc<Self>,
        kind: SourceKind,
        location: &str,
        token: Option<&SourceToken>,
    ) -> IpcResponse {
        let token = token.filter(|token| !token.0.trim().is_empty());
        let added = match (kind, token) {
            (SourceKind::Notion, None) => Err(failed("接 Notion 要给出内部集成的令牌")),
            (SourceKind::Folder | SourceKind::Feed, Some(_)) => {
                Err(failed("只有 Notion 用得上令牌"))
            }
            _ => register(&self.config.gleanit_home, kind, location),
        };
        self.sources_reply(added.and_then(|id| {
            if let Some(token) = token {
                let token = SourceToken(String::from(token.0.trim()));
                self.on_state(|state| state.save_source_token(&id, &token))?;
            }
            self.read_source_now(&id)
        }))
    }

    pub(crate) fn sea_source_read(self: &Arc<Self>, id: &str) -> IpcResponse {
        let known = view(&self.config.gleanit_home).and_then(|view| {
            (view.sources.iter().any(|one| one.id == id))
                .then_some(())
                .ok_or_else(|| failed("没有这一处外部资料"))
        });
        self.sources_reply(known.and_then(|()| self.read_source_now(id)))
    }

    /// 移除：令牌、索引、清单里的那一行，一样都不留。
    pub(crate) fn sea_source_remove(&self, id: &str) -> IpcResponse {
        let home = &self.config.gleanit_home;
        let remove = || {
            let _held = files();
            let mut sources = load(home)?;
            let at = sources
                .iter()
                .position(|one| one.view.id == id)
                .ok_or_else(|| failed("没有这一处外部资料"))?;
            if sources.remove(at).view.kind == SourceKind::Notion {
                self.on_state(|state| state.drop_source_token(id))?;
            }
            let path = index_path(home, id);
            // 正在重建时可能删不掉，重建的那一头发现这处没了会自己删。
            let _ = fs::remove_file(index::fresh_path(&path));
            match fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(failed(format!("索引删不掉: {e}")));
                }
                _ => {}
            }
            save(home, &sources)
        };
        self.sources_reply(remove())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn passwords_in_tables_lists_and_the_next_line_are_gone() {
        for text in [
            "| 账号 | 密码 |\n| --- | --- |\n| root | Zx9abcdefQ1 |",
            "密码\nZx9abcdefQ1",
            "密码：\n\nZx9abcdefQ1",
            "## 密码\n\n- 路由器 admin Zx9abcdefQ1\n\n- 门锁 Zx9abcdefQ1",
            "密码：github Zx9abcdefQ1",
            "Password for the router: admin / Zx9abcdefQ1",
        ] {
            let kept = super::without_secrets(text);
            assert!(!kept.contains("Zx9abc"), "{kept}");
        }
        let plain = "2026-12-27 起换新的密码策略，见 https://example.org/policy2\n\n## 菜谱\n\n面粉 500g123";
        assert_eq!(super::without_secrets(plain), plain);
    }
}
