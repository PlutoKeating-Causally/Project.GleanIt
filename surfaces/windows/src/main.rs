#![cfg_attr(windows, windows_subsystem = "windows")]
//! GleanIt 的 Windows 窗口：打开管理页、接你的产品、看上次送给编程工具的原样。

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    win::window::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("这个窗口只在 Windows 上运行。");
}
