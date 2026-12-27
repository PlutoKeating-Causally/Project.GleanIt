//! StatusNotifierItem 托盘：图标、标题与菜单由桌面自己画，这里只回答它的询问。

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use crate::bus::{Bus, CALL, Message, SIGNAL, Value};
use crate::model::{DISPLAY_NAME, TrayAction, daemon_online, perform, sibling_glit, status_text};

const ITEM_PATH: &str = "/StatusNotifierItem";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const MENU: &str = "com.canonical.dbusmenu";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

const ITEM_XML: &str = r#"<node><interface name="org.kde.StatusNotifierItem"><method name="Activate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="SecondaryActivate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="ContextMenu"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="Scroll"><arg type="i" direction="in"/><arg type="s" direction="in"/></method><property name="Category" type="s" access="read"/><property name="Id" type="s" access="read"/><property name="Title" type="s" access="read"/><property name="Status" type="s" access="read"/><property name="WindowId" type="i" access="read"/><property name="IconName" type="s" access="read"/><property name="IconPixmap" type="a(iiay)" access="read"/><property name="ToolTip" type="(sa(iiay)ss)" access="read"/><property name="ItemIsMenu" type="b" access="read"/><property name="Menu" type="o" access="read"/><signal name="NewTitle"/><signal name="NewToolTip"/></interface></node>"#;
const MENU_XML: &str = r#"<node><interface name="com.canonical.dbusmenu"><method name="GetLayout"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="as" direction="in"/><arg type="u" direction="out"/><arg type="(ia{sv}av)" direction="out"/></method><method name="GetGroupProperties"><arg type="ai" direction="in"/><arg type="as" direction="in"/><arg type="a(ia{sv})" direction="out"/></method><method name="GetProperty"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method><method name="Event"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/><arg type="u" direction="in"/></method><method name="EventGroup"><arg type="a(isvu)" direction="in"/><arg type="ai" direction="out"/></method><method name="AboutToShow"><arg type="i" direction="in"/><arg type="b" direction="out"/></method><method name="AboutToShowGroup"><arg type="ai" direction="in"/><arg type="ai" direction="out"/><arg type="ai" direction="out"/></method><property name="Version" type="u" access="read"/><property name="TextDirection" type="s" access="read"/><property name="Status" type="s" access="read"/><property name="IconThemePath" type="as" access="read"/><signal name="LayoutUpdated"><arg type="u"/><arg type="i"/></signal></interface></node>"#;

struct Tray {
    bus: Bus,
    glit: PathBuf,
    online: AtomicBool,
    revision: AtomicU32,
    /// 桌面上有没有托盘可放；没有时不去反复问后台程序的状态。
    shown: Mutex<bool>,
    changed: Condvar,
}

/// 菜单项从 1 编号；没有动作的是分隔线。
fn items(online: bool) -> [(String, Option<TrayAction>, bool); 7] {
    let item = |label: &str, action, enabled| (label.to_owned(), Some(action), enabled);
    let line = || (String::new(), None, true);
    [
        item(&status_text(online), TrayAction::OpenConsole, false),
        line(),
        item("打开控制台", TrayAction::OpenConsole, true),
        item("启动后台程序", TrayAction::StartDaemon, !online),
        item("停止后台程序", TrayAction::StopDaemon, online),
        line(),
        item("退出托盘（后台程序继续运行）", TrayAction::QuitTray, true),
    ]
}

fn item_properties(online: bool, id: i32) -> Vec<(&'static str, Value)> {
    if id == 0 {
        return vec![("children-display", Value::str("submenu"))];
    }
    let found = usize::try_from(id - 1)
        .ok()
        .and_then(|at| items(online).into_iter().nth(at));
    match found {
        Some((label, Some(_), enabled)) => vec![
            ("label", Value::str(label)),
            ("enabled", Value::Bool(enabled)),
        ],
        Some(_) => vec![("type", Value::str("separator"))],
        None => Vec::new(),
    }
}

/// 面板按自己的大小挑一档；资源是 RGBA，`StatusNotifierItem` 需要 ARGB32。
const ICONS: [(i32, &[u8]); 4] = [
    (24, include_bytes!("../resources/gleanit-24.rgba")),
    (32, include_bytes!("../resources/gleanit-32.rgba")),
    (48, include_bytes!("../resources/gleanit-48.rgba")),
    (64, include_bytes!("../resources/gleanit-64.rgba")),
];

fn icon() -> Value {
    let pictures = ICONS
        .iter()
        .map(|(size, rgba)| {
            let argb = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|pixel| [pixel[3], pixel[0], pixel[1], pixel[2]])
                .collect();
            Value::Struct(vec![
                Value::I32(*size),
                Value::I32(*size),
                Value::Bytes(argb),
            ])
        })
        .collect();
    Value::Array(String::from("(iiay)"), pictures)
}

fn no_icon() -> Value {
    Value::Array(String::from("(iiay)"), Vec::new())
}

fn menu_status() -> Vec<(&'static str, Value)> {
    vec![
        ("Version", Value::U32(3)),
        ("TextDirection", Value::str("ltr")),
        ("Status", Value::str("normal")),
        ("IconThemePath", Value::Array(String::from("s"), Vec::new())),
    ]
}

fn item_status(online: bool) -> Vec<(&'static str, Value)> {
    let status = status_text(online);
    let tip = vec![
        Value::str(""),
        no_icon(),
        Value::str(DISPLAY_NAME),
        Value::str(status.as_str()),
    ];
    vec![
        ("Category", Value::str("ApplicationStatus")),
        ("Id", Value::str("gleanit")),
        ("Title", Value::str(status)),
        ("Status", Value::str("Active")),
        ("WindowId", Value::I32(0)),
        // 名字留空：GNOME 见到名字就只按名字找，图标主题里没有时画成三个点，不看像素图。
        ("IconName", Value::str("")),
        ("IconPixmap", icon()),
        ("ToolTip", Value::Struct(tip)),
        ("ItemIsMenu", Value::Bool(false)),
        ("Menu", Value::Path(MENU_PATH.to_owned())),
    ]
}

/// 正文里的第 `at` 个整数。
fn number(body: &[Value], at: usize) -> Option<i32> {
    match body.get(at)? {
        Value::I32(number) => Some(*number),
        _ => None,
    }
}

fn text(body: &[Value], at: usize) -> Option<&str> {
    match body.get(at)? {
        Value::Str(text) => Some(text),
        _ => None,
    }
}

/// 一次询问的回答，以及它要做的动作。
fn respond(message: &Message, online: bool, revision: u32) -> Option<(Vec<Value>, Vec<i32>)> {
    let body = message.body.as_slice();
    let said = |values| Some((values, Vec::new()));
    let in_menu = message.path == MENU_PATH;
    if !in_menu && message.path != ITEM_PATH {
        return None;
    }
    match (message.interface.as_str(), message.member.as_str()) {
        ("org.freedesktop.DBus.Peer", "Ping") => said(Vec::new()),
        ("org.freedesktop.DBus.Introspectable", "Introspect") => {
            said(vec![Value::str(if in_menu { MENU_XML } else { ITEM_XML })])
        }
        (PROPERTIES, member @ ("Get" | "GetAll")) => {
            let mut all = if in_menu {
                menu_status()
            } else {
                item_status(online)
            };
            if member == "GetAll" {
                return said(vec![Value::dict(all)]);
            }
            let wanted = text(body, 1)?;
            let at = all.iter().position(|(name, _)| *name == wanted)?;
            said(vec![all.swap_remove(at).1.boxed()])
        }
        (_, "Activate") if !in_menu => Some((Vec::new(), vec![3])),
        (_, "SecondaryActivate" | "ContextMenu" | "Scroll") if !in_menu => said(Vec::new()),
        (_, "GetLayout") if in_menu => {
            let parent = number(body, 0)?;
            let node = |id: i32, children: Vec<Value>| {
                Value::Struct(vec![
                    Value::I32(id),
                    Value::dict(item_properties(online, id)),
                    Value::Array(String::from("v"), children),
                ])
            };
            let mut children = Vec::new();
            if parent == 0 && number(body, 1)? != 0 {
                children.extend((1..=7).map(|id| node(id, Vec::new()).boxed()));
            }
            said(vec![Value::U32(revision), node(parent, children)])
        }
        (_, "GetGroupProperties") if in_menu => {
            let Value::Array(_, asked) = body.first()? else {
                return None;
            };
            let ids: Vec<i32> = if asked.is_empty() {
                (0..=7).collect()
            } else {
                (0..asked.len())
                    .filter_map(|at| number(asked, at))
                    .collect()
            };
            let rows = ids
                .into_iter()
                .map(|id| {
                    Value::Struct(vec![
                        Value::I32(id),
                        Value::dict(item_properties(online, id)),
                    ])
                })
                .collect();
            said(vec![Value::Array(String::from("(ia{sv})"), rows)])
        }
        (_, "GetProperty") if in_menu => {
            let wanted = text(body, 1)?;
            let mut all = item_properties(online, number(body, 0)?);
            let at = all.iter().position(|(name, _)| *name == wanted)?;
            said(vec![all.swap_remove(at).1.boxed()])
        }
        (_, "Event") if in_menu => {
            let clicked = text(body, 1)? == "clicked";
            Some((
                Vec::new(),
                number(body, 0).filter(|_| clicked).into_iter().collect(),
            ))
        }
        (_, "EventGroup") if in_menu => {
            let Value::Array(_, events) = body.first()? else {
                return None;
            };
            let clicked = events
                .iter()
                .filter_map(|event| match event {
                    Value::Struct(event) if text(event, 1) == Some("clicked") => number(event, 0),
                    _ => None,
                })
                .collect();
            Some((vec![Value::Array(String::from("i"), Vec::new())], clicked))
        }
        (_, "AboutToShow") if in_menu => said(vec![Value::Bool(false)]),
        (_, "AboutToShowGroup") if in_menu => {
            let none = || Value::Array(String::from("i"), Vec::new());
            said(vec![none(), none()])
        }
        _ => None,
    }
}

impl Tray {
    fn is_online(&self) -> bool {
        self.online.load(Ordering::Relaxed)
    }

    fn register(&self) -> io::Result<()> {
        let name = format!("{ITEM}-{}-1", std::process::id());
        self.bus.call(
            WATCHER,
            "/StatusNotifierWatcher",
            WATCHER,
            "RegisterStatusNotifierItem",
            &[Value::str(name)],
        )
    }

    fn show(&self, shown: bool) {
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = shown;
        self.changed.notify_all();
    }

    /// 重新问一次状态，变了就让桌面来取。
    fn refresh(&self) -> io::Result<()> {
        let online = daemon_online(&self.glit);
        if self.online.swap(online, Ordering::Relaxed) == online {
            return Ok(());
        }
        let revision = self.revision.fetch_add(1, Ordering::Relaxed) + 1;
        self.bus.signal(ITEM_PATH, ITEM, "NewTitle", &[])?;
        self.bus.signal(ITEM_PATH, ITEM, "NewToolTip", &[])?;
        let changed = [Value::U32(revision), Value::I32(0)];
        self.bus.signal(MENU_PATH, MENU, "LayoutUpdated", &changed)
    }

    fn act(self: &Arc<Self>, id: i32) {
        let chosen = usize::try_from(id - 1)
            .ok()
            .and_then(|at| items(self.is_online()).into_iter().nth(at));
        let Some((_, Some(action), true)) = chosen else {
            return;
        };
        if action == TrayAction::QuitTray {
            // 用户明确退出托盘；守护进程由自己的 systemd 用户服务托管，不随之停止。
            std::process::exit(0);
        }
        let tray = Arc::clone(self);
        std::thread::spawn(move || {
            let _ = perform(action, &tray.glit);
            let _ = tray.refresh();
        });
    }

    fn receive(self: &Arc<Self>, message: &Message) -> io::Result<()> {
        if message.kind == SIGNAL
            && message.member == "NameOwnerChanged"
            && text(&message.body, 0) == Some(WATCHER)
        {
            // 桌面的托盘换了主人（登录后才起来、外壳重启）：重新登记。
            let present = text(&message.body, 2).is_some_and(|owner| !owner.is_empty());
            self.show(present);
            return if present { self.register() } else { Ok(()) };
        }
        if message.kind != CALL {
            return Ok(());
        }
        let revision = self.revision.load(Ordering::Relaxed);
        let (answer, clicked) = match respond(message, self.is_online(), revision) {
            Some((answer, clicked)) => (Some(answer), clicked),
            None => (None, Vec::new()),
        };
        self.bus.answer(message, answer)?;
        for id in clicked {
            self.act(id);
        }
        Ok(())
    }
}

pub fn run() -> Result<(), String> {
    let glit = sibling_glit()?;
    let (bus, mut incoming) = Bus::session().map_err(|error| error.to_string())?;
    let tray = Arc::new(Tray {
        online: AtomicBool::new(daemon_online(&glit)),
        bus,
        glit,
        revision: AtomicU32::new(1),
        shown: Mutex::new(true),
        changed: Condvar::new(),
    });
    let watched = Value::str(format!(
        "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{WATCHER}'"
    ));
    let name = Value::str(format!("{ITEM}-{}-1", std::process::id()));
    let start = || {
        tray.bus.daemon("AddMatch", &[watched])?;
        tray.bus.daemon("RequestName", &[name, Value::U32(4)])?;
        tray.register()
    };
    start().map_err(|error| error.to_string())?;
    let polled = Arc::clone(&tray);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let shown = polled.shown.lock().unwrap_or_else(PoisonError::into_inner);
            drop(
                polled
                    .changed
                    .wait_while(shown, |shown| !*shown)
                    .unwrap_or_else(PoisonError::into_inner),
            );
            let _ = polled.refresh();
        }
    });
    loop {
        let message = incoming.next().map_err(|error| error.to_string())?;
        tray.receive(&message).map_err(|error| error.to_string())?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(path: &str, member: &str, body: Vec<Value>) -> Option<(Vec<Value>, Vec<i32>)> {
        let message = Message {
            kind: CALL,
            path: path.to_owned(),
            member: member.to_owned(),
            body,
            ..Message::default()
        };
        respond(&message, true, 1)
    }

    #[test]
    fn the_icon_comes_from_pixels_in_every_size() {
        for (size, rgba) in ICONS {
            assert_eq!(usize::try_from(size * size * 4), Ok(rgba.len()));
            assert!(rgba.iter().skip(3).step_by(4).any(|alpha| *alpha == 255));
        }
        assert!(item_status(true).contains(&("IconName", Value::str(""))));
        assert!(item_status(true).contains(&("IconPixmap", icon())));
    }

    #[test]
    fn a_running_daemon_can_only_be_stopped() {
        let label = |id| item_properties(true, id);
        assert!(label(4).contains(&("enabled", Value::Bool(false))));
        assert!(label(5).contains(&("enabled", Value::Bool(true))));
        assert_eq!(label(2), vec![("type", Value::str("separator"))]);
        assert_eq!(label(9), Vec::new());
    }

    #[test]
    fn clicks_become_actions_and_hovers_do_not() {
        let event = |kind: &str| {
            let body = vec![
                Value::I32(3),
                Value::str(kind),
                Value::I32(0).boxed(),
                Value::U32(0),
            ];
            ask(MENU_PATH, "Event", body).map(|(_, clicked)| clicked)
        };
        assert_eq!(event("clicked"), Some(vec![3]));
        assert_eq!(event("hovered"), Some(Vec::new()));
        assert_eq!(ask("/elsewhere", "Event", Vec::new()), None);
    }
}
