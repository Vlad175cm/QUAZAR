//! Visual language for QUAZAR: black glass, warm gold accents, custom vector
//! icons, animated window entrance and tracked (letter-spaced) typography.

use std::f32::consts::TAU;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shadow, Shape, Stroke,
    StrokeKind, Ui, Vec2,
};

/// Warm gold accent (#F6C177).
pub const GOLD: Color32 = Color32::from_rgb(0xF6, 0xC1, 0x77);
/// Bright gold for hovered/active states.
pub const GOLD_BRIGHT: Color32 = Color32::from_rgb(0xFF, 0xE2, 0xB8);
/// Soft warm white body text (#ECE7DD).
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xE7, 0xDD);
/// Muted lavender-grey secondary text (#9A97A8).
pub const MUTED: Color32 = Color32::from_rgb(0x9A, 0x97, 0xA8);
/// Soft red for errors (#FF6B6B).
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);
/// Soft green for success (#8FE3B0).
pub const SUCCESS: Color32 = Color32::from_rgb(0x8F, 0xE3, 0xB0);
/// Primary text on gold buttons.
pub const ON_GOLD: Color32 = Color32::from_rgb(24, 18, 10);

/// Glass window fill rgba(10, 12, 22, 244) — mostly opaque for readability.
pub fn glass_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(10, 12, 22, 244)
}

/// Slightly lighter glass for floating rows/inputs.
pub fn glass_light() -> Color32 {
    Color32::from_rgba_unmultiplied(18, 21, 34, 210)
}

/// Deep input background.
pub fn input_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(6, 8, 15, 225)
}

/// Hairline stroke colour rgba(255, 205, 130, 55).
pub fn hairline() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 205, 130, 55)
}

/// Gold with custom alpha (`0..=1`).
pub fn gold_alpha(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(246, 193, 119, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Copy of a color with custom alpha (`0..=1`).
pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Standard translucent glass frame used by every floating window.
pub fn glass_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(glass_fill())
        .stroke(Stroke::new(1.0_f32, hairline()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(16))
        .shadow(Shadow {
            offset: [0, 6],
            blur: 26,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0, 0, 0, 110),
        })
}

/// Compact pill frame (toasts, hint chips).
pub fn pill_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(10, 12, 22, 228))
        .stroke(Stroke::new(1.0_f32, hairline()))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(egui::Margin::symmetric(16, 8))
        .shadow(Shadow {
            offset: [0, 4],
            blur: 18,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0, 0, 0, 100),
        })
}

/// Small chip/badge frame.
pub fn chip_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(246, 193, 119, 22))
        .stroke(Stroke::new(1.0_f32, gold_alpha(0.35)))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(8, 2))
}

/// Primary gold button.
pub fn primary_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.into())
            .color(ON_GOLD)
            .strong()
            .size(14.0),
    )
    .fill(GOLD)
    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(255, 224, 170)))
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(0.0, 30.0))
}

/// Subtle secondary button.
pub fn ghost_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.into()).color(TEXT).size(13.5))
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 10))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 34),
        ))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 28.0))
}

/// Muted small section heading used inside windows.
pub fn section_heading(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(text.to_ascii_uppercase())
            .color(GOLD)
            .size(11.0)
            .strong(),
    );
    ui.add_space(2.0);
}

/// Small muted hint text.
pub fn hint_text(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).color(MUTED).size(11.5));
}

/// Animation progress `0..=1` over `DURATION` seconds (instant with reduce motion).
pub const WINDOW_FADE: f32 = 0.225;

pub fn anim_alpha(
    now: std::time::Instant,
    opened_at: std::time::Instant,
    reduce_motion: bool,
) -> f32 {
    if reduce_motion {
        return 1.0;
    }
    let elapsed = now.saturating_duration_since(opened_at).as_secs_f32();
    (elapsed / WINDOW_FADE).clamp(0.0, 1.0)
}

/// Apply the QUAZAR dark style to an egui context.
pub fn configure_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(4, 5, 9);
    visuals.window_fill = glass_fill();
    visuals.window_stroke = Stroke::new(1.0_f32, hairline());
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.extreme_bg_color = input_fill();
    visuals.faint_bg_color = Color32::from_rgba_unmultiplied(255, 255, 255, 8);
    visuals.code_bg_color = Color32::from_rgba_unmultiplied(4, 6, 12, 220);
    visuals.selection.bg_fill = Color32::from_rgb(116, 82, 40);
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(255, 224, 176));
    visuals.hyperlink_color = GOLD;
    visuals.override_text_color = Some(TEXT);
    visuals.error_fg_color = DANGER;
    visuals.warn_fg_color = GOLD;
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgba_unmultiplied(10, 12, 22, 200);
    visuals.widgets.noninteractive.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 20));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 12);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 12);
    visuals.widgets.inactive.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 205, 130, 40));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(246, 193, 119, 36);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(246, 193, 119, 36);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, gold_alpha(0.7));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.bg_fill = Color32::from_rgba_unmultiplied(246, 193, 119, 64);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgba_unmultiplied(246, 193, 119, 64);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, GOLD);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    visuals.widgets.open.bg_fill = Color32::from_rgba_unmultiplied(246, 193, 119, 30);
    visuals.widgets.open.weak_bg_fill = Color32::from_rgba_unmultiplied(246, 193, 119, 30);
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, gold_alpha(0.5));
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 26,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, 110),
    };
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = egui::Margin::same(0);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.interact_size.y = 26.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = false;
    style.spacing.scroll.dormant_background_opacity = 0.25;
    style.spacing.scroll.dormant_handle_opacity = 0.35;
    style.spacing.scroll.active_handle_opacity = 0.75;
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::proportional(20.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(11.5));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    ctx.set_style(style);
}

/// Full-window translucent blocker used behind custom drawn overlays so
/// clicks never fall through to the 3D scene.
pub fn alloc_blocker(ui: &mut Ui, rect: Rect, id: egui::Id, sense: Sense) -> egui::Response {
    ui.interact(rect, id, sense)
}

// ---------------------------------------------------------------------------
// Vector icons (drawn with egui shapes — no emoji or icon fonts)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Document,
    Book,
    PlanList,
    CheckSquare,
    CalendarPlus,
    Calendar,
    Search,
    Flag,
    Planet,
    Spark,
    Gear,
    Lock,
    Close,
    ChevronLeft,
    ChevronRight,
}

fn ip(center: Pos2, r: f32, x: f32, y: f32) -> Pos2 {
    Pos2::new(center.x + x * r, center.y + y * r)
}

fn ellipse_points(center: Pos2, r: f32, rx: f32, ry: f32, rot: f32, n: usize) -> Vec<Pos2> {
    let (s, c) = rot.sin_cos();
    (0..=n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            let (ex, ey) = ((a.cos() * rx), (a.sin() * ry));
            let x = ex * c - ey * s;
            let y = ex * s + ey * c;
            Pos2::new(center.x + x * r, center.y + y * r)
        })
        .collect()
}

/// Draw a minimalist vector icon centred at `center` inside radius `r`.
pub fn draw_icon(painter: &Painter, icon: Icon, center: Pos2, r: f32, color: Color32) {
    let w = (r * 0.13).clamp(1.25, 2.2);
    let stroke = Stroke::new(w, color);
    let thin = Stroke::new((w * 0.8).max(1.0), color);
    let cr = CornerRadius::same((r * 0.14) as u8);
    match icon {
        Icon::Document => {
            let rect = Rect::from_min_max(ip(center, r, -0.52, -0.72), ip(center, r, 0.52, 0.72));
            painter.rect_stroke(rect, cr, stroke, StrokeKind::Middle);
            for y in [-0.28, 0.04, 0.36] {
                painter.line_segment([ip(center, r, -0.28, y), ip(center, r, 0.28, y)], thin);
            }
        }
        Icon::Book => {
            let rect = Rect::from_min_max(ip(center, r, -0.56, -0.72), ip(center, r, 0.56, 0.72));
            painter.rect_stroke(rect, cr, stroke, StrokeKind::Middle);
            painter.line_segment(
                [ip(center, r, -0.3, -0.62), ip(center, r, -0.3, 0.62)],
                thin,
            );
            for y in [-0.3, 0.0, 0.3] {
                painter.line_segment([ip(center, r, -0.08, y), ip(center, r, 0.34, y)], thin);
            }
        }
        Icon::PlanList => {
            for (i, y) in [-0.48, 0.0, 0.48].iter().enumerate() {
                painter.circle_stroke(ip(center, r, -0.46, *y), r * 0.1, thin);
                let end = if i == 2 { 0.36 } else { 0.56 };
                painter.line_segment([ip(center, r, -0.2, *y), ip(center, r, end, *y)], thin);
            }
        }
        Icon::CheckSquare => {
            let rect = Rect::from_min_max(ip(center, r, -0.62, -0.62), ip(center, r, 0.62, 0.62));
            painter.rect_stroke(rect, cr, stroke, StrokeKind::Middle);
            let pts = vec![
                ip(center, r, -0.34, 0.02),
                ip(center, r, -0.1, 0.28),
                ip(center, r, 0.38, -0.26),
            ];
            painter.add(Shape::line(pts, stroke));
        }
        Icon::CalendarPlus | Icon::Calendar => {
            let rect = Rect::from_min_max(ip(center, r, -0.64, -0.54), ip(center, r, 0.64, 0.66));
            painter.rect_stroke(rect, cr, stroke, StrokeKind::Middle);
            painter.line_segment(
                [ip(center, r, -0.64, -0.2), ip(center, r, 0.64, -0.2)],
                thin,
            );
            painter.line_segment(
                [ip(center, r, -0.32, -0.72), ip(center, r, -0.32, -0.42)],
                stroke,
            );
            painter.line_segment(
                [ip(center, r, 0.32, -0.72), ip(center, r, 0.32, -0.42)],
                stroke,
            );
            if icon == Icon::CalendarPlus {
                painter.line_segment(
                    [ip(center, r, -0.22, 0.22), ip(center, r, 0.22, 0.22)],
                    stroke,
                );
                painter.line_segment([ip(center, r, 0.0, 0.0), ip(center, r, 0.0, 0.44)], stroke);
            } else {
                for (x, y) in [
                    (-0.32, 0.08),
                    (0.0, 0.08),
                    (0.32, 0.08),
                    (-0.32, 0.38),
                    (0.0, 0.38),
                ] {
                    painter.circle_filled(ip(center, r, x, y), (r * 0.075).max(1.2), color);
                }
            }
        }
        Icon::Search => {
            painter.circle_stroke(ip(center, r, -0.12, -0.12), r * 0.44, stroke);
            painter.line_segment(
                [ip(center, r, 0.22, 0.22), ip(center, r, 0.62, 0.62)],
                stroke,
            );
        }
        Icon::Flag => {
            painter.line_segment(
                [ip(center, r, -0.38, -0.68), ip(center, r, -0.38, 0.68)],
                stroke,
            );
            let pts = vec![
                ip(center, r, -0.38, -0.6),
                ip(center, r, 0.56, -0.36),
                ip(center, r, -0.38, -0.06),
            ];
            painter.add(Shape::convex_polygon(
                pts,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 70),
                stroke,
            ));
        }
        Icon::Planet => {
            painter.circle_stroke(center, r * 0.4, stroke);
            painter.circle_filled(ip(center, r, -0.12, -0.12), r * 0.07, color);
            let ring = ellipse_points(center, r, 0.82, 0.28, -0.38, 28);
            painter.add(Shape::line(ring, thin));
        }
        Icon::Spark => {
            painter.circle_stroke(center, r * 0.28, stroke);
            painter.circle_filled(center, (r * 0.1).max(1.4), color);
            let orbit = ellipse_points(center, r, 0.72, 0.34, -0.5, 28);
            painter.add(Shape::line(orbit, thin));
            painter.circle_filled(ip(center, r, 0.55, -0.42), (r * 0.11).max(1.6), color);
        }
        Icon::Gear => {
            painter.circle_stroke(center, r * 0.32, stroke);
            painter.circle_filled(center, (r * 0.1).max(1.4), color);
            for i in 0..8 {
                let a = i as f32 / 8.0 * TAU + 0.2;
                let (s, c) = a.sin_cos();
                painter.line_segment(
                    [
                        Pos2::new(center.x + c * r * 0.46, center.y + s * r * 0.46),
                        Pos2::new(center.x + c * r * 0.66, center.y + s * r * 0.66),
                    ],
                    stroke,
                );
            }
        }
        Icon::Lock => {
            let body = Rect::from_min_max(ip(center, r, -0.46, -0.02), ip(center, r, 0.46, 0.66));
            painter.rect_stroke(body, cr, stroke, StrokeKind::Middle);
            let arc: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI + i as f32 / 12.0 * std::f32::consts::PI;
                    Pos2::new(
                        center.x + a.cos() * r * 0.3,
                        center.y - 0.04 * r + a.sin() * r * 0.32,
                    )
                })
                .collect();
            painter.add(Shape::line(arc, stroke));
            painter.circle_filled(ip(center, r, 0.0, 0.28), (r * 0.08).max(1.4), color);
        }
        Icon::Close => {
            painter.line_segment([ip(center, r, -0.5, -0.5), ip(center, r, 0.5, 0.5)], stroke);
            painter.line_segment([ip(center, r, 0.5, -0.5), ip(center, r, -0.5, 0.5)], stroke);
        }
        Icon::ChevronLeft => {
            let pts = vec![
                ip(center, r, 0.24, -0.5),
                ip(center, r, -0.26, 0.0),
                ip(center, r, 0.24, 0.5),
            ];
            painter.add(Shape::line(pts, stroke));
        }
        Icon::ChevronRight => {
            let pts = vec![
                ip(center, r, -0.24, -0.5),
                ip(center, r, 0.26, 0.0),
                ip(center, r, -0.24, 0.5),
            ];
            painter.add(Shape::line(pts, stroke));
        }
    }
}

/// Clickable circular icon button (returns the click response plus whether it
/// is hovered). Used by window close buttons and small toolbar controls.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter();
    if hovered {
        painter.circle_filled(
            rect.center(),
            size * 0.5,
            Color32::from_rgba_unmultiplied(246, 193, 119, 32),
        );
    }
    let color = if hovered { GOLD_BRIGHT } else { MUTED };
    draw_icon(painter, icon, rect.center(), size * 0.28, color);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

// ---------------------------------------------------------------------------
// Tracked text (manual letter spacing)
// ---------------------------------------------------------------------------

/// Measure a string drawn with extra letter spacing `tracking` (points).
pub fn tracked_text_size(painter: &Painter, text: &str, font: FontId, tracking: f32) -> Vec2 {
    let mut width = 0.0_f32;
    let mut height = 0.0_f32;
    let mut count = 0usize;
    for ch in text.chars() {
        let galley = painter.layout_no_wrap(ch.to_string(), font.clone(), Color32::WHITE);
        width += galley.size().x;
        height = height.max(galley.size().y);
        count += 1;
    }
    if count > 1 {
        width += tracking * (count - 1) as f32;
    }
    Vec2::new(width, height)
}

/// Paint letter-spaced text. `pos` is the anchor point; `align` controls
/// horizontal (LEFT/CENTER/RIGHT) and vertical (TOP/CENTER/BOTTOM) anchoring.
pub fn paint_tracked_text(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
    tracking: f32,
) -> Rect {
    let size = tracked_text_size(painter, text, font.clone(), tracking);
    let mut x = match align.x() {
        egui::Align::Min => pos.x,
        egui::Align::Max => pos.x - size.x,
        egui::Align::Center => pos.x - size.x * 0.5,
    };
    let y = match align.y() {
        egui::Align::Min => pos.y,
        egui::Align::Max => pos.y - size.y,
        egui::Align::Center => pos.y - size.y * 0.5,
    };
    let mut used = 0.0;
    for ch in text.chars() {
        let galley = painter.layout_no_wrap(ch.to_string(), font.clone(), color);
        let w = galley.size().x;
        painter.galley(Pos2::new(x, y), galley, color);
        x += w + tracking;
        used += w + tracking;
    }
    let width = (used - tracking).max(0.0);
    Rect::from_min_size(
        Pos2::new(pos.x - (width * 0.5), y),
        Vec2::new(width, size.y),
    )
}

/// Convert a linear-aligned UI scale (0.8..=1.5) into the egui zoom factor.
pub fn zoom_factor(ui_scale: f32) -> f32 {
    ui_scale.clamp(0.8, 1.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_factor_clamps_to_supported_range() {
        assert_eq!(zoom_factor(1.0), 1.0);
        assert_eq!(zoom_factor(0.1), 0.8);
        assert_eq!(zoom_factor(9.0), 1.5);
    }

    #[test]
    fn icon_button_does_not_panic_without_painter_context() {
        // Vector icon drawing is pure shape emission; build a context and a
        // throwaway frame to make sure every icon shape is accepted by egui.
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let p = ui.painter();
                let c = ui.max_rect().center();
                for icon in [
                    Icon::Document,
                    Icon::Book,
                    Icon::PlanList,
                    Icon::CheckSquare,
                    Icon::CalendarPlus,
                    Icon::Calendar,
                    Icon::Search,
                    Icon::Flag,
                    Icon::Planet,
                    Icon::Spark,
                    Icon::Gear,
                    Icon::Lock,
                    Icon::Close,
                    Icon::ChevronLeft,
                    Icon::ChevronRight,
                ] {
                    draw_icon(p, icon, c, 12.0, GOLD);
                }
                let _ = tracked_text_size(p, "QUAZAR", FontId::proportional(20.0), 2.0);
                paint_tracked_text(
                    p,
                    c,
                    Align2::CENTER_CENTER,
                    "Click the singularity",
                    FontId::proportional(13.0),
                    GOLD,
                    1.5,
                );
            });
        });
    }
}
