//! 命令行说给人听的话：把内部状态与错误换成中文，并说下一步怎么办。
//! 内部的原话留在括号里，反馈时能带上。`--json` 与退出码不经过这里。

use gleanit_types::GleanItError;

use crate::product_connections::View;

/// 出错时用户正在做的事，决定下一步说什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum During {
    Login,
    Pair,
    Other,
}

impl During {
    #[must_use]
    pub fn of(command: &str) -> Self {
        match command {
            "login" => Self::Login,
            "pair" => Self::Pair,
            _ => Self::Other,
        }
    }
}

type Words = &'static [(&'static [&'static str], &'static str)];

/// 只在配对时才有的情形，先于通用的那张表。
const PAIR: Words = &[
    (
        &[
            "FingerprintMismatch",
            "fingerprint changed",
            "confirmation rejected",
        ],
        "指纹对不上，没有批准。把新设备屏幕上的完整指纹重新核对一遍；还是对不上就别批准，取消它：glit pair cancel",
    ),
    (
        &["different pairing already pending"],
        "这台设备上还有一次配对没办完。看进度：glit pair status；不要它了：glit pair cancel",
    ),
    (
        &["adoption already pending", "adoption_awaiting_pin", "ACK "],
        "上一次配对接到一半。接着办：glit pair resume",
    ),
    (
        &["no pairing"],
        "现在没有在进行的配对。在已经有他的设备上开一份邀请：glit pair start --out invite.json",
    ),
    (
        &["not an offered pairing"],
        "批准要在开邀请的那台设备上做，不在这一台",
    ),
    (
        &["already using this Agent", "already in target Agent"],
        "这台设备上已经是他了，不用再配对",
    ),
    (
        &["pairing cancelled", "pairing revoked"],
        "这次配对已经取消。重新开一份邀请：glit pair start --out invite.json",
    ),
    (
        &["JoinRequired", "approval_pending"],
        "新设备还没有读入邀请。到新设备上运行：glit pair join --invitation <邀请文件>",
    ),
    (
        &["approval_required"],
        "还没有批准。核对过指纹再运行：glit pair approve --fingerprint <完整指纹>",
    ),
    (
        &["submitted device was replaced", "joined device changed"],
        "这份邀请已经被另一台设备用了。在旧设备上重新开一份：glit pair start --out invite.json",
    ),
    (&["device already inactive"], "这台设备之前已经移除了"),
    (
        &["pairing_required", "not an active member"],
        "这台设备自己还没有配对，不能替别的设备办。先在已经有他的设备上开邀请，再在这里运行：glit pair join --invitation <邀请文件>",
    ),
    (
        &[
            "invitation authority mismatch",
            "invitation deployment differs",
            "pair authority or owner mismatch",
        ],
        "两台设备登录的不是同一个账号。用同一个账号运行 glit login，再来一次",
    ),
    (
        &["Expired", "expired", "NotFound"],
        "这份邀请过期了，10 分钟内有效。在旧设备上重新开一份：glit pair start --out invite.json",
    ),
    (
        &[
            "invalid invitation",
            "invitation too large",
            "InvitationMismatch",
            "invitation signature",
        ],
        "这份邀请读不出来，多半没有拷全。把邀请文件重新拷一遍；还不行就在旧设备上重新开一份：glit pair start --out invite.json",
    ),
    (
        &["checkpoint_conflict", "Conflict", "registry conflict"],
        "设备名单刚变过，这份邀请用不了了。在旧设备上重新开一份：glit pair start --out invite.json",
    ),
    (
        &[
            "waiting_direct",
            "waiting for DirectIp",
            "direct path",
            "keys dial",
            "keys readiness",
            "keys read timeout",
        ],
        "两台设备还没有直接连上。让两台都开着、能上网，再运行：glit pair resume",
    ),
];

const COMMON: Words = &[
    (
        &["login already pending", "session Busy"],
        "上一次登录还没结束。先取消它：glit login --cancel，再运行 glit login",
    ),
    (
        &["busy or stopped"],
        "后台程序正忙着上一件事。等几秒再来一次",
    ),
    (
        &["invalid login operation", "operation cancelled"],
        "这次登录已经取消了。再来一次：glit login",
    ),
    (
        &["callback listener", "callback IO"],
        "这台设备上开不了接登录结果的本机端口。再来一次：glit login",
    ),
    (
        &["AccountDeleted"],
        "这个账号已经注销。换一个账号登录：glit login",
    ),
    (
        &["RateLimited"],
        "问得太勤，服务器让缓一缓。过几分钟再来一次",
    ),
    (
        &[
            "Transport",
            "transport_failed",
            "Unavailable",
            "registry unavailable",
            "InvalidDiscovery",
            "invalid_discovery",
        ],
        "连不上 GleanIt 的服务器。看看网络，再来一次",
    ),
    (
        &[
            "auth_required",
            "AuthRequired",
            "TokenRejected",
            "UserinfoRejected",
            "registry access",
            "Forbidden",
            "did not authorize",
            "ScopeMissing",
            "scope missing",
            "account pin unavailable",
        ],
        "没有登录，或者登录失效了。登录：glit login",
    ),
    (
        &["profile mismatch", "ProfileMismatch"],
        "这台设备已经连着另一个服务器，不能换成你给的这个。不带服务器参数再来一次：glit login",
    ),
    (
        &[
            "Integrity",
            "integrity",
            "Mismatch",
            "mismatch",
            "PinConflict",
            "corrupt",
        ],
        "这台设备上存着的登录信息和服务器对不上。先更新到最新版再试；还是这样就把这句话带给我们：glit feedback",
    ),
    (
        &[
            "Storage",
            "storage",
            "read failed",
            "directory",
            "state unavailable",
        ],
        "这台设备上读写不了登录信息。看看磁盘空间和数据目录的权限（默认在 ~/.gleanit）",
    ),
    (&["stopped"], "后台程序正在停下。重新启动：glit up"),
];

fn is_chinese(text: &str) -> bool {
    text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// 系统报的英文换成中文（Windows 的系统报错本来就跟随系统语言）。
fn system_words(text: &str) -> String {
    [
        ("No such file or directory", "没有这个文件或目录"),
        ("Permission denied", "没有权限"),
        ("No space left on device", "磁盘满了"),
        ("Read-only file system", "这里只能读，不能写"),
        ("Is a directory", "这是一个目录"),
        ("Not a directory", "这不是目录"),
        ("File exists", "已经有同名的文件"),
        ("Connection refused", "没有回应"),
        ("Resource temporarily unavailable", "等太久了"),
    ]
    .iter()
    .fold(text.to_owned(), |said, (from, to)| said.replace(from, to))
}

/// 出错时给人看的那一句。已经是中文的直接用；内部的说法换成人话和下一步，原话留在括号里。
#[must_use]
pub fn failure(during: During, error: &GleanItError) -> String {
    let raw = error.to_string();
    // 每过一层就多一个「account 」，不说给人听。
    let detail = error
        .detail()
        .unwrap_or(&raw)
        .trim_start_matches("account ");
    if is_chinese(detail) {
        let said = system_words(detail);
        return match error {
            GleanItError::VerificationFailed { .. } => format!("验收没有通过：{said}"),
            GleanItError::ConscienceViolation { .. } => format!("这一项受保护，不能这样改：{said}"),
            GleanItError::SandboxViolation { .. } => format!("隔离环境拦下了这一步：{said}"),
            _ => said,
        };
    }
    let look = |table: Words| {
        table
            .iter()
            .find(|(keys, _)| keys.iter().any(|key| detail.contains(key)))
            .map(|(_, said)| *said)
    };
    let said = (during == During::Pair)
        .then(|| look(PAIR))
        .flatten()
        .or_else(|| look(COMMON))
        .unwrap_or(match during {
            During::Login => "登录没成。再来一次：glit login",
            During::Pair => "配对没成。看进度：glit pair status",
            During::Other => "这一步没做成。再来一次；还是不行就告诉我们：glit feedback",
        });
    format!("{said}（{}）", system_words(detail))
}

/// 账号现在怎样。
#[must_use]
pub fn account(state: &str, signed_in_before: bool) -> String {
    match state {
        "auth_required" if signed_in_before => "登录失效了。重新登录：glit login",
        "auth_required" => "没登录，只在这台设备上。想在别的设备上也有他：glit login",
        "cancelled" => "上次登录没办完。再来一次：glit login",
        "cancelled_outcome_unknown" => {
            "上次登录取消得晚了一点，不知道登记上没有。再登录一次就清楚：glit login"
        }
        "cancelled_post_acknowledged" => {
            "上次登录取消时，这台设备已经登记上了。接着登录：glit login"
        }
        "unavailable" => "连不上，稍后会自己再试",
        "root_unlock_required" => "等你输口令：glit login",
        "pairing_required" => "已登录，等着和你的另一台设备配对：glit pair",
        "adoption_awaiting_pin" => "配对还差最后一步：glit pair resume",
        "login_pending" => "正在等你在浏览器里登录",
        "registration_required" => "已登录，还差登记这台设备：glit login --retry",
        "registry_active" => "已登录",
        "not_member" => "已登录，这台设备还没配对：glit pair",
        "revoked" => "这台设备已经被移除",
        other => return format!("正在处理（{other}）"),
    }
    .into()
}

/// 配对走到哪一步、接下来在哪台设备上做什么。
#[must_use]
pub fn pairing(state: &str, minutes_left: u64) -> String {
    match state {
        "idle" => {
            "现在没有在进行的配对。加一台设备，先在已经有他的设备上运行：glit pair start --out invite.json"
        }
        "invitation_pending" => "邀请还没有送到服务器。再运行一次：glit pair start --out invite.json",
        "invitation_ready" => {
            return format!(
                "邀请开好了，还有 {minutes_left} 分钟有效。把邀请文件传到新设备，在新设备上运行：glit pair join --invitation <邀请文件>"
            );
        }
        "join_pending" => "加入的请求还没有送到服务器。再送一次：glit pair resume",
        "approval_pending" => {
            "等旧设备批准。核对两台设备上的指纹，每一位都一样，就在旧设备上运行：glit pair approve --fingerprint <完整指纹>\n批准之后，在新设备上运行：glit pair resume"
        }
        "waiting_direct" => {
            "两台设备还没有直接连上。让两台都开着、能上网，再运行一次：glit pair resume"
        }
        "add_pending" | "add_confirmed" => "正在把新设备记进名单。接着办：glit pair resume",
        "approved" => "批准好了。回到新设备上运行：glit pair resume",
        "adoption_prepared" | "adoption_awaiting_pin" => {
            "他的东西已经传到这台设备，还差换上。接着办：glit pair resume"
        }
        "ack_pending" => {
            "这台设备已经能用了，还差告诉旧设备一声。两台都开着时运行：glit pair resume"
        }
        "paired" => "配对好了，两台设备以后自己同步。看连得怎么样：glit nodes",
        "cancelled" => "这次配对取消了。重新开始：glit pair start --out invite.json",
        "expired" => "这份邀请过期了。在旧设备上重新开一份：glit pair start --out invite.json",
        "revoked" => "这台设备已经移除，往后的内容不会再传给它",
        other => return format!("正在处理（{other}）。过一会儿看进度：glit pair status"),
    }
    .into()
}

/// SayIt、JellIt 的连接现在怎样。
#[must_use]
pub fn product(view: &View, (name, command): (&str, &str)) -> String {
    match view.state.as_str() {
        "not_connected" if command == "sayit" => {
            format!("还没有接上 {name}。接上：glit sayit connect --all-projects")
        }
        "not_connected" => format!("还没有接上 {name}。接上：glit {command} connect"),
        "active" => format!("已经接上 {name}。现在就取一次：glit {command} pull"),
        "pending" if view.cancellable => {
            format!("上次没有接完。把同一条命令再运行一次就能接着办；不接了：glit {command} cancel")
        }
        "pending" => String::from("上次没有接完。把同一条命令再运行一次就能接着办"),
        "pending_revoke" => format!("断开还没有办完。再运行一次：glit {command} disconnect"),
        "cancelled" => format!("已经取消，没有接上 {name}"),
        "needs_reauth" => {
            format!("{name} 的授权过期了。重新授权：glit {command} reauthorize")
        }
        "revocation_confirmed_cleanup_pending" => format!(
            "{name} 那边已经断开，这台设备上还没有清完。再运行一次：glit {command} disconnect"
        ),
        "revoked" => format!("已经和 {name} 断开"),
        other => format!("正在处理（{other}）。过一会儿再看：glit {command} status"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(during: During, detail: &str) -> String {
        failure(
            during,
            &GleanItError::StorageError {
                detail: detail.into(),
            },
        )
    }

    #[test]
    fn login_failures_say_what_to_do_and_keep_the_code() {
        assert_eq!(
            said(During::Login, "account 登录超时，请重新运行 `glit login`"),
            "登录超时，请重新运行 `glit login`"
        );
        // 断网时后台程序给的就是这一句。
        let offline = said(During::Login, "account account session OAuth(Transport)");
        assert!(offline.starts_with("连不上"), "{offline}");
        assert!(offline.ends_with("（session OAuth(Transport)）"));
        assert!(said(During::Login, "account account login already pending").contains("--cancel"));
        assert!(said(During::Login, "account account busy or stopped").starts_with("后台程序正忙"));
        assert!(said(During::Login, "account metadata Integrity").starts_with("这台设备上存着"));
        assert!(said(During::Login, "account account session Storage").contains("磁盘空间"));
        assert!(said(During::Login, "something new").starts_with("登录没成"));
    }

    #[test]
    fn pairing_failures_name_the_device_and_the_next_command() {
        for (detail, wants) in [
            ("account account invalid invitation", "没有拷全"),
            ("account account metadata FingerprintMismatch", "指纹对不上"),
            ("account account metadata Expired", "过期"),
            ("account account no pairing", "glit pair start"),
            ("account account metadata Transport", "连不上"),
            ("account account auth_required", "glit login"),
            ("something new", "glit pair status"),
        ] {
            let words = said(During::Pair, detail);
            assert!(words.contains(wants), "{detail}: {words}");
        }
    }

    #[test]
    fn system_errors_and_every_state_are_chinese() {
        assert_eq!(
            said(
                During::Other,
                "打开日志失败: Permission denied (os error 13)"
            ),
            "打开日志失败: 没有权限 (os error 13)"
        );
        for state in [
            "idle",
            "invitation_ready",
            "approval_pending",
            "paired",
            "not yet known",
        ] {
            assert!(is_chinese(&pairing(state, 9)), "{state}");
            assert!(is_chinese(&account(state, false)), "{state}");
        }
    }
}
