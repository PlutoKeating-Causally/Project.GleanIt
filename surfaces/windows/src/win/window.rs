//! 窗口本身：消息、焦点、滚动与选字。

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};

use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, EndPaint, GetMonitorInfoW, InvalidateRect,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{UiaReturnRawElementProvider, UiaRootObjectId};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_A,
    VK_C, VK_CONTROL, VK_DOWN, VK_END, VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SHIFT, VK_SPACE,
    VK_TAB, VK_UP,
};
use windows::Win32::UI::Input::Touch::{
    CloseGestureInfoHandle, GESTUREINFO, GetGestureInfo, HGESTUREINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetClientRect,
    GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowRect, HTCLIENT, ICON_BIG, ICON_SMALL,
    IDC_ARROW, IDC_IBEAM, IMAGE_ICON, IsIconic, KillTimer, LR_DEFAULTCOLOR, LoadCursorW,
    LoadImageW, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SM_CXICON, SM_CXSMICON,
    SW_RESTORE, SW_SHOWDEFAULT, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, WINDOW_EX_STYLE,
    WM_ACTIVATE, WM_APP, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GESTURE, WM_GETOBJECT,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR,
    WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOLORCHANGE, WM_TIMER, WNDCLASSW,
    WS_OVERLAPPEDWINDOW,
};
use windows::core::{PCWSTR, Result, w};

use gleanit_window::daemon::{Ask, Daemon, Told};
use gleanit_window::page::{Block, Effect, Id, Page};
use gleanit_window::words::Lang;

use super::layout::{Frame, Item, Shape, arrange};
use super::paint::{Moment, Painter};
use super::text::Fonts;
use super::theme::{self, Theme};
use super::{system, uia};

const CLASS: PCWSTR = w!("GleanItWindow");
const NAME: PCWSTR = w!("GleanIt");
/// 后台程序有回答了。
const TOLD: u32 = WM_APP;
/// 读屏替人按了一个按钮。
const PRESSED: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WAIT: usize = 1;
const GID_PAN: u32 = 4;
const GF_BEGIN: u32 = 1;
/// 方向键与滚轮的一格。
const STEP: f32 = 48.0;

pub struct State {
    window: HWND,
    lang: Lang,
    page: Page,
    shown: Vec<Block>,
    pub items: Vec<Item>,
    fonts: Fonts,
    painter: Painter,
    theme: Theme,
    scale: f32,
    pixels: (u32, u32),
    content: f32,
    scroll: f32,
    pub focus: Option<Id>,
    /// 用键盘走到的才画框。
    ring: bool,
    hover: Option<usize>,
    pressed: Option<Id>,
    selection: Option<(Id, u32, u32)>,
    selecting: bool,
    /// 拖着滚动条的哪一点。
    grab: Option<f32>,
    pan: f32,
    later: Vec<Id>,
    daemon: Daemon,
    tell: Sender<Told>,
    told: Receiver<Told>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// 正在改状态时答 `None`，不等。
pub fn with_state<T>(work: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|state| state.try_borrow_mut().ok()?.as_mut().map(work))
}

/// 只开一个窗口：已经开着就把它叫到前面来。
pub fn run() -> Result<()> {
    // SAFETY: 都在窗口线程上，句柄与静态字符串一直有效；互斥量随进程一起消失。
    unsafe {
        let only = CreateMutexW(None, false, w!("Local\\GleanIt.Window"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(window) = FindWindowW(CLASS, None) {
                if IsIconic(window).as_bool() {
                    let _ = ShowWindow(window, SW_RESTORE);
                }
                let _ = SetForegroundWindow(window);
            }
            return Ok(());
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        open()?;
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
        let _ = only;
    }
    Ok(())
}

fn open() -> Result<()> {
    // SAFETY: 类名与标题是静态字符串，窗口过程的签名与系统要的一致。
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        });
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            NAME,
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let side = GetSystemMetrics(metric);
            #[allow(clippy::manual_dangling_ptr, reason = "资源编号 1，不是地址")]
            let icon = LoadImageW(
                Some(instance.into()),
                PCWSTR(1 as *const u16),
                IMAGE_ICON,
                side,
                side,
                LR_DEFAULTCOLOR,
            )?;
            SendMessageW(
                window,
                WM_SETICON,
                Some(WPARAM(which as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }

        let scale = GetDpiForWindow(window) as f32 / 96.0;
        let lang = system::language();
        let theme = Theme::current();
        theme.paint_title_bar(window);
        let (tell, told) = channel();
        let state = State {
            window,
            lang,
            page: Page::new(lang),
            shown: Vec::new(),
            items: Vec::new(),
            fonts: Fonts::new()?,
            painter: Painter::new()?,
            theme,
            scale,
            pixels: (0, 0),
            content: 0.0,
            scroll: 0.0,
            focus: None,
            ring: false,
            hover: None,
            pressed: None,
            selection: None,
            selecting: false,
            grab: None,
            pan: 0.0,
            later: Vec::new(),
            daemon: Daemon::new(system::home()),
            tell,
            told,
        };
        STATE.with(|cell| cell.replace(Some(state)));
        place(window, scale)?;
        changed(window);
        let _ = ShowWindow(window, SW_SHOWDEFAULT);
    }
    Ok(())
}

/// 560×760，屏幕放不下就收到放得下。
fn place(window: HWND, scale: f32) -> Result<()> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut at = RECT::default();
    // SAFETY: 出参都指向本地结构，大小已经写在里面。
    unsafe {
        let _ = GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
            &raw mut info,
        );
        GetWindowRect(window, &raw mut at)?;
        let area = info.rcWork;
        let width = ((560.0 * scale) as i32).min(area.right - area.left);
        let height = ((760.0 * scale) as i32).min(area.bottom - area.top);
        SetWindowPos(
            window,
            None,
            at.left.min(area.right - width),
            at.top.min(area.bottom - height),
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
}

fn redraw(window: HWND) {
    // SAFETY: 自己的窗口句柄。
    let _ = unsafe { InvalidateRect(Some(window), None, false) };
}

/// 页面内容可能变了：重新排、重画，告诉读屏，需要的话隔两秒再看。
fn changed(window: HWND) {
    let spoken = with_state(|state| {
        let blocks = state.page.blocks(system::now_ms(), system::offset_ms());
        if blocks == state.shown {
            return None;
        }
        let before: Vec<String> = state.live().map(|(_, name)| name).collect();
        state.shown = blocks;
        state.lay_out();
        Some(
            state
                .live()
                .filter(|(_, name)| !name.is_empty() && !before.contains(name))
                .map(|(index, _)| index)
                .collect::<Vec<_>>(),
        )
    })
    .flatten();
    let waiting = with_state(|state| state.page.waiting()).unwrap_or_default();
    // SAFETY: 自己的窗口与自己的计时器编号。
    unsafe {
        if waiting {
            SetTimer(Some(window), WAIT, 2000, None);
        } else {
            let _ = KillTimer(Some(window), WAIT);
        }
    }
    if let Some(spoken) = spoken {
        redraw(window);
        uia::page_changed(window, &spoken);
    }
}

fn ask(window: HWND, question: Ask) {
    let Some((daemon, tell)) = with_state(|state| (state.daemon.clone(), state.tell.clone()))
    else {
        return;
    };
    let window = window.0 as isize;
    std::thread::spawn(move || {
        if tell.send(daemon.ask(question)).is_ok() {
            // SAFETY: 窗口已经关了的话，消息只是送不到。
            let _ =
                unsafe { PostMessageW(Some(HWND(window as *mut _)), TOLD, WPARAM(0), LPARAM(0)) };
        }
    });
}

/// 窗口回到前面时把两块都重新读一遍。
fn refresh(window: HWND) {
    if let Some(question) = with_state(|state| state.page.refresh_products()).flatten() {
        ask(window, question);
    }
    ask(window, Ask::Sent);
}

fn hear(window: HWND) {
    while let Some(told) = with_state(|state| state.told.try_recv().ok()).flatten() {
        if let Some(url) = with_state(|state| state.page.hear(told)).flatten() {
            system::open_url(window, &url);
        }
    }
    changed(window);
}

fn press(window: HWND, id: &Id) {
    let Some((effect, lang)) = with_state(|state| (state.page.press(id), state.lang)) else {
        return;
    };
    match effect {
        Effect::None => {}
        Effect::SwitchTheme => {
            let light = with_state(|state| !state.theme.light).unwrap_or_default();
            let kept = theme::choose(light);
            if !kept {
                with_state(|state| state.page.say(lang.words().not_kept));
            }
            wear(window, if kept { None } else { Some(light) });
        }
        Effect::OpenConsole => {
            let words = lang.words();
            let said = if system::open_console() {
                words.opened
            } else {
                words.no_glit
            };
            with_state(|state| state.page.say(said));
        }
        Effect::OpenUrl(url) => system::open_url(window, &url),
        Effect::Ask(question) => ask(window, question),
    }
    changed(window);
}

/// 换上现在该用的颜色。记不住选择时，这一次照选的来。
fn wear(window: HWND, light: Option<bool>) {
    let theme = light.map_or_else(Theme::current, Theme::plain);
    let worn = with_state(|state| {
        if state.theme == theme {
            return false;
        }
        state.theme = theme;
        true
    });
    if worn == Some(true) {
        theme.paint_title_bar(window);
        redraw(window);
    }
}

/// 读屏把焦点移过来。
pub fn focus(window: HWND, id: &Id) {
    // SAFETY: 自己的窗口句柄。
    let _ = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(window)) };
    with_state(|state| state.focus_on(id.clone()));
    redraw(window);
    uia::focus_moved(window, id);
}

/// 读屏按的按钮：先答应，回到消息循环再办。
pub fn press_later(window: HWND, id: &Id) {
    with_state(|state| state.later.push(id.clone()));
    // SAFETY: 自己的窗口句柄。
    let _ = unsafe { PostMessageW(Some(window), PRESSED, WPARAM(0), LPARAM(0)) };
}

impl State {
    fn view(&self) -> (f32, f32) {
        (
            self.pixels.0 as f32 / self.scale,
            self.pixels.1 as f32 / self.scale,
        )
    }

    fn live(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.live)
            .map(|(index, item)| (index, item.name.clone()))
    }

    fn lay_out(&mut self) {
        let stops = |items: &[Item]| -> Vec<Id> {
            items.iter().filter_map(|item| item.id.clone()).collect()
        };
        let before = stops(&self.items);
        // 排不出来只可能是系统内存不够，留着上一次的样子。
        let Ok((items, content)) = arrange(&self.shown, &self.fonts, self.view()) else {
            return;
        };
        self.items = items;
        self.content = content;
        self.hover = None;
        let after = stops(&self.items);
        if self
            .selection
            .as_ref()
            .is_some_and(|(id, _, _)| !after.contains(id))
        {
            self.selection = None;
        }
        // 停着的按钮没了，就停到原来位置上的那一个。
        if let Some(id) = &self.focus
            && !after.contains(id)
        {
            let at = before.iter().position(|old| old == id).unwrap_or_default();
            self.focus = after.get(at.min(after.len().saturating_sub(1))).cloned();
        }
        self.scroll_to(self.scroll);
    }

    fn scroll_to(&mut self, to: f32) {
        self.scroll = to.clamp(0.0, (self.content - self.view().1).max(0.0));
    }

    fn thumb(&self) -> Option<Frame> {
        let (width, height) = self.view();
        if self.content <= height || height < 48.0 {
            return None;
        }
        let track = height - 8.0;
        let length = (track * height / self.content).max(32.0);
        let along = self.scroll / (self.content - height);
        Some(Frame {
            x: width - 7.0,
            y: along.mul_add(track - length, 4.0),
            w: 4.0,
            h: length,
        })
    }

    fn drag_to(&mut self, y: f32, grab: f32) {
        let height = self.view().1;
        if let Some(thumb) = self.thumb() {
            let room = height - 8.0 - thumb.h;
            self.scroll_to((y - grab - 4.0) / room * (self.content - height));
        }
    }

    fn selected(&self) -> Option<(usize, u32, u32)> {
        let (id, from, to) = self.selection.as_ref()?;
        let index = self
            .items
            .iter()
            .position(|item| item.id.as_ref() == Some(id))?;
        (from != to).then_some((index, *from.min(to), *from.max(to)))
    }

    fn selected_text(&self) -> Option<Vec<u16>> {
        let (index, from, to) = self.selected()?;
        let units: Vec<u16> = self.items.get(index)?.name.encode_utf16().collect();
        units
            .get(from as usize..(to as usize).min(units.len()))
            .map(<[u16]>::to_vec)
    }

    fn caret(&self, id: &Id, x: f32, y: f32) -> u32 {
        self.items
            .iter()
            .find(|item| item.id.as_ref() == Some(id))
            .map_or(0, |item| match &item.shape {
                Shape::Text(shaped, _) => shaped.caret_at(x - item.frame.x, y - item.frame.y),
                _ => 0,
            })
    }

    fn focus_on(&mut self, id: Id) {
        self.ring = true;
        if let Some(item) = self.items.iter().find(|item| item.id.as_ref() == Some(&id)) {
            let (top, bottom) = (item.frame.y - 16.0, item.frame.y + item.frame.h + 16.0);
            let height = self.view().1;
            if top < self.scroll || bottom - top > height {
                self.scroll_to(top);
            } else if bottom > self.scroll + height {
                self.scroll_to(bottom - height);
            }
        }
        self.focus = Some(id);
    }

    /// Tab 走到的下一个，走到头就绕回来。
    fn next_stop(&self, back: bool) -> Option<Id> {
        let stops: Vec<&Id> = self
            .items
            .iter()
            .filter_map(|item| item.id.as_ref())
            .collect();
        let now = stops.iter().position(|id| Some(*id) == self.focus.as_ref());
        let next = match (now, back) {
            (None, false) => 0,
            (None | Some(0), true) => stops.len().checked_sub(1)?,
            (Some(at), false) => (at + 1) % stops.len(),
            (Some(at), true) => at - 1,
        };
        stops.get(next).map(|id| (*id).clone())
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        self.items
            .iter()
            .position(|item| item.id.is_some() && item.frame.holds(x, y + self.scroll))
    }

    pub fn on_screen(&self, frame: Frame) -> bool {
        frame.y + frame.h > self.scroll && frame.y < self.scroll + self.view().1
    }

    /// 屏幕上的点换成页面里的点。
    pub fn page_point(&self, x: f32, y: f32) -> (f32, f32) {
        let mut point = POINT {
            x: x as i32,
            y: y as i32,
        };
        // SAFETY: 出入参指向本地变量。
        let _ = unsafe { ScreenToClient(self.window, &raw mut point) };
        (
            point.x as f32 / self.scale,
            (point.y as f32 / self.scale) + self.scroll,
        )
    }

    pub fn screen_box(&self, frame: Frame) -> (f64, f64, f64, f64) {
        let mut origin = POINT::default();
        // SAFETY: 出入参指向本地变量。
        let _ = unsafe { ClientToScreen(self.window, &raw mut origin) };
        let scale = f64::from(self.scale);
        (
            f64::from(frame.x).mul_add(scale, f64::from(origin.x)),
            f64::from(frame.y - self.scroll).mul_add(scale, f64::from(origin.y)),
            f64::from(frame.w) * scale,
            f64::from(frame.h) * scale,
        )
    }

    fn paint(&mut self) {
        let ring = self.focus.as_ref().filter(|_| self.ring).and_then(|id| {
            self.items
                .iter()
                .position(|item| item.id.as_ref() == Some(id))
        });
        let moment = Moment {
            items: &self.items,
            theme: &self.theme,
            scroll: self.scroll,
            scale: self.scale,
            ring,
            hover: self.hover,
            selection: self.selected(),
            thumb: self.thumb(),
        };
        if self
            .painter
            .paint(self.window, self.pixels, &moment)
            .is_err()
        {
            redraw(self.window);
        }
    }

    fn mouse_down(&mut self, x: f32, y: f32) {
        self.ring = false;
        self.selection = None;
        if let Some(thumb) = self.thumb()
            && x >= thumb.x - 8.0
        {
            let grab = if (thumb.y..thumb.y + thumb.h).contains(&y) {
                y - thumb.y
            } else {
                thumb.h / 2.0
            };
            self.grab = Some(grab);
            self.drag_to(y, grab);
            return;
        }
        let Some(item) = self.at(x, y).and_then(|index| self.items.get(index)) else {
            self.focus = None;
            return;
        };
        let id = item.id.clone();
        if item.is_button() {
            self.pressed.clone_from(&id);
        } else if let Some(id) = &id {
            let caret = self.caret(id, x, y + self.scroll);
            self.selection = Some((id.clone(), caret, caret));
            self.selecting = true;
        }
        self.focus = id;
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        if let Some(grab) = self.grab {
            self.drag_to(y, grab);
        } else if self.selecting {
            if let Some((id, from, _)) = self.selection.clone() {
                let caret = self.caret(&id, x, y + self.scroll);
                self.selection = Some((id, from, caret));
            }
        } else {
            self.hover = self.at(x, y);
        }
    }

    /// 松开鼠标：还停在按下的那个按钮上才算。
    fn mouse_up(&mut self, x: f32, y: f32) -> Option<Id> {
        self.grab = None;
        self.selecting = false;
        let pressed = self.pressed.take()?;
        let here = self.items.get(self.at(x, y)?)?;
        (here.id.as_ref() == Some(&pressed)).then_some(pressed)
    }

    fn select_all(&mut self) {
        if let Some(id) = self.focus.clone()
            && let Some(item) = self
                .items
                .iter()
                .find(|item| item.id.as_ref() == Some(&id) && !item.is_button())
        {
            let end = u32::try_from(item.name.encode_utf16().count()).unwrap_or(u32::MAX);
            self.selection = Some((id, 0, end));
        }
    }
}

fn key_down(window: HWND, key: u16) -> bool {
    // SAFETY: 只读键盘状态。
    let held = |key: i32| unsafe { GetKeyState(key) } < 0;
    let control = held(i32::from(VK_CONTROL.0));
    let shift = held(i32::from(VK_SHIFT.0));
    let page = with_state(|state| state.view().1 - STEP).unwrap_or_default();
    let by = |step: f32| {
        with_state(|state| state.scroll_to(state.scroll + step));
        redraw(window);
        true
    };
    match windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(key) {
        VK_TAB if !control => {
            if let Some(id) = with_state(|state| state.next_stop(shift)).flatten() {
                with_state(|state| state.focus_on(id.clone()));
                redraw(window);
                uia::focus_moved(window, &id);
            }
            true
        }
        VK_RETURN | VK_SPACE => {
            let id = with_state(|state| {
                state.ring = true;
                state.focus.clone()
            })
            .flatten();
            if let Some(id) = id {
                press(window, &id);
            }
            true
        }
        VK_C if control => {
            if let Some(text) = with_state(|state| state.selected_text()).flatten() {
                let _ = system::copy(window, &text);
            }
            true
        }
        VK_A if control => {
            with_state(State::select_all);
            redraw(window);
            true
        }
        VK_UP => by(-STEP),
        VK_DOWN => by(STEP),
        VK_PRIOR => by(-page),
        VK_NEXT => by(page),
        VK_HOME => by(f32::MIN),
        VK_END => by(f32::MAX),
        _ => false,
    }
}

/// 手指上下推。
fn pan(window: HWND, handle: LPARAM) -> bool {
    let mut info = GESTUREINFO {
        cbSize: size_of::<GESTUREINFO>() as u32,
        ..Default::default()
    };
    let gesture = HGESTUREINFO(handle.0 as *mut _);
    // SAFETY: 句柄来自这条消息，出参指向本地结构；读完只关一次。
    unsafe {
        if GetGestureInfo(gesture, &raw mut info).is_err() || info.dwID != GID_PAN {
            return false;
        }
        let _ = CloseGestureInfoHandle(gesture);
    }
    let y = f32::from(info.ptsLocation.y);
    with_state(|state| {
        if info.dwFlags & GF_BEGIN == 0 {
            state.scroll_to(state.scroll - (y - state.pan) / state.scale);
        }
        state.pan = y;
        state.pressed = None;
    });
    redraw(window);
    true
}

/// 选得中的字上用竖线光标。
fn cursor(window: HWND) {
    let mut point = POINT::default();
    // SAFETY: 出参指向本地变量，光标是系统自带的。
    unsafe {
        let _ = GetCursorPos(&raw mut point);
        let text = with_state(|state| {
            let (x, y) = state.page_point(point.x as f32, point.y as f32);
            state
                .at(x, y - state.scroll)
                .and_then(|index| state.items.get(index))
                .is_some_and(|item| !item.is_button())
        });
        let shape = if text == Some(true) {
            IDC_IBEAM
        } else {
            IDC_ARROW
        };
        if let Ok(cursor) = LoadCursorW(None, shape) {
            SetCursor(Some(cursor));
        }
    }
    let _ = window;
}

fn resized(window: HWND) {
    let mut client = RECT::default();
    // SAFETY: 出参指向本地变量。
    let _ = unsafe { GetClientRect(window, &raw mut client) };
    with_state(|state| {
        state.pixels = (client.right.cast_unsigned(), client.bottom.cast_unsigned());
        state.painter.resize(state.pixels, state.scale * 96.0);
        if state.pixels.0 > 0 {
            state.lay_out();
        }
    });
    redraw(window);
}

const fn low(value: isize) -> i16 {
    (value & 0xFFFF) as i16
}

const fn high(value: isize) -> i16 {
    ((value >> 16) & 0xFFFF) as i16
}

/// 系统调用的窗口过程。
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mouse = || {
        let scale = with_state(|state| state.scale).unwrap_or(1.0);
        (
            f32::from(low(lparam.0)) / scale,
            f32::from(high(lparam.0)) / scale,
        )
    };
    match message {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            // SAFETY: BeginPaint 与 EndPaint 成对，结构是本地的。
            unsafe { BeginPaint(window, &raw mut paint) };
            with_state(State::paint);
            // SAFETY: 同上。
            let _ = unsafe { EndPaint(window, &raw const paint) };
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => resized(window),
        WM_DPICHANGED => {
            with_state(|state| state.scale = f32::from(low(wparam.0.cast_signed())) / 96.0);
            // SAFETY: 这条消息的 lparam 指向系统建议的位置。
            let _ = unsafe {
                let to = *(lparam.0 as *const RECT);
                SetWindowPos(
                    window,
                    None,
                    to.left,
                    to.top,
                    to.right - to.left,
                    to.bottom - to.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            resized(window);
        }
        WM_ACTIVATE => {
            if low(wparam.0.cast_signed()) != 0 {
                refresh(window);
            }
            // 默认处理会把键盘焦点交给窗口。
            // SAFETY: 原样转交收到的参数。
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => wear(window, None),
        WM_TIMER => {
            if let Some(question) = with_state(|state| state.page.refresh_products()).flatten() {
                ask(window, question);
            }
        }
        TOLD => hear(window),
        PRESSED => {
            while let Some(id) = with_state(|state| state.later.pop()).flatten() {
                press(window, &id);
            }
        }
        WM_KEYDOWN if key_down(window, low(wparam.0.cast_signed()).cast_unsigned()) => {}
        WM_LBUTTONDOWN => {
            let (x, y) = mouse();
            with_state(|state| state.mouse_down(x, y));
            // SAFETY: 自己的窗口句柄。
            unsafe { SetCapture(window) };
            redraw(window);
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse();
            with_state(|state| state.mouse_move(x, y));
            let mut leave = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                dwHoverTime: 0,
            };
            // SAFETY: 结构是本地的，大小已经写在里面。
            let _ = unsafe { TrackMouseEvent(&raw mut leave) };
            redraw(window);
        }
        WM_MOUSELEAVE => {
            with_state(|state| state.hover = None);
            redraw(window);
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse();
            let pressed = with_state(|state| state.mouse_up(x, y)).flatten();
            // SAFETY: 放开自己占着的鼠标。
            let _ = unsafe { ReleaseCapture() };
            if let Some(id) = pressed {
                press(window, &id);
            }
            redraw(window);
        }
        WM_MOUSEWHEEL => {
            let notches = f32::from(high(wparam.0.cast_signed())) / 120.0;
            with_state(|state| state.scroll_to(notches.mul_add(-STEP, state.scroll)));
            redraw(window);
        }
        WM_GESTURE if pan(window, lparam) => {}
        WM_SETCURSOR if low(lparam.0) as u32 == HTCLIENT => {
            cursor(window);
            return LRESULT(1);
        }
        WM_GETOBJECT if lparam.0 as i32 == UiaRootObjectId => {
            // SAFETY: 原样交回收到的参数和自己的根。
            return unsafe {
                UiaReturnRawElementProvider(window, wparam, lparam, &uia::root(window))
            };
        }
        WM_DESTROY => {
            STATE.with(|state| state.replace(None));
            // SAFETY: 告诉读屏这个窗口没有了，再结束消息循环。
            unsafe {
                UiaReturnRawElementProvider(window, WPARAM(0), LPARAM(0), None);
                PostQuitMessage(0);
            }
        }
        // SAFETY: 原样转交收到的参数。
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}
