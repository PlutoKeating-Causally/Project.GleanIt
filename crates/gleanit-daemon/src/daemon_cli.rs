//! `gleanitd` — GleanIt 本机后台独占脊柱守护进程的命令行入口。

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::cli_words::{During, failure};
use crate::{DaemonConfig, GleanItDaemon, resolve_gleanit_home};
use gleanit_types::{GleanItError, Result};

const VERSION_BANNER: &str = concat!("gleanitd ", env!("CARGO_PKG_VERSION"));

const HELP_TEXT: &str = "\
GleanIt 的后台程序。平时用 glit up 启动它，不用直接运行。

用法：
  gleanitd [选项]

选项：
  --home <目录>               数据目录（也可以设 GLEANIT_HOME）
  --ipc-addr <地址:端口>      本机接口的地址（默认 127.0.0.1:0）
  --gateway-addr <地址:端口>  本机模型网关的地址（默认 127.0.0.1:0）
  --upstream-url <网址>       换一个模型服务的地址
  --worker-bin <文件>         后台任务用哪个编程工具
  --web-dir <目录>            控制台的网页在哪
  -V, --version               版本
  -h, --help                  这份说明
";

enum DaemonCli {
    Help,
    Version,
    Run(Box<DaemonConfig>),
}

fn parse_args(args: Vec<String>) -> Result<DaemonCli> {
    let mut home: Option<PathBuf> = None;
    let mut ipc_addr: Option<SocketAddr> = None;
    let mut gateway_addr: Option<SocketAddr> = None;
    let mut upstream_url: Option<String> = None;
    let mut worker_bin: Option<PathBuf> = None;
    let mut web_dir: Option<PathBuf> = None;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => return Ok(DaemonCli::Help),
            "-V" | "--version" => return Ok(DaemonCli::Version),
            "--home" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| GleanItError::StorageError {
                    detail: String::from("--home 后面要跟一个目录"),
                })?;
                home = Some(PathBuf::from(v));
            }
            "--ipc-addr" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| GleanItError::StorageError {
                    detail: String::from("--ipc-addr 后面要跟一个地址"),
                })?;
                ipc_addr =
                    Some(
                        v.parse::<SocketAddr>()
                            .map_err(|e| GleanItError::StorageError {
                                detail: format!("--ipc-addr 要写成 127.0.0.1:端口（{e}）"),
                            })?,
                    );
            }
            "--gateway-addr" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| GleanItError::StorageError {
                    detail: String::from("--gateway-addr 后面要跟一个地址"),
                })?;
                gateway_addr =
                    Some(
                        v.parse::<SocketAddr>()
                            .map_err(|e| GleanItError::StorageError {
                                detail: format!("--gateway-addr 要写成 127.0.0.1:端口（{e}）"),
                            })?,
                    );
            }
            "--upstream-url" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| GleanItError::StorageError {
                    detail: String::from("--upstream-url 后面要跟一个网址"),
                })?;
                upstream_url = Some(v.clone());
            }
            "--worker-bin" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| GleanItError::StorageError {
                    detail: String::from("--worker-bin 后面要跟一个文件"),
                })?;
                worker_bin = Some(PathBuf::from(v));
            }
            "--web-dir" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| GleanItError::StorageError {
                    detail: String::from("--web-dir 后面要跟一个目录"),
                })?;
                web_dir = Some(PathBuf::from(v));
            }
            other => {
                return Err(GleanItError::StorageError {
                    detail: format!("不认识 {other}。看用法：gleanitd --help"),
                });
            }
        }
        i += 1;
    }

    let glit_home = resolve_gleanit_home(home);
    let mut cfg = DaemonConfig::new(glit_home);
    cfg.desktop_notifications = std::env::var("GLEANIT_NOTIFY").map_or(true, |v| v != "0");
    // 只在本机联调用的构建里有：登录与两款产品都换成这个回环地址。
    #[cfg(feature = "product-test-support")]
    if let Ok(origin) = std::env::var("GLEANIT_PRODUCT_TEST_ORIGIN") {
        cfg.product_test_origin =
            Some(
                origin
                    .parse::<SocketAddr>()
                    .map_err(|e| GleanItError::StorageError {
                        detail: format!("非法 GLEANIT_PRODUCT_TEST_ORIGIN: {e}"),
                    })?,
            );
    }
    if let Some(ia) = ipc_addr {
        cfg.ipc_bind_addr = ia;
    }
    if let Some(ga) = gateway_addr {
        cfg.gateway_bind_addr = ga;
    }
    if let Some(u) = upstream_url {
        cfg.upstream_endpoints.anthropic_base_url = u.clone();
        cfg.upstream_endpoints.openai_base_url = u.clone();
        cfg.upstream_endpoints.codex_chatgpt_base_url = u.clone();
        cfg.upstream_endpoints.gemini_base_url = u;
    }
    if let Some(wb) = worker_bin {
        cfg.worker_binary_override = Some(wb);
    }
    if let Some(dir) = web_dir {
        cfg.web_dir = Some(dir);
    }
    Ok(DaemonCli::Run(Box::new(cfg)))
}

fn said(error: &GleanItError) -> String {
    failure(During::Other, error)
}

#[must_use]
pub fn run(raw_args: Vec<String>) -> ExitCode {
    match parse_args(raw_args) {
        Ok(DaemonCli::Help) => {
            print!("{HELP_TEXT}");
            ExitCode::SUCCESS
        }
        Ok(DaemonCli::Version) => {
            println!("{VERSION_BANNER}");
            ExitCode::SUCCESS
        }
        Ok(DaemonCli::Run(cfg)) => match GleanItDaemon::start(*cfg) {
            Ok(mut handle) => match handle.wait_until_stopped() {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("后台程序没有好好停下：{} [{}]", said(&error), error.code());
                    ExitCode::from(1)
                }
            },
            Err(err) => {
                eprintln!("{} [{}]", said(&err), err.code());
                ExitCode::from(1)
            }
        },
        Err(err) => {
            eprintln!("{} [{}]", said(&err), err.code());
            ExitCode::from(2)
        }
    }
}
