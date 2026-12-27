//! 本机后台程序的接口。它每次启动都会换端口和令牌，所以每次都现读运行文件。

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use gleanit_types::products::{ProductAct, ProductsView};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const PATIENCE: Duration = Duration::from_secs(8);

/// 他回想时送给编程工具的一次，原样。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Sent {
    pub at_ms: i64,
    pub text: String,
}

#[derive(Deserialize)]
struct SentView {
    last: Option<Sent>,
}

#[derive(Deserialize)]
struct Runtime {
    ipc_http_addr: SocketAddr,
}

#[derive(Deserialize)]
struct Reply {
    kind: String,
    #[serde(default)]
    data: Value,
}

#[derive(Deserialize)]
struct Refusal {
    code: String,
    #[serde(default)]
    detail: String,
}

/// 后台程序没有办成。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Unreachable,
    Refused { code: String, detail: String },
}

pub type Answer<T> = Result<T, Trouble>;

/// 界面能问后台程序的事。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Products,
    Act {
        product: String,
        act: ProductAct,
        /// 按下时这一行亮着的六位数。
        code: Option<String>,
    },
    Sent,
}

/// 对应的回答，带着当时问的是什么。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    Products(Answer<ProductsView>),
    Acted {
        product: String,
        view: Answer<ProductsView>,
    },
    Sent(Answer<Option<Sent>>),
}

#[derive(Clone, Debug)]
pub struct Daemon {
    home: PathBuf,
}

impl Daemon {
    #[must_use]
    pub const fn new(home: PathBuf) -> Self {
        Self { home }
    }

    #[must_use]
    pub fn ask(&self, ask: Ask) -> Told {
        match ask {
            Ask::Products => Told::Products(self.call(&json!({"method": "sea_products"}))),
            Ask::Act { product, act, code } => {
                let view = self.call(&json!({
                    "method": "sea_product_act",
                    "params": {"product": product, "act": act, "code": code},
                }));
                Told::Acted { product, view }
            }
            Ask::Sent => Told::Sent(
                self.call::<SentView>(&json!({"method": "sea_sent"}))
                    .map(|view| view.last),
            ),
        }
    }

    fn call<T: DeserializeOwned>(&self, body: &Value) -> Answer<T> {
        let raw = exchange(&self.home, body).ok_or(Trouble::Unreachable)?;
        read(&raw)
    }
}

/// 一问一答，对方答完就挂断。
fn exchange(home: &Path, body: &Value) -> Option<Vec<u8>> {
    let run = home.join("run");
    let runtime: Runtime = serde_json::from_slice(&fs::read(run.join("daemon.json")).ok()?).ok()?;
    let token = fs::read_to_string(run.join("daemon.token")).ok()?;
    let addr = runtime.ipc_http_addr;
    let body = body.to_string();
    let mut stream = TcpStream::connect_timeout(&addr, PATIENCE).ok()?;
    stream.set_read_timeout(Some(PATIENCE)).ok()?;
    stream.set_write_timeout(Some(PATIENCE)).ok()?;
    let request = format!(
        "POST /v1/rpc HTTP/1.1\r\nHost: {addr}\r\nx-glit-ipc-token: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        token.trim(),
        body.len(),
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).ok()?;
    let head = raw.windows(4).position(|four| four == b"\r\n\r\n")?;
    Some(raw.split_off(head + 4))
}

fn read<T: DeserializeOwned>(raw: &[u8]) -> Answer<T> {
    let reply: Reply = serde_json::from_slice(raw).map_err(|_| Trouble::Unreachable)?;
    if reply.kind == "error" {
        let refusal: Refusal =
            serde_json::from_value(reply.data).map_err(|_| Trouble::Unreachable)?;
        return Err(Trouble::Refused {
            code: refusal.code,
            detail: refusal.detail,
        });
    }
    serde_json::from_value(reply.data).map_err(|_| Trouble::Unreachable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_keeps_what_the_daemon_said() {
        let raw = r#"{"kind":"error","data":{"code":"PERMISSION_DENIED","detail":"没有这款产品"}}"#;
        assert_eq!(
            read::<ProductsView>(raw.as_bytes()),
            Err(Trouble::Refused {
                code: String::from("PERMISSION_DENIED"),
                detail: String::from("没有这款产品"),
            })
        );
    }

    #[test]
    fn the_last_send_is_read_with_its_time_and_text() {
        let raw =
            r#"{"kind":"sea_sent","data":{"last":{"at_ms":1800000000000,"text":"昨天说到搬家"}}}"#;
        assert_eq!(
            read::<SentView>(raw.as_bytes()).map(|view| view.last),
            Ok(Some(Sent {
                at_ms: 1_800_000_000_000,
                text: String::from("昨天说到搬家"),
            }))
        );
    }

    #[test]
    fn nothing_running_is_unreachable() {
        let daemon = Daemon::new(PathBuf::from("/nonexistent"));
        assert_eq!(
            daemon.ask(Ask::Products),
            Told::Products(Err(Trouble::Unreachable))
        );
    }

    #[test]
    fn a_question_is_one_post_with_the_token() -> Result<(), Box<dyn std::error::Error>> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let home = std::env::temp_dir().join(format!("gleanit-window-{}", addr.port()));
        fs::create_dir_all(home.join("run"))?;
        fs::write(
            home.join("run/daemon.json"),
            json!({"pid": 1, "ipc_http_addr": addr}).to_string(),
        )?;
        fs::write(home.join("run/daemon.token"), "secret\n")?;
        let server = std::thread::spawn(move || -> std::io::Result<String> {
            let (mut stream, _) = listener.accept()?;
            let mut heard = String::new();
            while !heard.ends_with("}}") {
                let mut part = [0; 512];
                let read = stream.read(&mut part)?;
                heard.push_str(&String::from_utf8_lossy(&part[..read]));
            }
            stream.write_all(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"kind\":\"sea_products\",\"data\":{\"products\":[],\"open\":null}}".as_bytes(),
            )?;
            Ok(heard)
        });
        let told = Daemon::new(home.clone()).ask(Ask::Act {
            product: String::from("jellit"),
            act: ProductAct::Same,
            code: Some(String::from("052039")),
        });
        let heard = server.join().map_err(|_| "the server thread failed")??;
        fs::remove_dir_all(home)?;
        assert_eq!(
            told,
            Told::Acted {
                product: String::from("jellit"),
                view: Ok(ProductsView {
                    products: Vec::new(),
                    open: None,
                }),
            }
        );
        assert!(heard.starts_with("POST /v1/rpc HTTP/1.1\r\n"));
        assert!(heard.contains("\r\nx-glit-ipc-token: secret\r\n"));
        assert!(heard.contains(r#"{"act":"same","code":"052039","product":"jellit"}"#));
        Ok(())
    }
}
