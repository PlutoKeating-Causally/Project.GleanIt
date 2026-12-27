//! 用 Direct2D 把排好的页面画出来。

use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget,
    ID2D1PathGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::core::Result;
use windows_numerics::{Matrix3x2, Vector2};

use gleanit_window::page::Look;

use super::layout::{Frame, Item, Shape};
use super::theme::Theme;

const STROKE: f32 = 1.6;
/// 太阳的八道光，在 24×24 的格子里。
const RAYS: [[f32; 4]; 8] = [
    [12.0, 2.0, 12.0, 4.0],
    [12.0, 20.0, 12.0, 22.0],
    [2.0, 12.0, 4.0, 12.0],
    [20.0, 12.0, 22.0, 12.0],
    [5.0, 5.0, 6.5, 6.5],
    [17.5, 17.5, 19.0, 19.0],
    [5.0, 19.0, 6.5, 17.5],
    [17.5, 6.5, 19.0, 5.0],
];

pub struct Painter {
    factory: ID2D1Factory,
    round: ID2D1StrokeStyle,
    moon: ID2D1PathGeometry,
    target: Option<ID2D1HwndRenderTarget>,
}

/// 除了页面本身，这一刻还要画什么。
pub struct Moment<'a> {
    pub items: &'a [Item],
    pub theme: &'a Theme,
    pub scroll: f32,
    pub scale: f32,
    /// 键盘停在哪一项。
    pub ring: Option<usize>,
    /// 鼠标停在哪一项。
    pub hover: Option<usize>,
    /// 哪一项的第几个到第几个字被选中。
    pub selection: Option<(usize, u32, u32)>,
    pub thumb: Option<Frame>,
}

const fn point(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

const fn rect(frame: Frame) -> D2D_RECT_F {
    D2D_RECT_F {
        left: frame.x,
        top: frame.y,
        right: frame.x + frame.w,
        bottom: frame.y + frame.h,
    }
}

const fn rounded(frame: Frame, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect(frame),
        radiusX: radius,
        radiusY: radius,
    }
}

impl Painter {
    pub fn new() -> Result<Self> {
        // SAFETY: 都是同一个工厂造的对象，只在窗口线程上用。
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let round = factory.CreateStrokeStyle(&raw const ROUND, None)?;
            let moon = factory.CreatePathGeometry()?;
            let sink = moon.Open()?;
            sink.BeginFigure(point(20.5, 14.3), D2D1_FIGURE_BEGIN_HOLLOW);
            let arc = |x, y, sweep, size: D2D1_ARC_SIZE| D2D1_ARC_SEGMENT {
                point: point(x, y),
                size: D2D_SIZE_F {
                    width: 9.0,
                    height: 9.0,
                },
                rotationAngle: 0.0,
                sweepDirection: sweep,
                arcSize: size,
            };
            sink.AddArc(&arc(
                9.7,
                3.5,
                D2D1_SWEEP_DIRECTION_CLOCKWISE,
                D2D1_ARC_SIZE_SMALL,
            ));
            sink.AddArc(&arc(
                20.5,
                14.3,
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                D2D1_ARC_SIZE_LARGE,
            ));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(Self {
                factory,
                round,
                moon,
                target: None,
            })
        }
    }

    pub fn resize(&mut self, size: (u32, u32), dpi: f32) {
        let Some(target) = &self.target else { return };
        let pixels = D2D_SIZE_U {
            width: size.0,
            height: size.1,
        };
        // SAFETY: 目标只在窗口线程上用；改不成就丢掉，下次重画再造。
        let resized = unsafe {
            target.SetDpi(dpi, dpi);
            target.Resize(&raw const pixels)
        };
        if resized.is_err() {
            self.target = None;
        }
    }

    fn target(
        &mut self,
        window: HWND,
        size: (u32, u32),
        dpi: f32,
    ) -> Result<ID2D1HwndRenderTarget> {
        if let Some(target) = &self.target {
            return Ok(target.clone());
        }
        let common = D2D1_RENDER_TARGET_PROPERTIES {
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        };
        let own = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: window,
            pixelSize: D2D_SIZE_U {
                width: size.0,
                height: size.1,
            },
            ..Default::default()
        };
        // SAFETY: 两个结构在调用期间都活着，窗口句柄是自己的。
        let target = unsafe {
            let target = self
                .factory
                .CreateHwndRenderTarget(&raw const common, &raw const own)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target
        };
        self.target = Some(target.clone());
        Ok(target)
    }

    pub fn paint(&mut self, window: HWND, size: (u32, u32), moment: &Moment) -> Result<()> {
        let target = self.target(window, size, moment.scale * 96.0)?;
        // SAFETY: BeginDraw 与 EndDraw 成对，中间用到的对象都属于这个目标或它的工厂。
        let done = unsafe {
            target.BeginDraw();
            target.SetTransform(&Matrix3x2::identity());
            target.Clear(Some(&raw const moment.theme.canvas));
            let drawn = self.draw(&target, moment);
            target.EndDraw(None, None).and(drawn)
        };
        match done {
            // 显卡换了或重启了：丢掉旧的，再画一次就好。
            Err(error) if error.code() == D2DERR_RECREATE_TARGET => {
                self.target = None;
                self.target(window, size, moment.scale * 96.0).map(|_| ())
            }
            other => other,
        }
    }

    fn draw(&self, target: &ID2D1HwndRenderTarget, moment: &Moment) -> Result<()> {
        let theme = moment.theme;
        let snap = |value: f32| (value * moment.scale).round() / moment.scale;
        let brush = |color: D2D1_COLOR_F| -> Result<ID2D1SolidColorBrush> {
            // SAFETY: 出入参都指向本地结构；只在 BeginDraw 与 EndDraw 之间调用。
            unsafe { target.CreateSolidColorBrush(&raw const color, None) }
        };
        let ink = brush(theme.ink)?;
        for (index, item) in moment.items.iter().enumerate() {
            let frame = Frame {
                y: snap(item.frame.y - moment.scroll),
                ..item.frame
            };
            // SAFETY: 同上。
            unsafe {
                match &item.shape {
                    Shape::Rule => {
                        let line = Frame {
                            h: moment.scale.round().max(1.0) / moment.scale,
                            ..frame
                        };
                        target.FillRectangle(&rect(line), &brush(theme.line)?);
                    }
                    Shape::Text(shaped, look) => {
                        if let Some((at, from, to)) = moment.selection
                            && at == index
                        {
                            let marked = brush(theme.selected)?;
                            for part in shaped.boxes(from, to) {
                                let part = Frame {
                                    x: frame.x + part.left,
                                    y: frame.y + part.top,
                                    w: part.width,
                                    h: part.height,
                                };
                                target.FillRectangle(&rect(part), &marked);
                            }
                        }
                        let color = match look {
                            Look::Title | Look::Heading | Look::Ink | Look::Code => theme.ink,
                            Look::Body => theme.secondary,
                            Look::Subtle | Look::Note => theme.subtle,
                        };
                        target.DrawTextLayout(
                            point(frame.x, frame.y),
                            &shaped.layout,
                            &brush(color)?,
                            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        );
                    }
                    Shape::Primary(label) => {
                        let mut fill = theme.ink;
                        if moment.hover == Some(index) {
                            fill.a = 0.88;
                        }
                        target.FillRoundedRectangle(&rounded(frame, 8.0), &brush(fill)?);
                        target.DrawTextLayout(
                            point(frame.x + 18.0, frame.y + 9.0),
                            &label.layout,
                            &brush(theme.inverse)?,
                            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        );
                    }
                    Shape::Link(label) => target.DrawTextLayout(
                        point(frame.x, frame.y + 4.0),
                        &label.layout,
                        &brush(theme.subtle)?,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    ),
                    Shape::Toggle => self.toggle(target, frame, theme.light, &ink),
                }
                if moment.ring == Some(index) {
                    let radius = if matches!(item.shape, Shape::Primary(_)) {
                        11.0
                    } else {
                        4.0
                    };
                    target.DrawRoundedRectangle(&rounded(frame.grow(3.0), radius), &ink, 2.0, None);
                }
            }
        }
        if let Some(thumb) = moment.thumb {
            // SAFETY: 同上。
            unsafe {
                target.FillRoundedRectangle(&rounded(thumb, 2.0), &brush(theme.line)?);
            }
        }
        Ok(())
    }

    /// 深色时画太阳，浅色时画月亮：按下去会变成的样子。
    fn toggle(
        &self,
        target: &ID2D1HwndRenderTarget,
        frame: Frame,
        light: bool,
        ink: &ID2D1SolidColorBrush,
    ) {
        const SCALE: f32 = 20.0 / 24.0;
        let place = Matrix3x2 {
            M11: SCALE,
            M12: 0.0,
            M21: 0.0,
            M22: SCALE,
            M31: frame.x + 12.0,
            M32: frame.y + 12.0,
        };
        // SAFETY: 只在 BeginDraw 与 EndDraw 之间调用，画完把变换还原。
        unsafe {
            target.SetTransform(&raw const place);
            if light {
                target.DrawGeometry(&self.moon, ink, STROKE, &self.round);
            } else {
                let disc = D2D1_ELLIPSE {
                    point: point(12.0, 12.0),
                    radiusX: 4.0,
                    radiusY: 4.0,
                };
                target.DrawEllipse(&raw const disc, ink, STROKE, &self.round);
                for [x1, y1, x2, y2] in RAYS {
                    target.DrawLine(point(x1, y1), point(x2, y2), ink, STROKE, &self.round);
                }
            }
            target.SetTransform(&Matrix3x2::identity());
        }
    }
}

static ROUND: D2D1_STROKE_STYLE_PROPERTIES = D2D1_STROKE_STYLE_PROPERTIES {
    startCap: D2D1_CAP_STYLE_ROUND,
    endCap: D2D1_CAP_STYLE_ROUND,
    dashCap: D2D1_CAP_STYLE_ROUND,
    lineJoin: D2D1_LINE_JOIN_ROUND,
    miterLimit: 10.0,
    dashStyle: windows::Win32::Graphics::Direct2D::D2D1_DASH_STYLE_SOLID,
    dashOffset: 0.0,
};
