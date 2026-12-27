//! Markdown preview rendering: lays out parsed blocks into pixel lines, code
//! lines, tables and image thumbnails inside a scrollable inset panel, and
//! reports clicks on task checkboxes and wikilinks.

use std::path::PathBuf;

use macroquad::prelude::*;

use crate::gfx::{
    with_alpha, FontKind, Ui, C_BLUE, C_CYAN, C_DIM, C_GOLD, C_GOLD_BRIGHT, C_INSET, C_LAVENDER,
    C_MUTED, C_PEACH, C_PINK, C_PURPLE_DIM, C_TEXT, C_VIOLET,
};
use crate::markdown_view::{classify_link, parse_document, Block, Inline, LinkTarget};

/// A clickable element in the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewClick {
    ToggleTask(usize),
    OpenWiki(String),
    OpenAttachment(String),
}

#[derive(Clone, Debug)]
struct RunStyle {
    font: FontKind,
    size: u16,
    color: Color,
    underline: bool,
    strike: bool,
    link: Option<LinkTarget>,
}

impl RunStyle {
    fn body() -> Self {
        RunStyle {
            font: FontKind::Body,
            size: 13,
            color: C_TEXT,
            underline: false,
            strike: false,
            link: None,
        }
    }
}

#[derive(Clone, Debug)]
struct Run {
    x: f32,
    w: f32,
    text: String,
    style: RunStyle,
}

#[derive(Clone, Debug, PartialEq)]
enum Marker {
    None,
    Bullet,
    Number(String),
    Checkbox { checked: bool, index: usize },
}

#[derive(Clone, Debug)]
enum MdItem {
    Line {
        y: f32,
        h: f32,
        marker_x: f32,
        marker: Marker,
        text_x: f32,
        runs: Vec<Run>,
        quote: Option<f32>,
    },
    Rule {
        y: f32,
    },
    CodeLine {
        y: f32,
        h: f32,
        text: String,
        quote: Option<f32>,
    },
    Image {
        y: f32,
        h: f32,
        alt: String,
        resolved: Option<PathBuf>,
        quote: Option<f32>,
    },
    TableRow {
        y: f32,
        h: f32,
        cells: Vec<String>,
        col_w: f32,
        header: bool,
    },
}

struct Layout<'a, 'b> {
    ui: &'a Ui<'b>,
    width: f32,
    items: Vec<MdItem>,
    y: f32,
    tasks: usize,
    resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
}

const BODY_LH: f32 = 16.0;

impl<'a, 'b> Layout<'a, 'b> {
    fn gap(&mut self, g: f32) {
        self.y += g;
    }

    fn blocks(&mut self, blocks: &[Block], indent: f32, quote: Option<f32>) {
        for block in blocks {
            match block {
                Block::Heading(level, inlines) => {
                    let (font, size, color, lh) = match level {
                        1 => (FontKind::Heading, 12u16, C_GOLD_BRIGHT, 20.0),
                        2 => (FontKind::LabelBold, 14, C_PEACH, 19.0),
                        3 => (FontKind::LabelBold, 12, C_PINK, 17.0),
                        4 => (FontKind::LabelBold, 10, C_LAVENDER, 15.0),
                        _ => (FontKind::LabelBold, 10, C_MUTED, 15.0),
                    };
                    if self.y > 0.0 {
                        self.gap(4.0);
                    }
                    let style = RunStyle {
                        font,
                        size,
                        color,
                        underline: false,
                        strike: false,
                        link: None,
                    };
                    let lines = self.wrap_inlines(inlines, &style, indent, self.width - indent, lh);
                    match lines {
                        Some(lines) => {
                            for line in lines {
                                self.items.push(MdItem::Line {
                                    y: self.y,
                                    h: lh,
                                    marker_x: indent,
                                    marker: Marker::None,
                                    text_x: indent,
                                    runs: line,
                                    quote,
                                });
                                self.y += lh;
                            }
                            self.gap(5.0);
                        }
                        None => {
                            self.y += lh + 5.0;
                        }
                    }
                }
                Block::Paragraph(inlines) => {
                    // A paragraph holding only an image becomes a thumbnail box.
                    if let Some((dest, alt)) = single_image(inlines) {
                        let resolved = (self.resolve)(&dest);
                        let h = 76.0;
                        self.items.push(MdItem::Image {
                            y: self.y,
                            h,
                            alt,
                            resolved,
                            quote,
                        });
                        self.y += h + 6.0;
                        continue;
                    }
                    let style = RunStyle::body();
                    let inner_w = self.width - indent;
                    if let Some(lines) =
                        self.wrap_inlines(inlines, &style, indent, inner_w, BODY_LH)
                    {
                        for line in lines {
                            self.items.push(MdItem::Line {
                                y: self.y,
                                h: BODY_LH,
                                marker_x: indent,
                                marker: Marker::None,
                                text_x: indent,
                                runs: line,
                                quote,
                            });
                            self.y += BODY_LH;
                        }
                    } else {
                        self.y += BODY_LH;
                    }
                    self.gap(5.0);
                }
                Block::List {
                    ordered,
                    start,
                    items,
                } => {
                    for (i, item) in items.iter().enumerate() {
                        let marker = if let Some(checked) = item.marker {
                            let index = self.tasks;
                            self.tasks += 1;
                            Marker::Checkbox { checked, index }
                        } else if *ordered {
                            Marker::Number(format!("{}.", start + i as u64))
                        } else {
                            Marker::Bullet
                        };
                        let mut first = true;
                        for b in &item.blocks {
                            match b {
                                Block::Paragraph(inlines) => {
                                    let style = RunStyle::body();
                                    let text_x = indent + 10.0 + 14.0;
                                    if let Some(lines) = self.wrap_inlines(
                                        inlines,
                                        &style,
                                        text_x,
                                        self.width - text_x,
                                        BODY_LH,
                                    ) {
                                        for (li, line) in lines.into_iter().enumerate() {
                                            self.items.push(MdItem::Line {
                                                y: self.y,
                                                h: BODY_LH,
                                                marker_x: indent + 10.0,
                                                marker: if first && li == 0 {
                                                    marker.clone()
                                                } else {
                                                    Marker::None
                                                },
                                                text_x,
                                                runs: line,
                                                quote,
                                            });
                                            self.y += BODY_LH;
                                        }
                                        first = false;
                                    }
                                }
                                Block::List { .. } => {
                                    self.blocks(std::slice::from_ref(b), indent + 12.0, quote);
                                    first = false;
                                }
                                other => {
                                    self.blocks(std::slice::from_ref(other), indent + 24.0, quote);
                                    first = false;
                                }
                            }
                        }
                        if first {
                            // Task item with no paragraph content: still emit a row
                            // so the checkbox can be toggled.
                            self.items.push(MdItem::Line {
                                y: self.y,
                                h: BODY_LH,
                                marker_x: indent + 10.0,
                                marker,
                                text_x: indent + 34.0,
                                runs: Vec::new(),
                                quote,
                            });
                            self.y += BODY_LH;
                        }
                        self.gap(2.0);
                    }
                    self.gap(3.0);
                }
                Block::Code { code } => {
                    let inner_w = (self.width - 16.0).max(20.0);
                    let lh = 14.0;
                    let mut lines: Vec<String> = Vec::new();
                    for logical in code.trim_end_matches('\n').split('\n') {
                        if logical.is_empty() {
                            lines.push(String::new());
                            continue;
                        }
                        let mut cur = String::new();
                        for ch in logical.chars() {
                            let mut test = cur.clone();
                            test.push(ch);
                            if self.ui.text_width(FontKind::Label, 10, &test) > inner_w
                                && !cur.is_empty()
                            {
                                lines.push(std::mem::take(&mut cur));
                            }
                            cur.push(ch);
                        }
                        if !cur.is_empty() {
                            lines.push(cur);
                        }
                    }
                    if lines.is_empty() {
                        lines.push(String::new());
                    }
                    self.gap(2.0);
                    for text in lines {
                        self.items.push(MdItem::CodeLine {
                            y: self.y,
                            h: lh,
                            text,
                            quote,
                        });
                        self.y += lh;
                    }
                    self.gap(8.0);
                }
                Block::Quote(inner) => {
                    self.gap(2.0);
                    self.blocks(inner, indent + 10.0, Some(indent + 2.0));
                    self.gap(3.0);
                }
                Block::Rule => {
                    self.gap(4.0);
                    self.items.push(MdItem::Rule { y: self.y });
                    self.gap(9.0);
                }
                Block::Table { headers, rows } => {
                    let ncols = headers
                        .len()
                        .max(rows.iter().map(|r| r.len()).max().unwrap_or(0))
                        .max(1);
                    let col_w = (self.width - indent) / ncols as f32;
                    let rh = 18.0;
                    self.gap(2.0);
                    let header_cells: Vec<String> = headers
                        .iter()
                        .map(|c| {
                            self.ui.truncate(
                                FontKind::LabelBold,
                                9,
                                &crate::markdown_view::inline_plain_text(c),
                                col_w - 8.0,
                            )
                        })
                        .collect();
                    self.items.push(MdItem::TableRow {
                        y: self.y,
                        h: rh,
                        cells: header_cells,
                        col_w,
                        header: true,
                    });
                    self.y += rh;
                    for row in rows {
                        let cells: Vec<String> = (0..ncols)
                            .map(|i| {
                                let text = row
                                    .get(i)
                                    .map(|c| crate::markdown_view::inline_plain_text(c))
                                    .unwrap_or_default();
                                self.ui.truncate(FontKind::Label, 9, &text, col_w - 8.0)
                            })
                            .collect();
                        self.items.push(MdItem::TableRow {
                            y: self.y,
                            h: rh,
                            cells,
                            col_w,
                            header: false,
                        });
                        self.y += rh;
                    }
                    self.gap(7.0);
                }
                Block::Html(text) => {
                    let style = RunStyle {
                        font: FontKind::Body,
                        size: 12,
                        color: C_MUTED,
                        underline: false,
                        strike: false,
                        link: None,
                    };
                    let lines = self.ui.wrap(FontKind::Body, 12, text, self.width - indent);
                    for line in lines {
                        let w = self.ui.text_width(FontKind::Body, 12, &line);
                        self.items.push(MdItem::Line {
                            y: self.y,
                            h: 15.0,
                            marker_x: indent,
                            marker: Marker::None,
                            text_x: indent,
                            runs: vec![Run {
                                x: indent,
                                w,
                                text: line,
                                style: style.clone(),
                            }],
                            quote,
                        });
                        self.y += 15.0;
                    }
                    self.gap(5.0);
                }
            }
        }
    }

    /// Flatten inline nodes and wrap them into visual lines of runs.
    /// Returns `None` when there is no visible text.
    fn wrap_inlines(
        &self,
        inlines: &[Inline],
        base: &RunStyle,
        start_x: f32,
        max_w: f32,
        line_h: f32,
    ) -> Option<Vec<Vec<Run>>> {
        let mut words: Vec<(String, RunStyle)> = Vec::new();
        flatten_inlines(inlines, base, &mut words, self.width);
        if words.is_empty() {
            return None;
        }
        let mut lines: Vec<Vec<Run>> = Vec::new();
        let mut cur: Vec<Run> = Vec::new();
        let mut cur_x = 0.0f32;
        for (text, style) in words {
            if text == "\n" {
                if !cur.is_empty() {
                    lines.push(std::mem::take(&mut cur));
                    cur_x = 0.0;
                }
                continue;
            }
            let w = self.ui.text_width(style.font, style.size, &text);
            // The gap between words follows the style's own space advance
            // (Press Start 2P has 1 em spaces; body text is clamped inside
            // `Ui::text_width`), so headings and inline code do not collapse.
            let space_w = self.ui.text_width(style.font, style.size, " ").max(3.0);
            let space = if cur.is_empty() { 0.0 } else { space_w };
            if !cur.is_empty() && cur_x + space + w > max_w {
                lines.push(std::mem::take(&mut cur));
                cur_x = 0.0;
            }
            let space = if cur.is_empty() { 0.0 } else { space_w };
            let x = start_x + cur_x + space;
            cur_x += space + w;
            cur.push(Run { x, w, text, style });
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        if lines.is_empty() {
            return None;
        }
        let _ = line_h;
        Some(lines)
    }
}

fn single_image(inlines: &[Inline]) -> Option<(String, String)> {
    let mut found: Option<(String, String)> = None;
    for inl in inlines {
        match inl {
            Inline::Image { dest, alt } => {
                if found.is_some() {
                    return None;
                }
                found = Some((dest.clone(), alt.clone()));
            }
            Inline::SoftBreak | Inline::HardBreak => {}
            Inline::Text(t) if t.trim().is_empty() => {}
            _ => return None,
        }
    }
    found
}

/// Flatten inline nodes into space-separated words carrying their style.
fn flatten_inlines(
    inlines: &[Inline],
    base: &RunStyle,
    out: &mut Vec<(String, RunStyle)>,
    _width: f32,
) {
    let mut spans: Vec<(String, RunStyle)> = Vec::new();
    collect_spans(inlines, base, &mut spans);
    for (text, style) in spans {
        let mut first = true;
        for part in text.split('\n') {
            if !first {
                out.push(("\n".to_string(), style.clone()));
            }
            first = false;
            for word in part.split_whitespace() {
                out.push((word.to_string(), style.clone()));
            }
        }
    }
}

fn collect_spans(inlines: &[Inline], base: &RunStyle, out: &mut Vec<(String, RunStyle)>) {
    for inl in inlines {
        match inl {
            Inline::Text(t) => out.push((t.clone(), base.clone())),
            Inline::Code(t) => {
                let mut s = base.clone();
                s.font = FontKind::Label;
                s.size = 10;
                s.color = C_CYAN;
                s.underline = false;
                out.push((t.clone(), s));
            }
            Inline::Emphasis(children) => {
                let mut s = base.clone();
                if s.color == C_TEXT {
                    s.color = C_LAVENDER;
                }
                collect_spans(children, &s, out);
            }
            Inline::Strong(children) => {
                let mut s = base.clone();
                s.color = if base.color == C_TEXT {
                    C_GOLD_BRIGHT
                } else {
                    base.color
                };
                collect_spans(children, &s, out);
            }
            Inline::Strike(children) => {
                let mut s = base.clone();
                s.strike = true;
                s.color = C_MUTED;
                collect_spans(children, &s, out);
            }
            Inline::Link { dest, children } => {
                let target = classify_link(dest);
                let mut s = base.clone();
                s.link = Some(target.clone());
                match &target {
                    LinkTarget::Wiki(_) => {
                        s.color = C_GOLD_BRIGHT;
                        s.underline = true;
                    }
                    LinkTarget::Attachment(_) => {
                        s.color = C_CYAN;
                        s.underline = true;
                    }
                    LinkTarget::External => {
                        s.color = C_BLUE;
                        s.underline = false;
                    }
                }
                collect_spans(children, &s, out);
            }
            Inline::Image { alt, .. } => {
                let mut s = base.clone();
                s.font = FontKind::Body;
                s.color = C_MUTED;
                let label = if alt.trim().is_empty() {
                    "[image]".to_string()
                } else {
                    format!("[image: {}]", alt.trim())
                };
                out.push((label, s));
            }
            Inline::SoftBreak => out.push((" ".to_string(), base.clone())),
            Inline::HardBreak => out.push(("\n".to_string(), base.clone())),
        }
    }
}

/// Render Markdown inside `rect` (an inset scroll panel). Returns a click on
/// a checkbox or wikilink, if any. `resolve_image` maps an image destination
/// to a local attachment path (or `None`).
pub fn draw_markdown_preview(
    ui: &mut Ui,
    rect: Rect,
    markdown: &str,
    scroll: &mut f32,
    resolve_image: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<PreviewClick> {
    // Panel background.
    ui.inset(rect);
    let blocks = parse_document(markdown);
    let inner_w = rect.w - 8.0;
    let (items, content_h) = {
        let mut layout = Layout {
            ui,
            width: inner_w,
            items: Vec::new(),
            y: 6.0,
            tasks: 0,
            resolve: resolve_image,
        };
        layout.blocks(&blocks, 8.0, None);
        (layout.items, layout.y + 10.0)
    };
    if blocks.is_empty() || items.is_empty() {
        ui.text(
            FontKind::Body,
            13,
            C_DIM,
            rect.x + 10.0,
            rect.y + 10.0,
            "Nothing here yet. Switch to Source and write something.",
        );
        return None;
    }
    let view_h = rect.h - 4.0;
    let region = Rect::new(rect.x + 2.0, rect.y + 2.0, rect.w - 6.0, view_h);
    let offset = ui.scroll_region(region, content_h, view_h, scroll);
    let origin_x = rect.x + 4.0;
    let top = rect.y + 2.0;
    let bottom = rect.y + rect.h - 2.0;
    let mut click: Option<PreviewClick> = None;
    let mouse = ui.input.mouse;

    for item in &items {
        match item {
            MdItem::Line {
                y,
                h,
                marker_x,
                marker,
                text_x,
                runs,
                quote,
            } => {
                let sy = top + y - offset;
                if sy < top - 0.01 || sy + h > bottom + 0.01 {
                    continue;
                }
                if let Some(qx) = quote {
                    draw_rectangle(origin_x + qx, sy, 2.0, *h, with_alpha(C_VIOLET, 0.7));
                }
                match marker {
                    Marker::None => {}
                    Marker::Bullet => {
                        draw_rectangle(
                            (origin_x + marker_x).round(),
                            (sy + h * 0.5 - 2.0).round(),
                            4.0,
                            4.0,
                            C_GOLD,
                        );
                    }
                    Marker::Number(s) => {
                        ui.text(
                            FontKind::Label,
                            10,
                            C_PEACH,
                            origin_x + marker_x,
                            sy + 3.0,
                            s,
                        );
                    }
                    Marker::Checkbox { checked, index } => {
                        let box_rect = Rect::new(
                            (origin_x + marker_x - 2.0).round(),
                            (sy + (h - 13.0) * 0.5).round(),
                            13.0,
                            13.0,
                        );
                        let hit = Rect::new(box_rect.x - 2.0, sy, 18.0, *h);
                        let hovered = hit.contains(mouse);
                        if hovered {
                            ui.hover_hand = true;
                        }
                        ui.checkbox_visual(box_rect, *checked, hovered);
                        if hovered && ui.input.left_pressed && !ui.click_consumed && click.is_none()
                        {
                            ui.click_consumed = true;
                            ui.click_this_frame = true;
                            click = Some(PreviewClick::ToggleTask(*index));
                        }
                    }
                }
                for run in runs {
                    let rx = origin_x + run.x;
                    let ty = sy + ((h - run.style.size as f32) * 0.5).floor().max(0.0) + 1.0;
                    let mut color = run.style.color;
                    let mut hovered_link = false;
                    if let Some(target) = &run.style.link {
                        let hit = Rect::new(rx - 1.0, sy, run.w + 2.0, *h);
                        let hovered = hit.contains(mouse);
                        match target {
                            LinkTarget::Wiki(_) | LinkTarget::Attachment(_) => {
                                if hovered {
                                    ui.hover_hand = true;
                                    hovered_link = true;
                                    color = C_GOLD_BRIGHT;
                                    if ui.input.left_pressed
                                        && !ui.click_consumed
                                        && click.is_none()
                                    {
                                        ui.click_consumed = true;
                                        ui.click_this_frame = true;
                                        click = Some(match target {
                                            LinkTarget::Wiki(t) => {
                                                PreviewClick::OpenWiki(t.clone())
                                            }
                                            LinkTarget::Attachment(a) => {
                                                PreviewClick::OpenAttachment(a.clone())
                                            }
                                            LinkTarget::External => unreachable!(),
                                        });
                                    }
                                }
                            }
                            LinkTarget::External => {
                                // Inert external link: dimmed on hover, no hand cursor.
                                if hovered {
                                    color = with_alpha(C_BLUE, 0.7);
                                }
                            }
                        }
                    }
                    ui.text(run.style.font, run.style.size, color, rx, ty, &run.text);
                    if run.style.underline {
                        draw_rectangle(
                            rx,
                            (ty + run.style.size as f32 + 1.0).round(),
                            run.w,
                            1.0,
                            with_alpha(color, 0.8),
                        );
                    }
                    if run.style.strike {
                        draw_rectangle(
                            rx,
                            (ty + run.style.size as f32 * 0.5).round(),
                            run.w,
                            1.0,
                            C_MUTED,
                        );
                    }
                    let _ = hovered_link;
                }
                // If a non-checkbox line contains no runs but has a checkbox, fine.
                let _ = text_x;
            }
            MdItem::Rule { y } => {
                let sy = top + y - offset;
                if sy < top || sy + 1.0 > bottom {
                    continue;
                }
                draw_rectangle(
                    origin_x + 8.0,
                    sy.round(),
                    inner_w - 16.0,
                    1.0,
                    with_alpha(C_PURPLE_DIM, 0.9),
                );
                draw_rectangle(
                    origin_x + 8.0,
                    sy.round() + 1.0,
                    inner_w - 16.0,
                    1.0,
                    with_alpha(C_PINK, 0.35),
                );
            }
            MdItem::CodeLine { y, h, text, quote } => {
                let sy = top + y - offset;
                if sy < top - 0.01 || sy + h > bottom + 0.01 {
                    continue;
                }
                if let Some(qx) = quote {
                    draw_rectangle(origin_x + qx, sy, 2.0, *h, with_alpha(C_VIOLET, 0.7));
                }
                draw_rectangle(
                    origin_x + 6.0,
                    sy,
                    inner_w - 12.0,
                    *h,
                    Color::new(0.03, 0.025, 0.09, 0.85),
                );
                draw_rectangle(origin_x + 6.0, sy, 2.0, *h, with_alpha(C_CYAN, 0.55));
                if !text.is_empty() {
                    ui.text(
                        FontKind::Label,
                        10,
                        C_LAVENDER,
                        origin_x + 13.0,
                        sy + 2.0,
                        text,
                    );
                }
            }
            MdItem::Image {
                y,
                h,
                alt,
                resolved,
                quote,
            } => {
                let sy = top + y - offset;
                if sy < top - 0.01 || sy + h > bottom + 0.01 {
                    continue;
                }
                let box_w = (inner_w - 16.0).min(150.0);
                let brect = Rect::new(origin_x + 8.0, sy, box_w, *h);
                ui.inset(brect);
                if let Some(qx) = quote {
                    draw_rectangle(origin_x + qx, sy, 2.0, *h, with_alpha(C_VIOLET, 0.7));
                }
                let mut drew = false;
                if let Some(path) = resolved {
                    if let Some(tex) = ui.assets.runtime_image(path) {
                        let ts = tex.size();
                        let max_w = brect.w - 8.0;
                        let max_h = brect.h - 8.0;
                        let k = (max_w / ts.x).min(max_h / ts.y).min(3.0);
                        let dest =
                            Vec2::new((ts.x * k).floor().max(1.0), (ts.y * k).floor().max(1.0));
                        let dx = brect.x + ((brect.w - dest.x) * 0.5).round();
                        let dy = brect.y + ((brect.h - dest.y) * 0.5).round();
                        draw_texture_ex(
                            &tex,
                            dx,
                            dy,
                            Color::new(1.0, 1.0, 1.0, 1.0),
                            DrawTextureParams {
                                dest_size: Some(dest),
                                ..Default::default()
                            },
                        );
                        drew = true;
                    }
                }
                if !drew {
                    let label = if alt.trim().is_empty() {
                        "[image]".to_string()
                    } else {
                        format!("[image: {}]", alt.trim())
                    };
                    let shown = ui.truncate(FontKind::Body, 13, &label, brect.w - 10.0);
                    ui.text(
                        FontKind::Body,
                        13,
                        C_MUTED,
                        brect.x + 5.0,
                        brect.y + 8.0,
                        &shown,
                    );
                }
            }
            MdItem::TableRow {
                y,
                h,
                cells,
                col_w,
                header,
            } => {
                let sy = top + y - offset;
                if sy < top - 0.01 || sy + h > bottom + 0.01 {
                    continue;
                }
                let x0 = origin_x + 8.0;
                let total_w = col_w * cells.len() as f32;
                let bg = if *header {
                    Color::from_hex(0x241a48)
                } else {
                    Color::from_hex(0x100c24)
                };
                draw_rectangle(x0, sy, total_w.min(inner_w - 16.0), *h, bg);
                if *header {
                    draw_rectangle(
                        x0,
                        sy + h - 1.0,
                        total_w.min(inner_w - 16.0),
                        1.0,
                        with_alpha(C_PINK, 0.6),
                    );
                }
                for (i, cell) in cells.iter().enumerate() {
                    let cx = x0 + i as f32 * col_w;
                    if cx + col_w > x0 + inner_w - 14.0 {
                        break;
                    }
                    draw_rectangle(
                        (cx + col_w).round() - 1.0,
                        sy,
                        1.0,
                        *h,
                        with_alpha(C_PURPLE_DIM, 0.6),
                    );
                    let color = if *header { C_GOLD_BRIGHT } else { C_TEXT };
                    ui.text(FontKind::Label, 9, color, cx + 4.0, sy + 5.0, cell);
                }
            }
        }
    }
    ui.scrollbar(
        Rect::new(rect.x + rect.w - 4.0, rect.y + 2.0, 4.0, view_h),
        content_h,
        view_h,
        offset,
    );
    let _ = (C_GOLD, C_INSET);
    click
}
