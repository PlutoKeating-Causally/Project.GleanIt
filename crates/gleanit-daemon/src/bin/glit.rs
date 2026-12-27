#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! `glit` — GleanIt 唯一简写终端命令行入口（自动本地 IPC 薄客户端切换，杜绝 `SQLITE_BUSY`）。

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use gleanit_daemon::cli_words::{self, During};
use gleanit_daemon::host_connect::{
    ClaudeCodeTarget, StatusLineOutcome, connect_claude_code, disconnect_claude_code,
    doctor_claude_code,
};
use gleanit_daemon::host_hook::{HOST_CLAUDE_CODE, run_hook, run_status_line};
use gleanit_daemon::{
    DelegateRunRequest, IpcClient, IpcRequest, IpcResponse, export_offline_or_via_ipc,
    resolve_gleanit_home, restore_offline,
};
use gleanit_harness::{
    CodingAgentKind, DiscoveryConfig, discover_coding_agents, discover_coding_agents_patiently,
};
use gleanit_kernel::CleanRoomVerifierDag;
use gleanit_sandbox::SandboxCommand;
use gleanit_spine::ZipExportOptions;
use gleanit_types::{DeviceId, GleanItError, Result};

const VERSION_BANNER: &str = concat!("glit (GleanIt CLI) ", env!("CARGO_PKG_VERSION"));

const USAGE_TEXT: &str = "\
用法：
  glit <命令> [选项]

命令：
  up          启动后台程序，等它就绪；--foreground 留在这个终端里跑
  install     登记一份解好包的程序（安装包自己会调用，平时用不到）
  uninstall   撤下登录自启和编程工具里的接入，停掉后台程序；记忆留着
              （Windows 与 macOS 用；Linux 用 install.sh --uninstall）
  connect     接上本机的编程工具（Claude Code、Codex、OpenCode、DeepSeek Harness）；
              --undo 撤下；--profile <名字> 指定 DeepSeek Harness 的配置（默认 web）
  doctor      逐个检查编程工具：他的核心、往事和新事传不传得到
  down        停下后台程序
  open        打开控制台（没有桌面时印出地址）
  feedback    说说用得怎么样：在浏览器里打开匿名表单，这个命令自己什么都不发
  status      看后台程序、记录、账号、别的设备和上次回想
  agents      看本机装了哪些编程工具
  delegate    把一件事交给本机的编程工具，在独立的工作目录里做，做完自动验收：
              glit delegate --workspace <目录> \"要做的事\"；
              --verifier-suite <目录> 与 --verifier-cmd <命令> 指定怎么验收
  export      导出能直接读的 Markdown 和恢复包：glit export <文件.zip>；设了口令才能完整恢复；
              --readable-only 只要能读的；--no-sealed-spine 不带加密的原始记录；
              --passphrase-stdin 从标准输入读口令
  import      把导出恢复进一个空的数据目录（会问导出时的口令）：glit import <文件.zip>；
              --open 不用口令，凭公开格式重新开始；--passphrase-stdin 从标准输入读口令
  approve     列出等你决定的事；approve <编号> 同意，加 --deny 不要
  identity    看他的名字和自述，这两样都由他自己写
  bring       带进笔记、编程工具的规则文件、对话导出和角色卡，成为往事：glit bring <文件或目录>；
              --about-me 归到「关于我」；
              --undo <批次> 撤回一整批；--watch <目录> 一直看着一个笔记目录，--unwatch <目录> 停止；
              --before-pairing 带进这台设备配对之前自己记下的
  source      他查得到、但不算他的记忆的外部资料：笔记文件夹、订阅或站点地图、Notion 页面（只读）
  reflect     让他现在就回想一次最近的相处（平时你不在时他自己会做）；
              --quiet 不让他先开口，--speak-first 恢复；
              --explore 让他去读一件自己好奇的事（只读）；
              --quiet-hours 23-8 这段时间不打扰，off 取消；
              --show-sent 看上次送给模型的原样
  login       用浏览器登录；--status 看登录状态，--cancel 取消，全部选项见 glit login --help
  pair        加设备、移除设备（start、join、approve、status、resume、cancel、revoke），
              步骤见 glit pair --help
  nodes       看有哪些设备、连得怎么样
  sayit       读你在 SayIt 里的记录：connect --projects <编号,编号>（或 --all-projects）、
              reauthorize 重新授权、status、pull 现在取一次、giving 看会交过去什么、link 核对六位数、
              cancel 放弃没接完的、disconnect 断开（--local 只清掉这台设备上的）；
              connect 加 --give-back，把他记得的也交给 SayIt
  jellit      把他记得的交给 JellIt，再读回做成了什么：connect、link 核对六位数、giving 看会交过去什么、
              pull 现在取一次、status、reauthorize 重新授权、cancel 放弃没接完的、
              disconnect 断开（--local 只清掉这台设备上的）

由编程工具自己调用，平时用不到：
  hook        编程工具的钩子入口：从标准输入读事件，出什么问题都不挡路
  mcp         编程工具会话里的工具通道（标准输入输出上的 MCP）
  statusline  编程工具状态栏里的那一行

大多数命令能加 --home <目录>，指定数据目录（默认 ~/.gleanit，Windows 在 %LOCALAPPDATA%\\GleanIt）。
status、doctor、agents、nodes、delegate、login、pair 能加 --json，输出给程序读。
某个命令的说明：glit <命令> --help
";

fn locate_gleanitd_binary() -> PathBuf {
    if let Some(env_bin) = std::env::var_os("GLEANIT_DAEMON_BIN")
        && !env_bin.is_empty()
    {
        return PathBuf::from(env_bin);
    }
    if let Ok(curr) = std::env::current_exe()
        && let Some(dir) = curr.parent()
    {
        let name = if cfg!(windows) {
            "gleanitd.exe"
        } else {
            "gleanitd"
        };
        let sibling = dir.join(name);
        if sibling.is_file() {
            return sibling;
        }
        if let Some(parent_dir) = dir.parent() {
            let parent_sibling = parent_dir.join(name);
            if parent_sibling.is_file() {
                return parent_sibling;
            }
        }
    }
    PathBuf::from("gleanitd")
}

/// `glit up` 等守护进程就绪的上限。
const UP_READY_TIMEOUT: Duration = Duration::from_secs(30);

fn say_ready(said: &str, pid: u32) {
    println!("{said}（进程 {pid}）");
    println!(
        "打开你的编程工具就能用。还没接上就执行 `glit connect`；想看看他记了什么，用 `glit open`。"
    );
}

fn run_up(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut foreground = false;
    let mut upstream_url: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--foreground" => foreground = true,
            "--home" => {
                let v = parse_flag_value(args, &mut i, "--home")?;
                home = Some(PathBuf::from(v));
            }
            "--upstream-url" => {
                let v = parse_flag_value(args, &mut i, "--upstream-url")?;
                upstream_url = Some(v.clone());
            }
            other => {
                return Err(usage_error("up", &format!("不认识 {other}")));
            }
        }
        i += 1;
    }

    let glit_home = resolve_gleanit_home(home);
    if let Some(client) = IpcClient::connect_from_home(&glit_home)?
        && let Ok(IpcResponse::Status(st)) = client.call(&IpcRequest::Status)
    {
        say_ready("后台程序已经在运行", st.pid);
        return Ok(());
    }

    if foreground {
        let mut daemon = Command::new(locate_gleanitd_binary());
        daemon.arg("--home").arg(&glit_home);
        if let Some(u) = upstream_url {
            daemon.arg("--upstream-url").arg(u);
        }
        let ended = daemon.status().map_err(|e| GleanItError::StorageError {
            detail: format!("后台程序启动不了：{e}。重新安装一次 GleanIt 再试"),
        })?;
        if !ended.success() {
            return Err(GleanItError::StorageError {
                detail: format!("后台程序没有正常结束（{ended}），原因在上面几行"),
            });
        }
        return Ok(());
    }

    // 安装器装好了管这个家目录的用户服务时，交给服务去起：自己另起一个不归服务管的进程，
    // 升级后服务起的新版本拿不到锁，机器上就一直跑着旧版本。
    if upstream_url.is_none()
        && let Some(how) = start_user_service(&glit_home)
    {
        let deadline = Instant::now() + UP_READY_TIMEOUT;
        while Instant::now() < deadline {
            if let Some(client) = IpcClient::connect_from_home(&glit_home)?
                && let Ok(IpcResponse::Status(st)) = client.call(&IpcRequest::Status)
            {
                say_ready(&format!("后台程序启动好了，由{how}管着"), st.pid);
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        return Err(GleanItError::StorageError {
            detail: format!(
                "{how}已经去启动了，但 {} 秒内后台程序没有就绪。看原因：{}",
                UP_READY_TIMEOUT.as_secs(),
                if cfg!(target_os = "macos") {
                    "launchctl print gui/$(id -u)/org.gleanit.daemon"
                } else {
                    "journalctl --user -u gleanitd"
                }
            ),
        });
    }

    let run_dir = glit_home.join("run");
    fs::create_dir_all(&run_dir).map_err(|e| GleanItError::StorageError {
        detail: format!("建不了目录 {}：{e}", run_dir.display()),
    })?;
    let log_file_path = run_dir.join("daemon.log");
    let stdout_log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file_path)
        .map_err(|e| GleanItError::StorageError {
            detail: format!("写不了日志 {}：{e}", log_file_path.display()),
        })?;
    let logged_before = fs::metadata(&log_file_path).map_or(0, |log| log.len());
    let stderr_log = stdout_log
        .try_clone()
        .map_err(|e| GleanItError::StorageError {
            detail: format!("写不了日志 {}：{e}", log_file_path.display()),
        })?;

    let daemon_bin = locate_gleanitd_binary();
    let mut cmd = Command::new(&daemon_bin);
    cmd.arg("--home")
        .arg(&glit_home)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_log))
        .stderr(Stdio::from(stderr_log));
    if let Some(u) = upstream_url {
        cmd.arg("--upstream-url").arg(u);
    }

    let mut child = cmd.spawn().map_err(|e| GleanItError::StorageError {
        detail: format!(
            "后台程序启动不了（{}）：{e}。重新安装一次 GleanIt 再试",
            daemon_bin.display()
        ),
    })?;

    // 接了账号的后台程序要先起组网节点才开本地接口，真实网络上要好几秒。
    let deadline = Instant::now() + UP_READY_TIMEOUT;
    while Instant::now() < deadline {
        if let Some(client) = IpcClient::connect_from_home(&glit_home)?
            && let Ok(IpcResponse::Status(st)) = client.call(&IpcRequest::Status)
        {
            say_ready("后台程序启动好了", st.pid);
            return Ok(());
        }
        if let Ok(Some(_)) = child.try_wait() {
            // 日志是接着写的，只说这一次的最后一句。
            let log = fs::read(&log_file_path).unwrap_or_default();
            let this_time = usize::try_from(logged_before)
                .ok()
                .and_then(|start| log.get(start..))
                .unwrap_or_default();
            let this_time = String::from_utf8_lossy(this_time);
            let why = this_time
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("它没有留下原因");
            return Err(GleanItError::StorageError {
                detail: format!(
                    "后台程序没能启动：{why}\n完整日志：{}",
                    log_file_path.display()
                ),
            });
        }
        thread::sleep(Duration::from_millis(25));
    }

    Err(GleanItError::StorageError {
        detail: format!(
            "等了 {} 秒，后台程序还没有就绪。看原因：{}",
            UP_READY_TIMEOUT.as_secs(),
            log_file_path.display()
        ),
    })
}

/// 安装器写下的 systemd 单元里管的是不是这个家目录。
fn systemd_unit_manages(unit: &str, glit_home: &Path) -> bool {
    let want = format!("Environment=GLEANIT_HOME={}", glit_home.display());
    unit.lines().any(|line| line.trim() == want)
}

/// 安装器写下的 launchd 用户代理里管的是不是这个家目录。
fn launchd_plist_manages(plist: &str, glit_home: &Path) -> bool {
    let want = format!(
        "<key>GLEANIT_HOME</key><string>{}</string>",
        glit_home.display()
    );
    plist.contains(&want)
}

use gleanit_install::LAUNCHD_LABEL;

/// 有管这个家目录的用户服务就让服务起守护进程，返回用的是哪一个；没有或起不来时返回 `None`。
fn start_user_service(glit_home: &Path) -> Option<&'static str> {
    if std::env::var("GLIT_NO_USER_SERVICE").ok().as_deref() == Some("1") {
        return None;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    if cfg!(target_os = "linux") {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map_or_else(|| home.join(".config"), PathBuf::from);
        let unit = fs::read_to_string(config.join("systemd/user/gleanitd.service")).ok()?;
        if !systemd_unit_manages(&unit, glit_home) {
            return None;
        }
        let started = Command::new("systemctl")
            .args(["--user", "start", "gleanitd.service"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        return started.then_some("系统的用户服务（systemd）");
    }
    if cfg!(target_os = "macos") {
        let plist_path = home.join(format!("Library/LaunchAgents/{LAUNCHD_LABEL}.plist"));
        let plist = fs::read_to_string(&plist_path).ok()?;
        if !launchd_plist_manages(&plist, glit_home) {
            return None;
        }
        let uid = Command::new("id").arg("-u").output().ok()?;
        let uid = String::from_utf8_lossy(&uid.stdout).trim().to_owned();
        let target = format!("gui/{uid}/{LAUNCHD_LABEL}");
        let quiet = |args: &[&str]| {
            Command::new("launchctl")
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        // 没加载过就先加载（RunAtLoad 会顺带起来），已加载就踢一下。
        let started =
            quiet(&["kickstart", &target]) || quiet(&["load", &plist_path.to_string_lossy()]);
        return started.then_some("登录自启（launchd）");
    }
    None
}

fn console_url(addr: std::net::SocketAddr) -> String {
    format!("http://{addr}/")
}

/// 安装包把控制台的静态资源放在可执行文件旁的 `web/`；源码构建（`target/debug`）默认没有。
/// 只用于在打印控制台地址时给出诚实的说明，绝不阻断。
fn bundled_surface_available() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("web").join("index.html")))
        .is_some_and(|index| index.is_file())
}

/// 是否存在可用图形会话；无桌面（SSH/容器/CI）时只打印 URL，绝不尝试拉起浏览器。
fn desktop_session_available() -> bool {
    if cfg!(target_os = "linux") {
        std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
    } else {
        true
    }
}

/// 返回平台默认浏览器启动器；`GLIT_NO_BROWSER=1` 强制只打印 URL（测试与无头环境）。
fn browser_opener() -> Option<(&'static str, &'static [&'static str])> {
    if std::env::var("GLIT_NO_BROWSER").ok().as_deref() == Some("1") || !desktop_session_available()
    {
        return None;
    }
    #[cfg(target_os = "linux")]
    {
        Some(("xdg-open", &[]))
    }
    #[cfg(target_os = "macos")]
    {
        Some(("open", &[]))
    }
    #[cfg(target_os = "windows")]
    {
        Some(("rundll32", &["url.dll,FileProtocolHandler"]))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// 用默认浏览器打开一个地址；没有桌面、打不开都回 false，由调用方把地址印出来。
fn launch_browser(url: &str) -> bool {
    let Some((program, leading)) = browser_opener() else {
        return false;
    };
    // 浏览器启动器会继承并长期持有父进程的标准流：不重定向的话，
    // `glit open | tail`、CI 日志采集或脚本调用都会被挂住（实测可挂 5 分钟以上）。
    let spawned = Command::new(program)
        .args(leading)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match spawned {
        Ok(mut child) => {
            // 启动器可能长时间驻留（例如已运行的浏览器把 URL 转交后退出）；后台线程负责回收，避免僵尸进程。
            let _ = std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(e) => {
            eprintln!("浏览器打不开（{e}），自己打开下面的地址：");
            false
        }
    }
}

/// `glit feedback`：打开匿名反馈的网页。这个程序自己不发任何东西，写什么、发不发都在网页上由你点。
fn run_feedback(args: &[String]) -> Result<()> {
    if let Some(other) = args.first() {
        return Err(usage_error("feedback", &format!("不认识 {other}")));
    }
    let url = gleanit_daemon::feedback_page_url();
    if launch_browser(&url) {
        println!("已在浏览器里打开 {url}");
    } else {
        println!("{url}");
    }
    Ok(())
}

fn run_open(args: &[String]) -> Result<()> {
    let home = parse_optional_home("open", args)?;
    let glit_home = resolve_gleanit_home(home);
    let client =
        IpcClient::connect_from_home(&glit_home)?.ok_or_else(|| GleanItError::StorageError {
            detail: String::from("后台程序没在运行，先执行 glit up"),
        })?;
    match client.call(&IpcRequest::Status)? {
        IpcResponse::Status(st) => {
            let url = console_url(st.ipc_http_addr);
            if launch_browser(&url) {
                println!("已在浏览器里打开 {url}");
                return Ok(());
            }
            if !bundled_surface_available() {
                eprintln!(
                    "这份程序里没有控制台的网页（自己从源码编译的就没有），下面的地址会打不开。安装包装的带着它。"
                );
            }
            println!("{url}");
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        _ => Err(unexpected_reply()),
    }
}

fn run_down(args: &[String]) -> Result<()> {
    let home = parse_optional_home("down", args)?;
    let glit_home = resolve_gleanit_home(home);
    let Some(client) = IpcClient::connect_from_home(&glit_home)? else {
        println!("后台程序本来就没在运行。");
        return Ok(());
    };
    let _ = client.call(&IpcRequest::Shutdown)?;

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if IpcClient::connect_from_home(&glit_home)?.is_none()
            && !glit_home.join("run/daemon.json").exists()
        {
            println!("后台程序已经停下。要再启动：glit up");
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    println!("已经让后台程序停下，它还在收尾。过几秒看：glit status");
    Ok(())
}

fn run_status(args: &[String]) -> Result<()> {
    let (home, json_mode) = parse_home_and_json_flags("status", args)?;
    let glit_home = resolve_gleanit_home(home);
    if let Some(client) = IpcClient::connect_from_home(&glit_home)? {
        match client.call(&IpcRequest::Status)? {
            IpcResponse::Status(st) => {
                // Account status has a separate master-only IPC method. Do not add
                // it to DaemonStatus, which is also available to the Web surface.
                let account = gleanit_daemon::network_account::login::call(
                    &client,
                    gleanit_daemon::network_account::Command::Status,
                )?;
                let gleanit_daemon::network_account::Reply::Status(account) = account else {
                    return Err(unexpected_reply());
                };
                if json_mode {
                    let mut value = serde_json::to_value(&*st).map_err(|e| {
                        GleanItError::SerializationError {
                            detail: e.to_string(),
                        }
                    })?;
                    value["account"] = serde_json::to_value(&account).map_err(|e| {
                        GleanItError::SerializationError {
                            detail: e.to_string(),
                        }
                    })?;
                    value["reflection"] = serde_json::to_value(
                        gleanit_daemon::reflection::reflection_health(&glit_home),
                    )
                    .map_err(|e| GleanItError::SerializationError {
                        detail: e.to_string(),
                    })?;
                    let s = serde_json::to_string_pretty(&value).map_err(|e| {
                        GleanItError::SerializationError {
                            detail: e.to_string(),
                        }
                    })?;
                    println!("{s}");
                } else {
                    println!("在运行（进程 {}）", st.pid);
                    println!("记录: {} 条", st.spine_events_count);
                    println!("账号: {}", account_words(&account.state, &glit_home));
                    println!("别的设备: {}", devices_words(&st.fabric));
                    let reflection = gleanit_daemon::reflection::reflection_health(&glit_home);
                    println!("回想: {}", reflection.detail);
                }
                return Ok(());
            }
            IpcResponse::Error { detail, .. } => {
                return Err(GleanItError::StorageError { detail });
            }
            _ => {}
        }
    }

    if json_mode {
        println!("{{\"online\":false}}");
    } else {
        println!("没在运行。启动：glit up");
    }
    Ok(())
}

fn account_words(state: &str, home: &Path) -> String {
    cli_words::account(
        state,
        gleanit_daemon::network_account::signed_in_before(home),
    )
}

fn devices_words(fabric: &gleanit_daemon::FabricStatus) -> String {
    if !fabric.enabled || fabric.peer_count == 0 {
        return String::from("没有");
    }
    match fabric.last_direct_sync_ms {
        Some(ms) => format!(
            "{} 台，上次同步在 {}",
            fabric.peer_count,
            gleanit_daemon::host_sessions::format_day_utc(ms)
        ),
        None => format!("{} 台，还没有同步过", fabric.peer_count),
    }
}

/// 某个子命令自己的那几行说明。
fn command_usage(name: &str) -> Option<String> {
    let head = format!("  {name} ");
    let mut lines = USAGE_TEXT
        .lines()
        .skip_while(|line| !line.starts_with(&head));
    let mut out = format!("{}\n", lines.next()?.trim_start());
    for line in lines.take_while(|line| line.starts_with("     ")) {
        out.push_str(line);
        out.push('\n');
    }
    Some(out)
}

fn usage_error(command: &str, said: &str) -> GleanItError {
    GleanItError::StorageError {
        detail: format!("{said}。看用法：glit {command} --help"),
    }
}

/// 后台程序答了别的：多半是升级后还开着旧的那个。
fn unexpected_reply() -> GleanItError {
    GleanItError::StorageError {
        detail: String::from(
            "后台程序的回答对不上，多半还是旧版本在运行。重启它：glit down，再 glit up",
        ),
    }
}

/// 有人在终端前看着时说人话；接到管道或文件里时照旧给程序读的格式。
fn read_by_a_person() -> bool {
    io::IsTerminal::is_terminal(&io::stdout())
}

fn parse_flag_value<'a>(args: &'a [String], idx: &mut usize, flag: &str) -> Result<&'a String> {
    *idx += 1;
    args.get(*idx).ok_or_else(|| GleanItError::StorageError {
        detail: format!("{flag} 后面要跟一个值"),
    })
}

fn require_daemon(glit_home: &Path) -> Result<IpcClient> {
    IpcClient::connect_from_home(glit_home)?.ok_or_else(|| GleanItError::StorageError {
        detail: String::from("后台程序没在运行，先执行 glit up"),
    })
}

fn run_login(args: &[String]) -> Result<()> {
    use gleanit_daemon::network_account::{Command as AccountCommand, Deployment, Reply, login};
    let mut home = None;
    let mut origin = None;
    let mut issuer = None;
    let mut client_id = None;
    let mut stun_servers = Vec::new();
    let mut ca = None;
    let mut json_mode = false;
    let mut action = "login";
    let mut passphrase_stdin = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!(
                    "\
用法：glit login [选项]
  打开浏览器登录，再登记这台设备。

  --status            只看登录状态
  --cancel            取消还没结束的登录
  --retry             登录过了，登记没成时再登记一次
  --refresh           现在就问一次服务器
  --passphrase-stdin  要口令时从标准输入读
  --home <目录>       指定数据目录
  --json              输出给程序读

自己架的服务器（会记在这台设备上）：
  --origin <https 地址> --issuer <https 地址> --client-id <编号>
  --stun <主机:端口>  可以写多次
  --ca-file <文件>    DER 格式的根证书"
                );
                return Ok(());
            }
            "--json" => json_mode = true,
            "--status" => action = "status",
            "--cancel" => action = "cancel",
            "--retry" => action = "retry",
            "--refresh" => action = "refresh",
            "--passphrase-stdin" => passphrase_stdin = true,
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--origin" => origin = Some(parse_flag_value(args, &mut i, "--origin")?.clone()),
            "--issuer" => issuer = Some(parse_flag_value(args, &mut i, "--issuer")?.clone()),
            "--client-id" => {
                client_id = Some(parse_flag_value(args, &mut i, "--client-id")?.clone())
            }
            "--stun" => stun_servers.push(parse_flag_value(args, &mut i, "--stun")?.clone()),
            "--ca-file" => {
                ca = Some(
                    fs::read(parse_flag_value(args, &mut i, "--ca-file")?).map_err(|e| {
                        usage_error("login", &format!("读不了 --ca-file 给的文件：{e}"))
                    })?,
                )
            }
            _ => return Err(usage_error("login", "有不认识的选项")),
        }
        i += 1;
    }
    let incomplete = || usage_error("login", "--origin、--issuer 和 --client-id 要一起给");
    let deployment = if origin.is_some()
        || issuer.is_some()
        || client_id.is_some()
        || !stun_servers.is_empty()
        || ca.is_some()
    {
        Some(Deployment {
            origin: origin.ok_or_else(incomplete)?,
            issuer: issuer.ok_or_else(incomplete)?,
            client_id: client_id.ok_or_else(incomplete)?,
            stun_servers,
            ca_der: ca,
        })
    } else {
        None
    };
    let home = resolve_gleanit_home(home);
    let client = require_daemon(&home)?.with_timeout(Duration::from_secs(120));
    let mut reply = match action {
        "status" => login::call(&client, AccountCommand::Status)?,
        "cancel" => login::call(&client, AccountCommand::Cancel { operation: None })?,
        "retry" => login::call(&client, AccountCommand::Register { passphrase: None })?,
        "refresh" => login::call(&client, AccountCommand::Refresh)?,
        _ => login::authorize(&client, deployment, |url| {
            // Only this non-secret literal-loopback address is ever printed or passed to argv.
            eprintln!("在浏览器里登录：{url}（从远程终端进来的，先把这个端口转发过来）");
            if let Some((program, prefix)) = browser_opener() {
                let _ = Command::new(program)
                    .args(prefix)
                    .arg(url)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
            }
        })?,
    };
    if matches!(&reply, Reply::Status(s) if s.state == "root_unlock_required") {
        use std::io::IsTerminal;
        if passphrase_stdin || io::stdin().is_terminal() {
            reply = login::call(
                &client,
                AccountCommand::Register {
                    passphrase: Some(read_passphrase(passphrase_stdin, "口令：")?),
                },
            )?;
        }
    }
    match reply {
        Reply::Status(status) if json_mode => println!(
            "{}",
            serde_json::to_string(&status).map_err(|_| unexpected_reply())?
        ),
        Reply::Status(status) => println!("{}", account_words(&status.state, &home)),
        Reply::Cancelled => println!("已取消。想登录时再运行：glit login"),
        Reply::Authorization { .. } | Reply::Stale | Reply::Pair(_) => {
            return Err(unexpected_reply());
        }
    }
    Ok(())
}

fn run_pair(args: &[String]) -> Result<()> {
    use gleanit_daemon::network_account::{
        Command as AccountCommand, Invitation, PairCommand, Reply, login,
    };
    if args.is_empty() || args.iter().any(|v| v == "--help" || v == "-h") {
        println!(
            "\
用法：glit pair <步骤> [选项]

加一台设备（两台都先用同一个账号 glit login）：
  1. 旧设备：glit pair start --out invite.json             开一份邀请，10 分钟内有效
  2. 新设备：glit pair join --invitation invite.json       读入邀请，屏幕上显示指纹
  3. 旧设备：glit pair approve --fingerprint <完整指纹>    和新设备屏幕上的核对，每一位都一样再批准
  4. 新设备：glit pair resume                              把他接过来

其他：
  glit pair status                      看走到哪一步
  glit pair resume                      接着办没办完的那一步
  glit pair cancel                      取消这次配对
  glit pair revoke --device <设备编号>  移除一台设备，编号用 glit nodes 看

选项：
  --out <文件>          把邀请写进文件；不写就印在屏幕上
  --invitation <文件>   邀请文件；写 - 从标准输入读
  --passphrase-stdin    要口令时从标准输入读
  --home <目录>         指定数据目录
  --json                输出给程序读"
        );
        return Ok(());
    }
    let mut home = None;
    let mut json = false;
    let mut invitation = None;
    let mut fingerprint = None;
    let mut device = None;
    let mut out = None;
    let mut passphrase_stdin = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--json" => json = true,
            "--invitation" => {
                invitation = Some(parse_flag_value(args, &mut i, "--invitation")?.clone())
            }
            "--fingerprint" => {
                fingerprint = Some(parse_flag_value(args, &mut i, "--fingerprint")?.clone())
            }
            "--device" => {
                device = Some(
                    parse_flag_value(args, &mut i, "--device")?
                        .parse::<DeviceId>()
                        .map_err(|_| usage_error("pair", "设备编号不对。编号用 glit nodes 看"))?,
                )
            }
            "--out" => out = Some(PathBuf::from(parse_flag_value(args, &mut i, "--out")?)),
            "--passphrase-stdin" => passphrase_stdin = true,
            _ => return Err(usage_error("pair", "有不认识的选项")),
        }
        i += 1;
    }
    if out.is_some() && args[0] != "start" {
        return Err(usage_error("pair", "--out 只跟 glit pair start 一起用"));
    }
    let home = resolve_gleanit_home(home);
    let command = match args[0].as_str() {
        "start" => PairCommand::Start,
        "join" => {
            let path = invitation
                .ok_or_else(|| usage_error("pair", "要说明邀请文件在哪：--invitation <文件>"))?;
            let mut bytes = Vec::new();
            let read = if path == "-" {
                io::stdin().take(65537).read_to_end(&mut bytes)
            } else {
                fs::File::open(&path).and_then(|file| file.take(65537).read_to_end(&mut bytes))
            };
            read.map_err(|e| GleanItError::StorageError {
                detail: format!("读不了邀请文件 {path}：{e}"),
            })?;
            PairCommand::Join {
                invitation: Box::new(Invitation::from_bytes(&bytes)?),
            }
        }
        "approve" => PairCommand::Approve {
            fingerprint: fingerprint.ok_or_else(|| {
                usage_error(
                    "pair",
                    "要写上新设备屏幕上的完整指纹：--fingerprint <完整指纹>",
                )
            })?,
            passphrase: passphrase_for_root(&home, passphrase_stdin)?,
        },
        "status" => PairCommand::Status,
        "resume" => PairCommand::Resume {
            passphrase: if passphrase_stdin {
                Some(read_passphrase(true, "口令：")?)
            } else {
                None
            },
        },
        "cancel" => PairCommand::Cancel,
        "revoke" => PairCommand::Revoke {
            device: device.ok_or_else(|| {
                usage_error(
                    "pair",
                    "要说明移除哪台：--device <设备编号>，编号用 glit nodes 看",
                )
            })?,
            passphrase: passphrase_for_root(&home, passphrase_stdin)?,
        },
        _ => return Err(usage_error("pair", "没有这一步")),
    };
    let client = require_daemon(&home)?.with_timeout(Duration::from_secs(90));
    let Reply::Pair(mut status) = login::call(&client, AccountCommand::Pair(command))? else {
        return Err(unexpected_reply());
    };
    if status.state == "adoption_prepared" && args[0] == "resume" {
        let me = own_path()?;
        let restart = |action: &str| -> Result<()> {
            let done = Command::new(&me)
                .arg(action)
                .arg("--home")
                .arg(&home)
                .stdout(Stdio::null())
                .status();
            if done.is_ok_and(|status| status.success()) {
                return Ok(());
            }
            Err(GleanItError::StorageError {
                detail: format!(
                    "他的东西已经传到，换上时要重启后台程序，没成。先运行 glit {action}，再运行 glit pair resume"
                ),
            })
        };
        restart("down")?;
        // Observe the actual same OS lifetime lock, not just deleted run files.
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let lock = home.join("daemon.lock");
            let file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&lock)
                .map_err(|e| GleanItError::StorageError {
                    detail: format!("打不开 {}：{e}", lock.display()),
                })?;
            if file.try_lock().is_ok() {
                drop(file);
                break;
            }
            if Instant::now() >= deadline {
                return Err(GleanItError::StorageError {
                    detail:
                        "原来的后台程序还没有停下，这次先不换。过一会儿再运行：glit pair resume"
                            .into(),
                });
            }
            thread::sleep(Duration::from_millis(20));
        }
        restart("up")?;
        let client = require_daemon(&home)?.with_timeout(Duration::from_secs(90));
        let Reply::Pair(resumed) = login::call(
            &client,
            AccountCommand::Pair(PairCommand::Resume { passphrase: None }),
        )?
        else {
            return Err(unexpected_reply());
        };
        status = resumed;
    }
    if let Some(path) = &out {
        let invite = status.invitation.as_ref().ok_or_else(unexpected_reply)?;
        let bytes = serde_json::to_vec_pretty(invite).map_err(|_| unexpected_reply())?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .open(path)
            .and_then(|mut file| file.write_all(&bytes).and_then(|()| file.sync_all()))
            .map_err(|e| GleanItError::StorageError {
                detail: format!("邀请写不进 {}：{e}", path.display()),
            })?;
    }
    if json {
        print_json(&status)?;
    } else {
        let now = time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
        let left = i128::from(status.expires_at.unwrap_or_default()) - now;
        println!(
            "{}",
            cli_words::pairing(
                &status.state,
                u64::try_from(left / 60_000).unwrap_or_default()
            )
        );
        if let Some(fingerprint) = &status.fingerprint {
            println!("指纹：{fingerprint}");
        }
        if status.state == "paired"
            && !gleanit_daemon::notes_import::set_aside_seas(&home).is_empty()
        {
            println!(
                "这台设备配对之前自己记下的都还留着。要一起带进来：glit bring --before-pairing"
            );
        }
        if let Some(path) = &out {
            println!("邀请文件：{}", path.display());
        } else if args[0] == "start"
            && let Some(invitation) = &status.invitation
        {
            println!("邀请文件的内容（从 {{ 到 }}，整段存成文件）：");
            print_json(invitation)?;
        }
    }
    Ok(())
}

/// 根私钥是否已经用口令封存（看本机的密钥文件，不经守护进程）。
fn root_key_sealed(glit_home: &Path) -> bool {
    fs::read(glit_home.join("identity/keys.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        .is_some_and(|keys| keys.get("root_key_sealed").is_some())
}

/// 要用根私钥的命令：根私钥封存着时问口令，否则不问。
fn passphrase_for_root(glit_home: &Path, from_stdin: bool) -> Result<Option<String>> {
    if root_key_sealed(glit_home) {
        read_passphrase(from_stdin, "口令：").map(Some)
    } else {
        Ok(None)
    }
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    let s = serde_json::to_string_pretty(value).map_err(|e| GleanItError::SerializationError {
        detail: e.to_string(),
    })?;
    println!("{s}");
    Ok(())
}

fn run_nodes(args: &[String]) -> Result<()> {
    let (home, json_mode) = parse_home_and_json_flags("nodes", args)?;
    let glit_home = resolve_gleanit_home(home);
    let client = require_daemon(&glit_home)?;
    match client.call(&IpcRequest::FabricNodes)? {
        IpcResponse::FabricNodes(report) => {
            if json_mode {
                print_json(&*report)?;
                return Ok(());
            }
            if !report.enabled {
                println!(
                    "现在只有这一台设备。想在别的设备上也有他：glit login，再 glit pair start"
                );
                return Ok(());
            }
            println!("除了这台，还有 {} 台设备", report.peers.len());
            for p in &report.peers {
                // path_detail 里的地址和延迟给排查用，放在括号里。
                if p.path_kind == "direct" {
                    println!("  {}  直接连着（{}）", p.device_id, p.path_detail);
                } else {
                    println!("  {}  没连上，会自己再试", p.device_id);
                }
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        _ => Err(unexpected_reply()),
    }
}

fn agent_name(kind: CodingAgentKind) -> String {
    match kind {
        CodingAgentKind::ClaudeCode => "Claude Code".into(),
        CodingAgentKind::Dsh => "DeepSeek Harness".into(),
        other => format!("{other:?}"),
    }
}

fn run_agents(args: &[String]) -> Result<()> {
    let (home, json_mode) = parse_home_and_json_flags("agents", args)?;
    let glit_home = resolve_gleanit_home(home);
    let report = if let Some(client) = IpcClient::connect_from_home(&glit_home)? {
        match client.call(&IpcRequest::Agents)? {
            IpcResponse::Agents(rep) => rep,
            IpcResponse::Error { detail, .. } => {
                return Err(GleanItError::StorageError { detail });
            }
            _ => discover_coding_agents(&DiscoveryConfig::default())?,
        }
    } else {
        discover_coding_agents(&DiscoveryConfig::default())?
    };

    if json_mode {
        let s = serde_json::to_string_pretty(&report).map_err(|e| {
            GleanItError::SerializationError {
                detail: e.to_string(),
            }
        })?;
        println!("{s}");
    } else {
        if report.agents.is_empty() {
            println!("没有找到编程工具。装好并登录一个（比如 Claude Code），再执行 glit connect。");
        } else {
            println!("找到 {} 个编程工具：", report.agents.len());
        }
        for a in &report.agents {
            println!(
                "  {}  {}（{}）{}",
                agent_name(a.kind),
                a.binary_path.display(),
                a.version_banner,
                if a.is_default_recommended {
                    "，后台任务默认用它"
                } else {
                    ""
                }
            );
        }
    }
    Ok(())
}

/// `glit delegate`：把一件要做完的事委派给本机宿主（Coding Agent）。宿主在独立 worktree 里完成，
/// 结果经断网只读洁净室验收后才落回目标仓库。这是无人在场时的入口，不是对话。
fn run_delegate(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut json_mode = false;
    let mut workspace_dir: Option<PathBuf> = None;
    let mut verifier_suite: Option<PathBuf> = None;
    let mut verifier_cmd: Option<String> = None;
    let mut task_parts = Vec::<String>::new();

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_mode = true,
            "--home" => {
                let v = parse_flag_value(args, &mut i, "--home")?;
                home = Some(PathBuf::from(v));
            }
            "--workspace" => {
                let v = parse_flag_value(args, &mut i, "--workspace")?;
                workspace_dir = Some(PathBuf::from(v));
            }
            "--verifier-suite" => {
                let v = parse_flag_value(args, &mut i, "--verifier-suite")?;
                verifier_suite = Some(PathBuf::from(v));
            }
            "--verifier-cmd" => {
                let v = parse_flag_value(args, &mut i, "--verifier-cmd")?;
                verifier_cmd = Some(v.clone());
            }
            other => task_parts.push(String::from(other)),
        }
        i += 1;
    }

    let workspace_dir = workspace_dir.ok_or_else(|| GleanItError::StorageError {
        detail: String::from("要说明在哪个目录里做：glit delegate --workspace <目录> \"要做的事\""),
    })?;
    let task = task_parts.join(" ");
    if task.trim().is_empty() {
        return Err(GleanItError::StorageError {
            detail: String::from("要说明做什么：glit delegate --workspace <目录> \"要做的事\""),
        });
    }

    let glit_home = resolve_gleanit_home(home);
    let client =
        IpcClient::connect_from_home(&glit_home)?.ok_or_else(|| GleanItError::StorageError {
            detail: String::from("后台程序没在运行，先执行 glit up"),
        })?;

    let verifier_dag = match (verifier_suite, verifier_cmd) {
        (Some(suite), Some(cmd_str)) => Some(CleanRoomVerifierDag::single(
            "cli-verifier",
            suite,
            SandboxCommand::shell(cmd_str),
        )),
        _ => None,
    };

    let resp = client.call(&IpcRequest::DelegateRun(DelegateRunRequest {
        task,
        peer_id: None,
        workspace_dir,
        verifier_dag,
        router_attempted_forbidden_tools: Vec::new(),
        hold_for_approval: true,
    }))?;
    match resp {
        IpcResponse::DelegateRun(run) => {
            if json_mode {
                let s = serde_json::to_string_pretty(&*run).map_err(|e| {
                    GleanItError::SerializationError {
                        detail: e.to_string(),
                    }
                })?;
                println!("{s}");
            } else {
                println!("{}", run.final_text);
                if let Some(id) = &run.approval_id {
                    println!(
                        "\n验收通过，改了 {} 个文件，还没合进你的目录。合进去：glit approve {id}；不要：glit approve {id} --deny",
                        run.changed_files.len()
                    );
                }
            }
            let _ = io::stdout().flush();
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        _ => Err(unexpected_reply()),
    }
}

/// 宿主入口命令的参数解析：宽松处理，任何情况下都不报错（这些命令不能挡宿主的路）。
fn lenient_home_and_host(args: &[String]) -> (Option<PathBuf>, String) {
    let mut home = None;
    let mut host = String::from(HOST_CLAUDE_CODE);
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => {
                i += 1;
                home = args.get(i).map(PathBuf::from);
            }
            "--host" => {
                i += 1;
                if let Some(value) = args.get(i) {
                    host.clone_from(value);
                }
            }
            _ => {}
        }
        i += 1;
    }
    (home, host)
}

/// 读入宿主写到标准输入的事件；超出上限的部分丢弃。
fn read_host_event() -> String {
    const HOST_EVENT_LIMIT: u64 = 8 * 1024 * 1024;
    let mut input = String::new();
    let _ = io::stdin()
        .lock()
        .take(HOST_EVENT_LIMIT)
        .read_to_string(&mut input);
    input
}

/// `glit hook`：宿主钩子入口。无论发生什么都以成功码退出，也不在标准错误上说话。
fn run_host_hook(args: &[String]) -> Result<()> {
    let (home, host) = lenient_home_and_host(args);
    let glit_home = resolve_gleanit_home(home);
    let output = run_hook(&glit_home, &host, &read_host_event());
    if !output.is_empty() {
        print!("{output}");
        let _ = io::stdout().flush();
    }
    Ok(())
}

/// `glit statusline`：宿主状态栏的一行。
fn run_host_status_line(args: &[String]) -> Result<()> {
    let (home, host) = lenient_home_and_host(args);
    let glit_home = resolve_gleanit_home(home);
    let color = std::env::var_os("NO_COLOR").is_none();
    let line = run_status_line(&glit_home, &host, &read_host_event(), color);
    if !line.is_empty() {
        println!("{line}");
        let _ = io::stdout().flush();
    }
    Ok(())
}

/// `glit mcp`：宿主会话里的工具通道（标准输入输出上的 MCP 服务）。
fn run_host_mcp(args: &[String]) -> Result<()> {
    let (home, host) = lenient_home_and_host(args);
    // 没写明是谁就照实说没写明，不当成 Claude Code。
    let named = args.iter().any(|arg| arg == "--host").then_some(host);
    let glit_home = resolve_gleanit_home(home);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let _ = gleanit_daemon::host_mcp::serve_stdio(
        &glit_home,
        named.as_deref(),
        stdin.lock(),
        stdout.lock(),
    );
    Ok(())
}

/// 正在运行的 `glit` 的真实路径，写进各编程工具的配置。
///
/// Windows 的规范路径带 `\\?\` 前缀，命令行解释器认不得，去掉它。
fn own_path() -> Result<PathBuf> {
    let path = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| GleanItError::StorageError {
            detail: format!("找不到 glit 自己的位置：{e}。重新安装一次 GleanIt 再试"),
        })?;
    Ok(
        match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
            Some(plain) => PathBuf::from(plain),
            None => path,
        },
    )
}

/// 找到本机的 Claude Code 并拼出接入所需的全部位置；找不到时返回 `None`。
fn locate_claude_code_target(glit_home: &Path) -> Result<Option<ClaudeCodeTarget>> {
    // 这是用户主动执行的命令，不在热路径上：给宿主的版本探测留足时间。
    let report = discover_coding_agents_patiently(&DiscoveryConfig {
        probe_timeout: Duration::from_secs(3),
        ..DiscoveryConfig::default()
    })?;
    let Some(agent) = report
        .agents
        .iter()
        .find(|agent| agent.kind == CodingAgentKind::ClaudeCode)
    else {
        return Ok(None);
    };
    let glit_bin = own_path()?;
    let claude_config_dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| gleanit_harness::user_home().map(|home| home.join(".claude")))
        .ok_or_else(|| GleanItError::StorageError {
            detail: String::from("找不到 Claude Code 的配置目录：没有设 HOME"),
        })?;
    Ok(Some(ClaudeCodeTarget {
        glit_home: glit_home.to_path_buf(),
        glit_bin,
        claude_bin: agent.binary_path.clone(),
        claude_config_dir,
    }))
}

fn locate_codex_target(
    glit_home: &Path,
) -> Result<Option<gleanit_daemon::host_connect_codex::CodexTarget>> {
    let report = discover_coding_agents_patiently(&DiscoveryConfig {
        probe_timeout: Duration::from_secs(3),
        ..DiscoveryConfig::default()
    })?;
    let Some(agent) = report
        .agents
        .iter()
        .find(|agent| agent.kind == CodingAgentKind::Codex)
    else {
        return Ok(None);
    };
    let glit_bin = own_path()?;
    let Some(codex_home) = gleanit_daemon::host_connect_codex::codex_home_dir() else {
        return Ok(None);
    };
    Ok(Some(gleanit_daemon::host_connect_codex::CodexTarget {
        glit_home: glit_home.to_path_buf(),
        glit_bin,
        codex_bin: agent.binary_path.clone(),
        codex_home,
    }))
}

fn locate_opencode_target(
    glit_home: &Path,
) -> Result<Option<gleanit_daemon::host_connect_opencode::OpenCodeTarget>> {
    let report = discover_coding_agents_patiently(&DiscoveryConfig {
        probe_timeout: Duration::from_secs(3),
        ..DiscoveryConfig::default()
    })?;
    if !report
        .agents
        .iter()
        .any(|agent| agent.kind == CodingAgentKind::OpenCode)
    {
        return Ok(None);
    }
    let glit_bin = own_path()?;
    let Some(config_dir) = gleanit_daemon::host_connect_opencode::opencode_config_dir() else {
        return Ok(None);
    };
    Ok(Some(
        gleanit_daemon::host_connect_opencode::OpenCodeTarget {
            glit_home: glit_home.to_path_buf(),
            glit_bin,
            config_dir,
        },
    ))
}

fn locate_dsh_target(
    glit_home: &Path,
    profile: &str,
) -> Result<Option<gleanit_daemon::host_connect_dsh::DshTarget>> {
    let report = discover_coding_agents_patiently(&DiscoveryConfig {
        probe_timeout: Duration::from_secs(3),
        ..DiscoveryConfig::default()
    })?;
    let Some(agent) = report
        .agents
        .iter()
        .find(|agent| agent.kind == CodingAgentKind::Dsh)
    else {
        return Ok(None);
    };
    let dsh_bin = agent.binary_path.clone();
    let glit_bin = own_path()?;
    let Some(dsh_home) = gleanit_daemon::host_connect_dsh::dsh_home_dir() else {
        return Ok(None);
    };
    Ok(Some(gleanit_daemon::host_connect_dsh::DshTarget {
        glit_home: glit_home.to_path_buf(),
        glit_bin,
        dsh_home,
        dsh_bin,
        profile: profile.to_owned(),
    }))
}

/// `glit uninstall`：撤下自启与各编程工具里的接入，停掉后台程序。记忆留在原处。
fn run_uninstall() -> Result<()> {
    #[cfg(windows)]
    {
        for task in ["GleanIt Daemon", "GleanIt Tray"] {
            if let Err(err) = gleanit_install::remove_logon_task(task) {
                eprintln!("登录自启没有撤下：{err}");
            }
        }
        let _ = std::process::Command::new("taskkill")
            .args(["/IM", "gleanit-tray.exe", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME")
        && let Err(err) = gleanit_install::remove_macos_user_agent(Path::new(&home))
    {
        eprintln!("登录自启没有撤下：{err}");
    }
    if cfg!(target_os = "linux") {
        return Err(GleanItError::StorageError {
            detail: String::from("Linux 上用安装脚本卸载：bash install.sh --uninstall"),
        });
    }
    if let Err(err) = run_connect(&[String::from("--undo")]) {
        eprintln!(
            "编程工具里的接入没有撤干净：{}",
            cli_words::failure(During::Other, &err)
        );
    }
    run_down(&[])
}

fn installation_timestamp(instant: time::OffsetDateTime) -> Result<String> {
    let instant = instant.to_offset(time::UtcOffset::UTC);
    let pattern = match instant.nanosecond() {
        0 => "[year]-[month]-[day]T[hour]:[minute]:[second]+00:00",
        n if n % 1_000_000 == 0 => {
            "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]+00:00"
        }
        n if n % 1_000 == 0 => {
            "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:6]+00:00"
        }
        _ => "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:9]+00:00",
    };
    let invalid = || GleanItError::StorageError {
        detail: String::from("安装时间写不出来"),
    };
    let format = time::format_description::parse_borrowed::<2>(pattern).map_err(|_| invalid())?;
    instant.format(&format).map_err(|_| invalid())
}

#[cfg(test)]
mod installation_time_tests {

    #[test]
    fn installation_timestamp_keeps_numeric_utc_and_fraction_groups()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        for (nanos, expected) in [
            (0, "1970-01-01T00:00:00+00:00"),
            (120_000_000, "1970-01-01T00:00:00.120+00:00"),
            (123_400_000, "1970-01-01T00:00:00.123400+00:00"),
            (123_456_700, "1970-01-01T00:00:00.123456700+00:00"),
            (-1, "1969-12-31T23:59:59.999999999+00:00"),
        ] {
            assert_eq!(
                super::installation_timestamp(time::OffsetDateTime::from_unix_timestamp_nanos(
                    nanos
                )?)?,
                expected
            );
        }
        let now = time::OffsetDateTime::now_utc();
        let text = super::installation_timestamp(now)?;
        assert_eq!(
            time::OffsetDateTime::parse(&text, &time::format_description::well_known::Rfc3339)?,
            now
        );
        Ok(())
    }
}

/// `glit install`：把已经解包的完整运行时登记成一次正式安装。
///
/// Windows 安装器解包之后调用它。它写入 `install/receipt.json`（含 `glit_bin`），
/// 并登记登录自启。下载与验签由安装器完成。
fn run_install(args: &[String]) -> Result<()> {
    let mut runtime_root: Option<PathBuf> = None;
    let mut version: Option<String> = None;
    let mut entry = String::from("installer");
    let mut daemon: Option<PathBuf> = None;
    let mut tray: Option<PathBuf> = None;
    let mut register = false;
    let mut home: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--runtime-root" => {
                runtime_root = Some(PathBuf::from(parse_flag_value(
                    args,
                    &mut i,
                    "--runtime-root",
                )?))
            }
            "--version" => version = Some(parse_flag_value(args, &mut i, "--version")?.to_owned()),
            "--entry" => entry = parse_flag_value(args, &mut i, "--entry")?.to_owned(),
            "--daemon" => daemon = Some(PathBuf::from(parse_flag_value(args, &mut i, "--daemon")?)),
            "--tray" => tray = Some(PathBuf::from(parse_flag_value(args, &mut i, "--tray")?)),
            "--register" => register = true,
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            other => {
                return Err(usage_error("install", &format!("不认识 {other}")));
            }
        }
        i += 1;
    }
    let runtime_root = runtime_root.ok_or_else(|| GleanItError::StorageError {
        detail: String::from("glit install 要写上 --runtime-root <目录>"),
    })?;
    let version = version.ok_or_else(|| GleanItError::StorageError {
        detail: String::from("glit install 要写上 --version <版本>"),
    })?;
    let glit_home = resolve_gleanit_home(home);
    let glit_bin = own_path()?;
    let entry = match entry.as_str() {
        "installer" => gleanit_install::Entry::Installer,
        "dsh-bootstrap" => gleanit_install::Entry::DshBootstrap,
        "both" => gleanit_install::Entry::Both,
        other => {
            return Err(GleanItError::StorageError {
                detail: format!("--entry 不认识 {other}"),
            });
        }
    };
    #[allow(unused_mut)]
    let mut daemon_task: Option<String> = None;
    if register {
        let daemon = daemon.ok_or_else(|| GleanItError::StorageError {
            detail: String::from("--register 要和 --daemon <gleanitd 的位置> 一起给"),
        })?;
        // 旧版还开着时，新版拿不到锁，就会一直是旧版在跑：先请它退出。
        run_down(&[
            String::from("--home"),
            glit_home.to_string_lossy().into_owned(),
        ])?;
        #[cfg(windows)]
        {
            let name = String::from("GleanIt Daemon");
            gleanit_install::register_logon_task(&name, &daemon, &[]).map_err(|e| {
                GleanItError::StorageError {
                    detail: e.to_string(),
                }
            })?;
            daemon_task = Some(name);
            if let Some(tray) = tray.as_deref() {
                gleanit_install::register_logon_task("GleanIt Tray", tray, &[]).map_err(|e| {
                    GleanItError::StorageError {
                        detail: e.to_string(),
                    }
                })?;
            }
        }
        #[cfg(target_os = "linux")]
        {
            let config_home = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
                .unwrap_or_else(|| glit_home.join(".config"));
            gleanit_install::install_linux_user_services(
                &config_home,
                &glit_home,
                &daemon,
                tray.as_deref(),
            )
            .map_err(|e| GleanItError::StorageError {
                detail: e.to_string(),
            })?;
        }
        #[cfg(target_os = "macos")]
        {
            let user_home = std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| {
                GleanItError::StorageError {
                    detail: String::from("没有 HOME，无法登记登录自启"),
                }
            })?;
            gleanit_install::install_macos_user_agent(&user_home, &glit_home, &daemon).map_err(
                |e| GleanItError::StorageError {
                    detail: e.to_string(),
                },
            )?;
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let _ = daemon;
    }
    let receipt = gleanit_install::Receipt {
        version,
        entry,
        install_root: runtime_root,
        data_root: glit_home.clone(),
        daemon_task,
        dsh_profile: std::env::var("GLEANIT_DSH_PROFILE").ok(),
        glit_bin: Some(glit_bin),
        installed_at: installation_timestamp(time::OffsetDateTime::now_utc())?,
    };
    gleanit_install::write_receipt(&glit_home.join("install").join("receipt.json"), &receipt)
        .map_err(|e| GleanItError::StorageError {
            detail: e.to_string(),
        })?;
    println!("GleanIt {} 登记好了。", receipt.version);
    // 启动失败必须让调用方失败。
    // 保留调用方给的 home，不能在这里退回默认家目录。
    run_up(&[
        String::from("--home"),
        glit_home.to_string_lossy().into_owned(),
    ])?;
    if let Some(tray) = tray {
        // Linux 的托盘由刚启用的 systemd 用户服务启动；这里只负责 Windows。
        if cfg!(windows) && tray.is_file() {
            let mut command = Command::new(tray);
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt as _;
                command.creation_flags(0x0800_0000);
            }
            let _ = command.spawn();
        }
    }
    Ok(())
}

/// `glit connect`：把他接进本机已有的宿主。`--undo` 撤下。
fn run_connect(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut undo = false;
    let mut profile = std::env::var("GLEANIT_DSH_PROFILE")
        .unwrap_or_else(|_| String::from(gleanit_daemon::host_connect_dsh::DEFAULT_PROFILE));
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--undo" => undo = true,
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--profile" => profile = parse_flag_value(args, &mut i, "--profile")?.to_owned(),
            other => {
                return Err(usage_error("connect", &format!("不认识 {other}")));
            }
        }
        i += 1;
    }
    let glit_home = resolve_gleanit_home(home);
    let claude = locate_claude_code_target(&glit_home)?;
    let codex = locate_codex_target(&glit_home)?;
    let opencode = locate_opencode_target(&glit_home)?;
    let dsh = locate_dsh_target(&glit_home, &profile)?;
    if claude.is_none() && codex.is_none() && opencode.is_none() && dsh.is_none() {
        if undo {
            println!("本机没有编程工具，没有要撤的。");
            return Ok(());
        }
        return Err(GleanItError::StorageError {
            detail: String::from(
                "本机没有找到 Claude Code、Codex、OpenCode 或 DeepSeek Harness。装好并登录其中一个之后，再执行 `glit connect`。",
            ),
        });
    }

    if undo {
        if let Some(target) = &claude {
            disconnect_claude_code(target)?;
            println!("已从 Claude Code 撤下。它的配置里不再有 GleanIt 的任何东西。");
        }
        if let Some(target) = &codex {
            gleanit_daemon::host_connect_codex::disconnect_codex(target)?;
            println!("已从 Codex 撤下。");
        }
        if let Some(target) = &opencode {
            gleanit_daemon::host_connect_opencode::disconnect_opencode(target)?;
            println!("已从 OpenCode 撤下。");
        }
        if let Some(target) = &dsh {
            gleanit_daemon::host_connect_dsh::disconnect_dsh(target)?;
            println!("已从 DeepSeek Harness 撤下。它的配置里不再有 GleanIt。");
        }
        return Ok(());
    }

    if let Some(target) = &dsh {
        match gleanit_daemon::host_connect_dsh::connect_dsh(target) {
            Ok(()) => {
                println!("已接上 DeepSeek Harness。");
                println!("  已经开着的 dsh 重启后生效");
            }
            Err(err) => println!(
                "DeepSeek Harness 没有接上：{}",
                err.detail().unwrap_or("它的配置写不进去")
            ),
        }
    }

    if let Some(target) = &opencode {
        match gleanit_daemon::host_connect_opencode::connect_opencode(target) {
            Ok(()) => {
                println!("已接上 OpenCode。");
                println!("  它的后台服务会自己加载；没生效就执行 opencode service restart");
            }
            Err(err) => println!(
                "OpenCode 没有接上：{}",
                err.detail().unwrap_or("插件目录写不进去")
            ),
        }
    }

    if let Some(target) = &codex {
        match gleanit_daemon::host_connect_codex::connect_codex(target) {
            Ok(()) => {
                println!("已接上 Codex。");
                println!(
                    "  第一次打开 Codex 时，在 /hooks 里信任 GleanIt 的钩子；工具通道不需要这一步"
                );
            }
            Err(err) => println!(
                "Codex 没有接上：{}",
                err.detail().unwrap_or("编程工具的插件命令失败")
            ),
        }
    }
    let Some(target) = claude else {
        println!("接好了，打开你的编程工具就能用。想确认每一步都通，执行 `glit doctor`。");
        return Ok(());
    };
    let report = connect_claude_code(&target)?;
    println!("已接上 Claude Code。");
    match report.status_line {
        StatusLineOutcome::Written | StatusLineOutcome::AlreadyOurs => {
            println!("  状态栏  会显示他的名字和这一轮带入了几条往事");
        }
        StatusLineOutcome::KeptUserOwn => {
            println!("  状态栏  你已经有自己的状态栏，没有改动");
        }
        StatusLineOutcome::SettingsUntouched => {
            println!("  状态栏  设置文件读不懂，没有改动");
        }
    }
    println!("接好了，打开你的 Claude Code 就能用。想确认每一步都通，执行 `glit doctor`。");
    Ok(())
}

/// `glit doctor`：按宿主体检。
fn run_doctor(args: &[String]) -> Result<()> {
    let (home, json_mode) = parse_home_and_json_flags("doctor", args)?;
    let glit_home = resolve_gleanit_home(home);
    let target = locate_claude_code_target(&glit_home)?;
    let lines = doctor_claude_code(&glit_home, target.as_ref());
    if json_mode {
        let encoded =
            serde_json::to_string_pretty(&lines).map_err(|e| GleanItError::SerializationError {
                detail: e.to_string(),
            })?;
        println!("{encoded}");
        return Ok(());
    }
    println!("Claude Code");
    for item in &lines {
        // 实心点 = 通；空心点 = 需要你看一眼。颜色之外另有文字，不靠颜色区分。
        let mark = if item.ok { "●" } else { "○" };
        println!("  {mark} {}  {}", item.label, item.detail);
    }
    if let Some(codex) = locate_codex_target(&glit_home)?
        && codex.plugin_source_dir().exists()
    {
        println!("Codex");
        for item in gleanit_daemon::host_connect_codex::doctor_codex(&glit_home, &codex) {
            let mark = if item.ok { "●" } else { "○" };
            println!("  {mark} {}  {}", item.label, item.detail);
        }
    }
    if let Some(opencode) = locate_opencode_target(&glit_home)?
        && opencode.plugin_dir().exists()
    {
        println!("OpenCode");
        for item in gleanit_daemon::host_connect_opencode::doctor_opencode(&glit_home, &opencode) {
            let mark = if item.ok { "●" } else { "○" };
            println!("  {mark} {}  {}", item.label, item.detail);
        }
    }
    if let Some(dsh) = locate_dsh_target(
        &glit_home,
        &gleanit_daemon::host_connect_dsh::connected_profile(&glit_home),
    )? && dsh.profile_manifest_exists()
    {
        println!("DeepSeek Harness");
        for item in gleanit_daemon::host_connect_dsh::doctor_dsh(&glit_home, &dsh) {
            let mark = if item.ok { "●" } else { "○" };
            println!("  {mark} {}  {}", item.label, item.detail);
        }
    }
    Ok(())
}

fn map_ipc_error_code(code: &str, detail: String) -> GleanItError {
    match code {
        "SANDBOX_VIOLATION" => GleanItError::SandboxViolation { detail },
        "CREDENTIAL_REJECTED" => GleanItError::CredentialRejected { detail },
        "MODEL_NOT_CONFIGURED" => GleanItError::ModelNotConfigured { detail },
        "PERMISSION_DENIED" => GleanItError::PermissionDenied { detail },
        "VERIFICATION_FAILED" => GleanItError::VerificationFailed { detail },
        "CONSCIENCE_VIOLATION" => GleanItError::ConscienceViolation { detail },
        "SERIALIZATION_ERROR" => GleanItError::SerializationError { detail },
        "INTEGRITY_VIOLATION" => GleanItError::IntegrityViolation { detail },
        _ => GleanItError::StorageError { detail },
    }
}

fn jellit_code(
    consent: gleanit_fabric::jellit::Consent,
    purpose: &str,
) -> Result<gleanit_fabric::jellit::CodeProof> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use rand_core::{OsRng, RngCore};
    use sha2::{Digest, Sha256};
    let mut entropy = zeroize::Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(&mut entropy[..]);
    let mut verifier = zeroize::Zeroizing::new(URL_SAFE_NO_PAD.encode(&entropy[..]));
    let state = zeroize::Zeroizing::new(uuid::Uuid::new_v4().to_string());
    let url = zeroize::Zeroizing::new(gleanit_fabric::jellit::consent_url(
        consent,
        &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        &state,
    )?);
    open_product_consent(url)?;
    eprintln!(
        "{purpose}：在打开的浏览器里点同意，再把 xyz.causally.gleanit://auth 开头的整条地址粘贴到这里（粘贴时不显示）。不同意就不会接上。"
    );
    let callback = zeroize::Zeroizing::new(read_passphrase(false, "粘贴地址：")?);
    gleanit_fabric::jellit::callback_proof(&callback, &state, std::mem::take(&mut *verifier))
}

/// Hand only a non-secret loopback URL to the platform launcher. The authorization
/// URL (including PKCE state) lives in memory and is delivered once by HTTP redirect,
/// never in launcher argv, a file, or terminal output.
fn open_product_consent(url: zeroize::Zeroizing<String>) -> Result<()> {
    let blocked = || {
        GleanItError::PermissionDenied {
        detail: "接产品要在有桌面和浏览器的终端里做，这里打不开浏览器。到桌面上的终端里再运行一次，或者用控制台的「你的产品」页接：glit open".into(),
    }
    };
    let (program, leading) = browser_opener().ok_or_else(blocked)?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|_| blocked())?;
    listener.set_nonblocking(true).map_err(|_| blocked())?;
    let addr = listener.local_addr().map_err(|_| blocked())?;
    let path = format!("/authorize/{}", uuid::Uuid::new_v4());
    let mut child = Command::new(program)
        .args(leading)
        .arg(format!("http://{addr}{path}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| blocked())?;
    let _ = thread::spawn(move || {
        let _ = child.wait();
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, peer)) => {
                if !peer.ip().is_loopback() {
                    continue;
                }
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .map_err(|_| blocked())?;
                stream
                    .set_write_timeout(Some(Duration::from_secs(2)))
                    .map_err(|_| blocked())?;
                let mut request = [0u8; 4096];
                let n = stream.read(&mut request).map_err(|_| blocked())?;
                let request = std::str::from_utf8(&request[..n]).map_err(|_| blocked())?;
                if !request.starts_with(&format!("GET {path} HTTP/1.1\r\n")) {
                    continue;
                }
                let response = zeroize::Zeroizing::new(format!(
                    "HTTP/1.1 302 Found\r\nLocation: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    url.as_str()
                ));
                stream
                    .write_all(response.as_bytes())
                    .map_err(|_| blocked())?;
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20))
            }
            Err(_) => return Err(blocked()),
        }
    }
    Err(blocked())
}

fn run_jellit(args: &[String]) -> Result<()> {
    run_product(args, false)
}

fn run_sayit(args: &[String]) -> Result<()> {
    run_product(args, true)
}

fn run_product(args: &[String], sayit: bool) -> Result<()> {
    use gleanit_daemon::product_connections::{Command as ProductCommand, Kind, Purpose};
    use gleanit_fabric::{jellit::Consent, product_connections::Purpose as WirePurpose};
    let command = if sayit { "sayit" } else { "jellit" };
    let usage = || {
        GleanItError::invalid_id(
            "Product",
            match args.first().map(String::as_str) {
                Some("connect") if sayit => String::from(
                    "要说明读哪些项目：glit sayit connect --all-projects，或 --projects <编号,编号>",
                ),
                _ => format!("这样写不对。看用法：glit {command} --help"),
            },
        )
    };
    let action = args.first().map(String::as_str).ok_or_else(usage)?;
    if !matches!(
        action,
        "connect" | "reauthorize" | "status" | "disconnect" | "cancel" | "pull" | "giving" | "link"
    ) {
        return Err(usage());
    }
    // 接 JellIt 只有一种接法：读做成了什么，也把他记得的交过去。
    let mut give_back = !sayit && action == "connect";
    let mut local = false;
    let (mut home, mut scope, mut purpose) = (
        None,
        None,
        if sayit {
            Some(Purpose::GleanItStructure)
        } else {
            None
        },
    );
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--home" if home.is_none() => {
                home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?))
            }
            "--purpose" if !sayit && purpose.is_none() => {
                purpose = Some(
                    match parse_flag_value(args, &mut i, "--purpose")?.as_str() {
                        "behavior" => Purpose::Behavior,
                        "feedback" => Purpose::Feedback,
                        _ => return Err(usage()),
                    },
                )
            }
            "--local" if action == "disconnect" => local = true,
            "--give-back" if sayit && action == "connect" => give_back = true,
            "--all-projects" if sayit && action == "connect" && scope.is_none() => {
                scope = Some(
                    serde_json::from_value(serde_json::json!({"project_ids":null}))
                        .map_err(|_| usage())?,
                )
            }
            "--projects" if sayit && action == "connect" && scope.is_none() => {
                let mut ids: Vec<String> = parse_flag_value(args, &mut i, "--projects")?
                    .split(',')
                    .map(str::to_owned)
                    .collect();
                ids.sort();
                scope = Some(
                    serde_json::from_value(serde_json::json!({"project_ids":ids}))
                        .map_err(|_| usage())?,
                );
            }
            _ => return Err(usage()), // Never echo unknown arguments that might contain a secret.
        }
        i += 1;
    }
    let purpose = purpose.unwrap_or(Purpose::Behavior);
    if sayit && action == "connect" && scope.is_none() {
        return Err(usage());
    }
    let client =
        require_daemon(&resolve_gleanit_home(home))?.with_timeout(Duration::from_secs(300));
    if action == "pull" && !sayit {
        return match client.call(&IpcRequest::JellItPull)? {
            IpcResponse::JellItPull(report) => {
                if read_by_a_person() {
                    println!(
                        "{}",
                        if report.connected {
                            format!(
                                "从 JellIt 取回来了：记下 {} 条，抹除 {} 条，读不懂的 {} 条。",
                                report.written, report.erased, report.unreadable
                            )
                        } else {
                            String::from("还没有接上 JellIt。接上：glit jellit connect")
                        }
                    );
                    return Ok(());
                }
                println!(
                    "connected={} written={} erased={} unreadable={}",
                    report.connected, report.written, report.erased, report.unreadable,
                );
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            _ => Err(unexpected_reply()),
        };
    }
    if action == "pull" {
        return match client.call(&IpcRequest::SayItPull)? {
            IpcResponse::SayItPull(report) => {
                // Counts only: no source IDs, payload or credential metadata in the summary.
                if read_by_a_person() {
                    let unsure = report.deletion.needs_confirmation.len();
                    if report.connected {
                        println!(
                            "从 SayIt 取回来了：新增 {} 条，更新 {} 条，抹除 {} 条。",
                            report.added, report.updated, report.erased
                        );
                    } else {
                        println!("还没有接上 SayIt。接上：glit sayit connect --all-projects");
                    }
                    if unsure > 0 {
                        println!("有 {unsure} 条要不要抹除得你来定，在控制台里看：glit open");
                    }
                    return Ok(());
                }
                println!(
                    "connected={} added={} updated={} erased={} cursor={} rebuilt={} needs_confirmation={}",
                    report.connected,
                    report.added,
                    report.updated,
                    report.erased,
                    report.cursor,
                    report.rebuilt,
                    report.deletion.needs_confirmation.len(),
                );
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            _ => Err(unexpected_reply()),
        };
    }
    let product = (if sayit { "SayIt" } else { "JellIt" }, command);
    let show = |view: &gleanit_daemon::product_connections::View| -> Result<()> {
        if read_by_a_person() {
            println!("{}", cli_words::product(view, product));
            return Ok(());
        }
        print_json(view)
    };
    if action == "giving" {
        return show_giving(&client, purpose, product);
    }
    if action == "link" && sayit {
        return link_sayit(&client);
    }
    if action == "link" {
        return link_product(&client, purpose, product.0);
    }
    let call = |command| -> Result<gleanit_daemon::product_connections::View> {
        match client.call(&IpcRequest::ProductConnection { purpose, command })? {
            IpcResponse::ProductConnection(view) => Ok(view),
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            _ => Err(unexpected_reply()),
        }
    };
    if action == "status" {
        return show(&call(ProductCommand::Status)?);
    }
    if action == "cancel" {
        let current = call(ProductCommand::Status)?;
        let operation = current
            .operation
            .ok_or_else(|| GleanItError::StorageError {
                detail: format!("没有要取消的：{} 上没有没接完的连接", product.0),
            })?;
        return show(&call(ProductCommand::Cancel { operation })?);
    }
    if local {
        eprintln!(
            "只清掉这台设备上的。{} 那边的连接还在，到它的设置里断开。",
            product.0
        );
        return show(&call(ProductCommand::Forget)?);
    }
    let kind = match action {
        "connect" => Kind::Connect,
        "reauthorize" => Kind::Reauthorize,
        "disconnect" => Kind::Disconnect,
        _ => return Err(usage()),
    };
    let started = call(ProductCommand::Begin {
        kind,
        resource_scope: scope,
        give_back,
    })?;
    if started.state == "revoked" {
        return show(&started);
    }
    let operation = started.operation.ok_or_else(unexpected_reply)?;
    let consent = match purpose {
        Purpose::GleanItStructure if started.give_back => WirePurpose::GleanItStructureContext,
        Purpose::GleanItStructure => WirePurpose::GleanItStructure,
        Purpose::Behavior if started.give_back => WirePurpose::BehaviorContext,
        Purpose::Behavior => WirePurpose::Behavior,
        Purpose::Feedback => WirePurpose::Feedback,
    };
    let owner = jellit_code(Consent::Owner, "先确认这台设备是你的")?;
    let grant = jellit_code(
        Consent::Product(consent),
        &format!("再用同一个账号同意接上 {}", product.0),
    )?;
    let done = call(ProductCommand::Authorize {
        operation,
        owner,
        grant,
    })?;
    show(&done)?;
    if kind == Kind::Connect && done.give_back {
        eprintln!("还差一步，核对过六位数才开始送：glit {} link", product.1);
    }
    Ok(())
}

fn giving_of(
    client: &IpcClient,
    request: &IpcRequest,
) -> Result<gleanit_daemon::product_giving::GivingView> {
    match client.call(request)? {
        IpcResponse::ProductGiving(view) => Ok(view),
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        _ => Err(unexpected_reply()),
    }
}

/// `glit sayit giving`、`glit jellit giving`：逐条列出会交过去的内容。
fn show_giving(
    client: &IpcClient,
    purpose: gleanit_daemon::product_connections::Purpose,
    (name, command): (&str, &str),
) -> Result<()> {
    let view = giving_of(client, &IpcRequest::ProductGiving { purpose })?;
    if !view.allowed {
        println!("现在没有东西交给 {name}。");
        return Ok(());
    }
    for item in view.items.iter().filter(|item| !item.refused) {
        println!("{}", item.text);
    }
    println!(
        "以上 {} 条会封好交给 {name}，只有你的 {name} 设备打得开。给哪几类在 glit open 的「编程工具」页拨。",
        view.items.iter().filter(|item| !item.refused).count()
    );
    if view.refused > 0 {
        println!("你在 {name} 里删过的不会再送。");
    }
    if view.paused {
        println!("你在 {name} 里停用了交回来的内容，现在什么都不送。");
    }
    if view.stopped {
        println!("{name} 换过钥匙，要重新接一下：glit {command} link");
    } else if !view.paired {
        println!("还差一步，核对过才开始送：glit {command} link");
    }
    Ok(())
}

/// `glit sayit link`：和控制台「你的产品」里按「核对六位数」走同一条路。
fn link_sayit(client: &IpcClient) -> Result<()> {
    use gleanit_types::products::{ProductAct, ProductRow};
    let row_of = |request: &IpcRequest| -> Result<ProductRow> {
        match client.call(request)? {
            IpcResponse::SeaProducts(view) => view
                .products
                .into_iter()
                .find(|row| row.product == "sayit")
                .ok_or_else(unexpected_reply),
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            _ => Err(unexpected_reply()),
        }
    };
    let act = |act, code| {
        row_of(&IpcRequest::SeaProductAct {
            product: String::from("sayit"),
            act,
            code,
        })
    };
    let can = |row: &ProductRow, act| row.buttons.iter().any(|button| button.act == act);
    // 先读一次，才知道 SayIt 现在是不是加密的；没读成的原因在下面那一行里说。
    client.call(&IpcRequest::SayItPull)?;
    let mut row = row_of(&IpcRequest::SeaProducts)?;
    if can(&row, ProductAct::Link) {
        row = act(ProductAct::Link, None)?;
    }
    let mut said = String::new();
    loop {
        if let Some(problem) = row.problem {
            return Err(GleanItError::PermissionDenied { detail: problem });
        }
        if row.note != said {
            eprintln!("{}", row.note);
            said.clone_from(&row.note);
        }
        if let Some(code) = &row.code {
            println!("{code}");
            eprint!("一样输入 y：");
            let mut answer = String::new();
            std::io::stdin()
                .read_line(&mut answer)
                .map_err(|e| GleanItError::StorageError {
                    detail: format!("回答没有读到：{e}"),
                })?;
            let same = answer.trim().eq_ignore_ascii_case("y");
            let answer = if same {
                ProductAct::Same
            } else {
                ProductAct::Different
            };
            row = act(answer, row.code)?;
            continue;
        }
        if !row.waiting {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
        row = row_of(&IpcRequest::SeaProducts)?;
    }
}

/// `glit jellit link`：两边各显示六位数，一样才接上。
fn link_product(
    client: &IpcClient,
    purpose: gleanit_daemon::product_connections::Purpose,
    name: &str,
) -> Result<()> {
    use gleanit_daemon::product_giving::LinkStep;
    let step = |step| giving_of(client, &IpcRequest::ProductLink { purpose, step });
    let mut view = step(LinkStep::Ask)?;
    if view.code.is_none() {
        eprintln!("打开 {name} 的设置，进「GleanIt」，点「核对」。");
    }
    let started = std::time::Instant::now();
    // 等人点开要好几分钟，中间网络断一下不算数。
    let mut missed = 0;
    while view.code.is_none() {
        if started.elapsed() > Duration::from_secs(600) {
            step(LinkStep::Stop)?;
            return Err(GleanItError::PermissionDenied {
                detail: String::from("十分钟里没有点开，这次作废。要接再运行一次。"),
            });
        }
        std::thread::sleep(Duration::from_secs(2));
        match step(LinkStep::Ask) {
            Ok(now) => (view, missed) = (now, 0),
            Err(GleanItError::StorageError { .. }) if missed < 5 => missed += 1,
            Err(error) => return Err(error),
        }
    }
    println!("{}", view.code.unwrap_or_default());
    eprint!("{name} 上显示的数和上面一样吗？一样输入 y：");
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|e| GleanItError::StorageError {
            detail: format!("回答没有读到：{e}"),
        })?;
    if answer.trim().eq_ignore_ascii_case("y") {
        step(LinkStep::Same)?;
        eprintln!("在 {name} 那边也点一下「一样」。");
        // 那边点过之后才收；等一会儿，好让头一批马上到。
        for _ in 0..30 {
            if let IpcResponse::Error { code, detail } = client.call(&IpcRequest::JellItPull)? {
                let error = map_ipc_error_code(&code, detail);
                if !matches!(error, GleanItError::StorageError { .. }) {
                    return Err(error);
                }
            }
            if giving_of(client, &IpcRequest::ProductGiving { purpose })?
                .last_given_ms
                .is_some()
            {
                println!("接上了，头一批已经送到。");
                return Ok(());
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        println!("这边接上了。{name} 那边点过「一样」之后，几分钟内会自己送过去。");
    } else {
        step(LinkStep::Stop)?;
        println!("没有接上，什么都不会送。");
    }
    Ok(())
}

/// 读口令：`--passphrase-stdin` 时读标准输入的第一行；否则在终端上提示输入（不回显）。
///
/// 交互式输入统一走 `rpassword`（Unix 与 Windows 共用同一条路径）。绝不调用 `stty`：
/// Windows 上它静默失败，会把口令明文回显在终端里。
fn read_passphrase(from_stdin: bool, prompt: &str) -> Result<String> {
    use std::io::{BufRead, IsTerminal};
    let stdin = std::io::stdin();
    let interactive = !from_stdin && stdin.is_terminal();
    let line = if interactive {
        rpassword::prompt_password(prompt).map_err(|e| GleanItError::StorageError {
            detail: format!("口令没有读到：{e}"),
        })?
    } else {
        let mut line = String::new();
        stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| GleanItError::StorageError {
                detail: format!("口令没有读到：{e}"),
            })?;
        line
    };
    let passphrase = line.trim_end_matches(['\r', '\n']).to_owned();
    if passphrase.is_empty() {
        return Err(GleanItError::PermissionDenied {
            detail: String::from("没有输入口令。"),
        });
    }
    Ok(passphrase)
}

/// `glit approve`：列出等你决定的事；`glit approve <编号>` 合进去，加 `--deny` 不要。
fn run_approve(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut deny = false;
    let mut id: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--deny" => deny = true,
            other if !other.starts_with('-') && id.is_none() => id = Some(String::from(other)),
            other => {
                return Err(usage_error("approve", &format!("不认识 {other}")));
            }
        }
        i += 1;
    }
    let glit_home = resolve_gleanit_home(home);
    let client = require_daemon(&glit_home)?.with_timeout(Duration::from_secs(120));
    let Some(id) = id else {
        return match client.call(&IpcRequest::Approvals)? {
            IpcResponse::Approvals(items) if items.is_empty() => {
                println!("没有等你决定的事。");
                Ok(())
            }
            IpcResponse::Approvals(items) => {
                for item in &items {
                    println!("{}  {}", item.id, item.task);
                    for file in &item.files {
                        println!("      {file}");
                    }
                }
                println!("合进去：glit approve <编号>；不要：glit approve <编号> --deny");
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            _ => Err(unexpected_reply()),
        };
    };
    match client.call(&IpcRequest::ApprovalDecide { id, approve: !deny })? {
        IpcResponse::ApprovalDecide(outcome) if outcome.approved => {
            println!(
                "已合进你的目录：{}",
                if outcome.applied_files.is_empty() {
                    String::from("（没有文件变化）")
                } else {
                    outcome.applied_files.join("、")
                }
            );
            Ok(())
        }
        IpcResponse::ApprovalDecide(outcome) => {
            println!("不要了：{} 的改动已丢掉，你的目录没动。", outcome.id);
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        _ => Err(unexpected_reply()),
    }
}

/// `glit bring <文件或目录>...`：把已有的笔记、规则与对话导出带进来；`--undo <批次>` 整批撤回。
fn run_bring(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut undo: Option<String> = None;
    let mut watch: Option<(PathBuf, bool)> = None;
    let mut about_me = false;
    let mut before_pairing = false;
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            "--about-me" => about_me = true,
            "--before-pairing" => before_pairing = true,
            "--undo" => undo = Some(parse_flag_value(args, &mut i, "--undo")?.clone()),
            "--watch" => {
                watch = Some((
                    PathBuf::from(parse_flag_value(args, &mut i, "--watch")?),
                    false,
                ));
            }
            "--unwatch" => {
                watch = Some((
                    PathBuf::from(parse_flag_value(args, &mut i, "--unwatch")?),
                    true,
                ));
            }
            other => paths.push(PathBuf::from(other)),
        }
        i += 1;
    }
    let glit_home = resolve_gleanit_home(home);
    let client = require_daemon(&glit_home)?.with_timeout(Duration::from_secs(600));
    if let Some((dir, stop)) = watch {
        let dir = fs::canonicalize(&dir).unwrap_or(dir);
        return match client.call(&IpcRequest::ImportWatch {
            path: Some(dir.clone()),
            stop,
        })? {
            IpcResponse::ImportWatch(report) => {
                if stop {
                    println!("不再看 {}。已经带进来的留着。", dir.display());
                } else {
                    println!(
                        "会一直看着 {}：每五分钟重读一次，新增的带进来，改了的接替，连续两次都不在的抹除。",
                        dir.display()
                    );
                }
                println!(
                    "这一次：新增 {} 个文件，更新 {} 个，抹除 {} 个。",
                    report.added, report.updated, report.erased
                );
                for path in &report.unavailable {
                    println!(
                        "{path} 这次读不全，或者整个空了：可能是没挂上，带进来过的都先留着。真要全部撤掉，用 glit bring --undo <批次>。"
                    );
                }
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            _ => Err(unexpected_reply()),
        };
    }
    if let Some(batch_id) = undo {
        return match client.call(&IpcRequest::ImportUndo { batch_id })? {
            IpcResponse::ImportUndo(report) => {
                println!(
                    "已撤回批次 {}：抹除了 {} 条。",
                    report.batch_id, report.erased
                );
                Ok(())
            }
            IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
            _ => Err(unexpected_reply()),
        };
    }
    if paths.is_empty() && !before_pairing {
        return Err(GleanItError::StorageError {
            detail: String::from(
                "用法: glit bring <文件或目录>...（Markdown、纯文本、对话导出的 conversations.json、角色卡 JSON 或 PNG）；--about-me 把这些记进「关于我」；glit bring --undo <批次>；glit bring --before-pairing 带进这台设备配对之前自己记下的；glit bring --watch <目录> 一直看着一个笔记目录（--unwatch 取消）",
            ),
        });
    }
    let paths = paths
        .into_iter()
        .map(|p| fs::canonicalize(&p).unwrap_or(p))
        .collect();
    let request = if before_pairing {
        IpcRequest::ImportBeforePairing
    } else {
        IpcRequest::ImportNotes { paths, about_me }
    };
    match client.call(&request)? {
        IpcResponse::ImportNotes(report) => {
            println!(
                "带进来 {} 条（来自 {} 处），批次 {}。不想要了：glit bring --undo {}",
                report.added, report.files, report.batch_id, report.batch_id
            );
            if !report.skipped_files.is_empty() {
                println!(
                    "没有读的文件（格式不认识或太大）：{}",
                    report.skipped_files.len()
                );
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        _ => Err(unexpected_reply()),
    }
}

/// `glit reflect`：让他现在就回想一次最近的相处（平时在你不在场时自己进行）。
fn run_reflect(args: &[String]) -> Result<()> {
    let quiet = args.iter().any(|a| a == "--quiet");
    let speak = args.iter().any(|a| a == "--speak-first");
    let explore = args.iter().any(|a| a == "--explore");
    let show_sent = args.iter().any(|a| a == "--show-sent");
    let quiet_hours = args
        .iter()
        .position(|a| a == "--quiet-hours")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let rest: Vec<String> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| {
            !matches!(
                a.as_str(),
                "--quiet" | "--speak-first" | "--explore" | "--quiet-hours" | "--show-sent"
            ) && !(quiet_hours.is_some()
                && *i > 0
                && args.get(i - 1).map(String::as_str) == Some("--quiet-hours"))
        })
        .map(|(_, a)| a.clone())
        .collect();
    let home = parse_optional_home("reflect", &rest)?;
    let glit_home = resolve_gleanit_home(home);
    if let Some(window) = quiet_hours {
        let parsed = if window == "off" {
            None
        } else {
            let (start, end) = window
                .split_once('-')
                .and_then(|(a, b)| Some((a.parse::<u8>().ok()?, b.parse::<u8>().ok()?)))
                .filter(|(a, b)| *a < 24 && *b <= 24)
                .ok_or_else(|| GleanItError::StorageError {
                    detail: String::from("时段这样写：glit reflect --quiet-hours 23-8；取消写 off"),
                })?;
            Some((start, end))
        };
        gleanit_daemon::reflection::set_quiet_hours(&glit_home, parsed)?;
        match parsed {
            Some((start, end)) => println!("{start} 点到 {end} 点之间他不回想、也不出去读。"),
            None => println!("不再设不打扰的时段。"),
        }
        return Ok(());
    }
    if show_sent {
        match gleanit_daemon::reflection::sent_view(&glit_home).last {
            Some(sent) => println!("上一次送出去的原样：\n\n{}", sent.text),
            None => println!("还没有送出去过。"),
        }
        return Ok(());
    }
    if quiet || speak {
        gleanit_daemon::reflection::set_quiet(&glit_home, quiet)?;
        println!(
            "{}",
            if quiet {
                "他不再先开口。用 glit reflect --speak-first 恢复。"
            } else {
                "他会在有话想说时，在下次见面开场提一句（一天至多一次）。"
            }
        );
        return Ok(());
    }
    let client = require_daemon(&glit_home)?.with_timeout(Duration::from_secs(300));
    let request = if explore {
        IpcRequest::ExploreNow
    } else {
        IpcRequest::ReflectNow
    };
    match client.call(&request)? {
        IpcResponse::Reflection(report) => {
            if report.ran {
                println!(
                    "{}：提出 {} 条，留下 {} 条，{} 条等更多证据。",
                    report.note, report.proposed, report.accepted, report.pending
                );
            } else {
                println!("这次没有回想：{}。", report.note);
            }
            Ok(())
        }
        IpcResponse::Error { detail, .. } => Err(GleanItError::StorageError { detail }),
        _ => Err(unexpected_reply()),
    }
}

/// `glit identity`：看他现在叫什么、怎么说自己。名字和自述由他自己改，这里只看。
fn run_identity(args: &[String]) -> Result<()> {
    let client = require_daemon(&resolve_gleanit_home(parse_optional_home(
        "identity", args,
    )?))?;
    match client.call(&IpcRequest::SeaSelf)? {
        IpcResponse::SeaSelf(view) => {
            if view.identity.is_empty() {
                println!("他还没给自己起名字。有想法可以在聊天时跟他说，用不用由他定。");
            }
            for block in &view.identity {
                println!("{}：{}", block.label, block.text);
            }
            for other in &view.elsewhere {
                println!(
                    "\n另一台设备（{}）上的他是这样写的，等他自己定以哪一版为准：",
                    other.device_id
                );
                for block in &other.identity {
                    println!("{}：{}", block.label, block.text);
                }
            }
            Ok(())
        }
        IpcResponse::Error { code, detail } => Err(map_ipc_error_code(&code, detail)),
        _ => Err(unexpected_reply()),
    }
}

/// `glit import <导出包>`：把导出恢复进一个空的家目录。
fn run_import(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut zip_path: Option<PathBuf> = None;
    let mut from_stdin = false;
    let mut open = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--passphrase-stdin" => from_stdin = true,
            "--open" => open = true,
            "--home" => home = Some(PathBuf::from(parse_flag_value(args, &mut i, "--home")?)),
            other if zip_path.is_none() => zip_path = Some(PathBuf::from(other)),
            other => {
                return Err(usage_error("import", &format!("不认识 {other}")));
            }
        }
        i += 1;
    }
    let zip_path = zip_path.ok_or_else(|| GleanItError::StorageError {
        detail: String::from("要说明从哪份导出恢复：glit import <文件.zip>；不用口令加 --open"),
    })?;
    let glit_home = resolve_gleanit_home(home);
    if open {
        let report = restore_offline(&glit_home, &zip_path, None)?;
        println!(
            "读回来了：{}，{} 条往事，{} 条记录。这台是新的身份，要同步先 glit login。运行 glit up 启动。",
            report.agent_name, report.memories, report.events_imported
        );
        return Ok(());
    }
    let passphrase = read_passphrase(from_stdin, "导出时的口令：")?;
    let report = restore_offline(&glit_home, &zip_path, Some(&passphrase))?;
    println!(
        "{} 回来了：{} 条往事，{} 条记录。运行 glit up 启动，然后打开你的编程工具。",
        report.agent_name, report.memories, report.events_imported
    );
    Ok(())
}

fn run_export(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut include_sealed_spine = true;
    let mut zip_path: Option<PathBuf> = None;
    let mut recoverable = true;
    let mut from_stdin = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--no-sealed-spine" => include_sealed_spine = false,
            "--readable-only" => recoverable = false,
            "--passphrase-stdin" => from_stdin = true,
            "--home" => {
                let v = parse_flag_value(args, &mut i, "--home")?;
                home = Some(PathBuf::from(v));
            }
            other if zip_path.is_none() => zip_path = Some(PathBuf::from(other)),
            other => {
                return Err(usage_error("export", &format!("不认识 {other}")));
            }
        }
        i += 1;
    }

    let target_zip = zip_path.ok_or_else(|| GleanItError::StorageError {
        detail: String::from("要说明导出到哪：glit export <文件.zip>"),
    })?;
    // 写文件的是后台程序，它的当前目录和这里不同。
    let target_zip = std::path::absolute(&target_zip).unwrap_or(target_zip);
    let glit_home = resolve_gleanit_home(home);
    // 没有终端、也没有用 --passphrase-stdin 时，问不了口令：只导出能读的那一份。
    let can_ask = from_stdin || std::io::IsTerminal::is_terminal(&std::io::stdin());
    let passphrase = if recoverable && can_ask {
        let first = !glit_home.join("identity/owner_passphrase.json").exists();
        let passphrase = read_passphrase(
            from_stdin,
            if first {
                "给恢复包设一个口令："
            } else {
                "口令："
            },
        )?;
        // 第一次是在设口令：打错一个字，以后就打不开了。
        if first && !from_stdin && read_passphrase(false, "再输一遍：")? != passphrase {
            return Err(GleanItError::PermissionDenied {
                detail: String::from("两遍口令不一样，没有导出。"),
            });
        }
        Some(passphrase)
    } else {
        None
    };
    let (_via_ipc, can_restore) = export_offline_or_via_ipc(
        &glit_home,
        &target_zip,
        ZipExportOptions {
            include_spine_packs: include_sealed_spine,
        },
        passphrase.as_deref(),
    )?;
    if can_restore {
        println!(
            "已导出到 {}。在另一台设备上用 glit import 和这个口令恢复。",
            target_zip.display()
        );
    } else {
        println!(
            "已导出到 {}。没有设口令，只能用 glit import --open 凭它重新开始。",
            target_zip.display()
        );
    }
    Ok(())
}

fn parse_optional_home(command: &str, args: &[String]) -> Result<Option<PathBuf>> {
    let mut home = None;
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == "--home" {
            let v = parse_flag_value(args, &mut i, "--home")?;
            home = Some(PathBuf::from(v));
        } else {
            return Err(usage_error(command, &format!("不认识 {}", args[i])));
        }
        i += 1;
    }
    Ok(home)
}

fn parse_home_and_json_flags(command: &str, args: &[String]) -> Result<(Option<PathBuf>, bool)> {
    let mut home = None;
    let mut json_mode = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_mode = true,
            "--home" => {
                let v = parse_flag_value(args, &mut i, "--home")?;
                home = Some(PathBuf::from(v));
            }
            other => {
                return Err(usage_error(command, &format!("不认识 {other}")));
            }
        }
        i += 1;
    }
    Ok((home, json_mode))
}

fn dispatch_cli(raw_args: Vec<String>) -> Result<()> {
    let Some((subcmd, rest)) = raw_args.split_first() else {
        print!("{USAGE_TEXT}");
        return Ok(());
    };
    // login 与 pair 有自己更细的说明。
    if !matches!(subcmd.as_str(), "login" | "pair")
        && matches!(rest.first().map(String::as_str), Some("--help" | "-h"))
        && let Some(usage) = command_usage(subcmd)
    {
        print!("{usage}");
        return Ok(());
    }
    match subcmd.as_str() {
        "-h" | "--help" | "help" => {
            print!("{USAGE_TEXT}");
            Ok(())
        }
        "-V" | "--version" | "version" => {
            println!("{VERSION_BANNER}");
            Ok(())
        }
        "up" => run_up(rest),
        "down" => run_down(rest),
        "open" => run_open(rest),
        "feedback" => run_feedback(rest),
        "status" => run_status(rest),
        "agents" => run_agents(rest),
        "delegate" => run_delegate(rest),
        "connect" => run_connect(rest),
        "install" => run_install(rest),
        "uninstall" => run_uninstall(),
        "doctor" => run_doctor(rest),
        "hook" => run_host_hook(rest),
        "mcp" => run_host_mcp(rest),
        "statusline" => run_host_status_line(rest),
        "export" => run_export(rest),
        "identity" => run_identity(rest),
        "login" => run_login(rest),
        "pair" => run_pair(rest),
        "nodes" => run_nodes(rest),
        "sayit" => run_sayit(rest),
        "jellit" => run_jellit(rest),
        "import" => run_import(rest),
        "reflect" => run_reflect(rest),
        "bring" => run_bring(rest),
        "approve" => run_approve(rest),
        "source" => gleanit_daemon::source_cli::run(rest),
        other => Err(GleanItError::StorageError {
            detail: format!("没有 {other} 这个命令。看有哪些：glit help"),
        }),
    }
}

/// 几个程序装成一个文件：按被叫的名字，或第一个参数，决定这一次是谁。
fn program_of(called: &str, args: &mut Vec<String>) -> String {
    let known = |name: &str| {
        matches!(name, "gleanitd" | "gleanit-sandbox-exec")
            || (cfg!(target_os = "linux") && name == "gleanit-tray")
    };
    let called = Path::new(called)
        .file_stem()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default();
    if known(called) {
        return String::from(called);
    }
    if args.first().is_some_and(|first| known(first)) {
        return args.remove(0);
    }
    String::from("glit")
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().collect();
    let called = if args.is_empty() {
        String::new()
    } else {
        args.remove(0)
    };
    match program_of(&called, &mut args).as_str() {
        "gleanitd" => return gleanit_daemon::daemon_cli::run(args),
        "gleanit-sandbox-exec" => return gleanit_sandbox::exec_cli::run(args),
        #[cfg(target_os = "linux")]
        "gleanit-tray" => return gleanit_tray::run(),
        _ => {}
    }
    let during = During::of(args.first().map_or("", String::as_str));
    match dispatch_cli(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{} [{}]", cli_words::failure(during, &err), err.code());
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod user_service_tests {
    use super::*;

    #[test]
    fn one_file_answers_to_every_name() {
        let run = |called: &str, args: &[&str]| {
            let mut args: Vec<String> = args.iter().map(|arg| String::from(*arg)).collect();
            let program = program_of(called, &mut args);
            (program, args.join(" "))
        };
        let is = |program: &str, args: &str| (String::from(program), String::from(args));
        assert_eq!(run("/p/bin/glit", &["status"]), is("glit", "status"));
        assert_eq!(run("glit", &[]), is("glit", ""));
        assert_eq!(run("/p/bin/gleanitd", &["-V"]), is("gleanitd", "-V"));
        assert_eq!(run("glit.exe", &["gleanitd", "-V"]), is("gleanitd", "-V"));
        assert_eq!(
            run("gleanit-sandbox-exec", &["-c", "gleanitd"]),
            is("gleanit-sandbox-exec", "-c gleanitd")
        );
    }

    #[test]
    fn each_command_can_explain_itself() {
        let connect = command_usage("connect").unwrap_or_default();
        assert!(
            connect.contains("--undo") && !connect.contains("doctor"),
            "{connect}"
        );
        assert!(command_usage("nodes").is_some_and(|text| text.lines().count() == 1));
        assert!(command_usage("nope").is_none());
    }

    #[test]
    fn systemd_unit_is_used_only_for_the_home_it_manages() {
        let unit = "[Service]\nExecStart=/p/bin/gleanitd\nEnvironment=GLEANIT_HOME=/h/.gleanit\n";
        assert!(systemd_unit_manages(unit, Path::new("/h/.gleanit")));
        // 测试与临时家目录绝不能把用户真实的服务拉起来。
        assert!(!systemd_unit_manages(unit, Path::new("/tmp/glit-test")));
        assert!(!systemd_unit_manages(unit, Path::new("/h/.gleanit/sub")));
    }

    #[test]
    fn launchd_plist_is_used_only_for_the_home_it_manages() {
        let plist = "<dict><key>GLEANIT_HOME</key><string>/Users/u/.gleanit</string></dict>";
        assert!(launchd_plist_manages(plist, Path::new("/Users/u/.gleanit")));
        assert!(!launchd_plist_manages(plist, Path::new("/Users/u/other")));
    }
}
