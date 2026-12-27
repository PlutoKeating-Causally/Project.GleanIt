//! 向系统要的几样东西：语言、时间、剪贴板、打开网址、运行 glit。

use std::os::windows::process::CommandExt as _;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Result, w};

use gleanit_window::words::Lang;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PRIMARY_CHINESE: u16 = 0x04;

/// 系统界面是中文就说中文，否则说英文。`GLEANIT_LANG` 写 `zh` 或 `en` 可以指定。
pub fn language() -> Lang {
    match std::env::var("GLEANIT_LANG").as_deref() {
        Ok("zh") => return Lang::Zh,
        Ok("en") => return Lang::En,
        _ => {}
    }
    // SAFETY: 没有参数，只读一个数。
    if unsafe { GetUserDefaultUILanguage() } & 0x3FF == PRIMARY_CHINESE {
        Lang::Zh
    } else {
        Lang::En
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
        .unwrap_or_default()
}

/// 本地时间比世界时快多少。
pub fn offset_ms() -> i64 {
    const DAYLIGHT: u32 = 2;
    let mut zone = TIME_ZONE_INFORMATION::default();
    // SAFETY: 出参指向本地结构。
    let season = unsafe { GetTimeZoneInformation(&raw mut zone) };
    let extra = if season == DAYLIGHT {
        zone.DaylightBias
    } else {
        zone.StandardBias
    };
    -i64::from(zone.Bias + extra) * 60_000
}

/// 后台程序的数据目录，与 `glit` 用的一致。
pub fn home() -> PathBuf {
    match std::env::var_os("GLEANIT_HOME") {
        Some(home) if !home.is_empty() => PathBuf::from(home),
        _ => PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("GleanIt"),
    }
}

/// 安装包把窗口放在 `window\`，命令行放在旁边的 `bin\`；从源码运行时用 PATH 里的。
pub fn open_console() -> bool {
    let installed = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("bin").join("glit.exe")))
        .filter(|glit| glit.is_file());
    Command::new(installed.unwrap_or_else(|| PathBuf::from("glit")))
        .arg("open")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .is_ok()
}

/// 只打开网页地址。
pub fn open_url(window: HWND, url: &str) {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    // SAFETY: 两个字符串在调用期间都活着。
    unsafe {
        ShellExecuteW(
            Some(window),
            w!("open"),
            &HSTRING::from(url),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn copy(window: HWND, units: &[u16]) -> Result<()> {
    // SAFETY: 申请的内存比内容多一个结尾的 0；交给剪贴板以后归系统管。
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, (units.len() + 1) * 2)?;
        let start = GlobalLock(memory).cast::<u16>();
        if start.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        start.copy_from_nonoverlapping(units.as_ptr(), units.len());
        start.add(units.len()).write(0);
        let _ = GlobalUnlock(memory);
        OpenClipboard(Some(window))?;
        let done = EmptyClipboard()
            .and_then(|()| SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))));
        CloseClipboard()?;
        done.map(|_| ())
    }
}
