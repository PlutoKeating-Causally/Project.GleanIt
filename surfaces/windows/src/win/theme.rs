//! 颜色、深浅色与标题栏。数值取自 packages/design-system/tokens。

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor, SYS_COLOR_INDEX,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{PCWSTR, w};

const PREFERENCE: PCWSTR = w!("Software\\GleanIt\\Appearance");
const DWM_DEFAULT: u32 = 0xFFFF_FFFF;

#[derive(Clone, Copy, PartialEq)]
pub struct Theme {
    pub light: bool,
    pub canvas: D2D1_COLOR_F,
    pub ink: D2D1_COLOR_F,
    pub inverse: D2D1_COLOR_F,
    pub secondary: D2D1_COLOR_F,
    pub subtle: D2D1_COLOR_F,
    pub line: D2D1_COLOR_F,
    pub selected: D2D1_COLOR_F,
    contrast: bool,
}

const fn rgba(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a,
    }
}

impl Theme {
    /// 自己选过就用选的，没选过跟着系统；系统开着高对比度时全用系统的颜色。
    pub fn current() -> Self {
        Self::plain(saved().unwrap_or_else(system_light))
    }

    /// 指定深浅的颜色；高对比度时仍用系统的。
    pub fn plain(light: bool) -> Self {
        if high_contrast() {
            let (window, text) = (system(COLOR_WINDOW), system(COLOR_WINDOWTEXT));
            return Self {
                light,
                canvas: window,
                ink: text,
                inverse: window,
                secondary: text,
                subtle: text,
                line: text,
                selected: D2D1_COLOR_F {
                    a: 0.5,
                    ..system(COLOR_HIGHLIGHT)
                },
                contrast: true,
            };
        }
        if light {
            Self {
                light,
                canvas: rgba(0xF6_F5F1, 1.0),
                ink: rgba(0x1B_1A17, 1.0),
                inverse: rgba(0xF6_F5F1, 1.0),
                secondary: rgba(0x4B_4740, 1.0),
                subtle: rgba(0x4B_4740, 1.0),
                line: rgba(0xA9_A59C, 1.0),
                selected: rgba(0x1B_1A17, 0.16),
                contrast: false,
            }
        } else {
            Self {
                light,
                canvas: rgba(0x16_1827, 1.0),
                ink: rgba(0xE9_E7F2, 1.0),
                inverse: rgba(0x0E_0F1C, 1.0),
                secondary: rgba(0xC9_C8D8, 1.0),
                subtle: rgba(0xA7_A9BF, 1.0),
                line: rgba(0xFF_FFFF, 0.14),
                selected: rgba(0xE9_E7F2, 0.24),
                contrast: false,
            }
        }
    }

    /// 标题栏与窗口同色；高对比度时留给系统。Windows 10 只认深浅，不认颜色。
    pub fn paint_title_bar(&self, window: HWND) {
        let (caption, text) = if self.contrast {
            (DWM_DEFAULT, DWM_DEFAULT)
        } else {
            (bgr(self.canvas), bgr(self.ink))
        };
        for (attribute, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!self.light)),
            (DWMWA_CAPTION_COLOR, caption),
            (DWMWA_TEXT_COLOR, text),
        ] {
            // SAFETY: 三个属性都收一个 32 位数，指针指向本地变量。
            let _ = unsafe {
                DwmSetWindowAttribute(window, attribute, (&raw const value).cast::<c_void>(), 4)
            };
        }
    }
}

fn bgr(color: D2D1_COLOR_F) -> u32 {
    let byte = |part: f32| (part * 255.0).round() as u32;
    byte(color.r) | byte(color.g) << 8 | byte(color.b) << 16
}

fn system(index: SYS_COLOR_INDEX) -> D2D1_COLOR_F {
    // SAFETY: 只读一个系统颜色。
    let bgr = unsafe { GetSysColor(index) };
    rgba(
        (bgr & 0xFF) << 16 | (bgr & 0xFF00) | (bgr >> 16) & 0xFF,
        1.0,
    )
}

fn high_contrast() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: 出参指向本地结构，大小已经写在里面。
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

pub fn system_light() -> bool {
    let mut value = 0_u32;
    let mut size = 4_u32;
    // SAFETY: 只收 4 字节的数，出参够大。
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    read == ERROR_SUCCESS && value == 1
}

fn saved() -> Option<bool> {
    let mut value = [0_u16; 16];
    let mut size = 32_u32;
    // SAFETY: 出参是 32 字节的数组，大小如实写着；装不下会报错。
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PREFERENCE,
            w!("Theme"),
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if read != ERROR_SUCCESS {
        return None;
    }
    let end = value.iter().position(|unit| *unit == 0)?;
    match String::from_utf16_lossy(&value[..end]).as_str() {
        "light" => Some(true),
        "dark" => Some(false),
        _ => None,
    }
}

/// 记住选的深浅。选回和系统一样的，就回到跟着系统走。返回有没有记住。
pub fn choose(light: bool) -> bool {
    if light == system_light() {
        // SAFETY: 两个名字都是静态字符串。
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PREFERENCE, w!("Theme")) };
        return saved().is_none();
    }
    let value: Vec<u16> = if light { "light\0" } else { "dark\0" }
        .encode_utf16()
        .collect();
    // SAFETY: 数据是以 0 结尾的 UTF-16，字节数是它的两倍长。
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PREFERENCE,
            w!("Theme"),
            REG_SZ.0,
            Some(value.as_ptr().cast()),
            (value.len() * 2) as u32,
        ) == ERROR_SUCCESS
    }
}
