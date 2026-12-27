//! 三种外部资料各怎么读：本机目录、订阅或站点地图、Notion。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gleanit_fabric::public_web::{Page, PublicWeb, host_of};
use gleanit_types::{GleanItError, Result};
use serde_json::Value;

use super::index::Passage;
use super::markup::{self, Article};

/// 单个文件、单个网页最多这么大。
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;
/// 订阅与站点地图自己可以大一些。
const MAX_FEED_BYTES: usize = 8 * 1024 * 1024;
/// 每处资料最多留这么多段、这么多字节。
const MAX_PASSAGES: usize = 5_000;
const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;
/// 站点地图最多读几页、往下几份地图。
const MAX_SITE_PAGES: usize = 100;
const MAX_NESTED_MAPS: usize = 10;
/// 读一次 Notion 最多请求几次。
const MAX_NOTION_REQUESTS: usize = 300;
/// 读一次网络上的资料最多花多久。
const TIME_BUDGET: Duration = Duration::from_secs(90);
/// 一段大约这么多字：太长的切开，查到时给得出对得上的那一段。
const PASSAGE_CHARS: usize = 500;

const PARTLY: &str = "内容太多或时间不够，只读了前面一部分";

fn failed(detail: impl Into<String>) -> GleanItError {
    GleanItError::StorageError {
        detail: detail.into(),
    }
}

/// 读到的全部内容。
#[derive(Debug, Default)]
pub(super) struct Gathered {
    /// 来源自己的名字。
    pub name: Option<String>,
    pub passages: Vec<Passage>,
    /// 读了几篇。
    pub items: usize,
    /// 没读全时说明缺了什么。
    pub note: Option<String>,
    /// 用来认出「和上次一样」的标记。
    pub mark: Option<String>,
    bytes: usize,
}

impl Gathered {
    fn full(&self) -> bool {
        self.passages.len() >= MAX_PASSAGES || self.bytes >= MAX_TOTAL_BYTES
    }

    /// 收下一篇，切成段。装不下了就停在这里，并记下没读全。
    fn add(&mut self, title: &str, place: &str, text: &str) {
        if text.trim().is_empty() && title.trim().is_empty() {
            return;
        }
        // 先抹掉密码与密钥再切段：切开之后，后半截就认不出来了。
        let title = super::without_secrets(title);
        for text in passages_of(&super::without_secrets(text)) {
            if self.full() {
                self.note = Some(String::from(PARTLY));
                return;
            }
            self.bytes += text.len();
            self.passages.push(Passage {
                title: title.trim().into(),
                place: place.into(),
                text,
            });
        }
        self.items += 1;
    }
}

/// 按行攒到大约一段的长度；一行就太长的从中间切开。
fn passages_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut length = 0;
    for ch in text.trim().chars() {
        if (ch == '\n' && length >= PASSAGE_CHARS / 2) || length >= PASSAGE_CHARS {
            out.push(std::mem::take(&mut current).trim().into());
            length = 0;
        }
        current.push(ch);
        length += 1;
    }
    out.push(current.trim().into());
    out.retain(|passage| !passage.is_empty());
    if out.is_empty() {
        // 只有标题的也查得到。
        out.push(String::new());
    }
    out
}

/// 目录下的 Markdown 文件，隐藏的与符号链接都不看：链接可能指到目录外面去。
/// 打不开的子目录跳过，记在 `closed` 里。
fn markdown_files(
    dir: &Path,
    stop: &AtomicBool,
    out: &mut Vec<PathBuf>,
    closed: &mut usize,
) -> std::io::Result<()> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(dir)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            *closed += 1;
            continue;
        };
        if kind.is_dir() {
            if markdown_files(&path, stop, out, closed).is_err() {
                *closed += 1;
            }
        } else if kind.is_file()
            && path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
            })
        {
            out.push(path);
        }
    }
    Ok(())
}

/// 读一个目录。和上次一模一样时返回 `None`。后台程序要停时提前返回，读到的不算数。
pub(super) fn folder(
    root: &Path,
    last_mark: Option<&str>,
    stop: &AtomicBool,
) -> Result<Option<Gathered>> {
    let (mut listed, mut closed) = (Vec::new(), 0);
    markdown_files(root, stop, &mut listed, &mut closed)
        .map_err(|e| failed(format!("读不到这个目录: {e}")))?;
    let mut seen = blake3::Hasher::new();
    let mut files = Vec::new();
    for file in listed {
        let Ok(meta) = fs::metadata(&file) else {
            closed += 1;
            continue;
        };
        let changed = meta
            .modified()
            .ok()
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .unwrap_or_default();
        seen.update(
            format!(
                "{}\0{}\0{}\n",
                file.display(),
                meta.len(),
                changed.as_nanos()
            )
            .as_bytes(),
        );
        files.push((file, meta.len()));
    }
    seen.update(format!("{closed}").as_bytes());
    let mark = seen.finalize().to_hex().to_string();
    if last_mark == Some(mark.as_str()) {
        return Ok(None);
    }
    let mut got = Gathered {
        name: root.file_name().map(|name| name.to_string_lossy().into()),
        mark: Some(mark),
        ..Gathered::default()
    };
    let mut skipped = 0;
    for (file, size) in &files {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if got.full() {
            got.note = Some(String::from(PARTLY));
            break;
        }
        if *size > MAX_FILE_BYTES {
            skipped += 1;
            continue;
        }
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) => {
                skipped += 1;
                // 一时打不开的，下次不论目录变没变都再读一遍；不是文字的再读也一样。
                if error.kind() != std::io::ErrorKind::InvalidData {
                    got.mark = None;
                }
                continue;
            }
        };
        let title = file.file_stem().unwrap_or_default().to_string_lossy();
        let place = file.strip_prefix(root).unwrap_or(file).to_string_lossy();
        got.add(&title, &place, &text);
    }
    if got.note.is_none() {
        let missing: Vec<String> = [
            (closed, "个子目录或文件打不开"),
            (skipped, "个文件太大、打不开或不是 UTF-8 文字"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, why)| format!("有 {count} {why}，没有读"))
        .collect();
        got.note = (!missing.is_empty()).then(|| missing.join("；"));
    }
    Ok(Some(got))
}

fn text_of(page: &Page) -> Result<&str> {
    std::str::from_utf8(&page.body).map_err(|_| failed("对方给的不是 UTF-8 文字，读不懂"))
}

/// 读网络上的资料时一直带着的几样：客户端、停下的信号、时间上限。
pub(super) struct Reader<'a> {
    web: PublicWeb,
    stop: &'a AtomicBool,
    until: Instant,
}

impl<'a> Reader<'a> {
    pub(super) fn new(web: PublicWeb, stop: &'a AtomicBool) -> Self {
        Self {
            web,
            stop,
            until: Instant::now() + TIME_BUDGET,
        }
    }

    /// 后台程序要停、或时间用完时不再等下去。
    async fn while_wanted(&self, wanted: impl Future<Output = Result<Page>>) -> Result<Page> {
        let called_off = async {
            while !self.stop.load(Ordering::Relaxed) && Instant::now() < self.until {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::select! {
            page = wanted => page,
            () = called_off => Err(failed("时间不够，没有读完")),
        }
    }

    fn over(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || Instant::now() >= self.until
    }

    async fn get(&self, url: &str, max_bytes: usize) -> Result<Page> {
        let page = self.while_wanted(self.web.get(url, max_bytes)).await?;
        if page.status == 200 {
            Ok(page)
        } else {
            Err(failed(format!("对方回答 {}，没有读到", page.status)))
        }
    }

    /// 订阅地址直接取里面的文章；站点地图再去读它列出的、同一个网站的网页。
    pub(super) async fn feed(&self, url: &str) -> Result<Gathered> {
        let page = self.get(url, MAX_FEED_BYTES).await?;
        let xml = text_of(&page)?;
        if let Some((name, articles)) = markup::feed(xml) {
            let mut got = Gathered {
                name: Some(name).filter(|name| !name.is_empty()),
                ..Gathered::default()
            };
            for Article { title, link, text } in articles {
                let place = if link.is_empty() { &page.url } else { &link };
                got.add(&title, place, &text);
            }
            return Ok(got);
        }
        let Some((nested, listed)) = markup::site_map(xml) else {
            return Err(failed("这个地址不是 RSS、Atom 或站点地图"));
        };
        let host = host_of(&page.url);
        let mut got = Gathered {
            name: host.clone(),
            ..Gathered::default()
        };
        let mut missed = 0;
        let mut places = Vec::new();
        if nested {
            for map in listed
                .iter()
                .filter(|map| host_of(map) == host)
                .take(MAX_NESTED_MAPS)
            {
                let page = self.get(map, MAX_FEED_BYTES).await;
                match page.as_ref().map_err(Clone::clone).and_then(text_of) {
                    Ok(xml) => places.extend(
                        markup::site_map(xml)
                            .filter(|(nested, _)| !nested)
                            .map(|(_, places)| places)
                            .unwrap_or_default(),
                    ),
                    Err(_) => missed += 1,
                }
            }
        } else {
            places = listed;
        }
        places.retain(|place| host_of(place) == host);
        let listed = places.len();
        for place in places.iter().take(MAX_SITE_PAGES) {
            if got.full() || self.over() {
                got.note = Some(String::from(PARTLY));
                break;
            }
            let one = self
                .get(place, MAX_PAGE_BYTES)
                .await
                .and_then(|page| Ok(markup::web_page(text_of(&page)?, &page.url)));
            match one {
                Ok(one) => got.add(&one.title, &one.link, &one.text),
                Err(_) => missed += 1,
            }
        }
        if got.items == 0 {
            return Err(failed("站点地图里没有读得到的网页"));
        }
        if got.note.is_none() && listed > MAX_SITE_PAGES {
            got.note = Some(format!(
                "站点地图列了 {listed} 页，只读了前 {MAX_SITE_PAGES} 页"
            ));
        } else if got.note.is_none() && missed > 0 {
            got.note = Some(format!("有 {missed} 页没有读到"));
        }
        Ok(got)
    }

    /// 没有连接到这个集成、或已经不在了的，返回 `None`。一时的故障等一等再试。
    async fn notion_get(&self, path: &str, token: &str) -> Result<Option<Value>> {
        for patience in [1, 2, 4, 0] {
            let page = self
                .while_wanted(self.web.get_api(
                    &format!("https://api.notion.com/v1/{path}"),
                    token,
                    &[("notion-version", "2022-06-28")],
                    MAX_PAGE_BYTES,
                ))
                .await?;
            return match page.status {
                200 => serde_json::from_slice(&page.body)
                    .map(Some)
                    .map_err(|_| failed("Notion 的回答读不懂")),
                429 | 500..=599 if patience > 0 => {
                    tokio::time::sleep(Duration::from_secs(patience)).await;
                    continue;
                }
                401 => Err(failed("Notion 不认这个令牌，换一个再添加一次")),
                403 | 404 => Ok(None),
                status => Err(failed(format!("Notion 回答 {status}，没有读到"))),
            };
        }
        Err(failed("Notion 太忙，过一会儿再读"))
    }

    /// 从一页开始，连同它下面的子页面一起读。
    pub(super) async fn notion(&self, location: &str, token: &str) -> Result<Gathered> {
        let root = notion_page_id(location).ok_or_else(|| failed("这不是一个 Notion 页面地址"))?;
        let page = self
            .notion_get(&format!("pages/{root}"), token)
            .await?
            .ok_or_else(|| failed("读不到这一页：在 Notion 里打开它，把它连接到这个集成"))?;
        let title = page["properties"]
            .as_object()
            .and_then(|all| all.values().find(|one| one["type"] == "title"))
            .map(|one| words_of(&one["title"]))
            .unwrap_or_default();
        let mut got = Gathered {
            name: Some(title.clone()).filter(|title| !title.is_empty()),
            ..Gathered::default()
        };
        let mut left = MAX_NOTION_REQUESTS;
        let (mut databases, mut closed) = (0, 0);
        let mut pages = vec![(root, title)];
        while let Some((id, title)) = pages.pop() {
            let mut lines: Vec<String> = Vec::new();
            let mut blocks = vec![(id.clone(), None::<String>)];
            while let Some((block, cursor)) = blocks.pop() {
                if left == 0 || self.over() {
                    got.note = Some(String::from(PARTLY));
                    break;
                }
                left -= 1;
                let from = cursor.map_or_else(String::new, |at| format!("&start_cursor={at}"));
                let listed = match self
                    .notion_get(
                        &format!("blocks/{block}/children?page_size=100{from}"),
                        token,
                    )
                    .await
                {
                    Err(_) if self.over() => {
                        got.note = Some(String::from(PARTLY));
                        break;
                    }
                    listed => listed?,
                };
                let Some(listed) = listed else {
                    closed += 1;
                    continue;
                };
                if let Some(next) = listed["next_cursor"].as_str() {
                    blocks.push((block, Some(next.into())));
                }
                for child in listed["results"].as_array().into_iter().flatten() {
                    let kind = child["type"].as_str().unwrap_or_default();
                    let (inside, id) = (&child[kind], child["id"].as_str().unwrap_or_default());
                    match kind {
                        "child_page" => {
                            let title = inside["title"].as_str().unwrap_or_default();
                            pages.push((id.replace('-', ""), title.into()));
                        }
                        "child_database" => databases += 1,
                        _ => {
                            let mut line = words_of(&inside["rich_text"]);
                            for cell in inside["cells"].as_array().into_iter().flatten() {
                                line.push_str(&words_of(cell));
                                line.push(' ');
                            }
                            line.push_str(&words_of(&inside["caption"]));
                            lines.push(line);
                            if child["has_children"] == true {
                                blocks.push((id.into(), None));
                            }
                        }
                    }
                }
            }
            got.add(
                &title,
                &format!("https://www.notion.so/{id}"),
                &lines.join("\n"),
            );
            if got.note.is_some() {
                break;
            }
        }
        if got.note.is_none() {
            let mut missing = Vec::new();
            if databases > 0 {
                missing.push(format!("里面有 {databases} 个数据库，只读页面，没有读它们"));
            }
            if closed > 0 {
                missing.push(format!("有 {closed} 处内容 Notion 不给读"));
            }
            got.note = (!missing.is_empty()).then(|| missing.join("；"));
        }
        Ok(got)
    }
}

fn words_of(rich_text: &Value) -> String {
    rich_text
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|piece| piece["plain_text"].as_str())
        .collect()
}

/// 页面地址最后一段末尾的 32 位编号；直接给编号也认。
pub(super) fn notion_page_id(location: &str) -> Option<String> {
    let path = location.split(['?', '#']).next()?.trim_end_matches('/');
    let last: String = path.rsplit('/').next()?.replace('-', "");
    let id = last.get(last.len().checked_sub(32)?..)?;
    id.bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then(|| id.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::{Gathered, PASSAGE_CHARS, folder, notion_page_id, passages_of};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn secrets_are_gone_before_the_text_is_cut() {
        let line = "Zx9synthetic".repeat(5);
        let key = format!(
            "-----BEGIN PRIVATE KEY-----\n{}-----END PRIVATE KEY-----",
            format!("{line}\n").repeat(28)
        );
        let across = format!(
            "{}密码是 Zx9-synthetic-long-password",
            "土".repeat(PASSAGE_CHARS - 12)
        );
        for text in [key, across] {
            let mut got = Gathered::default();
            got.add("服务器", "服务器.md", &text);
            let kept: String = got.passages.iter().map(|one| one.text.as_str()).collect();
            assert!(!kept.contains("ynthetic"), "{kept}");
        }
    }

    #[test]
    fn page_ids_are_found_in_every_kind_of_notion_address() {
        let id = "0123456789abcdef0123456789abcdef";
        for text in [
            "https://www.notion.so/team/Plan-0123456789abcdef0123456789abcdef?pvs=4",
            "https://site.notion.site/0123456789ABCDEF0123456789ABCDEF",
            "01234567-89ab-cdef-0123-456789abcdef",
        ] {
            assert_eq!(notion_page_id(text).as_deref(), Some(id), "{text}");
        }
        assert_eq!(notion_page_id("https://www.notion.so/计划"), None);
    }

    #[test]
    fn long_text_is_cut_without_losing_anything() {
        let text = "一二三四五六七八九十".repeat(200);
        let cut = passages_of(&text);
        assert!(cut.iter().all(|one| one.chars().count() <= PASSAGE_CHARS));
        assert_eq!(cut.concat(), text);
        assert_eq!(passages_of(""), [""], "只有标题的也留一段");
    }

    #[test]
    fn a_folder_gives_only_its_own_markdown_and_knows_when_nothing_changed()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().join(format!("glit-folder-{}", uuid::Uuid::new_v4()));
        let vault = root.join("vault");
        std::fs::create_dir_all(vault.join(".obsidian"))?;
        std::fs::create_dir_all(vault.join("田"))?;
        std::fs::write(root.join("outside.md"), "外面的")?;
        std::fs::write(vault.join(".obsidian/a.md"), "设置")?;
        std::fs::write(vault.join("图.png"), "不是文字")?;
        std::fs::write(vault.join("田/藜麦.md"), "播种要浅")?;
        std::fs::write(vault.join("大.md"), "大".repeat(400_000))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("outside.md"), vault.join("link.md"))?;
        let go_on = AtomicBool::new(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::create_dir_all(vault.join("锁着"))?;
            std::fs::set_permissions(vault.join("锁着"), PermissionsExt::from_mode(0o000))?;
        }
        let got = folder(&vault, None, &go_on)?.ok_or("第一次总要读")?;
        assert_eq!(got.items, 1, "{:?}", got.passages);
        assert_eq!(got.passages[0].title, "藜麦");
        let note = got.note.unwrap_or_default();
        assert!(note.contains("1 个文件"), "{note}");
        #[cfg(unix)]
        assert!(note.contains("1 个子目录"), "{note}");
        assert!(folder(&vault, got.mark.as_deref(), &go_on)?.is_none());
        #[cfg(unix)]
        std::fs::remove_dir(vault.join("锁着"))?;
        std::fs::remove_dir_all(&root)?;
        assert!(folder(&vault, None, &go_on).is_err());
        Ok(())
    }
}
