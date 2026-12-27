//! 检索评测：同一份历史灌进临时的海，看证据有没有被取回，并与对照比。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use sha2::{Digest, Sha256};

use crate::Outcome;
use crate::data::{History, Place, Question};
use crate::sea::{DAY_MS, Entry, Sea, ids_in, now_ms};

/// 自动带入的上限是 800 token，按英文四个字母一个折成字数。
const SMALL_BUDGET: usize = 3_200;
/// 主动查二十条时给的字数。
const LARGE_BUDGET: usize = 20_000;
const DEPTH: usize = 20;
/// 和 `glit bring` 一样，超过这么长就切开。
const MAX_PIECE_CHARS: usize = 3_000;

pub struct Piece {
    pub entry: Entry,
    pub place: Place,
    pub chars: usize,
}

/// 往事的日期：保持与提问的间隔，或保留数据集里的日期。
#[derive(Clone, Copy, PartialEq)]
pub enum Clock {
    /// 整体平移到「提问就在此刻」，新旧权重与真实使用一致。
    Shifted,
    Original,
}

fn pieces_of(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((limit, _)) = rest.char_indices().nth(MAX_PIECE_CHARS) {
        let cut = rest[..limit].rfind('\n').map_or(limit, |at| at + 1);
        out.push(rest[..cut].trim().to_owned());
        rest = &rest[cut..];
    }
    out.push(rest.trim().to_owned());
    out.retain(|part| !part.is_empty());
    out
}

/// 一句话一条往事，原话照抄。编号由内容的位置算出，两次运行相同。
pub fn pieces(history: &History, clock: Clock) -> Vec<Piece> {
    let now = now_ms();
    let mut out = Vec::new();
    for (s, session) in history.sessions.iter().enumerate() {
        let days = history.asked_at_ms.saturating_sub(session.at_ms) / DAY_MS;
        let at_ms = match clock {
            // 落在一天的正中，运行的快慢不会让它跨过日界。
            Clock::Shifted => now - days * DAY_MS - DAY_MS / 2,
            // 同一个日期，钟点挪到离此刻半天远：今天什么时候跑，隔了几天都一样。
            Clock::Original => {
                session.at_ms / DAY_MS * DAY_MS + (now % DAY_MS + DAY_MS / 2) % DAY_MS
            }
        };
        for (t, turn) in session.turns.iter().enumerate() {
            for (n, text) in pieces_of(&turn.text).into_iter().enumerate() {
                let digest = Sha256::digest(format!("{}/{s}/{t}/{n}", history.name));
                // 只用字母：一长串数字会被出门前的打码当成卡号换掉，编号就对不上了。
                let id: String = digest[..16]
                    .iter()
                    .flat_map(|byte| [byte >> 4, byte & 15])
                    .map(|half| char::from(b'a' + half))
                    .collect();
                out.push(Piece {
                    chars: text.chars().count(),
                    entry: Entry {
                        id: format!("mem-{id}"),
                        text,
                        at_ms,
                    },
                    place: (s, t),
                });
            }
        }
    }
    out
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(String::from)
        .collect()
}

/// 教科书写法的 BM25（k1=1.5，b=0.75），同样的条目，不做任何筛选。
struct Bm25 {
    docs: Vec<HashMap<String, f64>>,
    lengths: Vec<f64>,
    seen_in: HashMap<String, f64>,
}

#[allow(clippy::cast_precision_loss)]
impl Bm25 {
    fn new(pieces: &[Piece]) -> Self {
        let mut index = Self {
            docs: Vec::new(),
            lengths: Vec::new(),
            seen_in: HashMap::new(),
        };
        for piece in pieces {
            let words = words(&piece.entry.text);
            index.lengths.push(words.len() as f64);
            let mut counts: HashMap<String, f64> = HashMap::new();
            for word in words {
                *counts.entry(word).or_default() += 1.0;
            }
            for word in counts.keys() {
                *index.seen_in.entry(word.clone()).or_default() += 1.0;
            }
            index.docs.push(counts);
        }
        index
    }

    fn rank(&self, query: &str, limit: usize) -> Vec<usize> {
        let total = self.docs.len() as f64;
        let mean = self.lengths.iter().sum::<f64>() / total.max(1.0);
        let query: BTreeSet<String> = words(query).into_iter().collect();
        let mut scored: Vec<(f64, usize)> = self
            .docs
            .iter()
            .enumerate()
            .map(|(at, doc)| {
                let score = query
                    .iter()
                    .filter_map(|word| Some((doc.get(word)?, self.seen_in.get(word)?)))
                    .map(|(tf, df)| {
                        let rarity = (1.0 + (total - df + 0.5) / (df + 0.5)).ln();
                        let norm = 1.5 * (0.25 + 0.75 * self.lengths[at] / mean);
                        rarity * tf * 2.5 / (tf + norm)
                    })
                    .sum();
                (score, at)
            })
            .filter(|(score, _)| *score > 0.0)
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().take(limit).map(|(_, at)| at).collect()
    }
}

/// 按顺序去重。
fn distinct<T: Ord + Copy>(items: impl Iterator<Item = T>) -> Vec<T> {
    let mut seen = BTreeSet::new();
    items.filter(|item| seen.insert(*item)).collect()
}

/// 在字数之内能放下的前几条；第一条总是放。
fn within(pieces: &[Piece], order: &[usize], budget: usize) -> Vec<Place> {
    let mut used = 0;
    order
        .iter()
        .take_while(|at| {
            let first = used == 0;
            used += pieces[**at].chars;
            first || used <= budget
        })
        .map(|at| pieces[*at].place)
        .collect()
}

type Row = Vec<(&'static str, f64)>;
/// 取一道题的哪一组指标。
type Pick = fn(&Measured) -> &Row;

fn yes(value: bool) -> f64 {
    f64::from(u8::from(value))
}

/// 名次类指标：段与句各看前几。
#[allow(clippy::cast_precision_loss)]
fn ranking(order: &[Place], question: &Question) -> Row {
    let sessions = distinct(order.iter().map(|place| place.0));
    let gold = &question.gold_sessions;
    let hits = |k: usize| sessions.iter().take(k).filter(|s| gold.contains(s)).count();
    let gain = |rank: usize| 1.0 / ((rank + 2) as f64).log2();
    let found: f64 = sessions
        .iter()
        .take(10)
        .enumerate()
        .filter(|(_, s)| gold.contains(s))
        .map(|(rank, _)| gain(rank))
        .sum();
    let ideal: f64 = (0..gold.len().min(10)).map(gain).sum();
    let mut row = vec![
        ("段命中@5", yes(hits(5) > 0)),
        ("段全中@5", yes(hits(5) == gold.len())),
        ("段全中@10", yes(hits(10) == gold.len())),
        ("段 NDCG@10", found / ideal),
    ];
    if !question.gold_turns.is_empty() {
        let first = order
            .iter()
            .position(|place| question.gold_turns.contains(place));
        row.extend([
            ("句命中@5", yes(first.is_some_and(|rank| rank < 5))),
            ("句命中@20", yes(first.is_some())),
            ("句 MRR", first.map_or(0.0, |rank| 1.0 / (rank + 1) as f64)),
        ]);
    }
    row
}

/// 证据句里有几成在给模型看的文字里。
#[allow(clippy::cast_precision_loss)]
fn covered(places: &[Place], question: &Question) -> f64 {
    let places: BTreeSet<Place> = places.iter().copied().collect();
    let hit = question.gold_turns.intersection(&places).count();
    hit as f64 / question.gold_turns.len() as f64
}

struct Measured {
    kind: String,
    counted: bool,
    tool: Row,
    bm25: Row,
    recent: Row,
    budget: Row,
}

fn measure_one(history: &History, home: &Path) -> Outcome<Vec<Measured>> {
    let pieces = pieces(history, Clock::Shifted);
    let at: HashMap<&str, usize> = pieces
        .iter()
        .enumerate()
        .map(|(at, piece)| (piece.entry.id.as_str(), at))
        .collect();
    let entries: Vec<Entry> = pieces
        .iter()
        .map(|piece| Entry {
            id: piece.entry.id.clone(),
            text: piece.entry.text.clone(),
            at_ms: piece.entry.at_ms,
        })
        .collect();
    let sea = Sea::open(home, &entries)?;
    let bm25 = Bm25::new(&pieces);
    let newest: Vec<usize> = (0..pieces.len()).rev().collect();
    let read = |text: &str| -> Outcome<Vec<usize>> {
        ids_in(text)
            .into_iter()
            .map(|id| {
                at.get(id)
                    .copied()
                    .ok_or_else(|| format!("取回了没灌过的往事 {id}").into())
            })
            .collect()
    };
    let mut out = Vec::new();
    for question in &history.questions {
        if question.gold_sessions.is_empty() {
            continue;
        }
        let carried = read(&sea.say(&question.id, &question.text)?)?;
        let looked_up = read(&sea.recall(&question.id, &question.text, DEPTH)?)?;
        let textbook = bm25.rank(&question.text, DEPTH);
        let ranked = |order: &[usize]| {
            ranking(
                &distinct(order.iter().map(|at| pieces[*at].place)),
                question,
            )
        };
        #[allow(clippy::cast_precision_loss)]
        let mut budget = vec![
            ("自动带入有内容", yes(!carried.is_empty())),
            ("自动带入条数", carried.len() as f64),
        ];
        if !question.gold_turns.is_empty() {
            let carried: Vec<Place> = carried.iter().map(|at| pieces[*at].place).collect();
            budget.extend([
                ("自动带入·命中", yes(covered(&carried, question) > 0.0)),
                ("自动带入·覆盖", covered(&carried, question)),
                (
                    "最近历史·小·覆盖",
                    covered(&within(&pieces, &newest, SMALL_BUDGET), question),
                ),
                (
                    "BM25·小·覆盖",
                    covered(&within(&pieces, &textbook, SMALL_BUDGET), question),
                ),
                (
                    "主动查·覆盖",
                    covered(&within(&pieces, &looked_up, LARGE_BUDGET), question),
                ),
                (
                    "最近历史·大·覆盖",
                    covered(&within(&pieces, &newest, LARGE_BUDGET), question),
                ),
                (
                    "BM25·大·覆盖",
                    covered(&within(&pieces, &textbook, LARGE_BUDGET), question),
                ),
            ]);
        }
        out.push(Measured {
            kind: question.kind.clone(),
            counted: question.kind != "adversarial",
            tool: ranked(&looked_up),
            bm25: ranked(&textbook),
            recent: ranked(&newest[..newest.len().min(DEPTH)]),
            budget,
        });
    }
    sea.close()?;
    Ok(out)
}

#[allow(clippy::cast_precision_loss)]
fn mean(rows: &[&Row], name: &str) -> f64 {
    let values: Vec<f64> = rows
        .iter()
        .flat_map(|row| row.iter())
        .filter(|(n, _)| *n == name)
        .map(|(_, value)| *value)
        .collect();
    values.iter().sum::<f64>() / values.len().max(1) as f64
}

fn cell(rows: &[&Row], name: &str) -> String {
    let value = mean(rows, name);
    if name.contains("MRR") || name.contains("NDCG") {
        format!("{value:.3}")
    } else if name.ends_with("条数") {
        format!("{value:.1}")
    } else {
        format!("{:.1}%", value * 100.0)
    }
}

pub fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    let mut out = line(header.iter().map(|cell| (*cell).to_owned()).collect());
    out.push_str(&line(header.iter().map(|_| String::from("---")).collect()));
    for row in rows {
        out.push_str(&line(row.clone()));
    }
    out
}

/// 跑完一份数据集，返回要写进报告的表。
pub fn run(title: &str, histories: &[History], homes: &Path) -> Outcome<String> {
    let started = std::time::Instant::now();
    let next = AtomicUsize::new(0);
    let done: Mutex<BTreeMap<usize, Vec<Measured>>> = Mutex::default();
    let failure: Mutex<Option<String>> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(history) = {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    histories.get(at).map(|history| (at, history))
                } {
                    let (at, history) = history;
                    match measure_one(history, &homes.join(format!("r{at}"))) {
                        Ok(rows) => {
                            if let Ok(mut done) = done.lock() {
                                done.insert(at, rows);
                                if done.len() % 50 == 0 {
                                    eprintln!("{title}：{} / {}", done.len(), histories.len());
                                }
                            }
                        }
                        Err(error) => {
                            next.store(histories.len(), Ordering::Relaxed);
                            if let Ok(mut failure) = failure.lock() {
                                *failure = Some(format!("{}：{error}", history.name));
                            }
                        }
                    }
                }
            });
        }
    });
    if let Some(error) = failure.into_inner().map_err(|_| "评测线程出错")? {
        return Err(error.into());
    }
    let all: Vec<Measured> = done
        .into_inner()
        .map_err(|_| "评测线程出错")?
        .into_values()
        .flatten()
        .collect();
    eprintln!("{title}：{} 题，用时 {:.0?}", all.len(), started.elapsed());
    Ok(render(title, &all))
}

fn render(title: &str, all: &[Measured]) -> String {
    let counted: Vec<&Measured> = all.iter().filter(|m| m.counted).collect();
    let mut groups: Vec<(String, Vec<&Measured>)> =
        vec![(String::from("**合计**"), counted.clone())];
    let kinds: BTreeSet<&str> = all.iter().map(|m| m.kind.as_str()).collect();
    for kind in kinds {
        let rows: Vec<&Measured> = all.iter().filter(|m| m.kind == kind).collect();
        let excluded = if rows.iter().any(|m| m.counted) {
            ""
        } else {
            "（不计入合计）"
        };
        groups.push((format!("{kind}{excluded}"), rows));
    }
    const RANKS: [&str; 7] = [
        "段命中@5",
        "段全中@5",
        "段全中@10",
        "段 NDCG@10",
        "句命中@5",
        "句命中@20",
        "句 MRR",
    ];
    const INLINE: [&str; 5] = [
        "自动带入有内容",
        "自动带入条数",
        "自动带入·命中",
        "自动带入·覆盖",
        "最近历史·小·覆盖",
    ];
    const LARGE: [&str; 3] = ["主动查·覆盖", "最近历史·大·覆盖", "BM25·大·覆盖"];

    let mut out = format!(
        "### {title}\n\n主动查（`recall` 工具，问题原句，前 20 条）与对照，{} 题：\n\n",
        counted.len()
    );
    let mut header = vec!["方法"];
    header.extend(RANKS);
    let methods: [(&str, Pick); 3] = [
        ("GleanIt 主动查", |m| &m.tool),
        ("最近的 20 句", |m| &m.recent),
        ("BM25", |m| &m.bm25),
    ];
    let mut rows: Vec<Vec<String>> = methods
        .iter()
        .map(|(name, pick)| {
            let picked: Vec<&Row> = counted.iter().map(|m| pick(m)).collect();
            let mut row = vec![(*name).to_owned()];
            row.extend(RANKS.iter().map(|metric| cell(&picked, metric)));
            row
        })
        .collect();
    rows.push(
        std::iter::once("不开记忆")
            .chain(RANKS.map(|_| "0"))
            .map(String::from)
            .collect(),
    );
    out.push_str(&table(&header, &rows));

    out.push_str("\nGleanIt 主动查，按题型：\n\n");
    header[0] = "题型";
    header.insert(1, "题数");
    let by_kind = |metrics: &[&str], pick: Pick| -> Vec<Vec<String>> {
        groups
            .iter()
            .map(|(name, rows)| {
                let picked: Vec<&Row> = rows.iter().map(|m| pick(m)).collect();
                let mut row = vec![name.clone(), rows.len().to_string()];
                row.extend(metrics.iter().map(|metric| cell(&picked, metric)));
                row
            })
            .collect()
    };
    out.push_str(&table(&header, &by_kind(&RANKS, |m| &m.tool)));

    out.push_str(&format!(
        "\n自动带入（最多 8 条、约 {SMALL_BUDGET} 字母）。「覆盖」是证据句里有几成进了给模型看的文字：\n\n"
    ));
    let mut header = vec!["题型", "题数"];
    header.extend(INLINE);
    header.push("BM25·小·覆盖");
    let mut metrics = INLINE.to_vec();
    metrics.push("BM25·小·覆盖");
    out.push_str(&table(&header, &by_kind(&metrics, |m| &m.budget)));

    out.push_str(&format!("\n字数放宽到 {LARGE_BUDGET} 字母时的覆盖：\n\n"));
    let mut header = vec!["题型", "题数"];
    header.extend(LARGE);
    out.push_str(&table(&header, &by_kind(&LARGE, |m| &m.budget)));
    out
}
