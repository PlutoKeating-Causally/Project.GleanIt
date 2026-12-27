//! 两份公开评测的读法，统一成「一段历史 + 若干提问」。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use crate::Outcome;

pub struct Turn {
    /// 灌进去的正文。
    pub text: String,
    /// 对照里写在正文前的说话人；正文已经带着说话人时为空。
    pub role: &'static str,
}

pub struct Session {
    pub at_ms: u64,
    /// 数据集里写的日期，原样。
    pub date: String,
    pub turns: Vec<Turn>,
}

/// 一轮对话的位置：第几段、第几句。
pub type Place = (usize, usize);

pub struct Question {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub answer: String,
    /// 历史里没有答案，正确的回答是说不知道。
    pub unanswerable: bool,
    pub gold_turns: BTreeSet<Place>,
    pub gold_sessions: BTreeSet<usize>,
}

pub struct History {
    pub name: String,
    pub asked_at_ms: u64,
    pub asked_date: String,
    pub sessions: Vec<Session>,
    pub questions: Vec<Question>,
}

fn unix_ms(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> Outcome<u64> {
    let at = time::Date::from_calendar_date(year, time::Month::try_from(month)?, day)?
        .with_hms(hour, minute, 0)?
        .assume_utc();
    Ok(u64::try_from(at.unix_timestamp())? * 1_000)
}

/// `2023/05/20 (Sat) 02:21`
fn slash_date(text: &str) -> Outcome<u64> {
    let numbers: Vec<&str> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .collect();
    let [year, month, day, hour, minute] = numbers[..] else {
        return Err(format!("读不懂日期 {text}").into());
    };
    unix_ms(
        year.parse()?,
        month.parse()?,
        day.parse()?,
        hour.parse()?,
        minute.parse()?,
    )
}

/// `1:56 pm on 8 May, 2023`
fn spoken_date(text: &str) -> Outcome<u64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let words: Vec<&str> = text.split_whitespace().collect();
    let [clock, half, "on", day, month, year] = words[..] else {
        return Err(format!("读不懂日期 {text}").into());
    };
    let (hour, minute) = clock.split_once(':').ok_or("读不懂钟点")?;
    let hour = hour.parse::<u8>()? % 12 + if half == "pm" { 12 } else { 0 };
    let month = MONTHS
        .iter()
        .position(|name| month.starts_with(name))
        .ok_or("读不懂月份")?;
    unix_ms(
        year.parse()?,
        u8::try_from(month + 1)?,
        day.parse()?,
        hour,
        minute.parse()?,
    )
}

fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), String::from)
}

#[derive(Deserialize)]
struct LmeTurn {
    role: String,
    content: String,
    #[serde(default)]
    has_answer: bool,
}

#[derive(Deserialize)]
struct LmeItem {
    question_id: String,
    question_type: String,
    question: String,
    question_date: String,
    answer: Value,
    answer_session_ids: Vec<String>,
    haystack_dates: Vec<String>,
    haystack_session_ids: Vec<String>,
    haystack_sessions: Vec<Vec<LmeTurn>>,
}

/// LongMemEval：每道题自带一份历史。
pub fn longmemeval(path: &Path) -> Outcome<Vec<History>> {
    let items: Vec<LmeItem> = serde_json::from_slice(&fs::read(path)?)?;
    items.into_iter().map(lme_history).collect()
}

fn lme_history(item: LmeItem) -> Outcome<History> {
    let mut raw: Vec<(u64, String, String, Vec<LmeTurn>)> = Vec::new();
    for ((date, id), turns) in item
        .haystack_dates
        .into_iter()
        .zip(item.haystack_session_ids)
        .zip(item.haystack_sessions)
    {
        raw.push((slash_date(&date)?, date, id, turns));
    }
    raw.sort_by_key(|session| session.0);
    let mut sessions = Vec::new();
    let mut gold_turns = BTreeSet::new();
    let mut gold_sessions = BTreeSet::new();
    // 这一类题的历史里没有答案，也就没有可找的证据。
    let unanswerable = item.question_id.ends_with("_abs");
    for (at, (at_ms, date, id, turns)) in raw.into_iter().enumerate() {
        if !unanswerable && item.answer_session_ids.contains(&id) {
            gold_sessions.insert(at);
        }
        gold_turns.extend(
            turns
                .iter()
                .enumerate()
                .filter(|(_, turn)| turn.has_answer)
                .map(|(n, _)| (at, n)),
        );
        sessions.push(Session {
            at_ms,
            date,
            turns: turns
                .into_iter()
                .map(|turn| Turn {
                    text: turn.content.trim().to_owned(),
                    role: if turn.role == "user" {
                        "user: "
                    } else {
                        "assistant: "
                    },
                })
                .collect(),
        });
    }
    Ok(History {
        name: item.question_id.clone(),
        asked_at_ms: slash_date(&item.question_date)?,
        asked_date: item.question_date,
        sessions,
        questions: vec![Question {
            unanswerable,
            id: item.question_id,
            kind: item.question_type,
            text: item.question,
            answer: plain(&item.answer),
            gold_turns,
            gold_sessions,
        }],
    })
}

/// 证据写法不统一（`D8:6; D9:17`、`D30:05`），逐个认出「D段:句」。
fn dialog_ids(raw: &str) -> Vec<String> {
    raw.split([' ', ';', ','])
        .filter_map(|part| {
            let (session, turn) = part.strip_prefix('D')?.split_once(':')?;
            Some(format!(
                "D{}:{}",
                session.parse::<usize>().ok()?,
                turn.parse::<usize>().ok()?
            ))
        })
        .collect()
}

/// LoCoMo：十段长对话，每段近两百道题共用一份历史。
pub fn locomo(path: &Path) -> Outcome<Vec<History>> {
    let samples: Vec<Value> = serde_json::from_slice(&fs::read(path)?)?;
    samples.iter().map(locomo_history).collect()
}

fn locomo_history(sample: &Value) -> Outcome<History> {
    let name = plain(&sample["sample_id"]);
    let talk = &sample["conversation"];
    let mut sessions = Vec::new();
    let mut places = std::collections::BTreeMap::new();
    for number in 1.. {
        let Some(turns) = talk[format!("session_{number}")].as_array() else {
            break;
        };
        let date = plain(&talk[format!("session_{number}_date_time")]);
        let mut kept = Vec::new();
        for turn in turns {
            places.insert(plain(&turn["dia_id"]), (sessions.len(), kept.len()));
            let mut text = format!("{}: {}", plain(&turn["speaker"]), plain(&turn["text"]));
            if let Some(caption) = turn["blip_caption"].as_str() {
                text.push_str(&format!(" [shared photo: {caption}]"));
            }
            kept.push(Turn { text, role: "" });
        }
        sessions.push(Session {
            at_ms: spoken_date(&date)?,
            date,
            turns: kept,
        });
    }
    let last = sessions.last().ok_or("空的对话")?;
    let (asked_at_ms, asked_date) = (last.at_ms + crate::sea::DAY_MS, last.date.clone());
    let mut questions = Vec::new();
    for (n, qa) in sample["qa"]
        .as_array()
        .ok_or("没有题目")?
        .iter()
        .enumerate()
    {
        let kind = match qa["category"].as_u64() {
            Some(1) => "multi-hop",
            Some(2) => "temporal",
            Some(3) => "open-domain",
            Some(4) => "single-hop",
            _ => "adversarial",
        };
        let gold_turns: BTreeSet<Place> = qa["evidence"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|raw| dialog_ids(&plain(raw)))
            .filter_map(|id| places.get(&id).copied())
            .collect();
        questions.push(Question {
            id: format!("{name}-{n}"),
            kind: kind.into(),
            text: plain(&qa["question"]),
            answer: plain(&qa["answer"]),
            unanswerable: kind == "adversarial",
            gold_sessions: gold_turns.iter().map(|place| place.0).collect(),
            gold_turns,
        });
    }
    Ok(History {
        name,
        asked_at_ms,
        asked_date,
        sessions,
        questions,
    })
}
