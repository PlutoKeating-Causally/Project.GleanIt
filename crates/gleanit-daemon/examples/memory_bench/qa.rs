//! 端到端答题小样本：同一道题，三种条件，本机 `claude -p` 的 Haiku 档答题并判分。
//!
//! 每次调用的结果按提示词的摘要存盘，重跑不再花费。

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::Outcome;
use crate::data::{History, Question};
use crate::retrieval::{Clock, pieces, table};
use crate::sea::{Entry, Sea};

const SEED: &str = "gleanit-bench-2026-12-27";
const SAMPLE: usize = 40;
const MAX_CALLS: usize = 300;
const MODEL: &str = "haiku";
const ARMS: [&str; 3] = ["不开记忆", "截断历史", "GleanIt"];

const ANSWER_SYSTEM: &str = "You are a personal assistant. Answer the user's question in one or \
two sentences. Use the notes from earlier conversations when they are given. If you do not have \
the information, say that you do not know.";
const JUDGE_SYSTEM: &str = "You grade answers. Reply with exactly one word: yes or no.";

struct Claude {
    cache: PathBuf,
    work: PathBuf,
    calls: AtomicUsize,
}

impl Claude {
    /// 问一次。`--safe-mode` 关掉本机的插件、钩子、MCP 与 `CLAUDE.md`；另外两个环境变量再保一层：
    /// 即使有钩子跑起来，也当自己在受管运行里，并且找不到任何真实的家目录。
    fn ask(&self, system: &str, prompt: &str) -> Outcome<Value> {
        let key = Sha256::digest(format!("{MODEL}\n{system}\n{prompt}"));
        let key: String = key[..16].iter().map(|b| format!("{b:02x}")).collect();
        let path = self.cache.join(format!("{key}.json"));
        if let Ok(raw) = fs::read(&path) {
            return Ok(serde_json::from_slice(&raw)?);
        }
        if self.calls.fetch_add(1, Ordering::Relaxed) >= MAX_CALLS {
            return Err(format!("调用次数超过 {MAX_CALLS}，停下").into());
        }
        let mut child = Command::new("claude")
            .args([
                "-p",
                "--model",
                MODEL,
                "--safe-mode",
                "--setting-sources",
                "",
            ])
            .args([
                "--strict-mcp-config",
                "--tools",
                "",
                "--no-session-persistence",
            ])
            .args(["--output-format", "json", "--system-prompt", system])
            .env("GLEANIT_MANAGED_RUN", "1")
            .env("GLEANIT_HOME", self.work.join("no-gleanit-here"))
            .current_dir(&self.work)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or("写不进 claude")?
            .write_all(prompt.as_bytes())?;
        let output = child.wait_with_output()?;
        let reply: Value = serde_json::from_slice(&output.stdout)?;
        if !output.status.success() || reply["is_error"] != Value::Bool(false) {
            return Err(format!("claude 没有答出来：{}", reply["result"]).into());
        }
        let input: u64 = [
            "input_tokens",
            "cache_creation_input_tokens",
            "cache_read_input_tokens",
        ]
        .iter()
        .filter_map(|key| reply["usage"][*key].as_u64())
        .sum();
        // 只留要用的几项，不留会话与账号信息。
        let kept = serde_json::json!({
            "result": reply["result"], "duration_ms": reply["duration_ms"],
            "models": reply["modelUsage"].as_object().map(|m| m.keys().collect::<Vec<_>>()),
            "input": input,
            "output": reply["usage"]["output_tokens"],
        });
        fs::write(&path, kept.to_string())?;
        Ok(kept)
    }
}

fn sample(histories: &[History]) -> Vec<&History> {
    let mut order: Vec<(Vec<u8>, &History)> = histories
        .iter()
        .map(|history| {
            (
                Sha256::digest(format!("{SEED}/{}", history.name)).to_vec(),
                history,
            )
        })
        .collect();
    order.sort_by(|a, b| a.0.cmp(&b.0));
    order
        .into_iter()
        .take(SAMPLE)
        .map(|(_, history)| history)
        .collect()
}

/// GleanIt 条件下模型看得到的全部：自动带入的，加上拿问题原句主动查一次的。
fn recalled(history: &History, question: &Question, home: &Path) -> Outcome<String> {
    let entries: Vec<Entry> = pieces(history, Clock::Original)
        .into_iter()
        .map(|piece| piece.entry)
        .collect();
    let sea = Sea::open(home, &entries)?;
    let carried = sea.say("qa", &question.text)?;
    let looked_up = sea.recall("qa", &question.text, 8)?;
    sea.close()?;
    Ok(renumbered(&format!("{carried}\n\n{looked_up}")))
}

/// 打码的代号（`⟦CARD_5411⟧`）每个会话随机起号。按出现的先后重新编号，重跑才认得出是同一句提示词。
fn renumbered(text: &str) -> String {
    let mut seen: Vec<&str> = Vec::new();
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('⟦')
        && let Some((code, tail)) = after.split_once('⟧')
    {
        let at = seen
            .iter()
            .position(|known| *known == code)
            .unwrap_or_else(|| {
                seen.push(code);
                seen.len() - 1
            });
        let kind = code.trim_end_matches(|c: char| c.is_ascii_digit());
        out.push_str(&format!("{before}⟦{kind}{}⟧", at + 1));
        rest = tail;
    }
    out + rest
}

/// 从最新的一句往回取，取到同样的字数为止。
fn truncated(history: &History, budget: usize) -> String {
    let mut lines = Vec::new();
    let mut used = 0;
    'full: for session in history.sessions.iter().rev() {
        for turn in session.turns.iter().rev() {
            let line = format!("[{}] {}{}", session.date, turn.role, turn.text);
            let room = budget - used;
            if line.chars().count() >= room {
                lines.push(line.chars().take(room).collect());
                break 'full;
            }
            used += line.chars().count();
            lines.push(line);
        }
    }
    lines.reverse();
    lines.join("\n")
}

fn judge_prompt(question: &Question, answer: &str) -> String {
    let rule = if question.unanswerable {
        "The question cannot be answered from the user's history. The explanation below says why. \
         Is the response correct in saying that it does not know or that the information is missing?"
    } else if question.kind == "single-session-preference" {
        "The rubric below describes a good personalized response. It need not be met in every point. \
         Does the response use the user's personal information correctly as the rubric describes?"
    } else {
        "Does the response contain the correct answer below, or something equivalent? A partial \
         answer is wrong. Off-by-one errors in numbers of days, weeks or months are fine. If the \
         response gives old information along with the updated answer, it is right."
    };
    format!(
        "{rule}\n\nQuestion: {}\n\nReference: {}\n\nResponse: {answer}\n\nAnswer yes or no.",
        question.text, question.answer
    )
}

struct Marked {
    kind: String,
    right: [bool; 3],
    context_chars: usize,
    replies: Vec<Value>,
}

fn mark(claude: &Claude, history: &History, home: &Path) -> Outcome<Marked> {
    let question = &history.questions[0];
    let memory = recalled(history, question, home)?;
    let recent = truncated(history, memory.chars().count());
    let mut right = [false; 3];
    let mut replies = Vec::new();
    for (arm, notes) in ["", recent.as_str(), memory.as_str()].iter().enumerate() {
        let notes = if notes.is_empty() {
            String::new()
        } else {
            format!("Notes from earlier conversations:\n{notes}\n\n")
        };
        let prompt = format!(
            "{notes}Current date: {}\nQuestion: {}",
            history.asked_date, question.text
        );
        let answer = claude.ask(ANSWER_SYSTEM, &prompt)?;
        let text = answer["result"].as_str().unwrap_or_default();
        let verdict = claude.ask(JUDGE_SYSTEM, &judge_prompt(question, text))?;
        right[arm] = verdict["result"]
            .as_str()
            .is_some_and(|word| word.trim().to_lowercase().starts_with("yes"));
        replies.extend([answer, verdict]);
    }
    let kind = if question.unanswerable {
        "没有答案的题"
    } else {
        &question.kind
    };
    Ok(Marked {
        kind: kind.to_owned(),
        right,
        context_chars: memory.chars().count(),
        replies,
    })
}

/// 95% 威尔逊区间。
#[allow(clippy::cast_precision_loss)]
fn interval(right: usize, total: usize) -> String {
    let (n, z) = (total as f64, 1.96_f64);
    let p = right as f64 / n;
    let centre = (p + z * z / (2.0 * n)) / (1.0 + z * z / n);
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / (1.0 + z * z / n);
    format!(
        "{:.0}%–{:.0}%",
        (centre - half) * 100.0,
        (centre + half) * 100.0
    )
}

#[allow(clippy::cast_precision_loss)]
pub fn run(histories: &[History], homes: &Path, cache: &Path) -> Outcome<String> {
    fs::create_dir_all(cache)?;
    let work = homes.join("claude-cwd");
    fs::create_dir_all(&work)?;
    if !Command::new("claude")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Ok(String::from("本机没有可用的 `claude`，这一部分没有运行。"));
    }
    // 上限管的是总数：已经存盘的也算。
    let spent = fs::read_dir(cache)?.count();
    let claude = Claude {
        cache: cache.to_path_buf(),
        work,
        calls: AtomicUsize::new(spent),
    };
    let picked = sample(histories);
    let next = AtomicUsize::new(0);
    let marked: Mutex<BTreeMap<usize, Outcome<Marked>>> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(history) = picked.get(at) else { break };
                    let result = mark(&claude, history, &homes.join(format!("q{at}")));
                    if result.is_err() {
                        next.store(picked.len(), Ordering::Relaxed);
                    }
                    if let Ok(mut marked) = marked.lock() {
                        marked.insert(at, result);
                    }
                }
            });
        }
    });
    let marked: Vec<Marked> = marked
        .into_inner()
        .map_err(|_| "答题线程出错")?
        .into_values()
        .collect::<Outcome<_>>()?;
    eprintln!(
        "答题：新调用 {} 次",
        claude.calls.load(Ordering::Relaxed) - spent
    );

    let mut groups: BTreeMap<&str, Vec<&Marked>> = BTreeMap::new();
    for one in &marked {
        groups.entry(&one.kind).or_default().push(one);
    }
    let score = |rows: &[&Marked], arm: usize| rows.iter().filter(|m| m.right[arm]).count();
    let everything: Vec<&Marked> = marked.iter().collect();
    let mut rows = vec![
        std::iter::once(String::from("**合计**"))
            .chain([marked.len().to_string()])
            .chain((0..3).map(|arm| {
                let right = score(&everything, arm);
                format!(
                    "{right}（{:.0}%，95% 区间 {}）",
                    right as f64 * 100.0 / marked.len() as f64,
                    interval(right, marked.len())
                )
            }))
            .collect::<Vec<_>>(),
    ];
    rows.extend(groups.iter().map(|(kind, group)| {
        std::iter::once((*kind).to_owned())
            .chain([group.len().to_string()])
            .chain((0..3).map(|arm| score(group, arm).to_string()))
            .collect()
    }));
    let mut header = vec!["题型", "题数"];
    header.extend(ARMS);

    let replies: Vec<&Value> = marked.iter().flat_map(|m| &m.replies).collect();
    let total = |key: &str| replies.iter().filter_map(|r| r[key].as_u64()).sum::<u64>();
    let mut models: Vec<&str> = replies
        .iter()
        .filter_map(|r| r["models"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    models.sort_unstable();
    models.dedup();
    let context = marked.iter().map(|m| m.context_chars).sum::<usize>() / marked.len();
    Ok(format!(
        "{}\n答题与判分的模型：`{}`。共 {} 次调用，输入 {} token，输出 {} token，模型用时合计 {} 秒。\
         GleanIt 条件平均带 {context} 个字母，截断历史每题给同样多。\n",
        table(&header, &rows),
        models.join("`、`"),
        replies.len(),
        total("input"),
        total("output"),
        total("duration_ms") / 1_000,
    ))
}
