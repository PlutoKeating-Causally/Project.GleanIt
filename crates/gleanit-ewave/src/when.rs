//! 事情什么时候发生、什么时候成立。
//!
//! 一条往事有两个时间：什么时候得知的（`valid_from_ms`，由系统记下），以及事情本身从哪天到哪天
//! （`happens_from_ms`、`happens_until_ms`，说得出来才有）。后者只到天：存的是那一天 UTC 零点的
//! 毫秒数，当成日历上的一天用，不随时区变；止的那一天算在内，起止同一天就是那天发生的一件事。

use crate::conscience::{Conscience, MemoryEntry};

const DAY_MS: u64 = 86_400_000;

/// 把毫秒时间戳写成 `YYYY-MM-DD`（UTC）。
#[must_use]
pub fn format_day(unix_ms: u64) -> String {
    // 公历换算（Howard Hinnant 的 civil_from_days）。
    let days = i64::try_from(unix_ms / DAY_MS).unwrap_or(0);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `YYYY-MM-DD` 对应的毫秒数；写成别的样子、日历上没有的或 1970 年以前的都不认。
#[must_use]
pub fn parse_day(text: &str) -> Option<u64> {
    let text = text.trim();
    let mut parts = text.splitn(3, '-').map(str::parse::<i64>);
    let (year, month, day) = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    if !(1_970..=9_999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // 同一算法的反向（days_from_civil）。
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    let unix_ms = u64::try_from(days).ok()? * DAY_MS;
    (format_day(unix_ms) == text).then_some(unix_ms)
}

/// 站在 `today`（日序）这一天看，这件事是将要发生、已经发生，还是已经不成立。没写时间的没有说法。
#[must_use]
pub fn standing(from_ms: Option<u64>, until_ms: Option<u64>, today: u64) -> Option<String> {
    let (from, until) = (
        from_ms.map(|ms| ms / DAY_MS),
        until_ms.map(|ms| ms / DAY_MS),
    );
    let on = |day: u64| format_day(day * DAY_MS);
    Some(match (from, until) {
        (Some(from), _) if from > today => {
            format!("将要发生（{} 天后，{}）", from - today, on(from))
        }
        (Some(from), Some(until)) if from == until && from < today => {
            format!("已经发生（{} 天前，{}）", today - from, on(from))
        }
        (_, Some(until)) if until < today => {
            format!("已经不成立（{} 天前结束，{}）", today - until, on(until))
        }
        (Some(from), _) if from == today => String::from("就在今天"),
        (_, Some(until)) => format!("现在成立（到 {} 为止）", on(until)),
        (Some(from), None) => format!("已经发生（{} 天前，{}）", today - from, on(from)),
        (None, None) => return None,
    })
}

/// 站在 `today` 这一天想起一件事时，心里怎么说它的日子：「昨天」「3 天后，2026-10-22」。
/// `noted` 是记下它的那天，事情本身没有日期时用。
#[must_use]
pub fn remembered(from_ms: Option<u64>, until_ms: Option<u64>, noted: u64, today: u64) -> String {
    let on = |day: u64| format_day(day * DAY_MS);
    let near = |day: u64| match (day.checked_sub(today), today.checked_sub(day)) {
        (Some(0), _) => String::from("今天"),
        (Some(1), _) => format!("明天，{}", on(day)),
        (Some(ahead), _) => format!("{ahead} 天后，{}", on(day)),
        (_, Some(1)) => format!("昨天，{}", on(day)),
        (_, back) => format!("{} 天前，{}", back.unwrap_or(0), on(day)),
    };
    match (
        from_ms.map(|ms| ms / DAY_MS),
        until_ms.map(|ms| ms / DAY_MS),
    ) {
        (Some(from), Some(until)) if from == until => near(from),
        (_, Some(until)) if until < today => format!("到 {} 为止，现在已经不是这样了", on(until)),
        (Some(from), _) if from > today => format!("{} 起", near(from)),
        (_, Some(until)) => format!("到 {} 为止", on(until)),
        (Some(from), None) => near(from),
        (None, None) => format!("{} 记得的", on(noted)),
    }
}

/// 把良知里的往事换成 `day`（日序）那一天成立的那些，都当作仍然成立。
///
/// 从说好的那天起成立，没说就从得知的那天起；到被接替、不再成立的前一天为止。
/// 接替它的说法写明了从哪天起，就以那天为界，没写才用得知的那天。
#[must_use]
pub fn as_of(conscience: &Conscience, day: u64, local_day: impl Fn(u64) -> u64) -> Conscience {
    let begins = |memory: &MemoryEntry| {
        memory
            .happens_from_ms
            .map_or_else(|| local_day(memory.valid_from_ms), |ms| ms / DAY_MS)
    };
    let holds = |memory: &MemoryEntry| {
        // 被接替的旧版本可能改名为「编号@时刻」。
        let id = memory.id.split('@').next().unwrap_or_default();
        let replaced = conscience
            .memories
            .iter()
            .filter(|next| {
                next.provenance.supersedes.as_deref() == Some(id)
                    && next.id != memory.id
                    && next.valid_from_ms >= memory.valid_from_ms
            })
            .min_by_key(|next| next.valid_from_ms)
            .map(begins)
            .or_else(|| memory.invalid_at_ms.map(&local_day));
        // 只在某一天发生的事，过后仍然是发生过的事。
        let over = memory
            .happens_until_ms
            .filter(|until| memory.happens_from_ms != Some(*until))
            .map(|until| until / DAY_MS + 1);
        begins(memory) <= day && [replaced, over].into_iter().flatten().all(|end| day < end)
    };
    let mut then = conscience.clone();
    then.memories = conscience
        .memories
        .iter()
        .filter(|memory| holds(memory))
        .cloned()
        .map(|mut memory| {
            memory.invalid_at_ms = None;
            memory
        })
        .collect();
    then
}

/// 一句话里说到的日子（日序，两头都算）：「昨天」「上周」「三天前」。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpokenDays {
    from: u64,
    until: u64,
}

impl SpokenDays {
    /// 站在 `today` 这一天，听懂这句话说的是哪几天；没提日子就没有。
    #[must_use]
    pub fn hear(text: &str, today: u64) -> Option<Self> {
        let text = text.to_lowercase();
        let says = |words: &[&str]| words.iter().any(|word| text.contains(word));
        let days = |from: u64, until: u64| Some(Self { from, until });
        let back = |n: u64| today.saturating_sub(n);
        if let Some((count, unit)) = ago(&text) {
            // 说得越远越粗：「两周前」前后差几天都算，「两个月前」差半个月。
            let (length, slack) = match unit {
                Unit::Day => (1, 0),
                Unit::Week => (7, 3),
                Unit::Month => (30, 15),
            };
            let middle = back(count.saturating_mul(length));
            return days(middle.saturating_sub(slack), middle + slack);
        }
        if says(&["大前天"]) {
            return days(back(3), back(3));
        }
        if says(&["前天", "前晚", "day before yesterday"]) {
            return days(back(2), back(2));
        }
        if says(&["昨天", "昨晚", "昨日", "yesterday", "last night"]) {
            return days(back(1), back(1));
        }
        if says(&["今天", "今早", "今晚", "今日", "today", "tonight"]) {
            return days(today, today);
        }
        // 日序 0 是星期四；一周从星期一算起。
        let monday = back((today + 3) % 7);
        if says(&[
            "上周",
            "上星期",
            "上个星期",
            "上礼拜",
            "上个礼拜",
            "last week",
        ]) {
            return days(monday.saturating_sub(7), monday.saturating_sub(1));
        }
        if says(&["上个月", "上月", "last month"]) {
            let first = |day: u64| {
                let date = format_day(day * DAY_MS);
                parse_day(&format!("{}-01", &date[..7])).map(|ms| ms / DAY_MS)
            };
            let end = first(today)?.checked_sub(1)?;
            return days(first(end)?, end);
        }
        if says(&["大后天"]) {
            return days(today + 3, today + 3);
        }
        if says(&["后天", "day after tomorrow"]) {
            return days(today + 2, today + 2);
        }
        if says(&["明天", "明晚", "明日", "tomorrow"]) {
            return days(today + 1, today + 1);
        }
        if says(&[
            "下周",
            "下星期",
            "下个星期",
            "下礼拜",
            "下个礼拜",
            "next week",
        ]) {
            return days(monday + 7, monday + 13);
        }
        None
    }

    /// 这件事是不是那几天的：写明了发生日期就看它，没写就看哪天记下的。
    #[must_use]
    pub fn covers(&self, memory: &MemoryEntry, day_of: fn(u64) -> u64) -> bool {
        let day = |ms: u64| ms / DAY_MS;
        let noted = || day_of(memory.valid_from_ms);
        let from = memory.happens_from_ms.map_or_else(noted, day);
        let until = memory.happens_until_ms.map_or(from, day);
        from <= self.until && until >= self.from
    }
}

#[derive(Clone, Copy)]
enum Unit {
    Day,
    Week,
    Month,
}

/// 「三天前」「2 周前」「two months ago」里的数和单位。
fn ago(text: &str) -> Option<(u64, Unit)> {
    const UNITS: &[(&str, Unit)] = &[
        ("天前", Unit::Day),
        ("个星期前", Unit::Week),
        ("个礼拜前", Unit::Week),
        ("星期前", Unit::Week),
        ("周前", Unit::Week),
        ("个月前", Unit::Month),
        (" days ago", Unit::Day),
        (" day ago", Unit::Day),
        (" weeks ago", Unit::Week),
        (" week ago", Unit::Week),
        (" months ago", Unit::Month),
        (" month ago", Unit::Month),
    ];
    const NUMBERS: &[(&str, u64)] = &[
        ("十", 10),
        ("一", 1),
        ("两", 2),
        ("二", 2),
        ("三", 3),
        ("四", 4),
        ("五", 5),
        ("六", 6),
        ("七", 7),
        ("八", 8),
        ("九", 9),
        ("a", 1),
        ("one", 1),
        ("two", 2),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
    ];
    UNITS.iter().find_map(|(word, unit)| {
        let before = text[..text.find(word)?].trim_end();
        let digits = before
            .rfind(|c: char| !c.is_ascii_digit())
            .map_or(before, |at| {
                before[at..].trim_start_matches(|c: char| !c.is_ascii_digit())
            });
        let count = digits.parse().ok().or_else(|| {
            NUMBERS
                .iter()
                .find(|(name, _)| {
                    before.strip_suffix(name).is_some_and(|rest| {
                        // 「十二天前」不是两天前，"banana days ago" 不是一天前。
                        !rest.ends_with(|c: char| "一二三四五六七八九十".contains(c))
                            && !(name.is_ascii()
                                && rest.ends_with(|c: char| c.is_ascii_alphabetic()))
                    })
                })
                .map(|(_, n)| *n)
        })?;
        Some((count, *unit))
    })
}

#[cfg(test)]
mod tests {
    use super::{DAY_MS, SpokenDays, format_day, parse_day, standing};

    #[test]
    fn spoken_days_are_counted_from_today() -> Result<(), &'static str> {
        // 2026-12-27 是星期日。
        let today = parse_day("2026-12-27").ok_or("日期")? / DAY_MS;
        let heard = |text: &str| {
            SpokenDays::hear(text, today)
                .map(|d| (format_day(d.from * DAY_MS), format_day(d.until * DAY_MS)))
        };
        let range = |from: &str, until: &str| Some((String::from(from), String::from(until)));
        for (text, from, until) in [
            ("昨天评审会决定了什么", "2026-12-26", "2026-12-26"),
            ("大前天跑步了吗", "2026-12-24", "2026-12-24"),
            ("前天查到的原因", "2026-12-25", "2026-12-25"),
            ("上周聊了什么", "2026-12-14", "2026-12-20"),
            ("上个月花了多少", "2026-11-01", "2026-11-30"),
            ("三天前的电话", "2026-12-24", "2026-12-24"),
            ("10 天前的电话", "2026-12-17", "2026-12-17"),
            ("两周前的电话", "2026-12-10", "2026-12-16"),
            ("what did I eat two days ago", "2026-12-25", "2026-12-25"),
            ("明天有什么安排", "2026-12-28", "2026-12-28"),
            ("下周的会", "2026-12-28", "2027-01-03"),
        ] {
            assert_eq!(heard(text), range(from, until), "{text}");
        }
        for text in ["", "评审会决定了什么", "十二天前的事", "几天前的事"] {
            assert_eq!(heard(text), None, "{text}");
        }
        Ok(())
    }

    #[test]
    fn days_go_back_and_forth_and_impossible_ones_are_refused() {
        for text in ["1970-01-01", "2024-02-29", "2026-12-31", "2100-03-01"] {
            assert_eq!(parse_day(text).map(format_day).as_deref(), Some(text));
        }
        for text in [
            "2026-02-29",
            "2026-13-01",
            "2026-1-2",
            "明天",
            "1969-12-31",
            "2026-10-22T09:00",
        ] {
            assert_eq!(parse_day(text), None, "{text}");
        }
    }

    #[test]
    fn what_was_ahead_becomes_what_has_happened() -> Result<(), &'static str> {
        let day = |text: &str| parse_day(text).ok_or("日期");
        let interview = Some(day("2026-10-22")?);
        let seen = |text: &str| -> Result<Option<String>, &'static str> {
            Ok(standing(interview, interview, day(text)? / DAY_MS))
        };
        assert_eq!(
            seen("2026-10-19")?.as_deref(),
            Some("将要发生（3 天后，2026-10-22）")
        );
        assert_eq!(seen("2026-10-22")?.as_deref(), Some("就在今天"));
        assert_eq!(
            seen("2026-10-23")?.as_deref(),
            Some("已经发生（1 天前，2026-10-22）")
        );
        let today = day("2026-10-23")? / DAY_MS;
        let june = Some(day("2026-06-01")?);
        assert_eq!(
            standing(june, Some(day("2026-10-13")?), today).as_deref(),
            Some("已经不成立（10 天前结束，2026-10-13）")
        );
        assert_eq!(
            standing(june, Some(day("2026-10-31")?), today).as_deref(),
            Some("现在成立（到 2026-10-31 为止）")
        );
        assert_eq!(standing(None, None, today), None);
        Ok(())
    }
}
