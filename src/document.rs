//! A static reader: parse markup into text and a fixed vocabulary of RTF styles.
//! No embedded objects, URL requests, script, CSS or source-supplied RTF.
use ego_tree::iter::Edge;
use scraper::{Html, Node};
use std::fmt::Write;
fn literal(out: &mut String, s: &str, pre: bool) {
    for c in s.encode_utf16() {
        match c {
            92 | 123 | 125 => {
                out.push('\\');
                out.push(c as u8 as char)
            }
            10 if pre => out.push_str(r"\line "),
            9 if pre => out.push_str(r"\tab "),
            9 | 10 | 13 | 32 => {
                if !out.ends_with(' ') {
                    out.push(' ')
                }
            }
            33..=126 => out.push(c as u8 as char),
            127.. => {
                let _ = write!(out, r"\u{}?", c as i16);
            }
            _ => {}
        }
    }
}
pub fn render(source: &str, markdown: bool) -> String {
    let mut html = String::new();
    if markdown {
        use pulldown_cmark::{html::push_html, Options, Parser};
        push_html(
            &mut html,
            Parser::new_ext(
                source,
                Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
            ),
        );
    }
    let parsed = Html::parse_document(if markdown { &html } else { source });
    let mut out = String::from(
        r"{\rtf1\ansi\uc1{\fonttbl{\f0 Segoe UI;}{\f1 Consolas;}}{\colortbl;\red32\green43\blue60;\red18\green96\blue160;\red241\green245\blue249;}\pard\li300\ri300\sa130\sb80\f0\fs23\cf1 ",
    );
    let (mut hidden, mut pre, mut depth) = (0usize, 0usize, 0usize);
    let mut lists = Vec::<usize>::new();
    for edge in parsed.root_element().traverse() {
        let (node, open) = match edge {
            Edge::Open(n) => (n, true),
            Edge::Close(n) => (n, false),
        };
        match node.value() {
            Node::Text(t) if open && hidden == 0 => literal(&mut out, t, pre != 0),
            Node::Element(el) => {
                let name = el.name();
                if matches!(
                    name,
                    "head"
                        | "script"
                        | "style"
                        | "iframe"
                        | "object"
                        | "svg"
                        | "template"
                        | "noscript"
                ) || el.attr("hidden").is_some()
                {
                    if open {
                        hidden += 1
                    } else {
                        hidden -= 1
                    }
                    continue;
                }
                if hidden > 0 {
                    continue;
                }
                if open {
                    depth += 1;
                    if depth > 96 {
                        continue;
                    }
                    out.push('{');
                    out.push_str(match name {
                        "h1" => r"\b\fs42\sb220 ",
                        "h2" => r"\b\fs34\sb200 ",
                        "h3" | "h4" | "h5" | "h6" => r"\b\fs28 ",
                        "b" | "strong" | "th" => r"\b ",
                        "i" | "em" => r"\i ",
                        "del" | "s" => r"\strike ",
                        "a" => r"\cf2\ul ",
                        "blockquote" => r"\li600\i\cf2 ",
                        "code" => r"\f1\fs21\highlight3 ",
                        "pre" => {
                            pre += 1;
                            r"\f1\fs21\li450 "
                        }
                        "ul" | "ol" => {
                            lists.push(usize::from(name == "ol"));
                            ""
                        }
                        "br" => r"\line ",
                        "hr" => r"\par \emdash\emdash\emdash\par ",
                        _ => "",
                    });
                    if name == "li" {
                        let _ = write!(out, r"\li{}\fi-260 ", 300 + lists.len() * 300);
                        match lists.last_mut() {
                            Some(n) if *n > 0 => {
                                let _ = write!(out, r"{}.\tab ", n);
                                *n += 1;
                            }
                            _ => out.push_str(r"\bullet\tab "),
                        }
                    }
                    if name == "img" {
                        literal(&mut out, el.attr("alt").unwrap_or("[image]"), false)
                    }
                } else {
                    depth -= 1;
                    if depth >= 96 {
                        continue;
                    }
                    if name == "pre" {
                        pre -= 1
                    }
                    if matches!(name, "ol" | "ul") {
                        lists.pop();
                    }
                    match name {
                        "p" | "li" | "div" | "tr" | "pre" | "blockquote" | "h1" | "h2" | "h3"
                        | "h4" | "h5" | "h6" => out.push_str(r"\par "),
                        "td" | "th" => out.push_str(r"\tab "),
                        _ => {}
                    }
                    out.push('}');
                }
            }
            _ => {}
        }
    }
    out.push('}');
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn styled_markdown() {
        let s = render("# Title\n\n**bold**\n\n- one\n- two\n\n`code`", true);
        assert!(
            s.contains(r"\fs42")
                && s.contains(r"\b bold")
                && s.contains(r"\bullet")
                && s.contains("code")
        );
    }
    #[test]
    fn static_html() {
        let s = render(
            r#"<script>BAD</script><style>BAD</style><p hidden>BAD</p><img src="https://example.org" alt="photo"><b>Hi &amp; தமிழ்</b>{\object}"#,
            false,
        );
        assert!(!s.contains("BAD") && !s.contains("example.org"));
        assert!(s.contains("photo") && s.contains(r"Hi & \u") && s.contains(r"\{\\object\}"));
    }
}
