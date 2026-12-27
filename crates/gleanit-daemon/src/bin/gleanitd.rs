#![forbid(unsafe_code)]
// 登录任务拉起它时不弹出终端窗口；输出仍写进交给它的句柄。
#![cfg_attr(windows, windows_subsystem = "windows")]

//! `gleanitd`。装好的 Linux 与 macOS 上它是指向 `glit` 的链接，见 `glit.rs` 的 `main`。
//! Windows 的终端程序与后台程序不能是同一个文件，所以那里它只负责不带窗口地拉起旁边的 `glit.exe`。

use std::process::ExitCode;

#[cfg(not(windows))]
fn main() -> ExitCode {
    gleanit_daemon::daemon_cli::run(std::env::args().skip(1).collect())
}

#[cfg(windows)]
fn main() -> ExitCode {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let ended = std::env::current_exe().and_then(|me| {
        std::process::Command::new(me.with_file_name("glit.exe"))
            .arg("gleanitd")
            .args(std::env::args_os().skip(1))
            .creation_flags(CREATE_NO_WINDOW)
            .status()
    });
    match ended {
        Ok(status) => status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .map_or(ExitCode::FAILURE, ExitCode::from),
        Err(error) => {
            eprintln!("启动 gleanitd 失败: {error}");
            ExitCode::FAILURE
        }
    }
}
