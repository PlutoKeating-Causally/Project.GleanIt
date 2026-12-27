//! `glit source`：接上、查看、重读、移除只读的外部资料。

use std::io::{BufRead as _, IsTerminal as _};
use std::path::PathBuf;
use std::time::Duration;

use gleanit_types::{GleanItError, Result};

use crate::daemon::resolve_gleanit_home;
use crate::local_ipc::{IpcClient, IpcRequest, IpcResponse};
use crate::sources::{SourceKind, SourceToken, SourceView, SourcesView};

const USAGE: &str = "\
用法：
  glit source add folder <目录>              本机的 Markdown 目录，Obsidian 库也可以
  glit source add feed <https://…>           RSS、Atom 或站点地图
  glit source add notion <页面地址>          连同它下面的子页面；会问你内部集成的令牌
  glit source list                           看看接了哪些、上次什么时候读的
  glit source read [编号]                    现在就重读一次；不写编号就全部重读
  glit source remove <编号>                  移除，索引和令牌一并删掉

只在你查往事时用到，标明来源，只当参考；内容不进他的记忆，也不去别的设备。
";

fn failed(detail: impl Into<String>) -> GleanItError {
    GleanItError::StorageError {
        detail: detail.into(),
    }
}

fn ask(client: &IpcClient, request: &IpcRequest) -> Result<SourcesView> {
    match client.call(request)? {
        IpcResponse::SeaSources(view) => Ok(view),
        IpcResponse::Error { detail, .. } => Err(failed(detail)),
        _ => Err(failed("后台程序返回了意外的回答")),
    }
}

/// 令牌不写在命令行上：别的程序看得到命令行。终端里问，接了管道就读一行。
fn read_token() -> Result<SourceToken> {
    let token = if std::io::stdin().is_terminal() {
        rpassword::prompt_password("Notion 内部集成的令牌（输入时不显示）：")
    } else {
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line).map(|_| line)
    };
    token
        .map(SourceToken::new)
        .map_err(|e| failed(format!("没有读到令牌: {e}")))
}

fn describe(source: &SourceView) -> String {
    let kind = match source.kind {
        SourceKind::Folder => "目录",
        SourceKind::Feed => "订阅",
        SourceKind::Notion => "Notion",
    };
    let read = source.last_read_ms.map_or_else(
        || String::from("还没有读到"),
        |ms| {
            let day = gleanit_ewave::format_day(crate::reflection::today(ms) * 86_400_000);
            format!("{} 篇，{day} 读的", source.items)
        },
    );
    let problem = source
        .problem
        .as_ref()
        .map_or_else(String::new, |why| format!("\n    {why}"));
    format!(
        "{}  {kind}「{}」  {read}\n    {}{problem}",
        source.id, source.name, source.location
    )
}

pub fn run(args: &[String]) -> Result<()> {
    let mut home: Option<PathBuf> = None;
    let mut words: Vec<&str> = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--home" {
            home = Some(args.next().ok_or_else(|| failed("--home 缺少目录"))?.into());
        } else {
            words.push(arg);
        }
    }
    let client = || {
        IpcClient::connect_from_home(&resolve_gleanit_home(home.clone()))?
            .map(|client| client.with_timeout(Duration::from_secs(120)))
            .ok_or_else(|| failed("后台程序没在运行，先执行 glit up"))
    };
    let view = match words.as_slice() {
        ["add", kind, location] => {
            let kind = match *kind {
                "folder" => SourceKind::Folder,
                "feed" => SourceKind::Feed,
                "notion" => SourceKind::Notion,
                _ => return Err(failed(format!("不认识这一种：{kind}\n{USAGE}"))),
            };
            let client = client()?;
            // 命令行里的相对路径按当前目录算；后台程序不知道你在哪个目录里。
            let location = match std::path::absolute(location) {
                Ok(path) if kind == SourceKind::Folder && !location.starts_with("~/") => {
                    path.to_string_lossy().into_owned()
                }
                _ => String::from(*location),
            };
            let token = (kind == SourceKind::Notion).then(read_token).transpose()?;
            ask(
                &client,
                &IpcRequest::SeaSourceAdd {
                    kind,
                    location,
                    token,
                },
            )?
        }
        ["list"] => ask(&client()?, &IpcRequest::SeaSources)?,
        ["read"] => {
            let client = client()?;
            let mut view = ask(&client, &IpcRequest::SeaSources)?;
            for source in view.sources.clone() {
                view = ask(&client, &IpcRequest::SeaSourceRead { id: source.id })?;
            }
            view
        }
        ["read", id] => ask(&client()?, &IpcRequest::SeaSourceRead { id: (*id).into() })?,
        ["remove", id] => {
            let view = ask(
                &client()?,
                &IpcRequest::SeaSourceRemove { id: (*id).into() },
            )?;
            println!("移除了，索引和令牌都已删掉。");
            view
        }
        _ => {
            print!("{USAGE}");
            return Ok(());
        }
    };
    if view.sources.is_empty() {
        println!("还没有接上外部资料。glit source add 可以接一处。");
    }
    for source in &view.sources {
        println!("{}", describe(source));
    }
    Ok(())
}
