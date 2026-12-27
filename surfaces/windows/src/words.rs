//! 窗口里的每一句话，中文与英文。
//!
//! 产品那一块的话由后台程序用中文写好；英文界面在这里逐句换成英文，认不出的照原样显示。

use crate::daemon::Trouble;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

pub struct Words {
    pub theme: &'static str,
    pub intro: &'static str,
    pub open: &'static str,
    pub opened: &'static str,
    pub no_glit: &'static str,
    pub not_kept: &'static str,
    pub products: &'static str,
    pub sending: &'static str,
    pub nothing_sent: &'static str,
    pub fold: &'static str,
    pub unreachable: &'static str,
}

static ZH: Words = Words {
    theme: "切换深色与浅色",
    intro: "他在这台电脑上，打开你的编程工具就能说话。",
    open: "打开控制台",
    opened: "已经在浏览器里打开。",
    no_glit: "没有找到 glit，重新安装 GleanIt 再试。",
    not_kept: "外观已切换，但无法在重启后保留。",
    products: "接你的产品",
    sending: "送给编程工具的",
    nothing_sent: "还没有送出去过。",
    fold: "收起",
    unreachable: "联系不上本机的后台程序。",
};

static EN: Words = Words {
    theme: "Switch between dark and light",
    intro: "Your agent is here. Open your coding tool to talk.",
    open: "Open the console",
    opened: "Opened in your browser.",
    no_glit: "glit was not found. Reinstall GleanIt and try again.",
    not_kept: "The appearance changed, but it will not be kept after a restart.",
    products: "Connect your products",
    sending: "Sent to your coding tool",
    nothing_sent: "Nothing has been sent yet.",
    fold: "Hide",
    unreachable: "The background service on this computer is not responding.",
};

/// 后台程序写的话。`{}` 是产品名；一句说明可能由几句接成，逐句换。
const FROM_DAEMON: &[(&str, &str)] = &[
    ("没接", "Not connected"),
    ("等你同意", "Waiting for your consent"),
    ("等你登录", "Waiting for you to sign in"),
    ("对不上", "Out of step"),
    ("没办完", "Unfinished"),
    ("要重新同意", "Consent expired"),
    ("已接上", "Connected"),
    ("停用着", "Paused"),
    ("要核对", "Needs a check"),
    ("没断完", "Disconnecting"),
    ("接上", "Connect"),
    ("没有打开？再开一次", "Didn’t open? Try again"),
    ("不接了", "Cancel"),
    ("只清掉这台机器上的", "Clear only this computer"),
    ("接着接", "Continue"),
    ("重新同意", "Consent again"),
    ("断开", "Disconnect"),
    ("停用", "Pause"),
    ("恢复", "Resume"),
    ("一样", "They match"),
    ("不一样", "They differ"),
    ("打开 {}", "Open {}"),
    ("以后再核对", "Check later"),
    ("核对六位数", "Compare the six digits"),
    ("接着断开", "Finish disconnecting"),
    ("登录", "Sign in"),
    ("重新登录", "Sign in again"),
    (
        "他记得的人和事，在 {} 里也问得到；你在那边做完了什么，他也会知道。",
        "The people and things your agent remembers can also be asked about in {}, and your agent learns what you finish there.",
    ),
    (
        "你在 {} 里说过的，每条记录成为他的一条往事；那边改了删了，这里跟着变。",
        "Each record of what you said in {} becomes one of your agent’s memories; edits and deletions there follow here.",
    ),
    (
        "在浏览器打开的页面里点同意。",
        "Give your consent on the page in your browser.",
    ),
    (
        "在浏览器打开的页面里登录。",
        "Sign in on the page in your browser.",
    ),
    (
        "已经登录，还要先和你的另一台设备配对：在终端运行 glit pair。",
        "You are signed in. Pair with your other device first: run glit pair in a terminal.",
    ),
    (
        "已经登录，还差你的口令：在终端运行 glit login。",
        "You are signed in, but your passphrase is still needed: run glit login in a terminal.",
    ),
    (
        "登录失效了，要重新登录一次。",
        "Your sign-in expired. Sign in again.",
    ),
    ("要先登录账号。", "Sign in to your account first."),
    (
        "上次没有办完，接着来就行。",
        "The last attempt was not finished. Continue from there.",
    ),
    (
        "{} 的授权到期了，同意一次就接着用。",
        "Your consent for {} expired. Give it once more to carry on.",
    ),
    ("每几分钟去 {} 看一次。", "Checks {} every few minutes."),
    (
        "现在不去 {} 读，也不往那边送。",
        "Nothing is read from {} or sent there for now.",
    ),
    (
        "你在 {} 里停用了，现在什么都不送。要恢复，到那边打开。",
        "You paused this in {}, so nothing is sent. Turn it back on there to resume.",
    ),
    (
        "在 {} 那边也点一下「一样」，就开始送。",
        "Choose “They match” in {} too, and sending starts.",
    ),
    (
        "{} 上显示的数，和这里一样吗？",
        "Is the number shown in {} the same as this one?",
    ),
    (
        "打开 {} 的设置，进「GleanIt」，点「核对」。数会出现在这里。",
        "In {}, open Settings, then GleanIt, and choose the check. The number appears here.",
    ),
    (
        "{} 换过钥匙，要重新核对一次。",
        "{} changed its key, so the number must be compared again.",
    ),
    (
        "还差一步：核对过六位数才开始送。",
        "One step left: nothing is sent until the six digits have been compared.",
    ),
    (
        "断开还没有办完，这里已经不再读也不再送。",
        "Disconnecting is not finished yet. Nothing is read or sent here any more.",
    ),
    (
        "数不一样，没有接上，什么都不会送。重新核对会换一组数。",
        "The numbers differ, so nothing is connected or sent. Comparing again uses a new number.",
    ),
    (
        "登录服务没有回应，过一会儿再试。",
        "The sign-in service did not respond. Try again in a moment.",
    ),
    (
        "后台程序忙不过来，稍后再试",
        "The background service is busy. Try again in a moment.",
    ),
    (
        "十分钟里没有核对，这一次作废。要接再点一次。",
        "The numbers were not compared within ten minutes, so this attempt ended. Start again to connect.",
    ),
    (
        "浏览器回来的那一步没有接住，再点一次",
        "The step back from the browser was missed. Try once more.",
    ),
    (
        "联系不上本机的后台程序。",
        "The background service on this computer is not responding.",
    ),
    ("正在停下。", "Stopping."),
    (
        "这组数已经作废，重新核对一次。",
        "That number is no longer valid. Compare again.",
    ),
    (
        "在 {} 那边也点一下「一样」，就打开了。",
        "Choose “They match” in {} too, and it opens.",
    ),
    (
        "在一台打得开 {} 的设备上打开它，点「是我，看数字」。数会出现在这里。",
        "Open {} on a device that can already read it and choose “It’s me, show digits”. The number appears here.",
    ),
    (
        "你的 {} 加密了，只有你的设备打得开。核对过六位数，这台才能接着读。",
        "Your {} is encrypted and only your devices can open it. Compare the six digits so this computer can keep reading.",
    ),
    (
        "要彻底断开，也到 {} 的「只有你的设备能打开」里移走 GleanIt。",
        "To disconnect for good, also remove GleanIt in {} under “Only your devices can open it”.",
    ),
    (
        "数不一样，没有打开。重新核对会换一组数。",
        "The numbers differ, so nothing was opened. Comparing again uses a new number.",
    ),
    (
        "SayIt 那边没有放行，这一次作废。要打开再核对一次。",
        "SayIt did not let this computer in, so this attempt ended. Compare again to open it.",
    ),
    (
        "十分钟里已经试过三次，过一会儿再来",
        "Three attempts in ten minutes. Try again later.",
    ),
];

impl Lang {
    #[must_use]
    pub const fn words(self) -> &'static Words {
        match self {
            Self::Zh => &ZH,
            Self::En => &EN,
        }
    }

    /// 后台程序写的一句话，换成这门语言。
    #[must_use]
    pub fn daemon(self, said: &str) -> String {
        match self {
            Self::Zh => String::from(said),
            Self::En => to_english(said).unwrap_or_else(|| String::from(said)),
        }
    }

    #[must_use]
    pub fn trouble(self, trouble: &Trouble) -> String {
        match trouble {
            Trouble::Unreachable => String::from(self.words().unreachable),
            Trouble::Refused { code, detail } if detail.is_empty() => match self {
                Self::Zh => format!("后台程序拒绝了这次请求（{code}）。"),
                Self::En => format!("The background service refused this request ({code})."),
            },
            Trouble::Refused { detail, .. } => self.daemon(detail),
        }
    }

    #[must_use]
    pub fn last_sent(self, ago: &str) -> String {
        match self {
            Self::Zh => format!("看上次送给编程工具的原样（{ago}）"),
            Self::En => format!("See exactly what was last sent ({ago})"),
        }
    }

    #[must_use]
    pub fn of_product(self, name: &str, label: &str) -> String {
        match self {
            Self::Zh => format!("{name}：{label}"),
            Self::En => format!("{name}: {label}"),
        }
    }

    /// 离现在多久，写法与控制台一致。`offset_ms` 是本地时间比世界时快多少。
    #[must_use]
    pub fn ago(self, then_ms: i64, now_ms: i64, offset_ms: i64) -> String {
        const MINUTE: i64 = 60_000;
        const HOUR: i64 = 60 * MINUTE;
        const DAY: i64 = 24 * HOUR;
        let elapsed = now_ms - then_ms;
        let (then_day, today) = (
            (then_ms + offset_ms).div_euclid(DAY),
            (now_ms + offset_ms).div_euclid(DAY),
        );
        let days = today - then_day;
        let zh = self == Self::Zh;
        if elapsed < MINUTE {
            return String::from(if zh { "刚刚" } else { "just now" });
        }
        if elapsed < HOUR {
            let n = elapsed / MINUTE;
            return if zh {
                format!("{n} 分钟前")
            } else {
                format!("{n} min ago")
            };
        }
        match days {
            ..=0 => {
                let n = elapsed / HOUR;
                if zh {
                    format!("{n} 小时前")
                } else {
                    format!("{n} h ago")
                }
            }
            1 => String::from(if zh { "昨天" } else { "yesterday" }),
            2..=30 if zh => format!("{days} 天前"),
            2..=30 => format!("{days} days ago"),
            _ => date(then_day),
        }
    }
}

/// 从 1970-01-01 起的第几天，写成年月日。
fn date(day: i64) -> String {
    let shifted = day + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn to_english(said: &str) -> Option<String> {
    let name = ["JellIt", "SayIt"]
        .into_iter()
        .find(|name| said.contains(name))
        .unwrap_or_default();
    let plain = if name.is_empty() {
        String::from(said)
    } else {
        said.replace(name, "{}")
    };
    let mut rest = plain.as_str();
    let mut out: Vec<&str> = Vec::new();
    while !rest.is_empty() {
        let (zh, en) = FROM_DAEMON
            .iter()
            .filter(|(zh, _)| rest.starts_with(zh))
            .max_by_key(|(zh, _)| zh.len())?;
        out.push(en);
        rest = &rest[zh.len()..];
    }
    Some(out.join(" ").replace("{}", name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    #[test]
    fn time_reads_like_the_console() {
        for (seconds, zh, en) in [
            (10, "刚刚", "just now"),
            (300, "5 分钟前", "5 min ago"),
            (3 * 3600, "3 小时前", "3 h ago"),
            (9 * 3600, "昨天", "yesterday"),
            (5 * 86_400, "5 天前", "5 days ago"),
            (60 * 86_400, "2026-11-16", "2026-11-16"),
        ] {
            let then = (NOW - seconds) * 1000;
            assert_eq!(Lang::Zh.ago(then, NOW * 1000, 0), zh);
            assert_eq!(Lang::En.ago(then, NOW * 1000, 0), en);
        }
        // 八个小时的时差把「昨天」挪回今天。
        let then = (NOW - 9 * 3600) * 1000;
        assert_eq!(Lang::Zh.ago(then, NOW * 1000, 8 * 3_600_000), "9 小时前");
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(19_782), "2024-02-29");
    }

    #[test]
    fn joined_notes_become_english_sentence_by_sentence() {
        assert_eq!(
            Lang::En.daemon(
                "你在 SayIt 里说过的，每条记录成为他的一条往事；那边改了删了，这里跟着变。要先登录账号。"
            ),
            "Each record of what you said in SayIt becomes one of your agent’s memories; edits and deletions there follow here. Sign in to your account first."
        );
        assert_eq!(Lang::En.daemon("打开 JellIt"), "Open JellIt");
        assert_eq!(Lang::En.daemon("别的话"), "别的话");
        assert_eq!(Lang::Zh.daemon("已接上"), "已接上");
    }

    /// 后台程序改了产品那一块的话，这里要跟着改。
    #[test]
    fn every_line_the_daemon_writes_for_products_has_english() {
        let source = include_str!("../../../crates/gleanit-daemon/src/product_desk.rs");
        let from = source.find("fn product_row").unwrap_or_default();
        let to = source.find("界面上按了一个按钮").unwrap_or_default();
        let row = &source[from..to];
        let from = source.find("fn before_login").unwrap_or_default();
        let to = source.find("fn account_state").unwrap_or_default();
        let mut seen = 0;
        for text in row
            .split('"')
            .chain(source[from..to].split('"'))
            .skip(1)
            .step_by(2)
        {
            if text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
                let said = text.replace("{name}", "JellIt");
                assert_ne!(Lang::En.daemon(&said), said);
                seen += 1;
            }
        }
        assert!(seen > 40, "only {seen}");
    }

    #[test]
    fn troubles_say_what_happened() {
        assert_eq!(
            Lang::Zh.trouble(&Trouble::Unreachable),
            "联系不上本机的后台程序。"
        );
        let refused = Trouble::Refused {
            code: String::from("X"),
            detail: String::new(),
        };
        assert_eq!(Lang::Zh.trouble(&refused), "后台程序拒绝了这次请求（X）。");
    }
}
