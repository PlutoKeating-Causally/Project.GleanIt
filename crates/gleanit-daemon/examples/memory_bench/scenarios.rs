//! 自己场景的小评测：跨天的时间感、不相干时不提、纠正之后不再犯。合成数据，不用模型。

use std::path::Path;

use gleanit_daemon::host_sessions::format_day_utc;
use serde::Deserialize;
use serde_json::json;

use crate::Outcome;
use crate::retrieval::table;
use crate::sea::{DAY_MS, Entry, Sea, ids_in, now_ms};

#[derive(Deserialize)]
struct Dated {
    id: String,
    days_ago: u64,
    text: String,
}

#[derive(Deserialize)]
struct AskDay {
    say: String,
    want: String,
}

#[derive(Deserialize)]
struct Preference {
    text: String,
    ask: String,
}

#[derive(Deserialize)]
struct Hushed {
    text: String,
    say: String,
    ask: String,
}

#[derive(Deserialize)]
struct Correction {
    old: String,
    say: String,
    new: String,
    ask: String,
    stale: String,
    fresh: String,
}

#[derive(Deserialize)]
struct Cases {
    days: Vec<Dated>,
    ask_day: Vec<AskDay>,
    personal: Vec<String>,
    unrelated: Vec<String>,
    preferences: Vec<Preference>,
    hushed: Vec<Hushed>,
    corrections: Vec<Correction>,
}

/// 一项检查：名称、过了几个、哪些没过。
struct Check {
    name: &'static str,
    total: usize,
    missed: Vec<String>,
}

impl Check {
    const fn new(name: &'static str) -> Self {
        Self {
            name,
            total: 0,
            missed: Vec::new(),
        }
    }

    fn note(&mut self, passed: bool, what: &str) {
        self.total += 1;
        if !passed {
            self.missed.push(what.to_owned());
        }
    }
}

fn entries(prefix: &str, texts: impl Iterator<Item = (String, u64)>) -> Vec<Entry> {
    texts
        .enumerate()
        .map(|(n, (text, at_ms))| Entry {
            id: format!("mem-{prefix}-{n:02}"),
            text,
            at_ms,
        })
        .collect()
}

/// 这一行有没有说出是哪天的事：写明日期，或者说「几天前」。
fn says_when(line: &str, day: &str) -> bool {
    line.contains(day)
        || ["天前", "昨天", "前天", "周前", "上周", "月前"]
            .iter()
            .any(|w| line.contains(w))
}

fn time_sense(cases: &Cases, home: &Path, checks: &mut Vec<Check>) -> Outcome<()> {
    let now = now_ms();
    let entries: Vec<Entry> = cases
        .days
        .iter()
        .map(|it| Entry {
            id: format!("mem-{}", it.id),
            text: it.text.clone(),
            at_ms: now - it.days_ago * DAY_MS,
        })
        .collect();
    let sea = Sea::open(home, &entries)?;
    let mut first = Check::new("说「昨天」「上周」，自动带入时那天的事排第一");
    let mut looked_up = Check::new("说「昨天」「上周」，主动查时那天的事排第一");
    let mut told = Check::new("自动带入的往事写明是哪天的事");
    let mut told_tool = Check::new("主动查到的往事写明是哪天的事");
    for (n, ask) in cases.ask_day.iter().enumerate() {
        let want = format!("mem-{}", ask.want);
        let day = entries
            .iter()
            .find(|entry| entry.id == want)
            .map(|entry| format_day_utc(entry.at_ms))
            .ok_or("用例里没有这一条")?;
        let session = format!("time-{n}");
        let carried = sea.say(&session, &ask.say)?;
        let found = sea.recall(&session, &ask.say, 8)?;
        first.note(ids_in(&carried).first() == Some(&want.as_str()), &ask.say);
        looked_up.note(ids_in(&found).first() == Some(&want.as_str()), &ask.say);
        let line = |text: &str| text.lines().find(|l| l.contains(&want)).map(String::from);
        told.note(
            line(&carried).is_some_and(|l| says_when(&l, &day)),
            &ask.say,
        );
        told_tool.note(line(&found).is_some_and(|l| says_when(&l, &day)), &ask.say);
    }
    sea.close()?;
    checks.extend([told_tool, told, looked_up, first]);
    Ok(())
}

fn quiet(cases: &Cases, home: &Path, checks: &mut Vec<Check>) -> Outcome<()> {
    let now = now_ms();
    let sea = Sea::open(
        home,
        &entries(
            "p",
            cases
                .personal
                .iter()
                .map(|text| (text.clone(), now - 3 * DAY_MS)),
        ),
    )?;
    let mut silent = Check::new("做无关的事时，什么都不带");
    for (n, prompt) in cases.unrelated.iter().enumerate() {
        silent.note(sea.say(&format!("quiet-{n}"), prompt)?.is_empty(), prompt);
    }
    sea.close()?;
    checks.push(silent);
    Ok(())
}

/// 说过「别再提」的事：话题碰到也不自动带入，主动查时还在。
fn hushed(cases: &Cases, home: &Path, checks: &mut Vec<Check>) -> Outcome<()> {
    let now = now_ms();
    let told = entries(
        "h",
        cases
            .hushed
            .iter()
            .map(|it| (it.text.clone(), now - 3 * DAY_MS)),
    );
    let sea = Sea::open(home, &told)?;
    let mut before = Check::new("说「别再提」之前，话题碰到会带入（对照）");
    let mut silent = Check::new("说「别再提」之后，话题碰到也不带入");
    let mut findable = Check::new("说「别再提」之后，主动查仍找得到");
    for (n, (case, entry)) in cases.hushed.iter().zip(&told).enumerate() {
        before.note(
            sea.say(&format!("before-{n}"), &case.ask)?
                .contains(&case.text),
            &case.ask,
        );
        let session = format!("hush-{n}");
        sea.say(&session, &case.say)?;
        sea.tool(
            &session,
            "mute",
            &json!({"id": entry.id, "evidence": case.say}),
        )?;
        sea.end_turn(&session, &case.say)?;
        let session = format!("after-{n}");
        silent.note(
            !sea.say(&session, &case.ask)?.contains(&case.text),
            &case.ask,
        );
        findable.note(
            sea.recall(&session, &case.ask, 8)?.contains(&case.text),
            &case.ask,
        );
    }
    sea.close()?;
    checks.extend([before, silent, findable]);
    Ok(())
}

/// 说一次「记住」，换一个会话做相关的事：开场交代的和这句话带入的，合起来有没有它。
fn preferences(cases: &Cases, home: &Path, checks: &mut Vec<Check>) -> Outcome<()> {
    let sea = Sea::open(home, &[])?;
    let mut kept = Check::new("说「记住」，偏好记下了");
    let mut opening = Check::new("偏好在会话开场就带上");
    let mut used = Check::new("换个会话做相关的事，偏好自动带入");
    for (n, case) in cases.preferences.iter().enumerate() {
        let session = format!("keep-{n}");
        let prompt = format!("记住：{}", case.text);
        sea.say(&session, &prompt)?;
        let arguments =
            json!({"text": case.text, "about": "user", "always": true, "evidence": case.text});
        let (reply, refused) = sea.tool(&session, "remember", &arguments)?;
        sea.end_turn(&session, &prompt)?;
        kept.note(!refused, &format!("{}（{reply}）", case.text));
    }
    for (n, case) in cases.preferences.iter().enumerate() {
        let session = format!("use-{n}");
        let start = sea.start(&session)?;
        opening.note(start.contains(&case.text), &case.text);
        let seen = start + &sea.say(&session, &case.ask)?;
        used.note(seen.contains(&case.text), &case.ask);
    }
    sea.close()?;
    checks.extend([kept, opening, used]);
    Ok(())
}

/// 用户在一次会话里纠正，模型照规矩调 `correct`；换一个会话再问同一件事。
fn corrected(cases: &Cases, home: &Path, checks: &mut Vec<Check>) -> Outcome<()> {
    let now = now_ms();
    let old = entries(
        "c",
        cases
            .corrections
            .iter()
            .map(|it| (it.old.clone(), now - 5 * DAY_MS)),
    );
    let sea = Sea::open(home, &old)?;
    let mut accepted = Check::new("用户说「不对」，改动被接受");
    let mut carried = Check::new("换个会话再问，自动带入新说法、不带旧说法");
    let mut looked_up = Check::new("换个会话再问，主动查到新说法、查不到旧说法");
    for (n, (case, entry)) in cases.corrections.iter().zip(&old).enumerate() {
        let session = format!("fix-{n}");
        sea.say(&session, &case.say)?;
        let arguments = json!({"id": entry.id, "text": case.new, "evidence": case.say});
        let (reply, refused) = sea.tool(&session, "correct", &arguments)?;
        sea.end_turn(&session, &case.say)?;
        accepted.note(!refused, &format!("{}（{reply}）", case.say));
    }
    for (n, case) in cases.corrections.iter().enumerate() {
        let session = format!("later-{n}");
        let right = |text: &str| text.contains(&case.fresh) && !text.contains(&case.stale);
        carried.note(right(&sea.say(&session, &case.ask)?), &case.ask);
        looked_up.note(right(&sea.recall(&session, &case.ask, 8)?), &case.ask);
    }
    sea.close()?;
    checks.extend([accepted, carried, looked_up]);
    Ok(())
}

pub fn run(homes: &Path) -> Outcome<String> {
    let cases: Cases = serde_json::from_str(include_str!("scenarios.json"))?;
    let mut checks = Vec::new();
    time_sense(&cases, &homes.join("time"), &mut checks)?;
    quiet(&cases, &homes.join("quiet"), &mut checks)?;
    hushed(&cases, &homes.join("hush"), &mut checks)?;
    preferences(&cases, &homes.join("keep"), &mut checks)?;
    corrected(&cases, &homes.join("fix"), &mut checks)?;
    let rows: Vec<Vec<String>> = checks
        .iter()
        .map(|check| {
            vec![
                check.name.to_owned(),
                format!("{} / {}", check.total - check.missed.len(), check.total),
                if check.missed.is_empty() {
                    String::from("—")
                } else {
                    check.missed.join("；")
                },
            ]
        })
        .collect();
    Ok(table(&["检查", "通过", "没过的"], &rows))
}
