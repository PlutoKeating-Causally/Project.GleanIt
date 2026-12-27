//! 一处外部资料的本机索引：一个 SQLite 文件，删掉文件就什么都不剩。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use gleanit_ewave::{RecallQuery, index_keys};
use gleanit_types::{GleanItError, Result};
use rusqlite::{Connection, OpenFlags, params};

/// 索引里的一段：出自哪一篇、在哪里、写了什么。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Passage {
    pub title: String,
    pub place: String,
    pub text: String,
}

fn broken(error: impl std::fmt::Display) -> GleanItError {
    GleanItError::StorageError {
        detail: format!("这处资料的索引出了问题: {error}"),
    }
}

/// 还没换上去的新索引放在这里。
pub(super) fn fresh_path(path: &Path) -> PathBuf {
    path.with_extension("new")
}

/// 整份重建，写在旁边，由调用者换上去。后台程序要停时不再写完。
pub(super) fn build(path: &Path, passages: &[Passage], stop: &AtomicBool) -> Result<()> {
    let fresh = fresh_path(path);
    match fs::remove_file(&fresh) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(broken(e)),
        _ => {}
    }
    let mut db = Connection::open(&fresh).map_err(broken)?;
    // 写坏了就整份重来，不需要日志，也不留旁边的文件。
    db.execute_batch(
        "PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF;
         CREATE TABLE passages (n INTEGER PRIMARY KEY, title TEXT, place TEXT, body TEXT, words INTEGER);
         CREATE TABLE keys (key TEXT, n INTEGER, PRIMARY KEY (key, n)) WITHOUT ROWID;",
    )
    .map_err(broken)?;
    let batch = db.transaction().map_err(broken)?;
    {
        let mut passage = batch
            .prepare("INSERT INTO passages VALUES (?1, ?2, ?3, ?4, ?5)")
            .map_err(broken)?;
        let mut key = batch
            .prepare("INSERT INTO keys VALUES (?1, ?2)")
            .map_err(broken)?;
        for (n, one) in (0i64..).zip(passages) {
            if stop.load(Ordering::Relaxed) {
                return Err(broken("后台程序要停了"));
            }
            let (keys, words) = index_keys(&format!("{}\n{}", one.title, one.text));
            let words = i64::try_from(words).map_err(broken)?;
            passage
                .execute(params![n, one.title, one.place, one.text, words])
                .map_err(broken)?;
            for word in keys {
                key.execute(params![word, n]).map_err(broken)?;
            }
        }
    }
    batch.commit().map_err(broken)
}

/// 把写好的新索引换上去。
pub(super) fn swap_in(path: &Path) -> Result<()> {
    fs::rename(fresh_path(path), path).map_err(broken)
}

/// 按几种问法一起查，每段取对得最好的那一种的分数，最相关的在前。
pub(super) fn search(path: &Path, phrasings: &[&str], limit: usize) -> Result<Vec<(f64, Passage)>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(broken)?;
    let total: i64 = db
        .query_row("SELECT count(*) FROM passages", [], |row| row.get(0))
        .map_err(broken)?;
    let total = usize::try_from(total).map_err(broken)?;
    let mut holders = db
        .prepare("SELECT n FROM keys WHERE key = ?1")
        .map_err(broken)?;
    let mut words = db
        .prepare("SELECT words FROM passages WHERE n = ?1")
        .map_err(broken)?;
    let mut best: BTreeMap<i64, f64> = BTreeMap::new();
    for phrasing in phrasings {
        let query = RecallQuery::new(phrasing);
        let mut held: BTreeMap<String, BTreeSet<i64>> = BTreeMap::new();
        for key in query.keys() {
            let who = holders
                .query_map([&key], |row| row.get(0))
                .and_then(Iterator::collect)
                .map_err(broken)?;
            held.insert(key, who);
        }
        for n in held.values().flatten().collect::<BTreeSet<_>>() {
            let length: i64 = words.query_row([n], |row| row.get(0)).map_err(broken)?;
            let length = usize::try_from(length).map_err(broken)?;
            let score = query.relevance(total, length, |key| {
                held.get(key)
                    .filter(|who| who.contains(n))
                    .map(BTreeSet::len)
            });
            if let Some(score) = score {
                let known = best.entry(*n).or_insert(score);
                *known = known.max(score);
            }
        }
    }
    let mut best: Vec<(i64, f64)> = best.into_iter().collect();
    best.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    best.truncate(limit);
    best.into_iter()
        .map(|(n, score)| {
            db.query_row(
                "SELECT title, place, body FROM passages WHERE n = ?1",
                [n],
                |row| {
                    Ok(Passage {
                        title: row.get(0)?,
                        place: row.get(1)?,
                        text: row.get(2)?,
                    })
                },
            )
            .map(|passage| (score, passage))
            .map_err(broken)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Passage, build, search, swap_in};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_rebuilt_index_answers_with_the_new_text_only()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("glit-index-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("one.db");
        let passage = |text: &str| Passage {
            title: String::from("栽培"),
            place: String::from("栽培.md"),
            text: String::from(text),
        };
        build(
            &path,
            &[passage("藜麦耐盐碱，播种要浅"), passage("水稻要水")],
            &AtomicBool::new(false),
        )?;
        swap_in(&path)?;
        let found = search(&path, &["藜麦播种多深", "没有的词"], 5)?;
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].1.text, "藜麦耐盐碱，播种要浅");
        build(&path, &[passage("水稻要水")], &AtomicBool::new(false))?;
        assert_eq!(
            search(&path, &["藜麦播种多深"], 5)?.len(),
            1,
            "换上之前仍查旧的"
        );
        swap_in(&path)?;
        assert!(search(&path, &["藜麦播种多深"], 5)?.is_empty());
        assert_eq!(std::fs::read_dir(&dir)?.count(), 1, "旁边不留别的文件");
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
