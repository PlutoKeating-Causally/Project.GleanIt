//! 每一块画在哪里。单位是与缩放无关的像素，原点在页面左上角，随滚动移动。

use windows::core::Result;

use gleanit_window::page::{Block, Button, Id, Kind, Look, Text};

use super::text::{Fonts, Shaped};

const PADDING: f32 = 32.0;
const COLUMN: f32 = 456.0;
const TOGGLE: f32 = 44.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Frame {
    pub fn holds(self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    pub fn grow(self, by: f32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            w: by.mul_add(2.0, self.w),
            h: by.mul_add(2.0, self.h),
        }
    }
}

pub enum Shape {
    Rule,
    Text(Shaped, Look),
    Toggle,
    Primary(Shaped),
    Link(Shaped),
}

pub struct Item {
    pub frame: Frame,
    pub shape: Shape,
    /// 读屏听到的。
    pub name: String,
    pub id: Option<Id>,
    pub live: bool,
}

impl Item {
    pub const fn is_button(&self) -> bool {
        matches!(
            self.shape,
            Shape::Toggle | Shape::Primary(_) | Shape::Link(_)
        )
    }
}

struct Column<'a> {
    fonts: &'a Fonts,
    x: f32,
    y: f32,
    width: f32,
    items: Vec<Item>,
}

/// 排好整页，返回各项与总高。放得下就上下居中，放不下就滚动。
pub fn arrange(blocks: &[Block], fonts: &Fonts, view: (f32, f32)) -> Result<(Vec<Item>, f32)> {
    let width = PADDING.mul_add(-2.0, view.0).clamp(1.0, COLUMN);
    let mut column = Column {
        fonts,
        x: ((view.0 - width) / 2.0).round(),
        y: PADDING,
        width,
        items: Vec::new(),
    };
    for block in blocks {
        column.y += block.before;
        column.place(&block.kind)?;
    }
    let total = column.y + PADDING;
    let spare = ((view.1 - total) / 2.0).max(0.0).round();
    for item in &mut column.items {
        item.frame.y += spare;
    }
    Ok((column.items, total))
}

impl Column<'_> {
    fn place(&mut self, kind: &Kind) -> Result<()> {
        let height = match kind {
            Kind::Rule => {
                self.push(0.0, 0.0, self.width, 1.0, Shape::Rule);
                1.0
            }
            Kind::Header(button) => {
                let title = self
                    .fonts
                    .shape("GleanIt", Look::Title, self.width - TOGGLE)?;
                let top = ((TOGGLE - title.height) / 2.0).round();
                self.text(0.0, top, title, Look::Title, "GleanIt", None, false);
                self.push(self.width - TOGGLE, 0.0, TOGGLE, TOGGLE, Shape::Toggle);
                self.name(button);
                TOGGLE
            }
            Kind::Primary(button) => {
                let label = self.fonts.button(&button.label, false)?;
                let (w, h) = (label.width + 36.0, label.height + 18.0);
                self.push(0.0, 0.0, w, h, Shape::Primary(label));
                self.name(button);
                h
            }
            Kind::Links(buttons) => {
                let (mut x, mut y, mut row) = (0.0, 0.0, 0.0);
                for button in buttons {
                    let label = self.fonts.button(&button.label, true)?;
                    let (w, h) = (label.width, label.height + 8.0);
                    if x > 0.0 && x + w > self.width {
                        (x, y) = (0.0, y + h);
                    }
                    self.push(x, y, w, h, Shape::Link(label));
                    self.name(button);
                    x += w + 16.0;
                    row = y + h;
                }
                row
            }
            Kind::Texts(texts) => self.texts(texts)?,
        };
        self.y += height;
        Ok(())
    }

    /// 挨着放的几段字对齐在同一条基线上。
    fn texts(&mut self, texts: &[Text]) -> Result<f32> {
        let mut shaped = Vec::new();
        let mut x = 0.0;
        for text in texts {
            let part = self
                .fonts
                .shape(&text.text, text.look, (self.width - x).max(1.0))?;
            let at = x;
            x += part.width + 12.0;
            shaped.push((at, part, text));
        }
        let baseline = shaped
            .iter()
            .fold(0.0_f32, |deep, (_, part, _)| deep.max(part.baseline));
        let mut height = 0.0_f32;
        for (at, part, text) in shaped {
            let top = baseline - part.baseline;
            height = height.max(top + part.height);
            self.text(
                at,
                top,
                part,
                text.look,
                &text.text,
                text.select.clone(),
                text.live,
            );
        }
        Ok(height)
    }

    #[allow(clippy::too_many_arguments, reason = "一段字的位置、样子与身份")]
    fn text(
        &mut self,
        x: f32,
        y: f32,
        shaped: Shaped,
        look: Look,
        name: &str,
        id: Option<Id>,
        live: bool,
    ) {
        let (w, h) = (shaped.width, shaped.height);
        self.push(x, y, w, h, Shape::Text(shaped, look));
        if let Some(item) = self.items.last_mut() {
            item.name = String::from(name);
            item.id = id;
            item.live = live;
        }
    }

    fn push(&mut self, x: f32, y: f32, w: f32, h: f32, shape: Shape) {
        self.items.push(Item {
            frame: Frame {
                x: self.x + x,
                y: self.y + y,
                w,
                h,
            },
            shape,
            name: String::new(),
            id: None,
            live: false,
        });
    }

    fn name(&mut self, button: &Button) {
        if let Some(item) = self.items.last_mut() {
            item.name.clone_from(&button.name);
            item.id = Some(button.id.clone());
        }
    }
}
