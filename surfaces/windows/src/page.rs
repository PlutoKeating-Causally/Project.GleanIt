//! 页面上有哪几块、按下去做什么。画在哪里、怎么画由系统那一半决定。

use std::collections::HashMap;

use gleanit_types::products::{ProductAct, ProductRow};

use crate::daemon::{Ask, Sent, Told};
use crate::words::Lang;

/// 能按、能选的东西。重画前后认的是它，焦点不会丢。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Id {
    Theme,
    Console,
    Product(String, ProductAct),
    /// 要核对的六位数，可以选中复制。
    Code(String),
    Sent,
    /// 上次送出去的原样，可以选中复制。
    SentText,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Title,
    Heading,
    Body,
    Ink,
    Subtle,
    Note,
    Code,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    pub look: Look,
    /// 变了要让读屏说出来。
    pub live: bool,
    /// 能选中的才有。
    pub select: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub id: Id,
    pub label: String,
    /// 读屏听到的名字。
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 产品名，右边是换深浅色的图标。
    Header(Button),
    Rule,
    /// 一行里挨着放的几段字，隔 12。
    Texts(Vec<Text>),
    /// 实心的那个按钮。
    Primary(Button),
    /// 只有下划线的按钮，隔 16。
    Links(Vec<Button>),
}

/// 一块，以及它和上一块隔多远。
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub before: f32,
    pub kind: Kind,
}

/// 按下去要做的事。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    SwitchTheme,
    OpenConsole,
    OpenUrl(String),
    Ask(Ask),
}

pub struct Page {
    lang: Lang,
    status: String,
    products: Vec<ProductRow>,
    products_shown: bool,
    products_busy: bool,
    failed: HashMap<String, String>,
    sent: Option<Sent>,
    sent_shown: bool,
    sent_open: bool,
}

impl Page {
    #[must_use]
    pub fn new(lang: Lang) -> Self {
        Self {
            lang,
            status: String::new(),
            products: Vec::new(),
            products_shown: false,
            products_busy: false,
            failed: HashMap::new(),
            sent: None,
            sent_shown: false,
            sent_open: false,
        }
    }

    pub fn say(&mut self, status: &str) {
        status.clone_into(&mut self.status);
    }

    /// 重新读一遍产品；上一件还没办完就不问。
    pub fn refresh_products(&mut self) -> Option<Ask> {
        (!std::mem::replace(&mut self.products_busy, true)).then_some(Ask::Products)
    }

    /// 在等你同意、等你核对：隔两秒再看一次。
    #[must_use]
    pub fn waiting(&self) -> bool {
        self.products.iter().any(|row| row.waiting)
    }

    /// 后台程序回答了。返回要在浏览器里打开的地址。
    pub fn hear(&mut self, told: Told) -> Option<String> {
        match told {
            Told::Products(view) => {
                self.products_busy = false;
                match view {
                    Ok(view) => {
                        self.products = view.products;
                        self.products_shown = true;
                    }
                    // 等着的时候断一下不收起，免得六位数闪没了。
                    Err(_) if self.waiting() => {}
                    Err(_) => self.products_shown = false,
                }
                None
            }
            Told::Acted { product, view } => {
                self.products_busy = false;
                match view {
                    Ok(view) => {
                        self.failed.remove(&product);
                        self.products = view.products;
                        view.open
                    }
                    Err(trouble) => {
                        self.failed.insert(product, self.lang.trouble(&trouble));
                        None
                    }
                }
            }
            Told::Sent(sent) => {
                self.sent_shown = sent.is_ok();
                self.sent = sent.ok().flatten();
                None
            }
        }
    }

    pub fn press(&mut self, id: &Id) -> Effect {
        match id {
            Id::Theme => Effect::SwitchTheme,
            Id::Console => Effect::OpenConsole,
            Id::Product(product, act) => {
                let row = self.products.iter().find(|row| row.product == *product);
                let code = row.and_then(|row| row.code.clone());
                let url = row
                    .and_then(|row| row.buttons.iter().find(|button| button.act == *act))
                    .and_then(|button| button.url.clone());
                if let Some(url) = url {
                    return Effect::OpenUrl(url);
                }
                if std::mem::replace(&mut self.products_busy, true) {
                    return Effect::None;
                }
                Effect::Ask(Ask::Act {
                    product: product.clone(),
                    act: *act,
                    code,
                })
            }
            Id::Sent => {
                self.sent_open = !self.sent_open;
                Effect::None
            }
            Id::Code(_) | Id::SentText => Effect::None,
        }
    }

    /// 整个页面，从上到下。
    #[must_use]
    pub fn blocks(&self, now_ms: i64, offset_ms: i64) -> Vec<Block> {
        let words = self.lang.words();
        let mut page = vec![
            block(0.0, Kind::Header(button(Id::Theme, "", words.theme))),
            text(16.0, words.intro, Look::Body),
            block(
                16.0,
                Kind::Primary(button(Id::Console, words.open, words.open)),
            ),
            live(16.0, &self.status, Look::Subtle),
        ];
        if self.products_shown {
            section(&mut page, words.products);
            for (index, row) in self.products.iter().enumerate() {
                self.product(&mut page, if index == 0 { 12.0 } else { 16.0 }, row);
            }
        }
        if self.sent_shown {
            section(&mut page, words.sending);
            match &self.sent {
                None => page.push(text(12.0, words.nothing_sent, Look::Note)),
                Some(sent) => {
                    let label = if self.sent_open {
                        String::from(words.fold)
                    } else {
                        self.lang
                            .last_sent(&self.lang.ago(sent.at_ms, now_ms, offset_ms))
                    };
                    page.push(block(
                        12.0,
                        Kind::Links(vec![button(Id::Sent, &label, &label)]),
                    ));
                    if self.sent_open {
                        page.push(selectable(12.0, &sent.text, Look::Ink, Id::SentText));
                    }
                }
            }
        }
        page
    }

    fn product(&self, page: &mut Vec<Block>, before: f32, row: &ProductRow) {
        let state = self.lang.daemon(&row.state);
        page.push(block(
            before,
            Kind::Texts(vec![
                plain(&row.name, Look::Ink),
                Text {
                    live: true,
                    ..plain(&state, Look::Note)
                },
            ]),
        ));
        page.push(text(6.0, &self.lang.daemon(&row.note), Look::Note));
        if let Some(code) = &row.code {
            let digits = match code.split_at_checked(3) {
                Some((first, last)) if code.len() == 6 => format!("{first} {last}"),
                _ => code.clone(),
            };
            page.push(selectable(
                6.0,
                &digits,
                Look::Code,
                Id::Code(row.product.clone()),
            ));
        }
        let problem = self
            .failed
            .get(&row.product)
            .cloned()
            .or_else(|| row.problem.as_ref().map(|said| self.lang.daemon(said)));
        if let Some(problem) = problem {
            page.push(live(6.0, &problem, Look::Note));
        }
        if !row.buttons.is_empty() {
            let links = row
                .buttons
                .iter()
                .map(|item| {
                    let label = self.lang.daemon(&item.label);
                    button(
                        Id::Product(row.product.clone(), item.act),
                        &label,
                        &self.lang.of_product(&row.name, &label),
                    )
                })
                .collect();
            page.push(block(6.0, Kind::Links(links)));
        }
    }
}

const fn block(before: f32, kind: Kind) -> Block {
    Block { before, kind }
}

fn button(id: Id, label: &str, name: &str) -> Button {
    Button {
        id,
        label: String::from(label),
        name: String::from(name),
    }
}

fn plain(text: &str, look: Look) -> Text {
    Text {
        text: String::from(text),
        look,
        live: false,
        select: None,
    }
}

fn text(before: f32, said: &str, look: Look) -> Block {
    block(before, Kind::Texts(vec![plain(said, look)]))
}

fn live(before: f32, said: &str, look: Look) -> Block {
    block(
        before,
        Kind::Texts(vec![Text {
            live: true,
            ..plain(said, look)
        }]),
    )
}

fn selectable(before: f32, said: &str, look: Look, id: Id) -> Block {
    block(
        before,
        Kind::Texts(vec![Text {
            select: Some(id),
            ..plain(said, look)
        }]),
    )
}

fn section(page: &mut Vec<Block>, title: &str) {
    page.push(block(24.0, Kind::Rule));
    page.push(text(16.0, title, Look::Heading));
}

#[cfg(test)]
mod tests {
    use gleanit_types::products::{ProductButton, ProductsView};

    use super::*;
    use crate::daemon::Trouble;

    fn row(waiting: bool) -> ProductRow {
        ProductRow {
            product: String::from("jellit"),
            name: String::from("JellIt"),
            state: String::from("要核对"),
            connected: false,
            note: String::from("JellIt 上显示的数，和这里一样吗？"),
            code: Some(String::from("123456")),
            problem: None,
            buttons: vec![
                ProductButton {
                    act: ProductAct::Same,
                    label: String::from("一样"),
                    url: None,
                },
                ProductButton {
                    act: ProductAct::Open,
                    label: String::from("打开 JellIt"),
                    url: Some(String::from("https://example.test/app")),
                },
            ],
            waiting,
        }
    }

    fn view(waiting: bool) -> ProductsView {
        ProductsView {
            products: vec![row(waiting)],
            open: None,
        }
    }

    fn said(page: &Page) -> String {
        let mut out = String::new();
        for block in page.blocks(1_800_000_000_000, 0) {
            match block.kind {
                Kind::Texts(texts) => texts.iter().for_each(|text| {
                    out.push_str(&text.text);
                    out.push('\n');
                }),
                Kind::Links(links) => links.iter().for_each(|link| {
                    out.push_str(&link.name);
                    out.push('\n');
                }),
                Kind::Header(button) | Kind::Primary(button) => {
                    out.push_str(&button.name);
                    out.push('\n');
                }
                Kind::Rule => {}
            }
        }
        out
    }

    #[test]
    fn without_the_daemon_only_the_console_button_is_there() {
        let mut page = Page::new(Lang::Zh);
        assert_eq!(page.refresh_products(), Some(Ask::Products));
        assert_eq!(page.refresh_products(), None);
        page.hear(Told::Products(Err(Trouble::Unreachable)));
        page.hear(Told::Sent(Err(Trouble::Unreachable)));
        assert_eq!(
            said(&page),
            "切换深色与浅色\n他在这台电脑上，打开你的编程工具就能说话。\n打开控制台\n\n"
        );
    }

    #[test]
    fn a_product_shows_its_digits_and_its_buttons() {
        let mut page = Page::new(Lang::En);
        page.hear(Told::Products(Ok(view(true))));
        let shown = said(&page);
        assert!(shown.contains("Needs a check\n"));
        assert!(shown.contains("123 456\nJellIt: They match\nJellIt: Open JellIt\n"));
        assert!(
            !shown
                .chars()
                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        );

        let open = Id::Product(String::from("jellit"), ProductAct::Open);
        assert_eq!(
            page.press(&open),
            Effect::OpenUrl(String::from("https://example.test/app"))
        );
        let same = Id::Product(String::from("jellit"), ProductAct::Same);
        assert!(matches!(page.press(&same), Effect::Ask(Ask::Act { .. })));
        assert_eq!(page.press(&same), Effect::None);
        page.hear(Told::Acted {
            product: String::from("jellit"),
            view: Err(Trouble::Unreachable),
        });
        assert!(said(&page).contains("not responding"));
    }

    #[test]
    fn the_digits_stay_through_a_short_break() {
        let mut page = Page::new(Lang::Zh);
        page.hear(Told::Products(Ok(view(true))));
        page.hear(Told::Products(Err(Trouble::Unreachable)));
        assert!(said(&page).contains("123 456"));
        page.hear(Told::Products(Ok(view(false))));
        page.hear(Told::Products(Err(Trouble::Unreachable)));
        assert!(!said(&page).contains("123 456"));
    }

    #[test]
    fn the_last_send_opens_and_folds() {
        let mut page = Page::new(Lang::Zh);
        page.hear(Told::Sent(Ok(None)));
        assert!(said(&page).ends_with("送给编程工具的\n还没有送出去过。\n"));
        page.hear(Told::Sent(Ok(Some(Sent {
            at_ms: 1_799_999_700_000,
            text: String::from("昨天说到搬家"),
        }))));
        assert!(said(&page).ends_with("看上次送给编程工具的原样（5 分钟前）\n"));
        page.press(&Id::Sent);
        assert!(said(&page).ends_with("收起\n昨天说到搬家\n"));
    }
}
