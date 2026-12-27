//! 从网页、RSS、Atom 与站点地图里取出文字。只认要用的那几个标签，不还原版式。

/// 一篇文章：标题、链接、正文（已经是纯文字）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Article {
    pub title: String,
    pub link: String,
    pub text: String,
}

/// 按顺序找出每个 `<name …>…</name>`，给出标签里的属性和中间的内容。自闭合的内容为空。
fn elements<'a>(xml: &'a str, name: &str) -> Vec<(&'a str, &'a str)> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        rest = &rest[at + open.len()..];
        if !rest.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') {
            continue;
        }
        let Some((tag, after)) = rest.split_once('>') else {
            break;
        };
        if let Some(attributes) = tag.strip_suffix('/') {
            found.push((attributes, ""));
            rest = after;
        } else if let Some((inside, after)) = after.split_once(close.as_str()) {
            found.push((tag, inside));
            rest = after;
        } else {
            break;
        }
    }
    found
}

fn first<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    elements(xml, name).first().map(|(_, inside)| *inside)
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    ['"', '\''].into_iter().find_map(|quote| {
        let (_, value) = tag.split_once(&format!("{name}={quote}"))?;
        Some(unescape(value.split_once(quote)?.0))
    })
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest
            .char_indices()
            .take(12)
            .find(|(_, c)| *c == ';')
            .map(|(end, _)| &rest[1..end]);
        let known = entity.and_then(|entity| match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => {
                let number = entity.strip_prefix('#')?;
                let code = number.strip_prefix(['x', 'X']).map_or_else(
                    || number.parse().ok(),
                    |hex| u32::from_str_radix(hex, 16).ok(),
                );
                char::from_u32(code?)
            }
        });
        if let (Some(entity), Some(known)) = (entity, known) {
            out.push(known);
            rest = &rest[entity.len() + 2..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out + rest
}

/// 元素里的内容：`CDATA` 原样取出，否则把转义还原。得到的可能仍是一段 HTML。
fn content(inside: &str) -> String {
    let inside = inside.trim();
    inside
        .strip_prefix("<![CDATA[")
        .and_then(|rest| rest.strip_suffix("]]>"))
        .map_or_else(|| unescape(inside), String::from)
}

/// 这些元素里没有正文。
const NOT_TEXT: &[&str] = &[
    "script", "style", "noscript", "svg", "head", "nav", "header", "footer", "aside", "form",
    "template", "iframe",
];
/// 这些标签另起一行。
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "br",
    "li",
    "ul",
    "ol",
    "tr",
    "table",
    "section",
    "article",
    "blockquote",
    "pre",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "dt",
    "dd",
    "figcaption",
];

/// HTML 变成纯文字，一段一行。
pub(super) fn plain_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        let name: String = rest[1..]
            .chars()
            .skip_while(|c| *c == '/')
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if name.is_empty() && !rest.starts_with("<!") {
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        let closing = rest.starts_with("</");
        rest = rest.split_once('>').map_or("", |(_, after)| after);
        if !closing && NOT_TEXT.contains(&name.as_str()) {
            let end = rest.match_indices("</").map(|(at, _)| at).find(|at| {
                (rest.as_bytes()[at + 2..].get(..name.len()))
                    .is_some_and(|tag| tag.eq_ignore_ascii_case(name.as_bytes()))
            });
            rest = end
                .and_then(|end| rest[end..].split_once('>'))
                .map_or("", |(_, after)| after);
        }
        if BLOCKS.contains(&name.as_str()) {
            out.push('\n');
        }
    }
    out.push_str(rest);
    unescape(&out)
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 一整张网页：标题与正文。有 `<main>` 或 `<article>` 时只取里面的。
pub(super) fn web_page(html: &str, link: &str) -> Article {
    let body = first(html, "main")
        .or_else(|| first(html, "article"))
        .or_else(|| first(html, "body"))
        .unwrap_or(html);
    Article {
        title: first(html, "title").map(plain_text).unwrap_or_default(),
        link: String::from(link),
        text: plain_text(body),
    }
}

/// RSS 的 `item` 或 Atom 的 `entry`，以及这份订阅自己的名字。两样都不是就是 `None`。
pub(super) fn feed(xml: &str) -> Option<(String, Vec<Article>)> {
    let atom = !elements(xml, "feed").is_empty();
    if !atom && elements(xml, "rss").is_empty() && elements(xml, "rdf:RDF").is_empty() {
        return None;
    }
    let one = |inside: &str, names: &[&str]| {
        names
            .iter()
            .find_map(|name| first(inside, name))
            .map(content)
            .unwrap_or_default()
    };
    let articles = elements(xml, if atom { "entry" } else { "item" })
        .into_iter()
        .map(|(_, inside)| {
            let link = if atom {
                let links = elements(inside, "link");
                links
                    .iter()
                    .find(|(tag, _)| attribute(tag, "rel").is_none_or(|rel| rel == "alternate"))
                    .and_then(|(tag, _)| attribute(tag, "href"))
                    .unwrap_or_default()
            } else {
                one(inside, &["link"])
            };
            Article {
                title: plain_text(&one(inside, &["title"])),
                link,
                text: plain_text(&one(
                    inside,
                    &["content:encoded", "content", "description", "summary"],
                )),
            }
        })
        .collect();
    Some((plain_text(&one(xml, &["title"])), articles))
}

/// 站点地图里的一批地址；`true` 表示它们各自又是一份站点地图。
pub(super) fn site_map(xml: &str) -> Option<(bool, Vec<String>)> {
    let nested = !elements(xml, "sitemapindex").is_empty();
    if !nested && elements(xml, "urlset").is_empty() {
        return None;
    }
    let places = elements(xml, "loc")
        .into_iter()
        .map(|(_, inside)| content(inside))
        .collect();
    Some((nested, places))
}

#[cfg(test)]
mod tests {
    use super::{feed, plain_text, site_map, web_page};

    #[test]
    fn feeds_give_title_link_and_plain_text() {
        let rss = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>望岳手记</title>
            <link>https://blog.example/</link>
            <item><title>盐碱地 &amp; 藜麦</title><link>https://blog.example/a?x=1&amp;y=2</link>
            <description><![CDATA[<p>第一段</p><script>alert(1)</script><p>第二段 &lt;小&gt;</p>]]></description></item>
            <item><title>只有标题</title></item></channel></rss>"#;
        let (name, items) = feed(rss).unwrap_or_default();
        assert_eq!(name, "望岳手记");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "盐碱地 & 藜麦");
        assert_eq!(items[0].link, "https://blog.example/a?x=1&y=2");
        assert_eq!(items[0].text, "第一段\n第二段 <小>");

        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Notes</title>
            <entry><title>One</title><link rel="self" href="https://a.example/self"/>
            <link href='https://a.example/1'/><summary type="html">&lt;b&gt;bold&lt;/b&gt; text</summary></entry></feed>"#;
        let (_, items) = feed(atom).unwrap_or_default();
        assert_eq!(items[0].link, "https://a.example/1");
        assert_eq!(items[0].text, "bold text");
        assert!(feed("<html><title>x</title></html>").is_none());
    }

    #[test]
    fn site_maps_and_pages_are_told_apart() {
        let map = "<urlset><url><loc>https://a.example/1</loc></url><url><loc> https://a.example/2 </loc></url></urlset>";
        let places = vec!["https://a.example/1".into(), "https://a.example/2".into()];
        assert_eq!(site_map(map), Some((false, places)));
        let index =
            "<sitemapindex><sitemap><loc>https://a.example/m.xml</loc></sitemap></sitemapindex>";
        assert_eq!(site_map(index).map(|(nested, _)| nested), Some(true));
        let page = web_page(
            "<html><head><title>说明</title></head><body><nav>菜单</nav><main><h1>安装</h1>先装好</main></body></html>",
            "https://a.example/1",
        );
        assert_eq!(
            (page.title.as_str(), page.text.as_str()),
            ("说明", "安装\n先装好")
        );
        assert_eq!(
            plain_text("a < b && c&unknown; &#20013;"),
            "a < b && c&unknown; 中"
        );
        assert_eq!(plain_text("<script>没有关上"), "");
    }
}
