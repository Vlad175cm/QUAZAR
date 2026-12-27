//! Markdown parsing for the pixel preview.
//!
//! `[[Wikilinks]]`, `[[Title|alias]]` and `![[embeds]]` are rewritten to
//! `quazar://` links before parsing (same approach as the old client). Raw HTML
//! is shown as plain text. No HTML is ever produced or executed.

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::format::markdown_options;

// ---------------------------------------------------------------------------
// Wikilink preprocessing
// ---------------------------------------------------------------------------

fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~')
}

/// Percent-encode a wikilink target for the internal `quazar://` URL.
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if is_unreserved(b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Decode a percent-encoded wikilink target.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn wikilink_markup(target: &str, alias: Option<&str>, embed: bool) -> Option<String> {
    let target = target.trim();
    if target.is_empty() {
        return None;
    }
    let display = alias
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .unwrap_or(target);
    let display = display.replace('[', "(").replace(']', ")");
    let encoded = percent_encode(target);
    if embed {
        Some(format!("![{display}](quazar://attachment/{encoded})"))
    } else {
        Some(format!("[{display}](quazar://doc/{encoded})"))
    }
}

/// Rewrite `[[Title]]`, `[[Title|alias]]` and `![[file|alias]]` into Markdown
/// links with `quazar://` destinations. Fenced code blocks and inline code
/// spans are copied verbatim.
pub fn preprocess_wikilinks(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len() + 32);
    let mut fence: Option<(char, usize)> = None;
    for segment in markdown.split_inclusive('\n') {
        let has_newline = segment.ends_with('\n');
        let line = segment.strip_suffix('\n').unwrap_or(segment);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start();
        let fence_char = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        if let Some(fc) = fence_char {
            let run = trimmed.chars().take_while(|c| *c == fc).count();
            if run >= 3 {
                match fence {
                    None => fence = Some((fc, run)),
                    Some((open, open_len))
                        if open == fc && run >= open_len && trimmed[run..].trim().is_empty() =>
                    {
                        fence = None;
                    }
                    _ => {}
                }
                out.push_str(line);
                if has_newline {
                    out.push('\n');
                }
                continue;
            }
        }
        if fence.is_some() {
            out.push_str(line);
            if has_newline {
                out.push('\n');
            }
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let n = chars.len();
        let mut i = 0usize;
        while i < n {
            let c = chars[i];
            if c == '`' {
                let run = chars[i..].iter().take_while(|ch| **ch == '`').count();
                for _ in 0..run {
                    out.push('`');
                }
                i += run;
                while i < n {
                    if chars[i] == '`' {
                        let close = chars[i..].iter().take_while(|ch| **ch == '`').count();
                        for _ in 0..close {
                            out.push('`');
                        }
                        i += close;
                        if close == run {
                            break;
                        }
                    } else {
                        out.push(chars[i]);
                        i += 1;
                    }
                }
                continue;
            }
            let embed = c == '!' && i + 2 < n && chars[i + 1] == '[' && chars[i + 2] == '[';
            let wiki = !embed && c == '[' && i + 1 < n && chars[i + 1] == '[';
            if embed || wiki {
                let start = if embed { i + 3 } else { i + 2 };
                let mut close = None;
                let mut j = start;
                while j + 1 < n {
                    if chars[j] == ']' && chars[j + 1] == ']' {
                        close = Some(j);
                        break;
                    }
                    if chars[j] == '\n' {
                        break;
                    }
                    j += 1;
                }
                if let Some(end) = close {
                    let inner: String = chars[start..end].iter().collect();
                    let mut parts = inner.splitn(2, '|');
                    let target = parts.next().unwrap_or("");
                    let alias = parts.next();
                    if let Some(markup) = wikilink_markup(target, alias, embed) {
                        out.push_str(&markup);
                        i = end + 2;
                        continue;
                    }
                }
            }
            out.push(c);
            i += 1;
        }
        if has_newline {
            out.push('\n');
        }
    }
    out
}

// ---------------------------------------------------------------------------
// AST
// ---------------------------------------------------------------------------

/// Inline Markdown element.
#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(String),
    Code(String),
    Emphasis(Vec<Inline>),
    Strong(Vec<Inline>),
    Strike(Vec<Inline>),
    Link { dest: String, children: Vec<Inline> },
    Image { dest: String, alt: String },
    SoftBreak,
    HardBreak,
}

/// One item of a list block.
#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    /// `Some(done)` for GFM task-list items, `None` for regular items.
    pub marker: Option<bool>,
    pub blocks: Vec<Block>,
}

/// Block-level Markdown element.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Inline>),
    Paragraph(Vec<Inline>),
    List {
        ordered: bool,
        start: u64,
        items: Vec<ListItem>,
    },
    Code {
        code: String,
    },
    Quote(Vec<Block>),
    Rule,
    Table {
        headers: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Html(String),
}

/// Classification of a link destination for the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// `[[Wikilink]]` → open or create that document.
    Wiki(String),
    /// `quazar://attachment/...` → an attachment of the open document.
    Attachment(String),
    /// External or unknown link: rendered, but inert.
    External,
}

/// Classify an inline link destination.
pub fn classify_link(dest: &str) -> LinkTarget {
    if let Some(rest) = dest.strip_prefix("quazar://doc/") {
        let title = percent_decode(rest);
        if !title.trim().is_empty() {
            return LinkTarget::Wiki(title.trim().to_string());
        }
        return LinkTarget::External;
    }
    if let Some(rest) = dest.strip_prefix("quazar://attachment/") {
        let name = percent_decode(rest);
        if !name.trim().is_empty() {
            return LinkTarget::Attachment(name.trim().to_string());
        }
    }
    LinkTarget::External
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Paragraph,
    Heading,
    Item,
    BlockQuote,
    TableCell,
    Emphasis,
    Strong,
    Strikethrough,
    Link,
}

fn end_matches(end: &TagEnd, stop: End) -> bool {
    matches!(
        (end, stop),
        (TagEnd::Paragraph, End::Paragraph)
            | (TagEnd::Heading(_), End::Heading)
            | (TagEnd::Item, End::Item)
            | (TagEnd::BlockQuote(_), End::BlockQuote)
            | (TagEnd::TableCell, End::TableCell)
            | (TagEnd::Emphasis, End::Emphasis)
            | (TagEnd::Strong, End::Strong)
            | (TagEnd::Strikethrough, End::Strikethrough)
            | (TagEnd::Link, End::Link)
    )
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn push_text(out: &mut Vec<Inline>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text(prev)) = out.last_mut() {
        prev.push_str(text);
    } else {
        out.push(Inline::Text(text.to_string()));
    }
}

/// Parse Markdown (including wikilink preprocessing) into a small block AST.
pub fn parse_document(markdown: &str) -> Vec<Block> {
    let pre = preprocess_wikilinks(markdown);
    // Same parser options as `format::toggle_checklist_item` so task-marker
    // indices in the preview match the body toggling helper exactly.
    let opts = markdown_options();
    let events: Vec<Event> = Parser::new_ext(&pre, opts).collect();
    let mut i = 0;
    parse_blocks(&events, &mut i, None)
}

fn parse_blocks(events: &[Event], i: &mut usize, stop: Option<End>) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut loose: Vec<Inline> = Vec::new();
    fn flush_loose(blocks: &mut Vec<Block>, loose: &mut Vec<Inline>) {
        if !loose.is_empty() {
            blocks.push(Block::Paragraph(std::mem::take(loose)));
        }
    }
    while *i < events.len() {
        if let Event::End(e) = &events[*i] {
            if stop.is_some_and(|s| end_matches(e, s)) {
                *i += 1;
                break;
            }
            *i += 1;
            continue;
        }
        match &events[*i] {
            Event::Start(tag) => {
                // Tight list items have no Paragraph wrapper, so inline tags
                // (links, emphasis, images, ...) appear directly at block
                // level. Parse them into the pending loose paragraph instead
                // of splitting the item text and dropping the inline node.
                match tag {
                    Tag::Emphasis
                    | Tag::Strong
                    | Tag::Strikethrough
                    | Tag::Link { .. }
                    | Tag::Image { .. } => {
                        match tag {
                            Tag::Emphasis => {
                                *i += 1;
                                let c = parse_inlines(events, i, End::Emphasis);
                                loose.push(Inline::Emphasis(c));
                            }
                            Tag::Strong => {
                                *i += 1;
                                let c = parse_inlines(events, i, End::Strong);
                                loose.push(Inline::Strong(c));
                            }
                            Tag::Strikethrough => {
                                *i += 1;
                                let c = parse_inlines(events, i, End::Strikethrough);
                                loose.push(Inline::Strike(c));
                            }
                            Tag::Link { dest_url, .. } => {
                                let dest = dest_url.to_string();
                                *i += 1;
                                let children = parse_inlines(events, i, End::Link);
                                loose.push(Inline::Link { dest, children });
                            }
                            Tag::Image { dest_url, .. } => {
                                let dest = dest_url.to_string();
                                *i += 1;
                                let mut alt = String::new();
                                while *i < events.len() {
                                    match &events[*i] {
                                        Event::End(TagEnd::Image) => {
                                            *i += 1;
                                            break;
                                        }
                                        Event::Text(t) | Event::Code(t) => {
                                            alt.push_str(t);
                                            *i += 1;
                                        }
                                        _ => *i += 1,
                                    }
                                }
                                loose.push(Inline::Image { dest, alt });
                            }
                            _ => unreachable!(),
                        }
                        continue;
                    }
                    _ => {}
                }
                flush_loose(&mut blocks, &mut loose);
                match tag {
                    Tag::Paragraph => {
                        *i += 1;
                        let inl = parse_inlines(events, i, End::Paragraph);
                        blocks.push(Block::Paragraph(inl));
                    }
                    Tag::Heading { level, .. } => {
                        let lvl = heading_level(*level);
                        *i += 1;
                        let inl = parse_inlines(events, i, End::Heading);
                        blocks.push(Block::Heading(lvl, inl));
                    }
                    Tag::CodeBlock(kind) => {
                        let _lang = match kind {
                            CodeBlockKind::Fenced(lang) => lang.to_string(),
                            CodeBlockKind::Indented => String::new(),
                        };
                        *i += 1;
                        let mut code = String::new();
                        while *i < events.len() {
                            match &events[*i] {
                                Event::Text(t) => {
                                    code.push_str(t);
                                    *i += 1;
                                }
                                Event::End(TagEnd::CodeBlock) => {
                                    *i += 1;
                                    break;
                                }
                                _ => *i += 1,
                            }
                        }
                        blocks.push(Block::Code { code });
                    }
                    Tag::BlockQuote(_) => {
                        *i += 1;
                        let inner = parse_blocks(events, i, Some(End::BlockQuote));
                        blocks.push(Block::Quote(inner));
                    }
                    Tag::List(start) => {
                        let ordered = start.is_some();
                        let first = start.unwrap_or(1);
                        *i += 1;
                        let mut items = Vec::new();
                        while *i < events.len() {
                            if matches!(&events[*i], Event::End(TagEnd::List(_))) {
                                *i += 1;
                                break;
                            }
                            if matches!(&events[*i], Event::Start(Tag::Item)) {
                                *i += 1;
                                let mut marker = None;
                                if let Some(Event::TaskListMarker(done)) = events.get(*i) {
                                    marker = Some(*done);
                                    *i += 1;
                                }
                                let item_blocks = parse_blocks(events, i, Some(End::Item));
                                items.push(ListItem {
                                    marker,
                                    blocks: item_blocks,
                                });
                            } else {
                                *i += 1;
                            }
                        }
                        blocks.push(Block::List {
                            ordered,
                            start: first,
                            items,
                        });
                    }
                    Tag::Table(_) => {
                        *i += 1;
                        let mut headers: Vec<Vec<Inline>> = Vec::new();
                        let mut rows: Vec<Vec<Vec<Inline>>> = Vec::new();
                        while *i < events.len() {
                            match &events[*i] {
                                Event::End(TagEnd::Table) => {
                                    *i += 1;
                                    break;
                                }
                                Event::Start(Tag::TableHead) => {
                                    *i += 1;
                                    let mut cells = Vec::new();
                                    while *i < events.len() {
                                        match &events[*i] {
                                            Event::End(TagEnd::TableHead) => {
                                                *i += 1;
                                                break;
                                            }
                                            Event::Start(Tag::TableCell) => {
                                                *i += 1;
                                                cells.push(parse_inlines(
                                                    events,
                                                    i,
                                                    End::TableCell,
                                                ));
                                            }
                                            _ => *i += 1,
                                        }
                                    }
                                    headers = cells;
                                }
                                Event::Start(Tag::TableRow) => {
                                    *i += 1;
                                    let mut cells = Vec::new();
                                    while *i < events.len() {
                                        match &events[*i] {
                                            Event::End(TagEnd::TableRow) => {
                                                *i += 1;
                                                break;
                                            }
                                            Event::Start(Tag::TableCell) => {
                                                *i += 1;
                                                cells.push(parse_inlines(
                                                    events,
                                                    i,
                                                    End::TableCell,
                                                ));
                                            }
                                            _ => *i += 1,
                                        }
                                    }
                                    rows.push(cells);
                                }
                                _ => *i += 1,
                            }
                        }
                        blocks.push(Block::Table { headers, rows });
                    }
                    Tag::HtmlBlock => {
                        *i += 1;
                        let mut text = String::new();
                        while *i < events.len() {
                            match &events[*i] {
                                Event::Html(t) | Event::Text(t) => {
                                    text.push_str(t);
                                    *i += 1;
                                }
                                Event::End(TagEnd::HtmlBlock) => {
                                    *i += 1;
                                    break;
                                }
                                _ => *i += 1,
                            }
                        }
                        blocks.push(Block::Html(text.trim_end().to_string()));
                    }
                    Tag::Item => {
                        *i += 1;
                        let inner = parse_blocks(events, i, Some(End::Item));
                        blocks.extend(inner);
                    }
                    _ => {
                        *i += 1;
                    }
                }
            }
            Event::Rule => {
                flush_loose(&mut blocks, &mut loose);
                blocks.push(Block::Rule);
                *i += 1;
            }
            Event::Text(t) => {
                push_text(&mut loose, t);
                *i += 1;
            }
            Event::Code(t) => {
                loose.push(Inline::Code(t.to_string()));
                *i += 1;
            }
            Event::SoftBreak => {
                loose.push(Inline::SoftBreak);
                *i += 1;
            }
            Event::HardBreak => {
                loose.push(Inline::HardBreak);
                *i += 1;
            }
            Event::Html(t) | Event::InlineHtml(t) => {
                // Raw HTML is shown as plain text, never executed.
                push_text(&mut loose, t);
                *i += 1;
            }
            Event::InlineMath(t) | Event::DisplayMath(t) => {
                loose.push(Inline::Code(t.to_string()));
                *i += 1;
            }
            Event::FootnoteReference(t) => {
                push_text(&mut loose, &format!("[{t}]"));
                *i += 1;
            }
            _ => *i += 1,
        }
    }
    flush_loose(&mut blocks, &mut loose);
    blocks
}

fn parse_inlines(events: &[Event], i: &mut usize, stop: End) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    while *i < events.len() {
        match &events[*i] {
            Event::End(e) if end_matches(e, stop) => {
                *i += 1;
                break;
            }
            Event::End(_) => {
                *i += 1;
            }
            Event::Start(tag) => match tag {
                Tag::Emphasis => {
                    *i += 1;
                    let c = parse_inlines(events, i, End::Emphasis);
                    out.push(Inline::Emphasis(c));
                }
                Tag::Strong => {
                    *i += 1;
                    let c = parse_inlines(events, i, End::Strong);
                    out.push(Inline::Strong(c));
                }
                Tag::Strikethrough => {
                    *i += 1;
                    let c = parse_inlines(events, i, End::Strikethrough);
                    out.push(Inline::Strike(c));
                }
                Tag::Link { dest_url, .. } => {
                    *i += 1;
                    let children = parse_inlines(events, i, End::Link);
                    out.push(Inline::Link {
                        dest: dest_url.to_string(),
                        children,
                    });
                }
                Tag::Image { dest_url, .. } => {
                    *i += 1;
                    let mut alt = String::new();
                    while *i < events.len() {
                        match &events[*i] {
                            Event::End(TagEnd::Image) => {
                                *i += 1;
                                break;
                            }
                            Event::Text(t) | Event::Code(t) => {
                                alt.push_str(t);
                                *i += 1;
                            }
                            _ => *i += 1,
                        }
                    }
                    out.push(Inline::Image {
                        dest: dest_url.to_string(),
                        alt,
                    });
                }
                _ => {
                    *i += 1;
                }
            },
            Event::Text(t) => {
                push_text(&mut out, t);
                *i += 1;
            }
            Event::Code(t) => {
                out.push(Inline::Code(t.to_string()));
                *i += 1;
            }
            Event::SoftBreak => {
                out.push(Inline::SoftBreak);
                *i += 1;
            }
            Event::HardBreak => {
                out.push(Inline::HardBreak);
                *i += 1;
            }
            Event::Html(t) | Event::InlineHtml(t) => {
                push_text(&mut out, t);
                *i += 1;
            }
            Event::TaskListMarker(_) => {
                *i += 1;
            }
            Event::Rule => {
                *i += 1;
            }
            _ => *i += 1,
        }
    }
    out
}

/// Flatten inline nodes into plain text (used for labels and tooltips).
pub fn inline_plain_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inl in inlines {
        match inl {
            Inline::Text(t) | Inline::Code(t) => out.push_str(t),
            Inline::Emphasis(c) | Inline::Strong(c) | Inline::Strike(c) => {
                out.push_str(&inline_plain_text(c))
            }
            Inline::Link { children, .. } => out.push_str(&inline_plain_text(children)),
            Inline::Image { alt, .. } => out.push_str(alt),
            Inline::SoftBreak | Inline::HardBreak => out.push(' '),
        }
    }
    out
}

/// Count GFM task-list items in a parsed document (document order).
pub fn count_task_items(blocks: &[Block]) -> usize {
    fn count_in(blocks: &[Block]) -> usize {
        let mut n = 0;
        for b in blocks {
            match b {
                Block::List { items, .. } => {
                    for it in items {
                        if it.marker.is_some() {
                            n += 1;
                        }
                        n += count_in(&it.blocks);
                    }
                }
                Block::Quote(inner) => n += count_in(inner),
                _ => {}
            }
        }
        n
    }
    count_in(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::checklist_item_count;

    #[test]
    fn percent_encoding_roundtrips_unicode_titles() {
        for s in ["Rust", "Мой мир", "a/b?c#d", "with space", "100%"] {
            let enc = percent_encode(s);
            assert!(enc.is_ascii());
            assert_eq!(percent_decode(&enc), s);
        }
        // Malformed escapes never panic.
        assert_eq!(percent_decode("%zz%2"), "%zz%2");
        assert_eq!(percent_decode("é%"), "é%");
    }

    #[test]
    fn wikilinks_are_rewritten_but_code_is_untouched() {
        let md = "See [[Rust]] and [[My Note|alias]] plus ![[pic.png|A pic]].\n```\n[[NotALink]]\n```\nInline `[[Nope]]` too.";
        let pre = preprocess_wikilinks(md);
        assert!(pre.contains("[Rust](quazar://doc/Rust)"));
        assert!(pre.contains("[alias](quazar://doc/My%20Note)"));
        assert!(pre.contains("![A pic](quazar://attachment/pic.png)"));
        assert!(pre.contains("```\n[[NotALink]]\n```"));
        assert!(pre.contains("`[[Nope]]`"));
        // Empty targets are left verbatim.
        assert_eq!(preprocess_wikilinks("[[]] and [[ ]]"), "[[]] and [[ ]]");
    }

    #[test]
    fn link_classification() {
        assert_eq!(
            classify_link("quazar://doc/My%20Note"),
            LinkTarget::Wiki("My Note".into())
        );
        assert_eq!(
            classify_link("quazar://attachment/pic.png"),
            LinkTarget::Attachment("pic.png".into())
        );
        assert_eq!(classify_link("https://example.com"), LinkTarget::External);
        assert_eq!(classify_link("quazar://doc/"), LinkTarget::External);
        assert_eq!(classify_link("relative/path.png"), LinkTarget::External);
    }

    #[test]
    fn markdown_blocks_parse_headings_lists_code_tables_quotes() {
        let md = "# Title\n\nHello **bold** and `code`.\n\n- [ ] one\n- [x] two\n- plain\n    - nested\n\n1. first\n2. second\n\n> quoted *text*\n\n```rust\nfn main() {}\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n---\n\n<div>raw</div>\n";
        let blocks = parse_document(md);
        assert!(matches!(&blocks[0], Block::Heading(1, _)));
        assert_eq!(
            inline_plain_text(match &blocks[0] {
                Block::Heading(_, i) => i,
                _ => unreachable!(),
            }),
            "Title"
        );
        assert!(matches!(&blocks[1], Block::Paragraph(_)));

        let list = blocks
            .iter()
            .find_map(|b| match b {
                Block::List { ordered, items, .. } if !ordered => Some(items),
                _ => None,
            })
            .expect("bullet list");
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].marker, Some(false));
        assert_eq!(list[1].marker, Some(true));
        assert_eq!(list[2].marker, None);
        assert!(
            list[2]
                .blocks
                .iter()
                .any(|b| matches!(b, Block::List { .. })),
            "nested list inside item"
        );

        let ordered = blocks.iter().find_map(|b| match b {
            Block::List {
                ordered: true,
                start,
                items,
            } => Some((*start, items.len())),
            _ => None,
        });
        assert_eq!(ordered, Some((1, 2)));

        assert!(blocks.iter().any(|b| matches!(b, Block::Quote(inner) if matches!(inner.first(), Some(Block::Paragraph(_))))));
        assert!(blocks
            .iter()
            .any(|b| matches!(b, Block::Code { code } if code.trim() == "fn main() {}")));
        assert!(blocks.iter().any(
            |b| matches!(b, Block::Table { headers, rows } if headers.len() == 2 && rows.len() == 1)
        ));
        assert!(blocks.iter().any(|b| matches!(b, Block::Rule)));
        assert!(blocks
            .iter()
            .any(|b| matches!(b, Block::Html(h) if h.contains("raw"))));

        // Task indices agree with the checklist toggling helper.
        assert_eq!(count_task_items(&blocks), 2);
        assert_eq!(count_task_items(&blocks), checklist_item_count(md));
    }

    #[test]
    fn tight_list_items_keep_inline_links_and_emphasis() {
        let blocks = parse_document("- Used by [[QUAZAR]] and **VLSWM**\n- Method: `x`");
        let Block::List { items, .. } = &blocks[0] else {
            panic!("expected list, got {blocks:?}");
        };
        assert_eq!(items.len(), 2);
        // One paragraph per tight item, with the link/strong preserved
        // inline instead of split into extra paragraphs.
        let Block::Paragraph(inl) = &items[0].blocks[0] else {
            panic!("expected paragraph, got {:?}", items[0].blocks);
        };
        assert_eq!(
            items[0].blocks.len(),
            1,
            "item must not split into paragraphs"
        );
        assert!(
            inl.iter()
                .any(|i| matches!(i, Inline::Link { dest, .. } if dest.contains("QUAZAR"))),
            "wikilink kept: {inl:?}"
        );
        assert!(
            inl.iter().any(
                |i| matches!(i, Inline::Strong(children) if inline_plain_text(children) == "VLSWM")
            ),
            "strong kept: {inl:?}"
        );
        let Block::Paragraph(inl2) = &items[1].blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(inl2
            .iter()
            .any(|i| matches!(i, Inline::Code(c) if c == "x")));
    }

    #[test]
    fn markdown_special_constructs_do_not_panic() {
        for md in [
            "",
            "[[",
            "![[",
            "# ",
            "```\nunterminated",
            "| broken |\n|---|",
            "<b>html</b> **unclosed",
            "![](x.png)",
            "\u{feff}unicode — em dash",
            "\0nul",
        ] {
            let blocks = parse_document(md);
            let _ = inline_plain_text(&match blocks.first() {
                Some(Block::Paragraph(i)) => i.clone(),
                _ => Vec::new(),
            });
            let _ = count_task_items(&blocks);
            let _ = preprocess_wikilinks(md);
        }
    }
}
