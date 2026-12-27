//! 一片临时的海：凭公开格式灌进去，起真的后台程序，经本机接口取回。

use std::fs;
use std::path::{Path, PathBuf};

use gleanit_daemon::{
    DaemonConfig, DaemonHandle, GleanItDaemon, IpcClient, IpcRequest, IpcResponse, restore_offline,
};
use serde_json::{Value, json};

use crate::Outcome;

pub const DAY_MS: u64 = 86_400_000;
const HOST: &str = "claude-code";

/// 要灌进去的一条往事。
pub struct Entry {
    pub id: String,
    pub text: String,
    pub at_ms: u64,
}

pub struct Sea {
    home: PathBuf,
    client: IpcClient,
    daemon: DaemonHandle,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

/// 公开格式里的一条往事，字段见 `spec/export.md`。
fn record(entry: &Entry) -> Value {
    json!({
        "type": "memory", "id": entry.id, "kind": "fact", "topic": null,
        "content": entry.text, "about": [], "salience": 0.9, "evidence_count": 1,
        "constant": false, "untrusted": false, "muted": false, "pressure_flags": [],
        "authority": "MEMORY",
        "mutability": {
            "mode": "free", "min_evidence": 1, "min_sessions": 1, "min_days": 0,
            "cooldown_days": 0, "max_pressure_ratio": 1.0, "reflector_agreement": 1,
            "prior": 1.0, "budget_per_episode": 1.0, "budget_total": 1.0, "budget_spent": 0.0
        },
        "valid_from_ms": entry.at_ms, "invalid_at_ms": null, "triggers": [],
        "provenance": {
            "written_by": "import", "at_ms": entry.at_ms, "source_event_ids": ["bench"],
            "model": null, "supersedes": null, "dependencies": []
        }
    })
}

impl Sea {
    /// 等同于 `glit import --open` 再 `glit up`。
    pub fn open(home: &Path, entries: &[Entry]) -> Outcome<Self> {
        let _ = fs::remove_dir_all(home);
        let source = home.with_extension("jsonl");
        // 一条都没有的那一类，公开格式里不写数目。
        let counts = if entries.is_empty() {
            json!({})
        } else {
            json!({"memory": entries.len()})
        };
        let mut lines = vec![
            json!({
                "type": "header", "format": "gleanit.export.v1", "exported_at_ms": now_ms(),
                "name": "bench", "counts": counts
            })
            .to_string(),
        ];
        lines.extend(entries.iter().map(|entry| record(entry).to_string()));
        fs::write(&source, lines.join("\n") + "\n")?;
        let restored = restore_offline(home, &source, None);
        fs::remove_file(&source)?;
        restored?;
        let mut config = DaemonConfig::new(home.to_path_buf());
        // 不找本机的编程工具：评测里没有对话，也不该碰到别人的配置。
        config.discovery_search_paths = Some(Vec::new());
        let daemon = GleanItDaemon::start(config)?;
        let client = IpcClient::from_home_unprobed(home).ok_or("后台程序没有起来")?;
        Ok(Self {
            home: home.to_path_buf(),
            client,
            daemon,
        })
    }

    /// 会话开场时带入的文字。
    pub fn start(&self, session: &str) -> Outcome<String> {
        context(self.client.call(&IpcRequest::HostSessionStart {
            host: HOST.into(),
            session_id: session.into(),
            cwd: None,
            source: "startup".into(),
        })?)
    }

    /// 用户说出一句话时自动带入的文字；什么都不带时为空串。
    pub fn say(&self, session: &str, prompt: &str) -> Outcome<String> {
        context(self.client.call(&IpcRequest::HostPromptSubmit {
            host: HOST.into(),
            session_id: session.into(),
            cwd: None,
            prompt: prompt.into(),
            transcript_path: None,
        })?)
    }

    /// 调一次工具，先登记票据，和真实的钩子一样。返回文字与是否报错。
    pub fn tool(&self, session: &str, tool: &str, arguments: &Value) -> Outcome<(String, bool)> {
        self.client.call(&IpcRequest::HostToolTicket {
            host: HOST.into(),
            session_id: session.into(),
            tool: tool.into(),
            arguments: arguments.clone(),
        })?;
        match self.client.call(&IpcRequest::HostToolCall {
            host: Some(HOST.into()),
            tool: tool.into(),
            arguments: arguments.clone(),
        })? {
            IpcResponse::HostToolResult { text, is_error } => Ok((text, is_error)),
            other => Err(format!("{tool} 得到意外的回答：{other:?}").into()),
        }
    }

    /// 主动查：`recall` 工具的原样输出。
    pub fn recall(&self, session: &str, query: &str, limit: usize) -> Outcome<String> {
        let (text, failed) =
            self.tool(session, "recall", &json!({"query": query, "limit": limit}))?;
        if failed {
            return Err(format!("recall 报错：{text}").into());
        }
        Ok(text)
    }

    /// 回合结束，附上对话记录，让后台程序核对这句话确实是用户说的。
    pub fn end_turn(&self, session: &str, prompt: &str) -> Outcome<()> {
        let transcript = self.home.join(format!("{session}.jsonl"));
        fs::write(
            &transcript,
            json!({"type": "user", "message": {"role": "user", "content": prompt}}).to_string()
                + "\n",
        )?;
        self.client.call(&IpcRequest::HostTurnEnd {
            host: HOST.into(),
            session_id: session.into(),
            transcript_path: Some(transcript),
        })?;
        Ok(())
    }

    pub fn close(mut self) -> Outcome<()> {
        self.daemon.shutdown()?;
        fs::remove_dir_all(&self.home)?;
        Ok(())
    }
}

fn context(response: IpcResponse) -> Outcome<String> {
    match response {
        IpcResponse::HostContext { context } => Ok(context),
        other => Err(format!("带入时得到意外的回答：{other:?}").into()),
    }
}

/// 从带入或查回的文字里，按出现的先后读出往事编号。
pub fn ids_in(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.strip_prefix('['))
        .filter_map(|line| {
            line.strip_prefix("id=")
                .unwrap_or(line)
                .split([' ', ']'])
                .next()
        })
        .filter(|id| id.starts_with("mem-"))
        .collect()
}
