//! Scene rendering: parallax space background, black hole, planets,
//! constellation clusters, type-sector stars, Temporal Space, links, effects
//! and the first-launch hint.

use std::collections::HashMap;
use std::f32::consts::TAU;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use macroquad::prelude::*;
use quazar_core::{AppConfig, DocType, Document, Priority, TaskStatus, UniverseMeta};
use uuid::Uuid;

use crate::camera::Camera;
use crate::effects::{draw_world_effects, Effect};
use crate::format::{fmt_date_weekday, hex_to_rgb};
use crate::gfx::{
    color_from_rgb, dotted_line, pixel_line, with_alpha, FontKind, Ui, C_CYAN, C_DIM, C_GOLD,
    C_GOLD_BRIGHT, C_GREEN, C_INSET, C_LAVENDER, C_MUTED, C_ORANGE, C_PEACH, C_PINK, C_PURPLE,
    C_PURPLE_DIM, C_RED, C_TEXT, C_VIOLET,
};
use crate::world::{
    hash01, BgAsteroid, BgStar, SceneHit, WorldLayout, WorldNode, BG_TILE_H, BG_TILE_W, BH_HIT_RX,
    BH_HIT_RY, TEMPORAL_Y,
};

/// Hover tooltip contents for the scene.
#[derive(Clone, Debug)]
pub struct HoverInfo {
    pub title: String,
    pub kind: &'static str,
    pub body: String,
    pub anchor: Vec2,
    pub accent: Color,
}

/// Everything the scene renderer needs for one frame.
pub struct SceneParams<'a> {
    pub layout: &'a WorldLayout,
    pub camera: &'a Camera,
    pub docs: &'a [Document],
    pub edges: &'a [(Uuid, Uuid)],
    pub meta: &'a UniverseMeta,
    pub config: &'a AppConfig,
    pub now: f32,
    pub time: f32,
    pub utc_now: DateTime<Utc>,
    /// Background density factor `1 - exp(-docs/40)`.
    pub density: f32,
    /// True once the hint was dismissed or any document exists.
    pub decor: bool,
    /// Labels allowed (no window/overlay/radial open).
    pub labels: bool,
    pub hint_visible: bool,
    pub hover: Option<SceneHit>,
    pub active_docs: &'a [Uuid],
    pub selected: Option<Uuid>,
    pub hovered_date: Option<NaiveDate>,
    pub pulse_until: &'a HashMap<Uuid, f32>,
    pub effects: &'a [Effect],
    pub radial_anchor: Option<Vec2>,
    pub stars: &'a [BgStar],
    pub asteroids: &'a [BgAsteroid],
}

/// Background gradient and accent colors for a universe palette.
pub fn space_palette(palette: &str) -> [Color; 3] {
    match palette {
        "quasar" => [
            Color::from_hex(0x070b1c),
            Color::from_hex(0x0e1a3e),
            Color::from_hex(0x7fdcff),
        ],
        "crimson" => [
            Color::from_hex(0x130812),
            Color::from_hex(0x2c0d22),
            Color::from_hex(0xff6b7f),
        ],
        "monochrome" => [
            Color::from_hex(0x0c0c14),
            Color::from_hex(0x1c1c2c),
            Color::from_hex(0xd0d4ea),
        ],
        _ => [
            Color::from_hex(0x0a0818),
            Color::from_hex(0x1a1034),
            Color::from_hex(0xff9a52),
        ],
    }
}

/// Star color for a document type.
pub fn doc_color(t: DocType) -> Color {
    match t {
        DocType::Note => Color::from_hex(0x9ecbff),
        DocType::Journal => Color::from_hex(0xb78cff),
        DocType::Diary => Color::from_hex(0xf4a261),
        DocType::Event => Color::from_hex(0xff7ac6),
        DocType::Task => Color::from_hex(0x7fe39a),
        DocType::Plan => Color::from_hex(0xffd166),
        DocType::Project => Color::from_hex(0xffab6e),
        DocType::Mission => Color::from_hex(0xff6b8b),
        DocType::Knowledge => Color::from_hex(0x7fdcff),
        DocType::List => Color::from_hex(0xc0caf5),
        DocType::AttachmentDoc => Color::from_hex(0xa0a8c0),
    }
}

/// Color of a priority dot.
pub fn priority_color(p: Priority) -> Color {
    match p {
        Priority::None => C_DIM,
        Priority::Low => C_CYAN,
        Priority::Medium => C_GREEN,
        Priority::High => C_GOLD,
        Priority::Urgent => C_RED,
    }
}

fn on_screen(p: Vec2, margin: f32) -> bool {
    p.x >= -margin && p.x <= 720.0 + margin && p.y >= -margin && p.y <= 450.0 + margin
}

/// Draw a crisp pixel star shape.
pub fn draw_pixel_star(ui: &Ui, pos: Vec2, size: f32, color: Color, alpha: f32, cross: bool) {
    let x = pos.x.round();
    let y = pos.y.round();
    let c = with_alpha(color, alpha);
    if size <= 2.0 {
        draw_rectangle(x - 1.0, y - 1.0, 2.0, 2.0, c);
    } else if size <= 3.0 {
        draw_rectangle(x - 1.0, y - 1.0, 3.0, 3.0, c);
        if cross {
            draw_rectangle(x - 0.5, y - 4.0, 1.0, 2.0, c);
            draw_rectangle(x - 0.5, y + 3.0, 1.0, 2.0, c);
            draw_rectangle(x - 4.0, y - 0.5, 2.0, 1.0, c);
            draw_rectangle(x + 3.0, y - 0.5, 2.0, 1.0, c);
        }
    } else {
        // Diamond star with a bright core.
        draw_rectangle(x - 1.0, y - 3.0, 2.0, 6.0, c);
        draw_rectangle(x - 3.0, y - 1.0, 6.0, 2.0, c);
        draw_rectangle(
            x - 1.0,
            y - 1.0,
            2.0,
            2.0,
            with_alpha(C_TEXT, alpha.min(1.0)),
        );
        if cross && size >= 5.0 {
            draw_rectangle(
                x - 0.5,
                y - 5.0,
                1.0,
                2.0,
                with_alpha(C_GOLD_BRIGHT, alpha * 0.8),
            );
            draw_rectangle(
                x - 0.5,
                y + 4.0,
                1.0,
                2.0,
                with_alpha(C_GOLD_BRIGHT, alpha * 0.8),
            );
            draw_rectangle(
                x - 5.0,
                y - 0.5,
                2.0,
                1.0,
                with_alpha(C_GOLD_BRIGHT, alpha * 0.8),
            );
            draw_rectangle(
                x + 4.0,
                y - 0.5,
                2.0,
                1.0,
                with_alpha(C_GOLD_BRIGHT, alpha * 0.8),
            );
        }
    }
    let _ = ui;
}

/// Draw the whole scene. Returns hover-tooltip info when the pointer is over
/// something interesting.
pub fn draw_scene(ui: &mut Ui, p: &SceneParams) -> Option<HoverInfo> {
    let pal = space_palette(&p.meta.palette);
    // Background gradient bands.
    const BANDS: usize = 18;
    for i in 0..BANDS {
        let t = i as f32 / (BANDS - 1) as f32;
        let col = Color::new(
            pal[0].r + (pal[1].r - pal[0].r) * t,
            pal[0].g + (pal[1].g - pal[0].g) * t,
            pal[0].b + (pal[1].b - pal[0].b) * t,
            1.0,
        );
        let y0 = (i as f32 * 450.0 / BANDS as f32).floor();
        let y1 = ((i + 1) as f32 * 450.0 / BANDS as f32).ceil();
        draw_rectangle(0.0, y0, 720.0, y1 - y0, col);
    }

    let bh_world = Vec2::ZERO;
    let bh = p.camera.world_to_screen(bh_world);
    let zoom = p.camera.current.zoom;
    let docs_by_id: HashMap<Uuid, &Document> = p.docs.iter().map(|d| (d.id, d)).collect();
    let active: std::collections::HashSet<Uuid> = p.active_docs.iter().copied().collect();

    if p.decor {
        draw_background(ui, p, &pal);
        draw_links(ui, p, &active);
    }

    // --- Constellations ----------------------------------------------------
    for (ci, c) in p.layout.constellations.iter().enumerate() {
        let col = color_from_rgb(hex_to_rgb(&c.color_hex), 1.0);
        let anchor_s = p.camera.world_to_screen(c.anchor);
        // Chain members sorted by angle around the anchor.
        let mut ordered: Vec<&WorldNode> = c.members.iter().collect();
        ordered.sort_by(|a, b| {
            let aa = (a.pos.y - c.anchor.y).atan2(a.pos.x - c.anchor.x);
            let bb = (b.pos.y - c.anchor.y).atan2(b.pos.x - c.anchor.x);
            aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
        });
        if on_screen(anchor_s, 80.0) {
            for m in &c.members {
                let ms = p.camera.world_to_screen(m.pos);
                dotted_line(anchor_s.x, anchor_s.y, ms.x, ms.y, with_alpha(col, 0.22));
            }
            for pair in ordered.windows(2) {
                let a = p.camera.world_to_screen(pair[0].pos);
                let b = p.camera.world_to_screen(pair[1].pos);
                pixel_line(a.x, a.y, b.x, b.y, with_alpha(col, 0.38), false);
            }
            // Beacon sparkle at the anchor.
            let tw = if p.config.reduce_motion {
                0.7
            } else {
                0.55 + 0.45 * (p.time * 1.7 + ci as f32 * 1.3).sin()
            };
            let ss = 9.0 + 3.0 * tw * zoom.min(1.5);
            ui.sprite_center(
                "sparkle",
                anchor_s.x,
                anchor_s.y,
                Some(Vec2::new(ss, ss)),
                with_alpha(col, 0.5 + 0.4 * tw),
            );
            if p.labels && !c.members.is_empty() {
                let name = c.name.to_uppercase();
                let shown = ui.truncate(FontKind::LabelBold, 8, &name, 130.0);
                let w = ui.text_width(FontKind::LabelBold, 8, &shown);
                let top_y = c
                    .members
                    .iter()
                    .map(|m| p.camera.world_to_screen(m.pos).y)
                    .fold(anchor_s.y, f32::min);
                let ly = (top_y - 16.0).clamp(4.0, 440.0);
                ui.text(
                    FontKind::LabelBold,
                    8,
                    Color::new(0.02, 0.02, 0.06, 0.8),
                    anchor_s.x - w * 0.5 + 1.0,
                    ly + 1.0,
                    &shown,
                );
                ui.text(
                    FontKind::LabelBold,
                    8,
                    with_alpha(col, 0.9),
                    anchor_s.x - w * 0.5,
                    ly,
                    &shown,
                );
            }
        }
        for m in &c.members {
            let ms = p.camera.world_to_screen(m.pos);
            if !on_screen(ms, 20.0) {
                continue;
            }
            if let Some(doc) = docs_by_id.get(&m.id) {
                let is_sel = p.selected == Some(doc.id);
                let is_hover = p.hover == Some(SceneHit::Doc(doc.id));
                if is_sel || is_hover {
                    draw_selection_ring(
                        ms,
                        if is_sel { C_GOLD_BRIGHT } else { C_PINK },
                        p.time,
                        8.0 * zoom.max(0.8),
                    );
                }
                draw_doc_star(ui, p, doc, ms, zoom, col, is_hover || is_sel);
            }
        }
    }

    // --- Planets and orbiting members -------------------------------------
    for planet in &p.layout.planets {
        let ps = p.camera.world_to_screen(planet.pos);
        if !on_screen(ps, 90.0) {
            continue;
        }
        let tex_size = ui.sprite_size(planet.sprite);
        let dest = tex_size * zoom;
        let scale = dest.x / tex_size.x.max(1.0);
        let sprite_w = planet.sprite_w * scale;
        let bob = if p.config.reduce_motion {
            0.0
        } else {
            (p.time * 0.9 + planet.pos.x * 0.013).sin() * 1.5
        };
        let hovered = p.hover == Some(SceneHit::Doc(planet.project_id));
        let selected = p.selected == Some(planet.project_id);
        if hovered || selected {
            let r = planet.hit_radius * zoom + 8.0 + ((p.time * 3.0).sin() * 1.5);
            draw_pixel_ring(
                ps,
                r,
                if selected { C_GOLD_BRIGHT } else { C_PINK },
                14,
                2.0,
            );
        }
        // Warm halo behind the planet.
        ui.sprite_center(
            planet.sprite,
            ps.x,
            ps.y + bob - 3.0,
            Some(Vec2::new(dest.x + 10.0, dest.y + 10.0)),
            with_alpha(C_PEACH, 0.10),
        );
        ui.sprite_center(
            planet.sprite,
            ps.x,
            ps.y + bob,
            Some(dest),
            Color::new(1.0, 1.0, 1.0, 1.0),
        );
        for m in &planet.members {
            let ms = p.camera.world_to_screen(m.pos);
            dotted_line(ps.x, ps.y + bob, ms.x, ms.y, with_alpha(C_PURPLE, 0.28));
            if let Some(doc) = docs_by_id.get(&m.id) {
                let is_sel = p.selected == Some(doc.id);
                let is_hover = p.hover == Some(SceneHit::Doc(doc.id));
                if is_sel || is_hover {
                    draw_selection_ring(
                        ms,
                        if is_sel { C_GOLD_BRIGHT } else { C_PINK },
                        p.time,
                        8.0 * zoom.max(0.8),
                    );
                }
                draw_doc_star(
                    ui,
                    p,
                    doc,
                    ms,
                    zoom,
                    doc_color(doc.doc_type),
                    is_hover || is_sel,
                );
            }
        }
        if p.labels {
            if let Some(proj) = docs_by_id.get(&planet.project_id) {
                let shown = ui.truncate(FontKind::LabelBold, 9, &proj.title, 120.0);
                let w = ui.text_width(FontKind::LabelBold, 9, &shown);
                let ly = ps.y + dest.y * 0.5 + 5.0;
                ui.text(
                    FontKind::LabelBold,
                    9,
                    Color::new(0.02, 0.02, 0.06, 0.85),
                    ps.x - w * 0.5 + 1.0,
                    ly + 1.0,
                    &shown,
                );
                ui.text(
                    FontKind::LabelBold,
                    9,
                    with_alpha(C_GOLD_BRIGHT, 0.92),
                    ps.x - w * 0.5,
                    ly,
                    &shown,
                );
            }
            let _ = sprite_w;
        }
    }

    // --- Sector stars ------------------------------------------------------
    for s in &p.layout.stars {
        let ss = p.camera.world_to_screen(s.pos);
        if !on_screen(ss, 20.0) {
            continue;
        }
        if let Some(doc) = docs_by_id.get(&s.id) {
            let is_sel = p.selected == Some(doc.id);
            let is_hover = p.hover == Some(SceneHit::Doc(doc.id));
            if is_sel || is_hover {
                draw_selection_ring(
                    ss,
                    if is_sel { C_GOLD_BRIGHT } else { C_PINK },
                    p.time,
                    8.0 * zoom.max(0.8),
                );
            }
            draw_doc_star(
                ui,
                p,
                doc,
                ss,
                zoom,
                doc_color(doc.doc_type),
                is_hover || is_sel,
            );
        }
    }

    // --- Temporal Space ----------------------------------------------------
    if p.layout.temporal_visible {
        draw_temporal(ui, p, &docs_by_id, zoom);
    }

    // --- Black hole --------------------------------------------------------
    draw_black_hole(ui, p, bh, zoom);

    if let Some(anchor) = p.radial_anchor {
        draw_pixel_elliptic_ring(anchor, 122.0, 88.0, with_alpha(C_PURPLE, 0.35), 48);
        draw_pixel_elliptic_ring(anchor, 128.0, 94.0, with_alpha(C_PINK, 0.16), 40);
    }

    // --- World-space effects ----------------------------------------------
    draw_world_effects(ui, p.camera, p.effects, p.now, p.config.reduce_motion);

    // --- First-launch hint -------------------------------------------------
    if p.hint_visible {
        let a = if p.config.reduce_motion {
            0.9
        } else {
            0.62 + 0.38 * (p.time * 2.2).sin()
        };
        let text = "Click the singularity";
        let w = ui.text_width(FontKind::LabelBold, 11, text);
        let hy = bh.y + 66.0;
        ui.text(
            FontKind::LabelBold,
            11,
            with_alpha(Color::from_hex(0x0a0818), a),
            360.0 - w * 0.5 + 1.0,
            hy + 1.0,
            text,
        );
        ui.text(
            FontKind::LabelBold,
            11,
            with_alpha(C_GOLD_BRIGHT, a),
            360.0 - w * 0.5,
            hy,
            text,
        );
        // Tiny downward chevron pixels.
        let cx = 360.0;
        draw_rectangle(cx - 3.0, hy + 17.0, 2.0, 2.0, with_alpha(C_GOLD, a));
        draw_rectangle(cx + 1.0, hy + 17.0, 2.0, 2.0, with_alpha(C_GOLD, a));
        draw_rectangle(cx - 1.0, hy + 19.0, 2.0, 2.0, with_alpha(C_GOLD, a));
    }

    // --- Tooltip info ------------------------------------------------------
    hover_info(p, &docs_by_id, bh)
}

fn draw_background(ui: &mut Ui, p: &SceneParams, pal: &[Color; 3]) {
    let tile = Vec2::new(BG_TILE_W, BG_TILE_H);
    let view = Vec2::new(720.0, 450.0);
    let density = p.density;

    // Nebula clouds (parallax 0.30–0.58), faded in with document density.
    let neb_alpha = (0.10 + 0.42 * density) * density.min(1.0);
    if density > 0.04 {
        let nebulae: [(&str, Vec2, f32, Vec2, Color); 4] = [
            (
                "nebula_a",
                Vec2::new(880.0, 170.0),
                0.30,
                Vec2::new(330.0, 186.0),
                pal[2],
            ),
            (
                "nebula_b",
                Vec2::new(260.0, 610.0),
                0.42,
                Vec2::new(300.0, 170.0),
                C_VIOLET,
            ),
            (
                "nebula_a",
                Vec2::new(120.0, 90.0),
                0.50,
                Vec2::new(250.0, 140.0),
                C_PURPLE,
            ),
            (
                "nebula_b",
                Vec2::new(1030.0, 700.0),
                0.58,
                Vec2::new(270.0, 152.0),
                pal[0],
            ),
        ];
        for (i, (name, pos, parallax, size, tint)) in nebulae.iter().enumerate() {
            if let Some(sp) = crate::world::wrap_layer(*pos, p.camera, *parallax, tile, view) {
                let tw = 0.85 + 0.15 * (p.time * 0.25 + i as f32).sin();
                ui.sprite_center(
                    name,
                    sp.x + size.x * 0.5,
                    sp.y + size.y * 0.5,
                    Some(*size),
                    with_alpha(*tint, neb_alpha * tw),
                );
            }
        }
    }

    // Background star field.
    for (i, s) in p.stars.iter().enumerate() {
        if let Some(sp) =
            crate::world::wrap_layer(Vec2::new(s.x, s.y), p.camera, s.parallax, tile, view)
        {
            let twinkle = if p.config.reduce_motion {
                0.85
            } else {
                0.62 + 0.38 * (p.time * s.speed + s.phase).sin()
            };
            let alpha = (density * s.base * twinkle).clamp(0.0, 1.0);
            if alpha < 0.04 {
                continue;
            }
            let col = if s.warm {
                C_PEACH
            } else if i % 5 == 0 {
                C_CYAN
            } else {
                C_LAVENDER
            };
            draw_rectangle(
                sp.x.round(),
                sp.y.round(),
                s.size,
                s.size,
                with_alpha(col, alpha),
            );
            // Bright stars get a tiny 1px twinkle cross at their peak.
            if s.size >= 2.0 && twinkle > 0.92 {
                draw_rectangle(
                    sp.x.round() - 2.0,
                    sp.y.round() + 0.5,
                    2.0,
                    1.0,
                    with_alpha(col, alpha * 0.7),
                );
                draw_rectangle(
                    sp.x.round() + 3.0,
                    sp.y.round() + 0.5,
                    2.0,
                    1.0,
                    with_alpha(col, alpha * 0.7),
                );
                draw_rectangle(
                    sp.x.round() + 0.5,
                    sp.y.round() - 2.0,
                    1.0,
                    2.0,
                    with_alpha(col, alpha * 0.7),
                );
                draw_rectangle(
                    sp.x.round() + 0.5,
                    sp.y.round() + 3.0,
                    1.0,
                    2.0,
                    with_alpha(col, alpha * 0.7),
                );
            }
        }
    }

    // Mid-layer asteroids.
    if density > 0.10 {
        let alpha = ((density - 0.10) * 2.0).clamp(0.0, 0.85);
        for (i, a) in p.asteroids.iter().enumerate() {
            if let Some(sp) =
                crate::world::wrap_layer(Vec2::new(a.x, a.y), p.camera, a.parallax, tile, view)
            {
                let natural = ui.sprite_size(a.sprite);
                let drift = if p.config.reduce_motion {
                    0.0
                } else {
                    (p.time * 0.35 + i as f32 * 1.7).sin() * 3.0
                };
                ui.sprite_center(
                    a.sprite,
                    sp.x + natural.x * 0.5 + drift,
                    sp.y + natural.y * 0.5,
                    Some(natural),
                    Color::new(1.0, 1.0, 1.0, alpha),
                );
            }
        }
    }
}

fn draw_links(ui: &mut Ui, p: &SceneParams, active: &std::collections::HashSet<Uuid>) {
    let _ = ui;
    for (a, b) in p.edges {
        let (Some(pa), Some(pb)) = (p.layout.by_id.get(a), p.layout.by_id.get(b)) else {
            continue;
        };
        let sa = p.camera.world_to_screen(*pa);
        let sb = p.camera.world_to_screen(*pb);
        let is_active = active.contains(a) || active.contains(b);
        if is_active {
            pixel_line(sa.x, sa.y, sb.x, sb.y, with_alpha(C_GOLD, 0.85), true);
        } else {
            pixel_line(
                sa.x,
                sa.y,
                sb.x,
                sb.y,
                with_alpha(Color::from_hex(0x9aa6ff), 0.20),
                false,
            );
        }
    }
}

fn draw_doc_star(
    ui: &Ui,
    p: &SceneParams,
    doc: &Document,
    pos: Vec2,
    zoom: f32,
    color: Color,
    bright: bool,
) {
    // Idle dimming.
    let mut alpha = 1.0f32;
    let mut col = color;
    if p.config.star_dimming_enabled && !bright {
        let last = doc.last_opened_at.unwrap_or(doc.created_at);
        let cutoff = p.utc_now - Duration::days(p.config.star_dimming_days as i64);
        if last < cutoff {
            alpha = 0.42;
            col = Color::new(
                color.r * 0.45 + C_PURPLE_DIM.r * 0.25,
                color.g * 0.45 + C_PURPLE_DIM.g * 0.25,
                color.b * 0.45 + C_PURPLE_DIM.b * 0.25,
                1.0,
            );
        }
    }
    let phase = hash01(doc.id.as_u128() as u32) * TAU;
    let twinkle = if p.config.reduce_motion {
        0.9
    } else {
        0.82 + 0.18 * (p.time * 1.9 + phase).sin()
    };
    let mut size = match doc.doc_type {
        DocType::Note | DocType::Diary | DocType::List | DocType::AttachmentDoc => 3.0,
        DocType::Journal | DocType::Event | DocType::Plan | DocType::Task => 3.0,
        DocType::Knowledge => 4.0,
        DocType::Mission => 4.0,
        DocType::Project => 4.0,
    };
    let mut star_alpha = alpha * twinkle;
    let cross = matches!(doc.doc_type, DocType::Knowledge | DocType::Mission);

    // Deadline pulse for open tasks due soon or overdue.
    if doc.doc_type == DocType::Task {
        if let Some(task) = &doc.task {
            if task.status.is_open() {
                if let Some(due) = task.due {
                    let until = due - p.utc_now;
                    let pulsing = until <= Duration::hours(24)
                        || (task.status == TaskStatus::InProgress && until <= Duration::hours(72));
                    if pulsing {
                        let pulse = if p.config.reduce_motion {
                            0.7
                        } else {
                            0.5 + 0.5 * (p.time * 4.5 + phase).sin()
                        };
                        size += 1.0 + pulse;
                        star_alpha = star_alpha.max(0.78 + 0.22 * pulse);
                        let r = 6.5 + pulse * 4.0;
                        draw_pixel_ring(pos, r * zoom.max(0.75), C_GOLD_BRIGHT, 6, 1.0);
                    }
                }
            }
        }
    }

    // Reminder pulse ring.
    if let Some(until) = p.pulse_until.get(&doc.id) {
        if *until > p.now {
            let pulse = 0.5 + 0.5 * (p.time * 7.0).sin();
            let r = 8.0 + pulse * 9.0;
            draw_pixel_ring(
                pos,
                r * zoom.max(0.75),
                with_alpha(C_PINK, 0.9 - pulse * 0.4),
                12,
                2.0,
            );
            draw_pixel_ring(
                pos,
                (r + 5.0) * zoom.max(0.75),
                with_alpha(C_GOLD_BRIGHT, 0.45),
                10,
                1.0,
            );
        }
    }

    if bright {
        star_alpha = 1.0;
        size = size.max(4.0);
    }
    // Soft glow pixel cross behind the star.
    if size >= 4.0 {
        let g = with_alpha(col, 0.22 * star_alpha);
        draw_rectangle(pos.x.round() - 5.0, pos.y.round() - 1.0, 10.0, 2.0, g);
        draw_rectangle(pos.x.round() - 1.0, pos.y.round() - 5.0, 2.0, 10.0, g);
        if size >= 5.0 {
            let g2 = with_alpha(C_GOLD_BRIGHT, 0.25 * star_alpha);
            draw_rectangle(pos.x.round() - 8.0, pos.y.round() - 0.5, 16.0, 1.0, g2);
            draw_rectangle(pos.x.round() - 0.5, pos.y.round() - 8.0, 1.0, 16.0, g2);
        }
    }
    draw_pixel_star(ui, pos, size, col, star_alpha, cross);

    if (bright || p.selected == Some(doc.id)) && p.labels {
        let shown = ui.truncate(FontKind::LabelBold, 9, &doc.title, 130.0);
        let w = ui.text_width(FontKind::LabelBold, 9, &shown);
        let lx = (pos.x - w * 0.5).clamp(4.0, 716.0 - w);
        let ly = (pos.y + 9.0 * zoom.max(1.0)).clamp(4.0, 440.0);
        ui.text(
            FontKind::LabelBold,
            9,
            Color::new(0.02, 0.02, 0.06, 0.85),
            lx + 1.0,
            ly + 1.0,
            &shown,
        );
        ui.text(FontKind::LabelBold, 9, C_TEXT, lx, ly, &shown);
    }
}

fn draw_selection_ring(pos: Vec2, color: Color, time: f32, radius: f32) {
    // Four corner pixel brackets around the star.
    let r = radius.round() + ((time * 3.0).sin() * 0.8).round();
    let c = 2.0;
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let x = pos.x.round() + sx * r;
        let y = pos.y.round() + sy * r;
        draw_rectangle(
            x - if sx > 0.0 { c } else { 0.0 },
            y - if sy > 0.0 { c } else { 0.0 },
            c,
            c,
            color,
        );
        // Tiny arm pixels pointing inward.
        draw_rectangle(
            x - if sx > 0.0 { c + 2.0 } else { -c },
            y - if sy > 0.0 { 0.5 } else { -0.5 },
            2.0,
            1.0,
            with_alpha(color, 0.6),
        );
    }
}

fn draw_pixel_ring(center: Vec2, radius: f32, color: Color, dots: usize, size: f32) {
    if radius <= 0.0 || dots == 0 {
        return;
    }
    for i in 0..dots {
        let a = i as f32 / dots as f32 * TAU;
        let x = center.x.round() + (a.cos() * radius).round();
        let y = center.y.round() + (a.sin() * radius).round();
        draw_rectangle(x - size * 0.5, y - size * 0.5, size, size, color);
    }
}

fn draw_pixel_elliptic_ring(center: Vec2, rx: f32, ry: f32, color: Color, dots: usize) {
    for i in 0..dots {
        let a = i as f32 / dots as f32 * TAU;
        let x = center.x.round() + (a.cos() * rx).round();
        let y = center.y.round() + (a.sin() * ry).round();
        draw_rectangle(x, y, 1.0, 1.0, color);
    }
}

fn draw_temporal(ui: &mut Ui, p: &SceneParams, docs_by_id: &HashMap<Uuid, &Document>, zoom: f32) {
    let cam = p.camera;
    // Lane baseline.
    let left = cam.world_to_screen(Vec2::new(-315.0, TEMPORAL_Y));
    let right = cam.world_to_screen(Vec2::new(322.0, TEMPORAL_Y));
    let mut x = left.x.round();
    while x <= right.x {
        draw_rectangle(x, left.y.round(), 2.0, 1.0, with_alpha(C_PURPLE, 0.35));
        x += 5.0;
    }
    // Date stars.
    for d in &p.layout.dates {
        let s = cam.world_to_screen(d.pos);
        if !on_screen(s, 12.0) {
            continue;
        }
        let offset = (d.date - p.layout.anchor.unwrap_or(d.date)).num_days();
        let day = d.date.format("%d").to_string();
        let first_of_month = day == "01";
        let hovered = p.hovered_date == Some(d.date);
        let sz = (if d.is_today || first_of_month {
            3.0
        } else {
            2.0
        }) * zoom.clamp(0.8, 1.6);
        let col = if d.is_today {
            C_GOLD_BRIGHT
        } else if offset < 0 {
            with_alpha(C_PURPLE, 0.75)
        } else if first_of_month {
            C_LAVENDER
        } else {
            with_alpha(C_LAVENDER, 0.72)
        };
        draw_rectangle(
            (s.x - sz * 0.5).round(),
            (s.y - sz * 0.5).round(),
            sz,
            sz,
            col,
        );
        if d.is_today {
            // Gold pixel ring around today's star.
            draw_pixel_ring(s, 6.5 * zoom.clamp(0.8, 1.5), C_GOLD, 10, 1.5);
            let bob = if p.config.reduce_motion {
                0.0
            } else {
                (p.time * 2.0).sin() * 2.0
            };
            let shown = "Today";
            let w = ui.text_width(FontKind::LabelBold, 8, shown);
            ui.text(
                FontKind::LabelBold,
                8,
                C_GOLD_BRIGHT,
                s.x - w * 0.5,
                s.y - 22.0 + bob,
                shown,
            );
        } else if first_of_month && zoom >= 0.9 && offset.abs() <= 100 {
            let label = d.date.format("%d %b").to_string();
            let w = ui.text_width(FontKind::Label, 8, &label);
            ui.text(
                FontKind::Label,
                8,
                with_alpha(C_LAVENDER, 0.8),
                s.x - w * 0.5,
                s.y + 8.0,
                &label,
            );
        }
        if hovered {
            draw_pixel_ring(s, 8.0 * zoom.clamp(0.8, 1.5), C_PINK, 8, 1.5);
        }
    }
    // Comets (events).
    for (ci, comet) in p.layout.comets.iter().enumerate() {
        let base = cam.world_to_screen(comet.pos);
        if !on_screen(base, 30.0) {
            continue;
        }
        let bob = if p.config.reduce_motion {
            0.0
        } else {
            (p.time * 2.1 + ci as f32 * 1.3).sin() * 1.5
        };
        let cs = base + Vec2::new(0.0, bob);
        let hovered = p.hover == Some(SceneHit::Doc(comet.doc_id));
        // Pixel trail.
        for k in 1..=3 {
            let tx = cs.x.round() - 12.0 - k as f32 * 4.0;
            draw_rectangle(
                tx,
                cs.y.round() + 1.0 + k as f32 * 0.5,
                2.0,
                1.0,
                with_alpha(C_ORANGE, 0.5 - k as f32 * 0.13),
            );
        }
        let size = Vec2::new(26.0, 12.0) * zoom.clamp(0.85, 1.5);
        let tint = if hovered {
            C_GOLD_BRIGHT
        } else {
            Color::new(1.0, 1.0, 1.0, 1.0)
        };
        ui.sprite_center("comet", cs.x, cs.y, Some(size), tint);
        if hovered || p.selected == Some(comet.doc_id) {
            draw_pixel_ring(
                cs,
                10.0 * zoom.max(0.8),
                if hovered { C_PINK } else { C_GOLD_BRIGHT },
                10,
                1.5,
            );
        }
        if (hovered || p.selected == Some(comet.doc_id)) && p.labels {
            if let Some(doc) = docs_by_id.get(&comet.doc_id) {
                let shown = ui.truncate(FontKind::LabelBold, 9, &doc.title, 130.0);
                let w = ui.text_width(FontKind::LabelBold, 9, &shown);
                let lx = (cs.x - w * 0.5).clamp(4.0, 716.0 - w);
                let ly = cs.y - 18.0;
                ui.text(
                    FontKind::LabelBold,
                    9,
                    Color::new(0.02, 0.02, 0.06, 0.85),
                    lx + 1.0,
                    ly + 1.0,
                    &shown,
                );
                ui.text(FontKind::LabelBold, 9, C_TEXT, lx, ly, &shown);
            }
        }
    }
}

fn draw_black_hole(ui: &Ui, p: &SceneParams, bh: Vec2, zoom: f32) {
    let size = Vec2::new(144.0, 96.0) * zoom;
    // Warm glow halo behind the sprite.
    ui.sprite_center(
        "blackhole",
        bh.x,
        bh.y,
        Some(size * 1.16),
        with_alpha(C_ORANGE, 0.10),
    );
    let hovered = p.hover == Some(SceneHit::BlackHole);
    let tint = if hovered {
        Color::new(1.08, 1.04, 0.98, 1.0)
    } else {
        Color::new(1.0, 1.0, 1.0, 1.0)
    };
    ui.sprite_center("blackhole", bh.x, bh.y, Some(size), tint);
    // Subtle orbiting sparkles on the photon ring.
    let t = if p.config.reduce_motion { 0.0 } else { p.time };
    for i in 0..2 {
        let a = 1.9 + i as f32 * 2.6 + t * (0.45 + i as f32 * 0.15);
        let sx = bh.x + a.cos() * BH_HIT_RX * 1.02 * zoom;
        let sy = bh.y + a.sin() * BH_HIT_RY * 0.82 * zoom;
        let alpha = if p.config.reduce_motion {
            0.55
        } else {
            0.35 + 0.45 * (t * 2.0 + i as f32 * 2.0).sin().abs()
        };
        let s = 7.0 + 3.0 * (i as f32);
        ui.sprite_center(
            "sparkle",
            sx,
            sy,
            Some(Vec2::new(s, s)),
            with_alpha(if i == 0 { C_GOLD_BRIGHT } else { C_PINK }, alpha),
        );
    }
    if hovered {
        draw_pixel_elliptic_ring(
            bh,
            BH_HIT_RX * zoom,
            BH_HIT_RY * zoom,
            with_alpha(C_PINK, 0.55),
            40,
        );
    }
}

fn hover_info(
    p: &SceneParams,
    docs_by_id: &HashMap<Uuid, &Document>,
    bh: Vec2,
) -> Option<HoverInfo> {
    match p.hover? {
        SceneHit::Doc(id) => {
            let doc = docs_by_id.get(&id)?;
            let excerpt = quazar_core::excerpt(&doc.body, 90);
            let body = if excerpt.is_empty() {
                match doc.doc_type {
                    DocType::Task => match &doc.task {
                        Some(t) if t.status.is_open() => {
                            format!("{} · {}", t.status, t.priority.label())
                        }
                        _ => String::new(),
                    },
                    _ => String::new(),
                }
            } else {
                excerpt
            };
            let pos = p.layout.by_id.get(&id).copied().unwrap_or(bh);
            Some(HoverInfo {
                title: doc.title.clone(),
                kind: doc.doc_type.label(),
                body,
                anchor: p.camera.world_to_screen(pos),
                accent: doc_color(doc.doc_type),
            })
        }
        SceneHit::Date(date) => Some(HoverInfo {
            title: fmt_date_weekday(date),
            kind: "Temporal Space",
            body: "Click to open this day".to_string(),
            anchor: p.camera.world_to_screen(Vec2::new(0.0, TEMPORAL_Y)),
            accent: C_GOLD_BRIGHT,
        }),
        SceneHit::BlackHole => Some(HoverInfo {
            title: "Singularity".to_string(),
            kind: "Black hole",
            body: "Click to open the menu".to_string(),
            anchor: bh,
            accent: C_PEACH,
        }),
    }
}

/// Draw a small ornate tooltip card near `anchor`.
pub fn draw_hover_tooltip(ui: &mut Ui, info: &HoverInfo, pointer: Vec2) {
    let w = 188.0;
    let title_shown = ui.truncate(FontKind::LabelBold, 11, &info.title, w - 16.0);
    let kind_w = ui.text_width(FontKind::Label, 9, info.kind);
    let body_lines = if info.body.is_empty() {
        0.0
    } else {
        let lines = ui.wrap(FontKind::Body, 12, &info.body, w - 16.0);
        let n = lines.len().min(3) as f32;
        n * 14.0 + 4.0
    };
    let h = 12.0 + 14.0 + 12.0 + body_lines + 8.0;
    let mut x = pointer.x + 14.0;
    let mut y = pointer.y + 16.0;
    if x + w > 716.0 {
        x = pointer.x - w - 10.0;
    }
    if y + h > 446.0 {
        y = pointer.y - h - 10.0;
    }
    x = x.clamp(4.0, 716.0 - w);
    y = y.clamp(4.0, 446.0 - h);
    let rect = Rect::new(x.round(), y.round(), w, h);
    ui.panel(rect);
    // Accent strip.
    draw_rectangle(rect.x + 5.0, rect.y + 5.0, rect.w - 10.0, 2.0, info.accent);
    ui.text(
        FontKind::LabelBold,
        11,
        C_GOLD_BRIGHT,
        rect.x + 8.0,
        rect.y + 12.0,
        &title_shown,
    );
    ui.text(
        FontKind::Label,
        9,
        info.accent,
        rect.x + 8.0,
        rect.y + 27.0,
        info.kind,
    );
    let _ = kind_w;
    if !info.body.is_empty() {
        ui.wrapped(
            FontKind::Body,
            12,
            C_LAVENDER,
            rect.x + 8.0,
            rect.y + 41.0,
            w - 16.0,
            &info.body,
            14.0,
            3,
        );
    }
    let _ = (C_MUTED, C_INSET, C_GOLD);
}
