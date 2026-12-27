#![forbid(unsafe_code)]
//! 托盘的跨平台公共模型；平台 UI 分别在 `linux.rs` 与 `windows.rs` 中实现。

#[cfg(target_os = "linux")]
mod bus;
#[cfg(target_os = "linux")]
mod linux;
pub mod model;
#[cfg(windows)]
mod windows;

use std::process::ExitCode;

#[must_use]
pub fn run() -> ExitCode {
    if std::env::var_os("GLEANIT_TRAY_NO_UI").is_some() {
        // CI 自检：不接触桌面会话，只验证状态与动作映射可以构造。
        println!("{}", model::status_text(false));
        println!("{}", model::status_text(true));
        return ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if let Err(error) = linux::run() {
        eprintln!("GleanIt 托盘未启动：{error}");
    }
    #[cfg(windows)]
    if let Err(error) = windows::run() {
        eprintln!("GleanIt 托盘未启动：{error}");
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    eprintln!("GleanIt 托盘目前只支持 Linux 与 Windows");
    ExitCode::SUCCESS
}
