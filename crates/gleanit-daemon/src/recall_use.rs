//! 每条往事上一次派上用场是哪天。只记在这台机器上，用来让长期没用到的往事在自动带入时往后排。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use gleanit_ewave::RecallUse;

const FILE: &str = "recall/last_used.json";
const DAY_MS: u64 = 24 * 60 * 60 * 1_000;

static LOCK: Mutex<()> = Mutex::new(());

/// 读出记录；还没有的话从现在记起，已有的往事不会一上来就算闲置。
pub(crate) fn load(home: &Path, now_ms: u64) -> RecallUse {
    fs::read(home.join(FILE))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_else(|| RecallUse {
            since_ms: now_ms,
            ..RecallUse::default()
        })
}

/// 记下这几条刚派上用场。同一条一天只写一次；`known` 里已经没有的编号一并清掉。
pub(crate) fn note(home: &Path, ids: &[String], known: &BTreeSet<String>, now_ms: u64) {
    let _held = LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut used = load(home, now_ms);
    let mut changed = used.since_ms == now_ms;
    for id in ids {
        let last = used.last_used_ms.entry(id.clone()).or_insert(0);
        if *last / DAY_MS != now_ms / DAY_MS {
            *last = now_ms;
            changed = true;
        }
    }
    if !changed {
        return;
    }
    used.last_used_ms.retain(|id, _| known.contains(id));
    let written = serde_json::to_vec(&used)
        .map_err(|e| e.to_string())
        .and_then(|bytes| {
            crate::daemon::write_private_file(&home.join(FILE), &bytes).map_err(|e| e.to_string())
        });
    if let Err(error) = written {
        eprintln!("gleanitd recall: 没能记下哪些往事派上了用场: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::{DAY_MS, load, note};

    #[test]
    fn each_memory_is_noted_once_a_day_and_dropped_when_it_is_gone()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let home = std::env::temp_dir().join(format!("glit-use-{}", uuid::Uuid::new_v4()));
        let known = ["a", "b"].map(String::from).into();
        let start = 1_000 * DAY_MS;
        note(&home, &[String::from("a")], &known, start + 1);
        note(&home, &[String::from("a")], &known, start + 2);
        let used = load(&home, start + 3);
        assert_eq!(used.since_ms, start + 1, "从第一次记起");
        assert_eq!(used.last_used_ms["a"], start + 1, "同一天不重复写");
        let left = [String::from("b")].into();
        note(&home, &[String::from("b")], &left, start + DAY_MS);
        let used = load(&home, start + DAY_MS);
        assert_eq!(used.last_used_ms.keys().collect::<Vec<_>>(), ["b"]);
        std::fs::remove_dir_all(&home)?;
        Ok(())
    }
}
