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

#[cfg(test)]
mod tests {
    use super::{DAY_MS, format_day, parse_day, standing};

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
