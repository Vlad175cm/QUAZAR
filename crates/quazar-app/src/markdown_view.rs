//! Markdown preview rendered directly into egui widgets via `pulldown-cmark`.
//!
//! No HTML is produced or executed: raw HTML events are shown as plain text.
//! `[[Wikilinks]]` and `![[embeds]]` are rewritten to internal `quazar://`
//! links before parsing. Images resolve only to attachments of the open
//! document (decoded locally with `image`); remote / missing images render as a
//! subtle `[image: alt]` placeholder and are never fetched.

use std::collections::HashMap;

use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Parser, Tag, TagEnd};
use quazar_core::{AttachmentRef, Universe};
use uuid::Uuid;

use crate::theme::{self, GOLD, MUTED, TEXT};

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
        // Inline scan with backtick code-span awareness.
        let chars: Vec<char> = line.chars().collect();
        let n = chars.len();
        let mut i = 0usize;
        while i < n {
            let c = chars[i];
            if c == '`' {
                let run = chars[i..].iter().take_while(|ch| **ch == '`').count();
                out.extend(std::iter::repeat_n('`', run));
                i += run;
                // Copy verbatim until a matching closing run of the same length.
                while i < n {
                    if chars[i] == '`' {
                        let close = chars[i..].iter().take_while(|ch| **ch == '`').count();
                        if close == run {
                            out.extend(std::iter::repeat_n('`', close));
                            i += close;
                            break;
                        }
                        out.extend(std::iter::repeat_n('`', close));
                        i += close;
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
                // Find closing "]]".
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

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub marker: Option<bool>,
    pub blocks: Vec<Block>,
}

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
    let opts = crate::format::markdown_options();
    let events: Vec<Event> = Parser::new_ext(&pre, opts).collect();
    let mut i = 0;
    parse_blocks(&events, &mut i, None)
}

fn parse_blocks(events: &[Event], i: &mut usize, stop: Option<End>) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut loose: Vec<Inline> = Vec::new();
    let flush_loose = |blocks: &mut Vec<Block>, loose: &mut Vec<Inline>| {
        if !loose.is_empty() {
            blocks.push(Block::Paragraph(std::mem::take(loose)));
        }
    };
    while *i < events.len() {
        if let Event::End(e) = &events[*i] {
            if stop.is_some_and(|s| end_matches(e, s)) {
                *i += 1;
                break;
            }
            // Stray or nested end we do not handle here.
            *i += 1;
            continue;
        }
        match &events[*i] {
            Event::Start(tag) => {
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
                        let lang = match kind {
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
                        let _ = lang;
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
                        // Unexpected inline/other tag at block level: keep going.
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
            Event::InlineMath(t) | Event::DisplayMath(t) => {
                out.push(Inline::Code(t.to_string()));
                *i += 1;
            }
            Event::FootnoteReference(t) => {
                push_text(&mut out, &format!("[{t}]"));
                *i += 1;
            }
            Event::Rule => break,
            Event::TaskListMarker(_) => {
                *i += 1;
            }
        }
    }
    out
}

fn plain_text_of(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Text(t) | Inline::Code(t) => out.push_str(t),
            Inline::Emphasis(c) | Inline::Strong(c) | Inline::Strike(c) => {
                out.push_str(&plain_text_of(c))
            }
            Inline::Link { children, .. } => out.push_str(&plain_text_of(children)),
            Inline::Image { alt, .. } => out.push_str(alt),
            Inline::SoftBreak | Inline::HardBreak => out.push(' '),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// Decoded attachment image cached as an egui texture.
pub struct CachedImage {
    pub texture: egui::TextureHandle,
    pub size: [usize; 2],
}

/// Shared state needed while rendering Markdown preview.
pub struct PreviewShared<'a> {
    pub ctx: &'a egui::Context,
    pub universe: &'a Universe,
    pub doc_id: Uuid,
    pub textures: &'a mut HashMap<String, Option<CachedImage>>,
}

/// User interaction emitted by the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdAction {
    /// Open (or create) a document linked with `[[Title]]`.
    OpenWiki(String),
    /// Toggle the n-th task-list item in the Markdown body.
    ToggleChecklist(usize),
}

struct RenderState {
    actions: Vec<MdAction>,
    checklist_index: usize,
    table_counter: usize,
}

#[derive(Clone, Copy)]
struct InlineStyle {
    size: f32,
    color: Color32,
    strong: bool,
    italic: bool,
    strike: bool,
}

impl InlineStyle {
    fn base(size: f32) -> Self {
        Self {
            size,
            color: TEXT,
            strong: false,
            italic: false,
            strike: false,
        }
    }
}

/// Render Markdown into `ui` and return any link / checklist actions.
pub fn render_markdown(
    ui: &mut egui::Ui,
    markdown: &str,
    shared: &mut PreviewShared<'_>,
) -> Vec<MdAction> {
    let blocks = parse_document(markdown);
    let mut state = RenderState {
        actions: Vec::new(),
        checklist_index: 0,
        table_counter: 0,
    };
    render_blocks(ui, &blocks, 0, shared, &mut state);
    state.actions
}

fn render_blocks(
    ui: &mut egui::Ui,
    blocks: &[Block],
    depth: usize,
    shared: &mut PreviewShared<'_>,
    state: &mut RenderState,
) {
    for block in blocks {
        match block {
            Block::Heading(level, inl) => {
                let size = match level {
                    1 => 24.0,
                    2 => 20.0,
                    3 => 17.0,
                    4 => 15.5,
                    5 => 14.5,
                    _ => 13.5,
                };
                ui.add_space(if *level <= 2 { 8.0 } else { 4.0 });
                let style = InlineStyle {
                    size,
                    color: if *level <= 2 { GOLD } else { TEXT },
                    strong: true,
                    italic: false,
                    strike: false,
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 3.0);
                    render_inlines(ui, inl, style, shared, state);
                });
                ui.add_space(4.0);
            }
            Block::Paragraph(inl) => {
                if inl.len() == 1 {
                    if let Inline::Image { dest, alt } = &inl[0] {
                        render_image(ui, dest, alt, shared);
                        ui.add_space(6.0);
                        continue;
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 3.0);
                    render_inlines(ui, inl, InlineStyle::base(14.0), shared, state);
                });
                ui.add_space(if depth > 0 { 3.0 } else { 7.0 });
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                render_list(ui, *ordered, *start, items, depth, shared, state);
                ui.add_space(4.0);
            }
            Block::Code { code } => {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(4, 6, 12, 225))
                    .stroke(Stroke::new(1.0_f32, theme::hairline()))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(code.trim_end())
                                    .monospace()
                                    .size(12.5)
                                    .color(Color32::from_rgb(0xE6, 0xDD, 0xC8)),
                            )
                            .selectable(true),
                        );
                    });
                ui.add_space(7.0);
            }
            Block::Quote(inner) => {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(246, 193, 119, 12))
                    .stroke(Stroke::new(1.0_f32, theme::gold_alpha(0.28)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        render_blocks(ui, inner, depth + 1, shared, state);
                    });
                ui.add_space(6.0);
            }
            Block::Rule => {
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
            }
            Block::Table { headers, rows } => {
                state.table_counter += 1;
                let counter = state.table_counter;
                let id = ui.make_persistent_id(("md-table", counter));
                let max_w = ui.available_width();
                // Wide tables scroll horizontally instead of overflowing the window.
                egui::ScrollArea::horizontal()
                    .id_salt(("md-table-scroll", counter))
                    .max_width(max_w)
                    .auto_shrink([true, true])
                    .show(ui, |ui| {
                        egui::Grid::new(id)
                            .striped(true)
                            .spacing(egui::vec2(14.0, 6.0))
                            .show(ui, |ui| {
                                // Table cells use a non-wrapping row: a wrapping row
                                // inside Grid would measure against the shrinking column
                                // width and collapse words into vertical fragments.
                                if !headers.is_empty() {
                                    for cell in headers {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 0.0;
                                            let style = InlineStyle {
                                                strong: true,
                                                color: GOLD,
                                                ..InlineStyle::base(13.5)
                                            };
                                            render_inlines(ui, cell, style, shared, state);
                                        });
                                    }
                                    ui.end_row();
                                }
                                for row in rows {
                                    for cell in row {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 0.0;
                                            render_inlines(
                                                ui,
                                                cell,
                                                InlineStyle::base(13.5),
                                                shared,
                                                state,
                                            );
                                        });
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                ui.add_space(7.0);
            }
            Block::Html(text) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(text)
                            .monospace()
                            .size(12.0)
                            .color(MUTED),
                    )
                    .selectable(true),
                );
                ui.add_space(6.0);
            }
        }
    }
}

fn render_list(
    ui: &mut egui::Ui,
    ordered: bool,
    start: u64,
    items: &[ListItem],
    depth: usize,
    shared: &mut PreviewShared<'_>,
    state: &mut RenderState,
) {
    for (idx, item) in items.iter().enumerate() {
        ui.horizontal_top(|ui| {
            if depth > 0 {
                ui.add_space(depth as f32 * 12.0);
            }
            if let Some(done) = item.marker {
                let checklist_idx = state.checklist_index;
                state.checklist_index += 1;
                let mut checked = done;
                let resp = ui.checkbox(&mut checked, "");
                if resp.changed() {
                    state.actions.push(MdAction::ToggleChecklist(checklist_idx));
                }
            } else {
                ui.add_space(2.0);
                let marker = if ordered {
                    format!("{}.", start + idx as u64)
                } else {
                    "•".to_string()
                };
                ui.label(egui::RichText::new(marker).color(GOLD).size(13.5));
            }
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                render_blocks(ui, &item.blocks, depth + 1, shared, state);
            });
        });
        ui.add_space(2.0);
    }
}

fn render_inlines(
    ui: &mut egui::Ui,
    inlines: &[Inline],
    style: InlineStyle,
    shared: &mut PreviewShared<'_>,
    state: &mut RenderState,
) {
    for inline in inlines {
        match inline {
            Inline::Text(text) => {
                for chunk in split_keep_spaces(text) {
                    let mut rt = egui::RichText::new(chunk)
                        .size(style.size)
                        .color(style.color);
                    if style.strong {
                        rt = rt.strong();
                    }
                    if style.italic {
                        rt = rt.italics();
                    }
                    if style.strike {
                        rt = rt.strikethrough();
                    }
                    ui.label(rt);
                }
            }
            Inline::Code(code) => {
                ui.add_space(1.5);
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 14))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(4, 1))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(code.trim())
                                .monospace()
                                .size((style.size - 1.0).max(10.0))
                                .color(GOLD),
                        );
                    });
                ui.add_space(1.5);
            }
            Inline::Emphasis(children) => render_inlines(
                ui,
                children,
                InlineStyle {
                    italic: true,
                    ..style
                },
                shared,
                state,
            ),
            Inline::Strong(children) => render_inlines(
                ui,
                children,
                InlineStyle {
                    strong: true,
                    ..style
                },
                shared,
                state,
            ),
            Inline::Strike(children) => render_inlines(
                ui,
                children,
                InlineStyle {
                    strike: true,
                    ..style
                },
                shared,
                state,
            ),
            Inline::Link { dest, children } => {
                let text = plain_text_of(children);
                if let Some(rest) = dest.strip_prefix("quazar://doc/") {
                    let title = percent_decode(rest);
                    let resp = ui.add(
                        egui::Label::new(
                            egui::RichText::new(&text)
                                .size(style.size)
                                .color(GOLD)
                                .underline(),
                        )
                        .sense(egui::Sense::click())
                        // Clickable labels must not use egui's wrapping-label path:
                        // it mis-measures inline widgets inside `horizontal_wrapped`.
                        .wrap_mode(egui::TextWrapMode::Extend),
                    );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let resp = resp.on_hover_text(format!("Open: {title}"));
                    if resp.clicked() {
                        state.actions.push(MdAction::OpenWiki(title));
                    }
                } else if dest.starts_with("quazar://attachment/") {
                    ui.label(
                        egui::RichText::new(&text)
                            .size(style.size)
                            .color(theme::GOLD)
                            .underline(),
                    )
                    .on_hover_text("Attachment of this document");
                } else if dest.starts_with("http://")
                    || dest.starts_with("https://")
                    || dest.starts_with("mailto:")
                {
                    ui.label(
                        egui::RichText::new(&text)
                            .size(style.size)
                            .color(MUTED)
                            .underline(),
                    )
                    .on_hover_text("External links are not opened (offline)");
                } else {
                    ui.label(
                        egui::RichText::new(&text)
                            .size(style.size)
                            .color(style.color),
                    );
                }
            }
            Inline::Image { dest, alt } => {
                render_image(ui, dest, alt, shared);
            }
            Inline::SoftBreak | Inline::HardBreak => {
                ui.label(egui::RichText::new(" ").size(style.size));
            }
        }
    }
}

/// Split text into word chunks that keep their trailing spaces, so egui can
/// wrap long paragraphs between words.
fn split_keep_spaces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, ch) in text.char_indices() {
        if ch == ' ' || ch == '\t' || ch == '\n' {
            let end = idx + ch.len_utf8();
            out.push(&text[start..end]);
            start = end;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn resolve_attachment<'a>(
    universe: &'a Universe,
    doc_id: Uuid,
    dest: &str,
) -> Option<&'a AttachmentRef> {
    let doc = universe.get(doc_id)?;
    let raw = if let Some(rest) = dest.strip_prefix("quazar://attachment/") {
        percent_decode(rest)
    } else {
        let d = dest.trim();
        if d.starts_with("http://")
            || d.starts_with("https://")
            || d.starts_with("data:")
            || d.starts_with("//")
            || d.starts_with('/')
            || d.starts_with("quazar://")
        {
            return None;
        }
        percent_decode(d)
    };
    let name = raw.trim_start_matches("./").rsplit('/').next()?.trim();
    if name.is_empty() || name.contains("..") {
        return None;
    }
    doc.attachments
        .iter()
        .find(|a| a.filename == name || a.stored_name == name)
}

fn ensure_texture(shared: &mut PreviewShared<'_>, att: &AttachmentRef) -> String {
    let key = format!("{}:{}", shared.doc_id, att.stored_name);
    if !shared.textures.contains_key(&key) {
        let loaded = (|| -> Option<CachedImage> {
            let path = shared.universe.attachment_path(shared.doc_id, att)?;
            let bytes = std::fs::read(path).ok()?;
            let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
            let (w, h) = img.dimensions();
            if w == 0 || h == 0 {
                return None;
            }
            let color =
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
            let texture = shared.ctx.load_texture(
                format!("quazar-att-{}-{}", shared.doc_id, att.stored_name),
                color,
                egui::TextureOptions::LINEAR,
            );
            Some(CachedImage {
                texture,
                size: [w as usize, h as usize],
            })
        })();
        shared.textures.insert(key.clone(), loaded);
        // Keep the texture cache bounded: drop entries for other documents.
        if shared.textures.len() > 96 {
            let prefix = format!("{}:", shared.doc_id);
            shared.textures.retain(|k, _| k.starts_with(&prefix));
        }
    }
    key
}

fn render_image(ui: &mut egui::Ui, dest: &str, alt: &str, shared: &mut PreviewShared<'_>) {
    let att = resolve_attachment(shared.universe, shared.doc_id, dest);
    let key = att.map(|a| ensure_texture(shared, a));
    let cached = key
        .as_ref()
        .and_then(|k| shared.textures.get(k))
        .and_then(|o| o.as_ref());
    if let Some(cached) = cached {
        let (w, h) = (cached.size[0] as f32, cached.size[1] as f32);
        if w > 0.0 && h > 0.0 {
            let max_w = ui.available_width().clamp(80.0, 420.0);
            let max_h = 260.0_f32;
            let scale = (max_w / w).min(max_h / h).min(1.0);
            let size = egui::vec2((w * scale).max(8.0), (h * scale).max(8.0));
            let resp = ui.add(
                egui::Image::new(egui::load::SizedTexture::new(cached.texture.id(), size))
                    .corner_radius(CornerRadius::same(6)),
            );
            if !alt.trim().is_empty() {
                resp.on_hover_text(alt);
            }
            if !alt.trim().is_empty() {
                ui.label(
                    egui::RichText::new(alt.trim())
                        .size(11.0)
                        .color(MUTED)
                        .italics(),
                );
            }
            return;
        }
    }
    let label = if alt.trim().is_empty() {
        "[image]".to_string()
    } else {
        format!("[image: {}]", alt.trim())
    };
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 8))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 26),
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).size(12.0).italics().color(MUTED));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wikilinks_are_rewritten_and_code_is_untouched() {
        let md = "See [[Rust]] and [[Black Holes|gravity]] and ![[pic.png|alt]].\n\n`[[NotALink]]`\n\n```\n[[AlsoNot]]\n```\n";
        let out = preprocess_wikilinks(md);
        assert!(out.contains("[Rust](quazar://doc/Rust)"));
        assert!(out.contains("[gravity](quazar://doc/Black%20Holes)"));
        assert!(out.contains("![alt](quazar://attachment/pic.png)"));
        assert!(out.contains("`[[NotALink]]`"));
        assert!(out.contains("[[AlsoNot]]"));
        let blocks = parse_document(md);
        let text = format!("{blocks:?}");
        assert!(text.contains("quazar://doc/Rust"));
        assert!(text.contains("gravity"));
        assert!(text.contains("Image"));
        assert!(!text.contains("quazar://doc/NotALink"));
        assert_eq!(
            percent_decode(&percent_encode("Black Holes / 100%")),
            "Black Holes / 100%"
        );
    }

    #[test]
    fn parser_handles_lists_tasks_tables_quotes_and_html() {
        let md = concat!(
            "# Title\n\n",
            "Hello **bold** and *italic* and ~~gone~~ and `code`.\n\n",
            "- [x] done\n- [ ] todo\n  - nested\n- plain\n\n",
            "1. one\n2. two\n\n",
            "> quoted text\n\n",
            "| A | B |\n|---|---|\n| 1 | 2 |\n\n",
            "```rust\nfn main() {}\n```\n\n",
            "<script>alert(1)</script>\n\n",
            "---\n"
        );
        let blocks = parse_document(md);
        assert!(matches!(blocks[0], Block::Heading(1, _)));
        let list = blocks
            .iter()
            .find_map(|b| match b {
                Block::List { items, .. } => Some(items),
                _ => None,
            })
            .unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].marker, Some(true));
        assert_eq!(list[1].marker, Some(false));
        assert_eq!(list[2].marker, None);
        // The indented nested list lives inside the second (todo) item.
        assert!(list[1]
            .blocks
            .iter()
            .any(|b| matches!(b, Block::List { .. })));
        assert!(blocks.iter().any(
            |b| matches!(b, Block::Table { headers, rows } if headers.len() == 2 && rows.len() == 1)
        ));
        assert!(blocks.iter().any(|b| matches!(b, Block::Quote(_))));
        assert!(blocks
            .iter()
            .any(|b| matches!(b, Block::Code { code } if code.contains("fn main"))));
        assert!(blocks.iter().any(|b| matches!(b, Block::Rule)));
        // Raw HTML becomes plain text.
        let html = blocks
            .iter()
            .find_map(|b| match b {
                Block::Html(t) => Some(t.clone()),
                Block::Paragraph(inl) => {
                    let t = plain_text_of(inl);
                    t.contains("<script>").then_some(t)
                }
                _ => None,
            })
            .unwrap();
        assert!(html.contains("alert(1)"));
    }

    #[test]
    fn split_keep_spaces_covers_all_text() {
        let s = "hello brave new world";
        let parts = split_keep_spaces(s);
        assert_eq!(parts.concat(), s);
        assert_eq!(parts.len(), 4);
        assert!(parts.iter().all(|p| p.ends_with(' ') || p == &"world"));
    }

    #[test]
    fn decodes_jpeg_gif_and_webp_via_image_crate() {
        // Minimal fixtures generated with the encoders enabled by the
        // "jpeg", "gif" and "webp" features; the preview decodes attachments
        // through the same `image::load_from_memory` path.
        let img = image::RgbaImage::from_fn(6, 4, |x, y| {
            image::Rgba([(x * 40) as u8, (y * 60) as u8, 180, 255])
        });

        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode_image(&img)
            .expect("encode jpeg");

        let mut gif = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut gif);
            enc.encode(&img, 6, 4, image::ExtendedColorType::Rgba8)
                .expect("encode gif");
        }

        let mut webp = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(std::io::Cursor::new(&mut webp))
            .encode(&img, 6, 4, image::ExtendedColorType::Rgba8)
            .expect("encode webp");

        for (name, bytes) in [("jpeg", &jpeg), ("gif", &gif), ("webp", &webp)] {
            assert!(!bytes.is_empty(), "{name} fixture is empty");
            let decoded = image::load_from_memory(bytes)
                .unwrap_or_else(|e| panic!("decode {name}: {e}"))
                .to_rgba8();
            assert_eq!(decoded.dimensions(), (6, 4), "{name} dimensions");
        }
    }
}
