//! A Markdown artifact as a page with no script and no address that leaves the page: raw HTML is shown as text, only `#fragment` links
//! stay links (a sandboxed frame may still navigate itself, which no CSP stops), and only embedded `data:` pictures are drawn.
use pulldown_cmark::{Alignment, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use super::server::escape;

const STYLE: &str = "body{font:15px/1.6 system-ui,sans-serif;max-width:46rem;margin:0 auto;padding:1rem;overflow-wrap:break-word}\
pre,code{font-family:ui-monospace,monospace;background:#8882;border-radius:4px}code{padding:0 .25em}pre{padding:.75em;overflow:auto}pre code{background:none;padding:0}\
table{border-collapse:collapse}th,td{border:1px solid #8886;padding:.25em .6em}blockquote{margin:0;padding-left:1em;border-left:3px solid #8886}\
img{max-width:100%}span[title]{text-decoration:underline dotted}@media (prefers-color-scheme:dark){body{background:#151817;color:#dde2de}a{color:#9bd}}";

fn picture(url: &str) -> bool {
    ["png", "jpeg", "gif", "webp"].iter().any(|t| url.starts_with(&format!("data:image/{t};base64,")))
}

fn level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn body(src: &str) -> String {
    let mut out = String::new();
    // One closing text per open tag, so the two always match.
    let mut open: Vec<String> = Vec::new();
    // The picture being read: its address and the words of its description.
    let mut image: Option<(String, String)> = None;
    // Pictures named inside a picture's description.
    let mut inner = 0;
    let mut columns: Vec<Alignment> = Vec::new();
    let mut cell = 0;
    let mut head = false;
    for event in Parser::new_ext(src, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
        if let Some((url, alt)) = &mut image {
            match event {
                Event::Text(t) | Event::Code(t) => alt.push_str(&t),
                Event::Start(Tag::Image { .. }) => inner += 1,
                Event::End(TagEnd::Image) if inner > 0 => inner -= 1,
                Event::End(TagEnd::Image) => {
                    if picture(url) {
                        out.push_str(&format!("<img src=\"{}\" alt=\"{}\">", escape(url), escape(alt)));
                    } else {
                        out.push_str(&format!("[image: {}]", escape(alt)));
                    }
                    image = None;
                }
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(tag) => {
                let (start, end): (String, String) = match tag {
                    Tag::Paragraph => ("<p>".into(), "</p>".into()),
                    Tag::Heading { level: l, .. } => (format!("<h{}>", level(l)), format!("</h{}>", level(l))),
                    Tag::BlockQuote(_) => ("<blockquote>".into(), "</blockquote>".into()),
                    Tag::CodeBlock(_) => ("<pre><code>".into(), "</code></pre>".into()),
                    Tag::HtmlBlock => ("<pre>".into(), "</pre>".into()),
                    Tag::List(Some(n)) => (format!("<ol start=\"{n}\">"), "</ol>".into()),
                    Tag::List(None) => ("<ul>".into(), "</ul>".into()),
                    Tag::Item => ("<li>".into(), "</li>".into()),
                    Tag::Table(aligns) => {
                        columns = aligns;
                        ("<table>".into(), "</table>".into())
                    }
                    Tag::TableHead => {
                        (head, cell) = (true, 0);
                        ("<thead><tr>".into(), "</tr></thead>".into())
                    }
                    Tag::TableRow => {
                        (head, cell) = (false, 0);
                        ("<tr>".into(), "</tr>".into())
                    }
                    Tag::TableCell => {
                        let name = if head { "th" } else { "td" };
                        let align = match columns.get(cell) {
                            Some(Alignment::Left) => " style=\"text-align:left\"",
                            Some(Alignment::Center) => " style=\"text-align:center\"",
                            Some(Alignment::Right) => " style=\"text-align:right\"",
                            _ => "",
                        };
                        cell += 1;
                        (format!("<{name}{align}>"), format!("</{name}>"))
                    }
                    Tag::Emphasis => ("<em>".into(), "</em>".into()),
                    Tag::Strong => ("<strong>".into(), "</strong>".into()),
                    Tag::Strikethrough => ("<del>".into(), "</del>".into()),
                    Tag::Link { dest_url, .. } if dest_url.starts_with('#') => (format!("<a href=\"{}\">", escape(&dest_url)), "</a>".into()),
                    Tag::Link { dest_url, .. } => (format!("<span title=\"{}\">", escape(&dest_url)), "</span>".into()),
                    Tag::Image { dest_url, .. } => {
                        image = Some((dest_url.into_string(), String::new()));
                        continue;
                    }
                    _ => (String::new(), String::new()),
                };
                out.push_str(&start);
                open.push(end);
            }
            Event::End(_) => out.push_str(&open.pop().unwrap_or_default()),
            Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => out.push_str(&escape(&t)),
            Event::Code(t) => out.push_str(&format!("<code>{}</code>", escape(&t))),
            Event::SoftBreak => out.push('\n'),
            Event::HardBreak => out.push_str("<br>"),
            Event::Rule => out.push_str("<hr>"),
            Event::TaskListMarker(done) => out.push_str(if done { "☑ " } else { "☐ " }),
            _ => {}
        }
    }
    out
}

pub fn page(title: &str, src: &str) -> String {
    format!("<!doctype html><meta charset=\"utf-8\"><title>{}</title><style>{STYLE}</style><body>{}", escape(title), body(src))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_html_is_shown_as_text() {
        let out = body("<script>alert(1)</script>\n\nhi <img src=x onerror=alert(1)> <iframe></iframe>");
        assert!(!out.contains("<script") && !out.contains("<img") && !out.contains("<iframe"), "{out}");
        assert!(out.contains("&lt;script&gt;"), "{out}");
    }

    #[test]
    fn only_a_fragment_is_a_link_and_only_an_embedded_picture_is_drawn() {
        for url in ["https://e.com", "javascript:alert(1)", "a.md"] {
            assert!(!body(&format!("[a]({url}) <{url}>")).contains("href"), "{url}");
        }
        assert!(body("[a](#x)").contains("<a href=\"#x\">a</a>"));
        assert_eq!(body("![p](https://e.com/a.png)"), "<p>[image: p]</p>");
        assert!(body("![p](data:image/png;base64,AAAA)").contains("<img src=\"data:image/png;base64,AAAA\" alt=\"p\">"));
        let quoted = body("![x\"y](data:image/png;base64,A\"B)");
        assert!(quoted.contains("alt=\"x&quot;y\"") && quoted.contains("base64,A&quot;B\""), "{quoted}");
    }

    #[test]
    fn tables_and_lists_close_what_they_open() {
        let out = body("| a | b |\n|:--|--:|\n| 1 | 2 |\n\n- [x] one\n  1. two\n\n> ~~three~~ **four**");
        for tag in ["table", "thead", "tr", "th", "td", "ul", "ol", "li", "blockquote", "del", "strong", "p"] {
            let opened = out.matches(&format!("<{tag}>")).count() + out.matches(&format!("<{tag} ")).count();
            assert_eq!(opened, out.matches(&format!("</{tag}>")).count(), "{tag}: {out}");
        }
        assert_eq!(body("> ![a ![b](x) c](y)"), "<blockquote><p>[image: a b c]</p></blockquote>");
        assert!(out.contains("☑ one") && out.contains("style=\"text-align:right\""), "{out}");
        assert!(page("a<b", "x").contains("<title>a&lt;b</title>"));
    }
}
