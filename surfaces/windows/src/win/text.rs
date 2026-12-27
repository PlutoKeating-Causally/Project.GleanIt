//! 字体与排版。拉丁字母用随程序带的 Sora，中文由系统补上；一律按简体中文挑字形，英文界面里也会有中文内容。

use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_HIT_TEST_METRICS, DWRITE_LINE_SPACING_METHOD_UNIFORM,
    DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWriteCreateFactory, IDWriteFactory5,
    IDWriteFontCollection1, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::core::{BOOL, Result, w};

use gleanit_window::page::Look;

static SORA: [&[u8]; 2] = [
    include_bytes!("../../../linux/resources/fonts/sora-latin-400-normal.ttf"),
    include_bytes!("../../../linux/resources/fonts/sora-latin-500-normal.ttf"),
];

const REGULAR: i32 = 400;
const MEDIUM: i32 = 500;

pub struct Fonts {
    factory: IDWriteFactory5,
    collection: IDWriteFontCollection1,
}

/// 排好的一段字。
#[derive(Clone)]
pub struct Shaped {
    pub layout: IDWriteTextLayout,
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
}

const fn shape_of(look: Look) -> (f32, f32, i32) {
    match look {
        Look::Title => (26.0, 35.0, MEDIUM),
        Look::Heading => (15.0, 20.0, MEDIUM),
        Look::Body | Look::Ink | Look::Subtle => (14.0, 19.0, REGULAR),
        Look::Note => (12.0, 16.0, REGULAR),
        Look::Code => (28.0, 37.0, REGULAR),
    }
}

impl Fonts {
    pub fn new() -> Result<Self> {
        // SAFETY: 都是同一个工厂造出来的对象；字体数据是静态的，比加载器活得久。
        unsafe {
            let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let loader = factory.CreateInMemoryFontFileLoader()?;
            factory.RegisterFontFileLoader(&loader)?;
            let set = factory.CreateFontSetBuilder()?;
            for data in SORA {
                let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
                let file = loader.CreateInMemoryFontFileReference(
                    &factory,
                    data.as_ptr().cast(),
                    size,
                    None,
                )?;
                set.AddFontFile(&file)?;
            }
            let collection = factory.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?;
            Ok(Self {
                factory,
                collection,
            })
        }
    }

    pub fn shape(&self, text: &str, look: Look, width: f32) -> Result<Shaped> {
        let (size, _, weight) = shape_of(look);
        self.set(text, size, weight, look, width, false)
    }

    /// 按钮上的字：14 号，不换行。
    pub fn button(&self, text: &str, underline: bool) -> Result<Shaped> {
        let weight = if underline { REGULAR } else { MEDIUM };
        self.set(text, 14.0, weight, Look::Body, 10_000.0, underline)
    }

    fn set(
        &self,
        text: &str,
        size: f32,
        weight: i32,
        look: Look,
        width: f32,
        underline: bool,
    ) -> Result<Shaped> {
        let line = shape_of(look).1;
        let baseline = (line * 0.8).round();
        let units: Vec<u16> = text.encode_utf16().collect();
        let length = u32::try_from(units.len()).unwrap_or(u32::MAX);
        // SAFETY: 传进去的切片与结构在调用期间都活着，DirectWrite 会自己留一份。
        unsafe {
            let format: IDWriteTextFormat = self.factory.CreateTextFormat(
                w!("Sora"),
                &self.collection,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("zh-CN"),
            )?;
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, baseline)?;
            let layout = self
                .factory
                .CreateTextLayout(&units, &format, width, f32::MAX)?;
            if underline {
                layout.SetUnderline(
                    true,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length,
                    },
                )?;
            }
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&raw mut metrics)?;
            Ok(Shaped {
                layout,
                width: metrics.widthIncludingTrailingWhitespace.ceil(),
                height: metrics.height.max(line),
                baseline,
            })
        }
    }
}

impl Shaped {
    /// 离这一点最近的字缝。
    pub fn caret_at(&self, x: f32, y: f32) -> u32 {
        let mut trailing = BOOL::default();
        let mut inside = BOOL::default();
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: 三个出参都指向本地变量。
        let done = unsafe {
            self.layout
                .HitTestPoint(x, y, &raw mut trailing, &raw mut inside, &raw mut hit)
        };
        match done {
            Ok(()) if trailing.as_bool() => hit.textPosition + hit.length,
            Ok(()) => hit.textPosition,
            Err(_) => 0,
        }
    }

    /// 选中的这一段占着哪几块。
    pub fn boxes(&self, from: u32, to: u32) -> Vec<DWRITE_HIT_TEST_METRICS> {
        let mut count = 0;
        // SAFETY: 第一次只问要几块，第二次给够地方。
        unsafe {
            let _ = self
                .layout
                .HitTestTextRange(from, to - from, 0.0, 0.0, None, &raw mut count);
            let mut boxes = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
            if self
                .layout
                .HitTestTextRange(from, to - from, 0.0, 0.0, Some(&mut boxes), &raw mut count)
                .is_err()
            {
                boxes.clear();
            }
            boxes
        }
    }
}
