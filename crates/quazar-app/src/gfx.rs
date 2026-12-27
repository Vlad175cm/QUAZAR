//! Pixel rendering foundation: palette, embedded fonts, text helpers,
//! pixel primitives, ornate window frames and immediate-mode widgets.
//!
//! Everything is drawn in logical 720×450 coordinates. A `Ui` value borrows the
//! per-frame input snapshot, fonts and assets, and tracks click/hover capture
//! so that exactly one widget reacts to a press.

use macroquad::prelude::*;
use macroquad::text::{draw_text_ex, load_ttf_font_from_bytes, measure_text, Font, TextParams};

use crate::assets::Assets;
use crate::input::{InputFrame, TextEdit};

/// Logical canvas width.
pub const W: f32 = 720.0;
/// Logical canvas height.
pub const H: f32 = 450.0;

// ---------------------------------------------------------------------------
// Palette — deep indigo space, violet/pink double frames, warm gold accents.
// ---------------------------------------------------------------------------

pub const C_VOID: Color = Color::from_hex(0x06050f);
pub const C_SPACE: Color = Color::from_hex(0x0a0818);
pub const C_SPACE_2: Color = Color::from_hex(0x110c26);
pub const C_SPACE_3: Color = Color::from_hex(0x1a1035);
pub const C_PANEL: Color = Color::from_hex(0x14102c);
pub const C_PANEL_2: Color = Color::from_hex(0x1c163a);
pub const C_PANEL_3: Color = Color::from_hex(0x282050);
pub const C_PANEL_4: Color = Color::from_hex(0x352a66);
pub const C_INSET: Color = Color::from_hex(0x0a081a);
pub const C_BORDER_DARK: Color = Color::from_hex(0x060512);
pub const C_PURPLE: Color = Color::from_hex(0x7a4bd8);
pub const C_PURPLE_DIM: Color = Color::from_hex(0x493487);
pub const C_PINK: Color = Color::from_hex(0xe86bb4);
pub const C_PINK_DIM: Color = Color::from_hex(0x8f3f78);
pub const C_GOLD: Color = Color::from_hex(0xffc861);
pub const C_GOLD_BRIGHT: Color = Color::from_hex(0xffe7a6);
pub const C_PEACH: Color = Color::from_hex(0xffab6e);
pub const C_ORANGE: Color = Color::from_hex(0xff8a3d);
pub const C_TEXT: Color = Color::from_hex(0xf3edff);
pub const C_LAVENDER: Color = Color::from_hex(0xbba9e6);
pub const C_MUTED: Color = Color::from_hex(0x8c7fba);
pub const C_DIM: Color = Color::from_hex(0x5d5390);
pub const C_RED: Color = Color::from_hex(0xff5f73);
pub const C_RED_DARK: Color = Color::from_hex(0x4d1a2a);
pub const C_GREEN: Color = Color::from_hex(0x7fe39a);
pub const C_CYAN: Color = Color::from_hex(0x7fdcff);
pub const C_BLUE: Color = Color::from_hex(0x6ea8fe);
pub const C_VIOLET: Color = Color::from_hex(0xb78cff);
pub const C_BLACK: Color = Color::from_hex(0x000000);

/// Multiply the alpha of a color.
pub fn with_alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, (c.a * a).clamp(0.0, 1.0))
}

/// Build a color from sRGB bytes and an alpha factor.
pub fn color_from_rgb(rgb: [u8; 3], alpha: f32) -> Color {
    Color::new(
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    )
}

/// Linear blend between two colors (`t = 0` → `a`, `t = 1` → `b`).
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

pub const FONT_PRESS_START: &[u8] =
    include_bytes!("../../../assets/fonts/PressStart2P-Regular.ttf");
pub const FONT_SILKSCREEN: &[u8] = include_bytes!("../../../assets/fonts/Silkscreen-Regular.ttf");
pub const FONT_SILKSCREEN_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Silkscreen-Bold.ttf");
pub const FONT_PIXELIFY: &[u8] = include_bytes!("../../../assets/fonts/PixelifySans.ttf");

/// Font roles used across the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontKind {
    /// Press Start 2P — headings, logo, clock, big titles.
    Heading,
    /// Silkscreen Regular — labels, HUD hints, small text.
    Label,
    /// Silkscreen Bold — button text, window titles, emphasis labels.
    LabelBold,
    /// Pixelify Sans — body text, Markdown preview, source editor.
    Body,
}

/// Embedded fonts loaded once at startup.
pub struct Fonts {
    heading: Font,
    label: Font,
    label_bold: Font,
    body: Font,
}

impl Fonts {
    pub fn load() -> Fonts {
        let heading = load_ttf_font_from_bytes(FONT_PRESS_START).expect("Press Start 2P font");
        let label = load_ttf_font_from_bytes(FONT_SILKSCREEN).expect("Silkscreen font");
        let label_bold = load_ttf_font_from_bytes(FONT_SILKSCREEN_BOLD).expect("Silkscreen Bold");
        let body = match load_ttf_font_from_bytes(FONT_PIXELIFY) {
            Ok(f) => f,
            Err(err) => {
                log::warn!("PixelifySans failed to load ({err:?}); using Silkscreen for body");
                load_ttf_font_from_bytes(FONT_SILKSCREEN).expect("Silkscreen fallback font")
            }
        };
        Fonts {
            heading,
            label,
            label_bold,
            body,
        }
    }

    pub fn get(&self, kind: FontKind) -> &Font {
        match kind {
            FontKind::Heading => &self.heading,
            FontKind::Label => &self.label,
            FontKind::LabelBold => &self.label_bold,
            FontKind::Body => &self.body,
        }
    }
}

// ---------------------------------------------------------------------------
// Per-frame UI context
// ---------------------------------------------------------------------------

/// Immediate-mode UI context for one frame.
pub struct Ui<'a> {
    pub input: &'a InputFrame,
    pub fonts: &'a Fonts,
    pub assets: &'a Assets,
    pub now: f32,
    pub dt: f32,
    /// Set once the left press of this frame was consumed by a widget.
    pub click_consumed: bool,
    /// True when any clickable widget was activated this frame (plays click).
    pub click_this_frame: bool,
    /// True when the pointer hovers something clickable (hand cursor).
    pub hover_hand: bool,
    /// Set when the mouse wheel was consumed by a scrollable region.
    pub wheel_consumed: bool,
}

/// Minimum advance of a space in [`FontKind::Body`], in ems. Pixelify Sans has
/// an unusually tight 0.2 em space which makes running words look collapsed
/// (especially in the source editor and Help window), so the UI enforces a
/// slightly wider minimum space for that font.
const BODY_MIN_SPACE_EM: f32 = 0.30;

impl<'a> Ui<'a> {
    pub fn new(
        input: &'a InputFrame,
        fonts: &'a Fonts,
        assets: &'a Assets,
        now: f32,
        dt: f32,
    ) -> Ui<'a> {
        Ui {
            input,
            fonts,
            assets,
            now,
            dt,
            click_consumed: false,
            click_this_frame: false,
            hover_hand: false,
            wheel_consumed: false,
        }
    }

    // -- text ---------------------------------------------------------------

    pub fn font(&self, kind: FontKind) -> &Font {
        self.fonts.get(kind)
    }

    /// Raw font advance sum for `s` (no space compensation).
    fn raw_text_width(&self, kind: FontKind, size: u16, s: &str) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        measure_text(s, Some(self.font(kind)), size, 1.0).width
    }

    /// Minimum space advance for `kind`/`size`, or `None` when the font's
    /// natural space is already wide enough.
    fn space_min(&self, kind: FontKind, size: u16) -> Option<f32> {
        if kind != FontKind::Body {
            return None;
        }
        let native = self.raw_text_width(kind, size, " ");
        let min = size as f32 * BODY_MIN_SPACE_EM;
        if min > native + 0.01 {
            Some(min)
        } else {
            None
        }
    }

    /// Draw text with the top-left corner at `(x, y)`. Returns the width.
    pub fn text(&self, kind: FontKind, size: u16, color: Color, x: f32, y: f32, s: &str) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        let font = self.font(kind);
        let dim = measure_text(s, Some(font), size, 1.0);
        let baseline = (y + dim.offset_y).round();
        if let Some(min_space) = self.space_min(kind, size) {
            if s.contains(' ') {
                // Draw word-by-word so spaces use the compensated advance.
                let native = self.raw_text_width(kind, size, " ");
                let mut cx = x;
                for part in s.split(' ') {
                    if !part.is_empty() {
                        draw_text_ex(
                            part,
                            cx.round(),
                            baseline,
                            TextParams {
                                font: Some(font),
                                font_size: size,
                                font_scale: 1.0,
                                color,
                                ..Default::default()
                            },
                        );
                        cx += self.raw_text_width(kind, size, part);
                    }
                    cx += min_space;
                }
                let spaces = s.bytes().filter(|&b| b == b' ').count() as f32;
                return dim.width + spaces * (min_space - native);
            }
        }
        draw_text_ex(
            s,
            x.round(),
            baseline,
            TextParams {
                font: Some(font),
                font_size: size,
                font_scale: 1.0,
                color,
                ..Default::default()
            },
        );
        dim.width
    }

    pub fn text_width(&self, kind: FontKind, size: u16, s: &str) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        let raw = self.raw_text_width(kind, size, s);
        if let Some(min_space) = self.space_min(kind, size) {
            let spaces = s.bytes().filter(|&b| b == b' ').count() as f32;
            if spaces > 0.0 {
                let native = self.raw_text_width(kind, size, " ");
                return raw + spaces * (min_space - native);
            }
        }
        raw
    }

    /// Vertically centered single-line text inside `rect` (left aligned).
    pub fn text_vcenter(
        &self,
        kind: FontKind,
        size: u16,
        color: Color,
        x: f32,
        rect: Rect,
        s: &str,
    ) -> f32 {
        let y = rect.y + ((rect.h - size as f32) * 0.5).floor().max(0.0);
        self.text(kind, size, color, x, y, s)
    }

    pub fn text_center(
        &self,
        kind: FontKind,
        size: u16,
        color: Color,
        cx: f32,
        y: f32,
        s: &str,
    ) -> f32 {
        let w = self.text_width(kind, size, s);
        self.text(kind, size, color, cx - w * 0.5, y, s)
    }

    pub fn text_center_in(&self, kind: FontKind, size: u16, color: Color, rect: Rect, s: &str) {
        let shown = self.truncate(kind, size, s, rect.w);
        let w = self.text_width(kind, size, &shown);
        let x = rect.x + (rect.w - w) * 0.5;
        let y = rect.y + ((rect.h - size as f32) * 0.5).floor();
        self.text(kind, size, color, x, y, &shown);
    }

    pub fn text_right(
        &self,
        kind: FontKind,
        size: u16,
        color: Color,
        x_right: f32,
        y: f32,
        s: &str,
    ) -> f32 {
        let w = self.text_width(kind, size, s);
        self.text(kind, size, color, x_right - w, y, s);
        w
    }

    /// Fit a single-line label into `max_w`: shrink the font from `size` down
    /// to `min_size` first, and only fall back to `..` truncation when it still
    /// does not fit at `min_size`. Used by buttons so labels are never
    /// truncated while a smaller pixel size would still be legible.
    pub fn fit_label(
        &self,
        kind: FontKind,
        size: u16,
        min_size: u16,
        s: &str,
        max_w: f32,
    ) -> (u16, String) {
        let flat: String = s
            .chars()
            .map(|c| {
                if c == '\n' || c == '\r' || c == '\t' {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let min_size = min_size.max(1);
        let mut sz = size.max(min_size);
        while sz > min_size && self.text_width(kind, sz, &flat) > max_w {
            sz -= 1;
        }
        if max_w > 0.0 && self.text_width(kind, sz, &flat) > max_w {
            (sz, self.truncate(kind, sz, &flat, max_w))
        } else {
            (sz, flat)
        }
    }

    /// Truncate a string with a trailing `..` so it fits `max_w`.
    pub fn truncate(&self, kind: FontKind, size: u16, s: &str, max_w: f32) -> String {
        let flat: String = s
            .chars()
            .map(|c| {
                if c == '\n' || c == '\r' || c == '\t' {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        if max_w <= 0.0 {
            return String::new();
        }
        if self.text_width(kind, size, &flat) <= max_w {
            return flat;
        }
        let ell = "..";
        let ell_w = self.text_width(kind, size, ell);
        let budget = (max_w - ell_w).max(0.0);
        let mut out = String::new();
        let mut w = 0.0;
        for ch in flat.chars() {
            let cw = self.text_width(kind, size, &ch.to_string());
            if w + cw > budget {
                break;
            }
            w += cw;
            out.push(ch);
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out.push_str(ell);
        out
    }

    /// Word-wrap `s` into lines that fit `max_w`. Explicit newlines are kept.
    pub fn wrap(&self, kind: FontKind, size: u16, s: &str, max_w: f32) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let max_w = max_w.max(8.0);
        for para in s.split('\n') {
            if para.trim().is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut cur = String::new();
            for word in para.split_whitespace() {
                let candidate = if cur.is_empty() {
                    word.to_string()
                } else {
                    format!("{cur} {word}")
                };
                if self.text_width(kind, size, &candidate) <= max_w {
                    cur = candidate;
                    continue;
                }
                if !cur.is_empty() {
                    lines.push(std::mem::take(&mut cur));
                }
                if self.text_width(kind, size, word) <= max_w {
                    cur = word.to_string();
                } else {
                    // Break a long word character by character.
                    for ch in word.chars() {
                        let mut test = cur.clone();
                        test.push(ch);
                        if self.text_width(kind, size, &test) > max_w && !cur.is_empty() {
                            lines.push(std::mem::take(&mut cur));
                        }
                        cur.push(ch);
                    }
                }
            }
            if !cur.is_empty() {
                lines.push(cur);
            }
        }
        lines
    }

    /// Draw wrapped text, returning the total height (and stopping after
    /// `max_lines` with a trailing `..` on the last line).
    #[allow(clippy::too_many_arguments)]
    pub fn wrapped(
        &self,
        kind: FontKind,
        size: u16,
        color: Color,
        x: f32,
        y: f32,
        max_w: f32,
        s: &str,
        line_h: f32,
        max_lines: usize,
    ) -> f32 {
        let mut lines = self.wrap(kind, size, s, max_w);
        let truncated = lines.len() > max_lines && max_lines > 0;
        if truncated {
            lines.truncate(max_lines);
            if let Some(last) = lines.last_mut() {
                *last = self.truncate(kind, size, &format!("{last}.."), max_w);
            }
        }
        for (i, line) in lines.iter().enumerate() {
            self.text(kind, size, color, x, y + i as f32 * line_h, line);
        }
        lines.len() as f32 * line_h
    }

    // -- click / hover bookkeeping -----------------------------------------

    /// True (once per frame) when the left press landed inside `rect`.
    pub fn press_in(&mut self, rect: Rect) -> bool {
        if self.input.left_pressed && !self.click_consumed && rect.contains(self.input.mouse) {
            self.click_consumed = true;
            self.click_this_frame = true;
            true
        } else {
            false
        }
    }

    pub fn hover_in(&mut self, rect: Rect) -> bool {
        if rect.contains(self.input.mouse) {
            self.hover_hand = true;
            true
        } else {
            false
        }
    }

    // -- icons / sprites ----------------------------------------------------

    /// Draw an embedded 16×16 icon scaled to `size` with its top-left at
    /// `(x, y)`. Returns false when the icon is missing.
    pub fn icon(&self, name: &str, x: f32, y: f32, size: f32, tint: Color) -> bool {
        match self.assets.icon(name) {
            Some(tex) => {
                draw_texture_ex(
                    tex,
                    x.round(),
                    y.round(),
                    tint,
                    DrawTextureParams {
                        dest_size: Some(Vec2::new(size, size)),
                        ..Default::default()
                    },
                );
                true
            }
            None => {
                draw_rectangle(x, y, size, size, with_alpha(tint, 0.4));
                false
            }
        }
    }

    pub fn icon_center(&self, name: &str, cx: f32, cy: f32, size: f32, tint: Color) {
        self.icon(name, cx - size * 0.5, cy - size * 0.5, size, tint);
    }

    /// Draw a sprite centered at `(cx, cy)`, optionally scaled (dest size).
    pub fn sprite_center(
        &self,
        name: &str,
        cx: f32,
        cy: f32,
        dest: Option<Vec2>,
        tint: Color,
    ) -> bool {
        match self.assets.sprite(name) {
            Some(tex) => {
                let size = dest.unwrap_or_else(|| tex.size());
                draw_texture_ex(
                    tex,
                    (cx - size.x * 0.5).round(),
                    (cy - size.y * 0.5).round(),
                    tint,
                    DrawTextureParams {
                        dest_size: Some(size),
                        ..Default::default()
                    },
                );
                true
            }
            None => false,
        }
    }

    /// Natural pixel size of a sprite (fallback 16×16).
    pub fn sprite_size(&self, name: &str) -> Vec2 {
        self.assets
            .sprite(name)
            .map(|t| t.size())
            .unwrap_or(Vec2::new(16.0, 16.0))
    }

    // -- scroll -------------------------------------------------------------

    /// Apply mouse wheel scrolling to a region. Returns the clamped offset
    /// and marks the wheel as consumed when the pointer is inside `area`.
    pub fn scroll_region(
        &mut self,
        area: Rect,
        content_h: f32,
        view_h: f32,
        offset: &mut f32,
    ) -> f32 {
        let max_off = (content_h - view_h).max(0.0);
        if self.input.wheel != 0.0 && area.contains(self.input.mouse) {
            *offset -= self.input.wheel * 28.0;
            self.wheel_consumed = true;
        }
        *offset = offset.clamp(0.0, max_off);
        *offset
    }

    /// Draw a pixel scrollbar on the right edge of `area` when content
    /// overflows the view.
    pub fn scrollbar(&self, area: Rect, content_h: f32, view_h: f32, offset: f32) {
        if content_h <= view_h + 0.5 || view_h <= 0.0 {
            return;
        }
        let track = Rect::new(area.x + area.w - 3.0, area.y, 3.0, view_h);
        draw_rectangle(
            track.x,
            track.y,
            track.w,
            track.h,
            with_alpha(C_PURPLE_DIM, 0.45),
        );
        let thumb_h = ((view_h / content_h) * view_h).clamp(12.0, view_h);
        let max_off = (content_h - view_h).max(0.001);
        let thumb_y = track.y + (offset / max_off) * (view_h - thumb_h);
        draw_rectangle(
            track.x,
            thumb_y.round(),
            track.w,
            thumb_h.round(),
            with_alpha(C_GOLD, 0.85),
        );
        draw_rectangle(track.x, thumb_y.round(), track.w, 1.0, C_GOLD_BRIGHT);
    }

    // -- panels -------------------------------------------------------------

    /// Ornate pixel window body: drop shadow, dark outer border, purple/pink
    /// double outline, deep indigo fill and gold corner gems.
    pub fn panel(&self, rect: Rect) {
        // Soft drop shadow.
        draw_rectangle(
            rect.x + 3.0,
            rect.y + 3.0,
            rect.w,
            rect.h,
            Color::new(0.0, 0.0, 0.0, 0.38),
        );
        // Outer dark border.
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, C_BORDER_DARK);
        // Purple outline.
        draw_rectangle(
            rect.x + 1.0,
            rect.y + 1.0,
            rect.w - 2.0,
            rect.h - 2.0,
            C_PURPLE,
        );
        // Pink inner outline.
        draw_rectangle(
            rect.x + 2.0,
            rect.y + 2.0,
            rect.w - 4.0,
            rect.h - 4.0,
            C_PINK,
        );
        // Dark separator + panel fill.
        draw_rectangle(
            rect.x + 3.0,
            rect.y + 3.0,
            rect.w - 6.0,
            rect.h - 6.0,
            C_PURPLE_DIM,
        );
        draw_rectangle(
            rect.x + 4.0,
            rect.y + 4.0,
            rect.w - 8.0,
            rect.h - 8.0,
            C_PANEL,
        );
        // Top inner highlight.
        draw_rectangle(
            rect.x + 4.0,
            rect.y + 4.0,
            rect.w - 8.0,
            1.0,
            with_alpha(C_LAVENDER, 0.22),
        );
        // Corner gems (mirrored on all four corners).
        let corners = [
            (rect.x - 1.0, rect.y - 1.0, 1.0, 1.0),
            (rect.x + rect.w - 4.0, rect.y - 1.0, -1.0, 1.0),
            (rect.x - 1.0, rect.y + rect.h - 4.0, 1.0, -1.0),
            (rect.x + rect.w - 4.0, rect.y + rect.h - 4.0, -1.0, -1.0),
        ];
        for (cx, cy, sx, sy) in corners {
            let ox = if sx > 0.0 { cx } else { cx - 4.0 };
            let oy = if sy > 0.0 { cy } else { cy - 4.0 };
            draw_rectangle(ox, oy, 5.0, 5.0, C_BORDER_DARK);
            draw_rectangle(ox + 1.0, oy + 1.0, 3.0, 3.0, C_GOLD);
            draw_rectangle(ox + 2.0, oy + 2.0, 1.0, 1.0, C_PINK);
            // Tiny sparkle pixels trailing along the edges.
            let hx = if sx > 0.0 { ox + 6.0 } else { ox - 2.0 };
            let vy = if sy > 0.0 { oy + 6.0 } else { oy - 2.0 };
            draw_rectangle(hx, oy + 2.0, 2.0, 1.0, C_GOLD);
            draw_rectangle(ox + 2.0, vy, 1.0, 2.0, C_PINK);
        }
    }

    /// Ornate window with a title bar. Returns true when the close button was
    /// pressed. `−` and `□` are decorative.
    pub fn window_frame(&mut self, rect: Rect, icon: &str, title: &str) -> bool {
        self.panel(rect);
        let bar = Rect::new(rect.x + 5.0, rect.y + 5.0, rect.w - 10.0, 27.0);
        draw_rectangle(bar.x, bar.y, bar.w, bar.h, C_PANEL_2);
        draw_rectangle(bar.x, bar.y, bar.w, 1.0, with_alpha(C_LAVENDER, 0.18));
        draw_rectangle(bar.x, bar.y + bar.h - 1.0, bar.w, 1.0, C_PURPLE_DIM);
        self.icon(icon, bar.x + 5.0, bar.y + 6.0, 16.0, C_GOLD_BRIGHT);
        let title_x = bar.x + 26.0;
        let title_max = bar.w - 26.0 - 70.0;
        let shown = self.truncate(FontKind::LabelBold, 11, title, title_max.max(20.0));
        self.text_vcenter(FontKind::LabelBold, 11, C_GOLD_BRIGHT, title_x, bar, &shown);

        // Decorative minimize / maximize boxes.
        for (i, kind) in ["minimize", "maximize"].iter().enumerate() {
            let bx = bar.x + bar.w - 64.0 + i as f32 * 20.0;
            let by = bar.y + 7.0;
            self.icon(kind, bx, by, 13.0, with_alpha(C_LAVENDER, 0.45));
        }
        // Close button.
        let close_rect = Rect::new(bar.x + bar.w - 23.0, bar.y + 4.0, 19.0, 19.0);
        let hovered = close_rect.contains(self.input.mouse);
        if hovered {
            draw_rectangle(
                close_rect.x,
                close_rect.y,
                close_rect.w,
                close_rect.h,
                C_RED_DARK,
            );
        }
        self.icon(
            "close",
            close_rect.x + 3.0,
            close_rect.y + 3.0,
            13.0,
            if hovered { C_GOLD_BRIGHT } else { C_LAVENDER },
        );
        if self.press_in(close_rect) {
            return true;
        }
        if hovered {
            self.hover_hand = true;
        }
        false
    }

    // -- buttons ------------------------------------------------------------

    /// Standard rectangular pixel button with bevel. Returns true on press.
    pub fn button(
        &mut self,
        rect: Rect,
        label: &str,
        icon: Option<&str>,
        style: BtnStyle,
        enabled: bool,
    ) -> bool {
        let inside = rect.contains(self.input.mouse);
        let hovered = enabled && inside;
        let clicked = self.press_in_enabled(rect, enabled);
        if hovered {
            self.hover_hand = true;
        }
        let pressed = hovered && self.input.left_down && !clicked;
        if clicked {
            log::debug!(
                "button '{}' clicked at logical ({:.1},{:.1}) rect {:?}",
                label,
                self.input.mouse.x,
                self.input.mouse.y,
                rect
            );
        }
        let pal = style.palette(hovered, pressed, enabled);
        draw_bevel_button(self, rect, label, icon, &pal, pressed && enabled, 10);
        clicked
    }

    /// Like `press_in` but ignores disabled widgets and still consumes the
    /// click so nothing underneath reacts.
    pub fn press_in_enabled(&mut self, rect: Rect, enabled: bool) -> bool {
        if self.input.left_pressed && !self.click_consumed && rect.contains(self.input.mouse) {
            self.click_consumed = true;
            if enabled {
                self.click_this_frame = true;
                true
            } else {
                false
            }
        } else {
            false
        }
    }

    /// Small square icon button.
    pub fn icon_button(&mut self, rect: Rect, icon: &str, style: BtnStyle, enabled: bool) -> bool {
        let inside = rect.contains(self.input.mouse);
        let hovered = enabled && inside;
        let clicked = self.press_in_enabled(rect, enabled);
        if hovered {
            self.hover_hand = true;
        }
        let pressed = hovered && self.input.left_down;
        let pal = style.palette(hovered, pressed, enabled);
        draw_button_box(self, rect, &pal, pressed);
        let tint = if !enabled {
            with_alpha(C_DIM, 0.7)
        } else if style == BtnStyle::Danger {
            if hovered {
                C_GOLD_BRIGHT
            } else {
                C_RED
            }
        } else if hovered {
            C_GOLD_BRIGHT
        } else {
            pal.text
        };
        let s = (rect.h - 6.0).clamp(8.0, 16.0);
        self.icon(
            icon,
            rect.x + (rect.w - s) * 0.5 + if pressed { 1.0 } else { 0.0 },
            rect.y + (rect.h - s) * 0.5 + if pressed { 1.0 } else { 0.0 },
            s,
            tint,
        );
        clicked
    }

    /// Octagonal pixel button used by the radial menu.
    pub fn oct_button(&mut self, rect: Rect, icon: &str, lines: &[&str], enabled: bool) -> bool {
        let inside = rect.contains(self.input.mouse);
        let hovered = enabled && inside && !self.click_consumed;
        let clicked = self.press_in_enabled(rect, enabled);
        if clicked {
            log::debug!(
                "oct button {:?} clicked at logical ({:.1},{:.1}) rect {:?}",
                lines,
                self.input.mouse.x,
                self.input.mouse.y,
                rect
            );
        }
        if hovered {
            self.hover_hand = true;
        }
        let pressed = hovered && self.input.left_down;
        let off = if pressed {
            1.0
        } else if hovered {
            -1.0
        } else {
            0.0
        };
        let r = Rect::new(rect.x, rect.y + off, rect.w, rect.h);

        // Soft glow / pink halo on hover.
        if hovered {
            draw_octagon(
                &Rect::new(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0),
                10.0,
                with_alpha(C_PINK, 0.55),
            );
        }
        draw_octagon(&r, 8.0, C_BORDER_DARK);
        draw_octagon(
            &Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0),
            7.0,
            if hovered { C_GOLD_BRIGHT } else { C_PURPLE },
        );
        let inner_border = if hovered { C_PINK } else { C_PURPLE_DIM };
        draw_octagon(
            &Rect::new(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h - 4.0),
            6.0,
            inner_border,
        );
        let fill = if pressed {
            C_PANEL_2
        } else if hovered {
            C_PANEL_4
        } else {
            C_PANEL_3
        };
        let fill_r = Rect::new(r.x + 3.0, r.y + 3.0, r.w - 6.0, r.h - 6.0);
        draw_octagon(&fill_r, 5.0, fill);
        // Top pixel highlight.
        draw_rectangle(
            fill_r.x + 9.0,
            fill_r.y + 1.0,
            fill_r.w - 18.0,
            1.0,
            with_alpha(C_LAVENDER, if hovered { 0.35 } else { 0.16 }),
        );

        let icon_y = r.y + 8.0 + off; // icon already shifted via r
        self.icon_center(
            icon,
            r.x + r.w * 0.5,
            icon_y + 8.0,
            17.0,
            if hovered { C_GOLD_BRIGHT } else { C_LAVENDER },
        );
        let text_color = if hovered { C_GOLD_BRIGHT } else { C_TEXT };
        let lh = 10.0;
        let total = lines.len() as f32 * lh;
        let mut ty = r.y + 28.0 + ((26.0 - total) * 0.5) + 1.0;
        for line in lines {
            let (sz, shown) = self.fit_label(FontKind::LabelBold, 8, 7, line, r.w - 6.0);
            let tw = self.text_width(FontKind::LabelBold, sz, &shown);
            self.text(
                FontKind::LabelBold,
                sz,
                text_color,
                r.x + (r.w - tw) * 0.5,
                ty,
                &shown,
            );
            ty += lh;
        }
        clicked
    }

    /// Pixel checkbox with optional label. Returns true when clicked.
    pub fn checkbox(&mut self, rect: Rect, checked: bool, label: &str) -> bool {
        let clicked = self.press_in(rect);
        let hovered = rect.contains(self.input.mouse);
        if hovered {
            self.hover_hand = true;
        }
        self.checkbox_visual(
            Rect::new(rect.x, rect.y + ((rect.h - 13.0) * 0.5).floor(), 13.0, 13.0),
            checked,
            hovered,
        );
        if !label.is_empty() {
            let lh = 10.0;
            let ty = rect.y + ((rect.h - lh) * 0.5).floor();
            let shown = self.truncate(FontKind::Label, 10, label, rect.w - 19.0);
            self.text(
                FontKind::Label,
                10,
                if hovered { C_GOLD_BRIGHT } else { C_TEXT },
                rect.x + 18.0,
                ty,
                &shown,
            );
        }
        clicked
    }

    pub fn checkbox_visual(&self, rect: Rect, checked: bool, hovered: bool) {
        let border = if checked {
            C_GOLD
        } else if hovered {
            C_PINK
        } else {
            C_PURPLE
        };
        let (x, y) = (rect.x.round(), rect.y.round());
        draw_rectangle(x, y, rect.w, rect.h, C_BORDER_DARK);
        let inner = Rect::new(x + 1.0, y + 1.0, rect.w - 2.0, rect.h - 2.0);
        frame(inner, border, 1.0);
        if inner.w > 4.0 && inner.h > 4.0 {
            let fill = if checked { C_PURPLE_DIM } else { C_INSET };
            draw_rectangle(
                inner.x + 1.0,
                inner.y + 1.0,
                inner.w - 2.0,
                inner.h - 2.0,
                fill,
            );
        }
        if checked {
            self.icon("check", x + 1.0, y + 1.0, rect.w - 2.0, C_GOLD_BRIGHT);
        }
    }

    /// Cycle selector: `prev` / value / `next`. Returns `Some(delta)` when
    /// the user pressed the left (-1) or right (+1) zone (middle cycles +1).
    pub fn cycle_selector(&mut self, rect: Rect, value: &str, enabled: bool) -> Option<i32> {
        let hovered = enabled && rect.contains(self.input.mouse);
        let press = self.press_in_enabled(rect, enabled);
        if hovered {
            self.hover_hand = true;
        }
        let pal = BtnStyle::Normal.palette(hovered, false, enabled);
        draw_button_box(self, rect, &pal, false);
        let arrow_color = if enabled { C_GOLD_BRIGHT } else { C_DIM };
        self.icon(
            "prev",
            rect.x + 4.0,
            rect.y + (rect.h - 11.0) * 0.5,
            11.0,
            arrow_color,
        );
        self.icon(
            "next",
            rect.x + rect.w - 15.0,
            rect.y + (rect.h - 11.0) * 0.5,
            11.0,
            arrow_color,
        );
        let shown = self.truncate(FontKind::Label, 10, value, rect.w - 38.0);
        let tw = self.text_width(FontKind::Label, 10, &shown);
        let tc = if enabled { C_TEXT } else { C_MUTED };
        self.text(
            FontKind::Label,
            10,
            tc,
            rect.x + (rect.w - tw) * 0.5,
            rect.y + ((rect.h - 10.0) * 0.5).floor(),
            &shown,
        );
        if press {
            if self.input.mouse.x < rect.x + 18.0 {
                Some(-1)
            } else {
                Some(1)
            }
        } else {
            None
        }
    }

    /// Slider with − / + buttons and a clickable track. Returns true when the
    /// value changed (and writes the new value into `value`).
    pub fn slider(&mut self, rect: Rect, value: &mut f32) -> bool {
        let mut changed = false;
        let btn = 15.0;
        let minus = Rect::new(rect.x, rect.y, btn, rect.h);
        let plus = Rect::new(rect.x + rect.w - btn, rect.y, btn, rect.h);
        let track = Rect::new(
            rect.x + btn + 4.0,
            rect.y + rect.h * 0.5 - 3.0,
            rect.w - btn * 2.0 - 8.0,
            6.0,
        );
        if self.button(minus, "-", None, BtnStyle::Normal, true) {
            *value = (*value - 0.05).clamp(0.0, 1.0);
            changed = true;
        }
        if self.button(plus, "+", None, BtnStyle::Normal, true) {
            *value = (*value + 0.05).clamp(0.0, 1.0);
            changed = true;
        }
        let hit = Rect::new(track.x - 2.0, rect.y, track.w + 4.0, rect.h);
        if self.press_in(hit) {
            let t = ((self.input.mouse.x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0);
            *value = t;
            changed = true;
        }
        if hit.contains(self.input.mouse) {
            self.hover_hand = true;
        }
        // Track.
        draw_rectangle(track.x, track.y, track.w, track.h, C_INSET);
        draw_rectangle(track.x, track.y, track.w, 1.0, C_BORDER_DARK);
        let fill_w = (track.w * value.clamp(0.0, 1.0)).round();
        if fill_w > 0.0 {
            draw_rectangle(track.x, track.y + 1.0, fill_w, track.h - 2.0, C_PURPLE);
            draw_rectangle(track.x, track.y + 1.0, fill_w, 1.0, C_PINK);
        }
        let kx = track.x + (track.w * value.clamp(0.0, 1.0)).clamp(0.0, track.w);
        draw_rectangle(
            (kx - 3.0).round(),
            track.y - 4.0,
            6.0,
            track.h + 8.0,
            C_BORDER_DARK,
        );
        draw_rectangle(
            (kx - 2.0).round(),
            track.y - 3.0,
            4.0,
            track.h + 6.0,
            C_GOLD,
        );
        draw_rectangle((kx - 2.0).round(), track.y - 3.0, 4.0, 1.0, C_GOLD_BRIGHT);
        changed
    }

    /// Thin 1px divider.
    pub fn divider(&self, x: f32, y: f32, w: f32) {
        draw_rectangle(x, y, w, 1.0, C_PURPLE_DIM);
        draw_rectangle(x, y + 1.0, w, 1.0, with_alpha(C_BORDER_DARK, 0.8));
    }

    /// Dark inset box used behind editable text and lists.
    pub fn inset(&self, rect: Rect) {
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, C_INSET);
        draw_rectangle(rect.x, rect.y, rect.w, 1.0, C_BORDER_DARK);
        draw_rectangle(rect.x, rect.y, 1.0, rect.h, C_BORDER_DARK);
        draw_rectangle(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0, C_PURPLE_DIM);
        draw_rectangle(rect.x + rect.w - 1.0, rect.y, 1.0, rect.h, C_PURPLE_DIM);
    }

    /// Small pill used for badges/tags.
    pub fn badge(&self, x: f32, y: f32, text: &str, bg: Color, fg: Color) -> f32 {
        let w = self.text_width(FontKind::Label, 9, text) + 8.0;
        draw_rectangle(x, y, w, 13.0, C_BORDER_DARK);
        draw_rectangle(x + 1.0, y + 1.0, w - 2.0, 11.0, bg);
        self.text(FontKind::Label, 9, fg, x + 4.0, y + 2.0, text);
        w
    }
}

/// Shared button color set.
pub struct BtnPalette {
    pub fill: Color,
    pub fill_hover: Color,
    pub fill_press: Color,
    pub border: Color,
    pub border_hover: Color,
    pub text: Color,
}

/// Visual style of a standard button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnStyle {
    /// Dark indigo with purple border.
    Normal,
    /// Violet fill with pink border.
    Primary,
    /// Warm gold accent (confirm / create).
    Gold,
    /// Dark red with red border (destructive).
    Danger,
    /// Inactive tab.
    Tab,
    /// Active tab.
    TabActive,
    /// Borderless until hovered.
    Ghost,
}

impl BtnStyle {
    pub fn palette(self, hovered: bool, pressed: bool, enabled: bool) -> BtnPalette {
        let (fill, fill_hover, fill_press, border, border_hover, text) = match self {
            BtnStyle::Normal => (C_PANEL_3, C_PANEL_4, C_PANEL_2, C_PURPLE, C_GOLD, C_TEXT),
            BtnStyle::Primary => (
                Color::from_hex(0x6038c8),
                Color::from_hex(0x7448e0),
                Color::from_hex(0x4a2aa8),
                C_PINK,
                C_GOLD_BRIGHT,
                C_TEXT,
            ),
            BtnStyle::Gold => (
                Color::from_hex(0xe0a23c),
                Color::from_hex(0xffc861),
                Color::from_hex(0xb47a2a),
                C_GOLD_BRIGHT,
                Color::from_hex(0xfff3c4),
                Color::from_hex(0x1b1030),
            ),
            BtnStyle::Danger => (
                C_RED_DARK,
                Color::from_hex(0x6e2438),
                Color::from_hex(0x38121e),
                C_RED,
                C_GOLD_BRIGHT,
                Color::from_hex(0xffd9de),
            ),
            BtnStyle::Tab => (C_PANEL, C_PANEL_2, C_PANEL, C_PURPLE_DIM, C_PURPLE, C_MUTED),
            BtnStyle::TabActive => (
                C_PANEL_3,
                C_PANEL_4,
                C_PANEL_3,
                C_GOLD,
                C_GOLD_BRIGHT,
                C_GOLD_BRIGHT,
            ),
            BtnStyle::Ghost => (C_PANEL, C_PANEL_2, C_PANEL, C_PANEL, C_PURPLE, C_LAVENDER),
        };
        if !enabled {
            return BtnPalette {
                fill: C_PANEL_2,
                fill_hover: C_PANEL_2,
                fill_press: C_PANEL_2,
                border: C_PURPLE_DIM,
                border_hover: C_PURPLE_DIM,
                text: C_DIM,
            };
        }
        BtnPalette {
            fill: if pressed {
                fill_press
            } else if hovered {
                fill_hover
            } else {
                fill
            },
            fill_hover,
            fill_press,
            border: if hovered { border_hover } else { border },
            border_hover,
            text,
        }
    }
}

fn draw_button_box(ui: &Ui, rect: Rect, pal: &BtnPalette, pressed: bool) {
    let (x, y) = (rect.x.round(), rect.y.round());
    let (w, h) = (rect.w.round(), rect.h);
    if pal.border.a > 0.0 {
        draw_rectangle(x, y, w, h, pal.border);
        draw_rectangle(x + 1.0, y + 1.0, w - 2.0, h - 2.0, pal.fill);
    } else {
        draw_rectangle(x, y, w, h, pal.fill);
    }
    // Bevel: light top/left, dark bottom/right.
    if pal.border.a > 0.0 {
        draw_rectangle(
            x + 1.0,
            y + 1.0,
            w - 2.0,
            1.0,
            with_alpha(C_TEXT, if pressed { 0.08 } else { 0.28 }),
        );
        draw_rectangle(x + 1.0, y + 1.0, 1.0, h - 2.0, with_alpha(C_TEXT, 0.14));
        draw_rectangle(
            x + 1.0,
            y + h - 2.0,
            w - 2.0,
            1.0,
            Color::new(0.0, 0.0, 0.0, 0.35),
        );
        draw_rectangle(
            x + w - 2.0,
            y + 1.0,
            1.0,
            h - 2.0,
            Color::new(0.0, 0.0, 0.0, 0.25),
        );
    }
    let _ = ui;
}

pub fn draw_bevel_button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    icon: Option<&str>,
    pal: &BtnPalette,
    pressed: bool,
    text_size: u16,
) {
    draw_button_box(ui, rect, pal, pressed);
    let off = if pressed { 1.0 } else { 0.0 };
    let icon_w = if icon.is_some() { 14.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() {
        4.0
    } else {
        0.0
    };
    let avail = (rect.w - 10.0 - icon_w - gap).max(6.0);
    // Slightly smaller fonts are allowed on short buttons; the label shrinks
    // down to 7 px before `..` truncation is ever used.
    let base_size = text_size.min((rect.h - 4.0).max(7.0) as u16).max(7);
    let (font_size, shown) = if label.is_empty() {
        (base_size, String::new())
    } else {
        ui.fit_label(FontKind::Label, base_size, 7, label, avail)
    };
    let text_w = if label.is_empty() {
        0.0
    } else {
        ui.text_width(FontKind::Label, font_size, &shown)
    };
    let total = icon_w + gap + text_w;
    let mut cx = rect.x + (rect.w - total) * 0.5 + off;
    let cy = rect.y + ((rect.h - 14.0) * 0.5).floor() + off;
    if let Some(icon_name) = icon {
        ui.icon(
            icon_name,
            cx.round(),
            cy,
            14.0,
            Color::new(1.0, 1.0, 1.0, 1.0),
        );
        cx += icon_w + gap;
    }
    if !label.is_empty() {
        let ty = rect.y + ((rect.h - font_size as f32) * 0.5).floor() + off;
        ui.text(FontKind::Label, font_size, pal.text, cx.round(), ty, &shown);
    }
}

// ---------------------------------------------------------------------------
// Pixel primitives
// ---------------------------------------------------------------------------

/// Fill a rectangle with pixel-snapped origin.
pub fn fill(rect: Rect, color: Color) {
    draw_rectangle(rect.x.round(), rect.y.round(), rect.w, rect.h, color);
}

/// 1px (or `t`px) outline inside `rect`.
pub fn frame(rect: Rect, color: Color, t: f32) {
    let r = Rect::new(rect.x.round(), rect.y.round(), rect.w, rect.h);
    draw_rectangle(r.x, r.y, r.w, t, color);
    draw_rectangle(r.x, r.y + r.h - t, r.w, t, color);
    draw_rectangle(r.x, r.y, t, r.h, color);
    draw_rectangle(r.x + r.w - t, r.y, t, r.h, color);
}

/// Five horizontal bands that form a pixel octagon with diagonal corners cut
/// by `cut` pixels.
pub fn oct_bands(rect: Rect, cut: f32) -> [Rect; 5] {
    let c = cut.max(2.0).min(rect.w * 0.45).min(rect.h * 0.45);
    let s1 = (c * 0.5).floor();
    let x = rect.x.round();
    let y = rect.y.round();
    [
        Rect::new(x + c, y, rect.w - 2.0 * c, s1),
        Rect::new(x + s1, y + s1, rect.w - 2.0 * s1, s1),
        Rect::new(x, y + 2.0 * s1, rect.w, rect.h - 4.0 * s1),
        Rect::new(x + s1, y + rect.h - 2.0 * s1, rect.w - 2.0 * s1, s1),
        Rect::new(x + c, y + rect.h - s1, rect.w - 2.0 * c, s1),
    ]
}

/// Fill a pixel octagon.
pub fn draw_octagon(rect: &Rect, cut: f32, color: Color) {
    for band in oct_bands(*rect, cut) {
        if band.w > 0.0 && band.h > 0.0 {
            draw_rectangle(band.x, band.y, band.w, band.h, color);
        }
    }
}

/// 1px Bresenham pixel line. Returns every plotted pixel (useful for tests).
pub fn pixel_line_points(x1: i32, y1: i32, x2: i32, y2: i32) -> Vec<(i32, i32)> {
    let mut pts = Vec::new();
    let dx = (x2 - x1).abs();
    let dy = -(y2 - y1).abs();
    let sx = if x1 < x2 { 1 } else { -1 };
    let sy = if y1 < y2 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x1, y1);
    loop {
        pts.push((x, y));
        if x == x2 && y == y2 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    pts
}

/// Draw a pixel-perfect 1px line (or 2px when `thick` is true).
pub fn pixel_line(x1: f32, y1: f32, x2: f32, y2: f32, color: Color, thick: bool) {
    for (x, y) in pixel_line_points(
        x1.round() as i32,
        y1.round() as i32,
        x2.round() as i32,
        y2.round() as i32,
    ) {
        let (xf, yf) = (x as f32, y as f32);
        draw_rectangle(xf, yf, 1.0, 1.0, color);
        if thick {
            draw_rectangle(xf + 1.0, yf, 1.0, 1.0, color);
        }
    }
}

/// Dashed pixel line (every other pixel) for faint orbit hints.
pub fn dotted_line(x1: f32, y1: f32, x2: f32, y2: f32, color: Color) {
    let mut pts = pixel_line_points(
        x1.round() as i32,
        y1.round() as i32,
        x2.round() as i32,
        y2.round() as i32,
    );
    pts.retain(|(x, y)| (x + y) % 2 == 0);
    for (x, y) in pts {
        draw_rectangle(x as f32, y as f32, 1.0, 1.0, color);
    }
}

// ---------------------------------------------------------------------------
// Text field widget
// ---------------------------------------------------------------------------

/// Visual parameters for a text field.
#[derive(Clone, Copy, Debug)]
pub struct FieldStyle {
    pub font: FontKind,
    pub size: u16,
    pub text: Color,
    pub placeholder: Color,
    pub line_h: f32,
    pub pad: f32,
}

impl Default for FieldStyle {
    fn default() -> Self {
        FieldStyle {
            font: FontKind::Label,
            size: 10,
            text: C_TEXT,
            placeholder: C_DIM,
            line_h: 15.0,
            pad: 5.0,
        }
    }
}

impl FieldStyle {
    pub fn body() -> Self {
        FieldStyle {
            font: FontKind::Body,
            size: 13,
            text: C_TEXT,
            placeholder: C_DIM,
            line_h: 15.0,
            pad: 5.0,
        }
    }

    pub fn heading() -> Self {
        FieldStyle {
            font: FontKind::LabelBold,
            size: 11,
            text: C_TEXT,
            placeholder: C_DIM,
            line_h: 14.0,
            pad: 5.0,
        }
    }
}

/// A wrapped visual line of a multiline text edit (byte range in `text`).
#[derive(Clone, Debug, PartialEq)]
pub struct EditLine {
    pub start: usize,
    pub end: usize,
}

/// Break the text into wrapped visual lines (byte ranges, excluding newlines).
pub fn layout_edit_lines(
    ui: &Ui,
    edit: &TextEdit,
    style: &FieldStyle,
    wrap_w: f32,
) -> Vec<EditLine> {
    if !edit.multiline {
        return vec![EditLine {
            start: 0,
            end: edit.text.len(),
        }];
    }
    let mut lines = Vec::new();
    let graph_w = |s: &str| -> f32 {
        if edit.mask {
            let n = s.chars().count() as f32;
            n * ui.text_width(style.font, style.size, "M")
        } else {
            ui.text_width(style.font, style.size, s)
        }
    };
    let mut line_start = 0usize;
    for logical in edit.text.split('\n') {
        let line_end = line_start + logical.len();
        let mut chunk_start = line_start;
        let mut chunk = String::new();
        for (off, ch) in logical.char_indices() {
            let mut test = chunk.clone();
            test.push(ch);
            if graph_w(&test) > wrap_w && !chunk.is_empty() {
                let abs = line_start + off;
                // Prefer breaking after the last space so words stay intact.
                let mut keep = 0usize;
                if let Some(sp) = chunk.rfind(' ') {
                    if chunk[..sp].chars().any(|c| c != ' ') {
                        keep = sp + 1;
                    }
                }
                let break_abs = abs - (chunk.len() - keep);
                lines.push(EditLine {
                    start: chunk_start,
                    end: break_abs,
                });
                chunk = chunk[keep..].to_string();
                chunk_start = break_abs;
            }
            chunk.push(ch);
        }
        lines.push(EditLine {
            start: chunk_start,
            end: line_end,
        });
        line_start = line_end + 1;
    }
    if lines.is_empty() {
        lines.push(EditLine { start: 0, end: 0 });
    }
    lines
}

/// Display string for an edit (masks characters with bullets when masked).
fn display_slice(edit: &TextEdit, start: usize, end: usize) -> String {
    let slice = &edit.text[start..end];
    if edit.mask {
        slice.chars().map(|_| '*').collect()
    } else {
        slice.to_string()
    }
}

/// Prefix width up to byte `pos` inside the display text.
fn display_prefix_width(
    ui: &Ui,
    edit: &TextEdit,
    start: usize,
    pos: usize,
    style: &FieldStyle,
) -> f32 {
    let s = display_slice(edit, start, pos);
    ui.text_width(style.font, style.size, &s)
}

/// Response of a text field widget for one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldOut {
    pub changed: bool,
    pub submitted: bool,
    pub focused: bool,
}

/// Single-line or multiline text field. Handles focus, caret placement by
/// click, keyboard editing and vertical/horizontal scroll keeping the caret
/// visible.
#[allow(clippy::too_many_arguments)]
pub fn text_field(
    ui: &mut Ui,
    edit: &mut TextEdit,
    focus: &mut Option<u64>,
    id: u64,
    rect: Rect,
    placeholder: &str,
    style: &FieldStyle,
    enabled: bool,
) -> FieldOut {
    let mut out = FieldOut::default();
    let inside = rect.contains(ui.input.mouse);
    let mut focused = *focus == Some(id);
    let clicked = enabled && ui.input.left_pressed && inside && !ui.click_consumed;
    if clicked {
        log::debug!(
            "text field {id} focused at logical ({:.1},{:.1})",
            ui.input.mouse.x,
            ui.input.mouse.y
        );
    }
    let caret_before = edit.cursor;
    let len_before = edit.text.len();
    let mut caret_activity = clicked;
    if clicked {
        ui.click_consumed = true;
        ui.click_this_frame = true;
        *focus = Some(id);
        focused = true;
        edit.blink = 0.0;
        place_caret(ui, edit, style, rect, ui.input.mouse);
    } else if focused && ui.input.left_pressed && !inside {
        *focus = None;
        focused = false;
    }
    if enabled && inside {
        ui.hover_hand = true;
    }
    if focused && enabled {
        let res = edit.handle(ui.input);
        out.changed = res.changed;
        out.submitted = res.submitted;
        edit.blink += ui.dt;
        if edit.cursor != caret_before || edit.text.len() != len_before {
            caret_activity = true;
        }
        if res.submitted {
            *focus = None;
            focused = false;
        }
    } else if !focused {
        edit.blink = 0.0;
    }
    out.focused = focused;
    // Mouse wheel scrolls multiline fields without snapping back to the caret.
    if enabled && inside && edit.multiline && ui.input.wheel != 0.0 {
        edit.scroll = (edit.scroll - ui.input.wheel * 28.0).max(0.0);
        ui.wheel_consumed = true;
    }

    // Background / border.
    let border = if focused {
        C_GOLD
    } else if inside && enabled {
        C_PINK
    } else {
        C_PURPLE_DIM
    };
    draw_rectangle(rect.x, rect.y, rect.w, rect.h, C_BORDER_DARK);
    draw_rectangle(
        rect.x + 1.0,
        rect.y + 1.0,
        rect.w - 2.0,
        rect.h - 2.0,
        border,
    );
    draw_rectangle(
        rect.x + 2.0,
        rect.y + 2.0,
        rect.w - 4.0,
        rect.h - 4.0,
        C_INSET,
    );

    let inner_x = rect.x + 2.0 + style.pad;
    let inner_y = rect.y + 2.0 + style.pad * 0.5;
    let inner_w = rect.w - 4.0 - style.pad * 2.0;
    let inner_h = rect.h - 4.0 - style.pad;

    if edit.is_empty() && !focused {
        let shown = ui.truncate(style.font, style.size, placeholder, inner_w);
        let py = if edit.multiline {
            inner_y
        } else {
            inner_y + ((inner_h - style.size as f32) * 0.5).floor().max(0.0)
        };
        ui.text(
            style.font,
            style.size,
            style.placeholder,
            inner_x,
            py,
            &shown,
        );
        return out;
    }

    let show_caret = focused && (edit.blink % 1.0) < 0.55;
    let caret_color = C_GOLD_BRIGHT;

    if !edit.multiline {
        // Single line: horizontal scroll keeps caret visible.
        let total_w = display_prefix_width(ui, edit, 0, edit.text.len(), style);
        let caret_x = display_prefix_width(ui, edit, 0, edit.cursor.min(edit.text.len()), style);
        let mut scroll = edit.scroll;
        if focused && caret_activity {
            if caret_x - scroll > inner_w - 3.0 {
                scroll = caret_x - inner_w + 3.0;
            }
            if caret_x - scroll < 0.0 {
                scroll = caret_x;
            }
        }
        scroll = scroll.clamp(0.0, (total_w - inner_w).max(0.0));
        edit.scroll = scroll;
        let ty = inner_y + ((inner_h - style.size as f32) * 0.5).floor().max(0.0);
        // Draw only the fully visible part of the string.
        for (idx, ch) in edit.text.char_indices() {
            let next = idx + ch.len_utf8();
            let x0 = display_prefix_width(ui, edit, 0, idx, style) - scroll;
            let x1 = display_prefix_width(ui, edit, 0, next, style) - scroll;
            if x1 > inner_w + 0.01 {
                break;
            }
            if x1 <= 0.0 || x0 < -0.5 {
                continue;
            }
            let s = display_slice(edit, idx, next);
            ui.text(style.font, style.size, style.text, inner_x + x0, ty, &s);
        }
        if show_caret {
            let cx = inner_x + caret_x - scroll;
            if cx >= inner_x - 1.0 && cx <= inner_x + inner_w + 1.0 {
                draw_rectangle(cx.round(), rect.y + 4.0, 1.5, rect.h - 8.0, caret_color);
            }
        }
    } else {
        // Multiline: wrap into visual lines and scroll vertically.
        let lines = layout_edit_lines(ui, edit, style, inner_w);
        let content_h = lines.len() as f32 * style.line_h;
        // Caret line.
        let mut caret_line = 0usize;
        for (i, l) in lines.iter().enumerate() {
            if edit.cursor >= l.start && edit.cursor <= l.end {
                caret_line = i;
                break;
            }
        }
        let mut scroll = edit.scroll;
        if focused && caret_activity {
            let top = caret_line as f32 * style.line_h;
            if top - scroll < 0.0 {
                scroll = top;
            }
            if top + style.line_h - scroll > inner_h + 0.01 {
                scroll = top + style.line_h - inner_h;
            }
        }
        scroll = scroll.clamp(0.0, (content_h - inner_h).max(0.0));
        edit.scroll = scroll;
        for (i, line) in lines.iter().enumerate() {
            let ly = inner_y + i as f32 * style.line_h - scroll;
            if ly < inner_y - 0.5 || ly + style.line_h > inner_y + inner_h + 0.5 {
                continue;
            }
            let s = display_slice(edit, line.start, line.end);
            ui.text(style.font, style.size, style.text, inner_x, ly + 1.0, &s);
        }
        if show_caret {
            if let Some(line) = lines.get(caret_line) {
                let ly = inner_y + caret_line as f32 * style.line_h - scroll;
                if ly >= inner_y - 0.5 && ly + style.line_h <= inner_y + inner_h + 0.5 {
                    let cx = inner_x
                        + display_prefix_width(
                            ui,
                            edit,
                            line.start,
                            edit.cursor.clamp(line.start, line.end),
                            style,
                        );
                    draw_rectangle(cx.round(), ly + 2.0, 1.5, style.line_h - 3.0, caret_color);
                }
            }
        }
        // Tiny scrollbar.
        if content_h > inner_h + 0.5 {
            let track_h = inner_h;
            let thumb_h = ((inner_h / content_h) * inner_h).clamp(8.0, inner_h);
            let max_s = (content_h - inner_h).max(0.001);
            let ty = inner_y + (scroll / max_s) * (track_h - thumb_h);
            draw_rectangle(
                rect.x + rect.w - 5.0,
                inner_y,
                2.0,
                track_h,
                with_alpha(C_PURPLE_DIM, 0.4),
            );
            draw_rectangle(
                rect.x + rect.w - 5.0,
                ty.round(),
                2.0,
                thumb_h.round(),
                C_GOLD,
            );
        }
    }
    out
}

/// Place the caret at the position closest to the mouse click.
fn place_caret(ui: &Ui, edit: &mut TextEdit, style: &FieldStyle, rect: Rect, mouse: Vec2) {
    let inner_x = rect.x + 2.0 + style.pad;
    let inner_w = rect.w - 4.0 - style.pad * 2.0;
    let inner_y = rect.y + 2.0 + style.pad * 0.5;
    let inner_h = rect.h - 4.0 - style.pad;
    if !edit.multiline {
        let mx = mouse.x - inner_x + edit.scroll;
        let mut best = 0usize;
        let mut best_d = f32::MAX;
        for (idx, _) in edit
            .text
            .char_indices()
            .chain(std::iter::once((edit.text.len(), ' ')))
        {
            let w = display_prefix_width(ui, edit, 0, idx, style);
            let d = (w - mx).abs();
            if d < best_d {
                best_d = d;
                best = idx;
            }
        }
        edit.cursor = best;
        return;
    }
    let lines = layout_edit_lines(ui, edit, style, inner_w);
    let content_h = lines.len() as f32 * style.line_h;
    let max_scroll = (content_h - inner_h).max(0.0);
    let scroll = edit.scroll.clamp(0.0, max_scroll);
    let rel_y = mouse.y - inner_y + scroll;
    let mut line_idx = (rel_y / style.line_h).floor().max(0.0) as usize;
    if line_idx >= lines.len() {
        line_idx = lines.len().saturating_sub(1);
    }
    let line = &lines[line_idx];
    let mx = mouse.x - inner_x;
    let mut best = line.start;
    let mut best_d = f32::MAX;
    for idx in (line.start..=line.end)
        .filter(|i| edit.text.is_char_boundary(*i))
        .chain(std::iter::once(line.end))
    {
        let w = display_prefix_width(ui, edit, line.start, idx, style);
        let d = (w - mx).abs();
        if d < best_d {
            best_d = d;
            best = idx;
        }
    }
    edit.cursor = best;
    edit.blink = 0.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_helpers_mix_and_alpha() {
        let a = with_alpha(C_GOLD, 0.5);
        assert!((a.a - 0.5).abs() < 1e-6);
        let m = mix(C_BORDER_DARK, C_TEXT, 0.5);
        assert!((m.r - (C_BORDER_DARK.r + C_TEXT.r) * 0.5).abs() < 1e-4);
        // t is clamped.
        assert_eq!(mix(C_BLACK, C_TEXT, 2.0).r, C_TEXT.r);
    }

    #[test]
    fn octagon_bands_stay_inside_rect() {
        let r = Rect::new(10.0, 20.0, 64.0, 54.0);
        let bands = oct_bands(r, 8.0);
        let mut total_w = 0.0;
        for b in bands {
            assert!(b.x >= r.x && b.x + b.w <= r.x + r.w + 0.01);
            assert!(b.y >= r.y && b.y + b.h <= r.y + r.h + 0.01);
            total_w += b.w * b.h;
        }
        assert!(
            total_w > 64.0 * 54.0 * 0.75,
            "octagon keeps most of the area"
        );
        assert!(total_w < 64.0 * 54.0);
        // Degenerate rects never panic.
        let tiny = oct_bands(Rect::new(0.0, 0.0, 4.0, 4.0), 8.0);
        assert_eq!(tiny.len(), 5);
    }

    #[test]
    fn pixel_line_is_connected_and_inclusive() {
        let pts = pixel_line_points(0, 0, 5, 3);
        assert_eq!(pts.first(), Some(&(0, 0)));
        assert_eq!(pts.last(), Some(&(5, 3)));
        for w in pts.windows(2) {
            let dx = (w[1].0 - w[0].0).abs();
            let dy = (w[1].1 - w[0].1).abs();
            assert!(dx <= 1 && dy <= 1 && dx + dy >= 1);
        }
        let single = pixel_line_points(3, 3, 3, 3);
        assert_eq!(single, vec![(3, 3)]);
        let rev = pixel_line_points(5, 3, 0, 0);
        assert_eq!(rev.first(), Some(&(5, 3)));
        assert_eq!(rev.last(), Some(&(0, 0)));
    }

    #[test]
    fn button_styles_have_distinct_disabled_palette() {
        let normal = BtnStyle::Normal.palette(false, false, true);
        let hover = BtnStyle::Normal.palette(true, false, true);
        let press = BtnStyle::Normal.palette(true, true, true);
        assert_ne!(normal.fill, hover.fill);
        assert_ne!(hover.fill, press.fill);
        assert_ne!(normal.border, hover.border);
        assert_eq!(hover.border, normal.border_hover);
        let dis = BtnStyle::Gold.palette(true, true, false);
        assert_eq!(dis.text, C_DIM);
        assert_eq!(dis.fill, C_PANEL_2);
    }
}
