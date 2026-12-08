//! Markdown message bodies → blocks of Pango markup for GTK labels, plus
//! bare-URL linkification for plain bodies.

use glib::markup_escape_text;
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Pango markup.
    Paragraph(String),
    Heading(u8, String),
    /// Marker ("•" or "3."), indent level, Pango markup.
    Item(String, usize, String),
    Quote(String),
    /// Raw text, shown monospaced.
    Code(String),
    Rule,
}

fn options() -> Options {
    Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS
}

fn escape(s: &str) -> String {
    markup_escape_text(s).to_string()
}

/// Escapes text and turns bare http(s) URLs into `<a>` links.
pub fn linkify(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    loop {
        let next = ["https://", "http://"].iter().filter_map(|p| rest.find(p)).min();
        let Some(start) = next else {
            out.push_str(&escape(rest));
            return out;
        };
        out.push_str(&escape(&rest[..start]));
        let tail = &rest[start..];
        let mut end = tail.find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"').unwrap_or(tail.len());
        while end > 0 && tail[..end].ends_with(['.', ',', ';', ':', '!', '?', ')', ']', '\'']) {
            end -= 1;
        }
        let url = &tail[..end];
        if url.len() <= "https://".len() {
            out.push_str(&escape(url));
        } else {
            out.push_str(&format!("<a href=\"{}\">{}</a>", escape(url), escape(url)));
        }
        rest = &tail[end..];
        if rest.is_empty() {
            return out;
        }
    }
}

enum Container {
    Quote,
    List(Option<u64>),
}

/// Parses Markdown into displayable blocks.
pub fn parse(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut containers: Vec<Container> = Vec::new();
    let mut buf = String::new();
    let mut heading: Option<u8> = None;
    let mut item: Option<(String, usize)> = None;
    let mut code: Option<String> = None;
    let mut link_depth = 0usize;
    let mut table_row: Vec<String> = Vec::new();
    let mut in_table_head = false;

    let in_quote = |c: &Vec<Container>| c.iter().any(|c| matches!(c, Container::Quote));
    let list_depth = |c: &Vec<Container>| c.iter().filter(|c| matches!(c, Container::List(_))).count();

    fn flush(
        blocks: &mut Vec<Block>,
        buf: &mut String,
        item: &mut Option<(String, usize)>,
        quote: bool,
        heading: Option<u8>,
    ) {
        let text = buf.trim_end().to_string();
        buf.clear();
        if let Some((marker, indent)) = item.take() {
            blocks.push(Block::Item(marker, indent, text));
            return;
        }
        if text.trim().is_empty() {
            return;
        }
        blocks.push(match (heading, quote) {
            (Some(l), _) => Block::Heading(l, text),
            (None, true) => Block::Quote(text),
            (None, false) => Block::Paragraph(text),
        });
    }

    for event in Parser::new_ext(text, options()) {
        if let Some(code_buf) = code.as_mut() {
            match event {
                Event::Text(t) => code_buf.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let c = code.take().unwrap_or_default();
                    blocks.push(Block::Code(c.trim_end_matches('\n').to_string()));
                }
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::Paragraph) => {
                if item.is_some() && !buf.is_empty() {
                    buf.push('\n');
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if item.is_none() {
                    flush(&mut blocks, &mut buf, &mut item, in_quote(&containers), None);
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                flush(&mut blocks, &mut buf, &mut item, false, None);
                heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    _ => 4,
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                flush(&mut blocks, &mut buf, &mut item, false, heading.take());
            }
            Event::Start(Tag::BlockQuote(_)) => {
                flush(&mut blocks, &mut buf, &mut item, in_quote(&containers), None);
                containers.push(Container::Quote);
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                flush(&mut blocks, &mut buf, &mut item, true, None);
                containers.pop();
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut blocks, &mut buf, &mut item, in_quote(&containers), None);
                let _ = matches!(kind, CodeBlockKind::Fenced(_));
                code = Some(String::new());
            }
            Event::Start(Tag::List(start)) => {
                flush(&mut blocks, &mut buf, &mut item, in_quote(&containers), None);
                containers.push(Container::List(start));
            }
            Event::End(TagEnd::List(_)) => {
                flush(&mut blocks, &mut buf, &mut item, in_quote(&containers), None);
                containers.pop();
            }
            Event::Start(Tag::Item) => {
                flush(&mut blocks, &mut buf, &mut item, in_quote(&containers), None);
                let depth = list_depth(&containers);
                let marker = match containers.iter_mut().rev().find(|c| matches!(c, Container::List(_))) {
                    Some(Container::List(Some(n))) => {
                        let m = format!("{n}.");
                        *n += 1;
                        m
                    }
                    _ => "•".to_string(),
                };
                item = Some((marker, depth.saturating_sub(1)));
            }
            Event::End(TagEnd::Item) => {
                if item.is_some() {
                    flush(&mut blocks, &mut buf, &mut item, false, None);
                }
            }
            Event::TaskListMarker(done) => {
                if let Some((m, _)) = item.as_mut() {
                    *m = if done { "☑".into() } else { "☐".into() };
                }
            }
            Event::Rule => {
                flush(&mut blocks, &mut buf, &mut item, in_quote(&containers), None);
                blocks.push(Block::Rule);
            }
            Event::Start(Tag::Emphasis) => buf.push_str("<i>"),
            Event::End(TagEnd::Emphasis) => buf.push_str("</i>"),
            Event::Start(Tag::Strong) => buf.push_str("<b>"),
            Event::End(TagEnd::Strong) => buf.push_str("</b>"),
            Event::Start(Tag::Strikethrough) => buf.push_str("<s>"),
            Event::End(TagEnd::Strikethrough) => buf.push_str("</s>"),
            Event::Start(Tag::Link { dest_url, .. }) => {
                link_depth += 1;
                buf.push_str(&format!("<a href=\"{}\">", escape(&dest_url)));
            }
            Event::End(TagEnd::Link) => {
                link_depth = link_depth.saturating_sub(1);
                buf.push_str("</a>");
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                link_depth += 1;
                buf.push_str(&format!("<a href=\"{}\">🖼 ", escape(&dest_url)));
            }
            Event::End(TagEnd::Image) => {
                link_depth = link_depth.saturating_sub(1);
                buf.push_str("</a>");
            }
            Event::Start(Tag::Table(_)) => {
                flush(&mut blocks, &mut buf, &mut item, in_quote(&containers), None);
            }
            Event::Start(Tag::TableHead) => in_table_head = true,
            Event::End(TagEnd::TableHead) => {
                let row = std::mem::take(&mut table_row).join("   ");
                blocks.push(Block::Paragraph(format!("<b>{row}</b>")));
                in_table_head = false;
            }
            Event::Start(Tag::TableCell) => buf.clear(),
            Event::End(TagEnd::TableCell) => table_row.push(std::mem::take(&mut buf)),
            Event::End(TagEnd::TableRow) => {
                if !in_table_head {
                    blocks.push(Block::Paragraph(std::mem::take(&mut table_row).join("   ")));
                }
            }
            Event::Text(t) => {
                if link_depth > 0 {
                    buf.push_str(&escape(&t));
                } else {
                    buf.push_str(&linkify(&t));
                }
            }
            Event::Code(t) => buf.push_str(&format!("<tt>{}</tt>", escape(&t))),
            Event::InlineHtml(t) | Event::Html(t) => buf.push_str(&escape(&t)),
            Event::SoftBreak => buf.push('\n'),
            Event::HardBreak => buf.push('\n'),
            _ => {}
        }
    }
    flush(&mut blocks, &mut buf, &mut item, false, None);
    blocks
}

/// The text of a Markdown body without syntax (for notifications).
pub fn to_plain(text: &str) -> String {
    let mut out = String::new();
    for event in Parser::new_ext(text, options()) {
        match event {
            Event::Text(t) | Event::Code(t) => out.push_str(&t),
            Event::SoftBreak => out.push(' '),
            Event::HardBreak => out.push('\n'),
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::CodeBlock | TagEnd::TableRow,
            ) => out.push('\n'),
            Event::End(TagEnd::TableCell) => out.push(' '),
            Event::Start(Tag::List(_)) if !out.is_empty() && !out.ends_with('\n') => out.push('\n'),
            _ => {}
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linkifies_urls() {
        assert_eq!(
            linkify("see https://ntfy.sh/docs. ok <b>"),
            "see <a href=\"https://ntfy.sh/docs\">https://ntfy.sh/docs</a>. ok &lt;b&gt;"
        );
    }

    #[test]
    fn parses_blocks() {
        let b = parse(
            "# Title\n\nSome **bold** and `code`\n\n- one\n- two\n\n1. a\n2. b\n\n> quote\n\n```\nx < y\n```\n\n---",
        );
        assert_eq!(b[0], Block::Heading(1, "Title".into()));
        assert_eq!(b[1], Block::Paragraph("Some <b>bold</b> and <tt>code</tt>".into()));
        assert_eq!(b[2], Block::Item("•".into(), 0, "one".into()));
        assert_eq!(b[4], Block::Item("1.".into(), 0, "a".into()));
        assert_eq!(b[5], Block::Item("2.".into(), 0, "b".into()));
        assert_eq!(b[6], Block::Quote("quote".into()));
        assert_eq!(b[7], Block::Code("x < y".into()));
        assert_eq!(b[8], Block::Rule);
    }

    #[test]
    fn nested_list_indent() {
        let b = parse("- a\n  - b\n");
        assert_eq!(b, vec![Block::Item("•".into(), 0, "a".into()), Block::Item("•".into(), 1, "b".into())]);
    }

    #[test]
    fn plain_text() {
        assert_eq!(to_plain("**Backup** done: [log](https://x)"), "Backup done: log");
        assert_eq!(to_plain("- a\n  - b"), "a\nb");
    }
}
