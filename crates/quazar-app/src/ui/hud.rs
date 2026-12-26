//! Non-interactive HUD painted above the 3D scene: first-use hint, toasts,
//! selection hint chip, hover tooltip, constellation labels, F3 diagnostics
//! and the portal / new-year flash.

use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2,
};
use glam::Vec2 as GVec2;
use glam::Vec3;

use crate::app::QuazarApp;
use crate::audio::MusicTrack;
use crate::format;
use crate::theme::{self, DANGER, GOLD, GOLD_BRIGHT, MUTED, SUCCESS, TEXT};
use crate::ui::ToastKind;

impl QuazarApp {
    pub(crate) fn draw_hud(&mut self, ctx: &egui::Context, now: Instant) {
        let screen = ctx.screen_rect();
        let ppp = ctx.pixels_per_point().max(0.1);

        // ---- Non-interactive full-screen HUD layer -----------------------
        egui::Area::new(egui::Id::new("quazar-hud"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::ZERO)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                let painter = ui.painter().clone();

                // First-use hint: only the black hole + this fading-in line.
                if !self.locked && self.universe.docs.is_empty() && !self.ui_state.hint_seen {
                    let elapsed = now.saturating_duration_since(self.start).as_secs_f32();
                    let a = (elapsed / 0.6).clamp(0.0, 1.0);
                    if let Some((bh_pos, bh_r)) = self.bh_screen(ppp) {
                        let pos = Pos2::new(bh_pos.x, bh_pos.y + bh_r + 24.0);
                        let font = FontId::proportional(13.5);
                        theme::paint_tracked_text(
                            &painter,
                            pos + Vec2::new(0.7, 1.2),
                            Align2::CENTER_TOP,
                            "Click the singularity",
                            font.clone(),
                            Color32::from_rgba_unmultiplied(0, 0, 0, (150.0 * a) as u8),
                            1.9,
                        );
                        theme::paint_tracked_text(
                            &painter,
                            pos,
                            Align2::CENTER_TOP,
                            "Click the singularity",
                            font,
                            theme::with_alpha(GOLD, 0.82 * a),
                            1.9,
                        );
                    }
                }

                // Selection hint chip + toast.
                let show_chip = self.selected_doc.is_some()
                    && self.editor.is_none()
                    && self.overlay.is_none()
                    && self.radial.is_none()
                    && !self.locked;
                let mut bottom = screen.bottom() - 40.0;
                if show_chip {
                    paint_pill(
                        &painter,
                        Pos2::new(screen.center().x, bottom),
                        "Enter — open · Esc — back",
                        MUTED,
                        12.5,
                    );
                    bottom -= 46.0;
                }
                if !self.locked {
                    if let Some(toast) = &self.toast {
                        let age = now.saturating_duration_since(toast.created).as_secs_f32();
                        let fade = if age > 3.5 {
                            ((4.0 - age) / 0.5).clamp(0.0, 1.0)
                        } else {
                            (age / 0.15).clamp(0.0, 1.0)
                        };
                        let color = match toast.kind {
                            ToastKind::Info => TEXT,
                            ToastKind::Success => SUCCESS,
                            ToastKind::Error => DANGER,
                        };
                        let (pos, _) = paint_pill(
                            &painter,
                            Pos2::new(screen.center().x, bottom),
                            &toast.text,
                            theme::with_alpha(color, fade),
                            13.5,
                        );
                        let _ = pos;
                    }
                }

                // F3 diagnostics.
                if self.show_diagnostics && !self.locked {
                    let pose = self.camera.pose();
                    let audio_note = if self.audio_enabled {
                        format!(
                            "on - {} (master {:.2}, music {:.2}, sfx {:.2}{})",
                            self.audio
                                .current_track()
                                .map(|t| t.label())
                                .unwrap_or("silent"),
                            self.audio.master_volume(),
                            self.config.music_volume,
                            self.config.sfx_volume,
                            if self.config.muted { ", muted" } else { "" }
                        )
                    } else {
                        "off / unavailable".to_string()
                    };
                    let overlay_note = match &self.overlay {
                        Some(o) => format!("{o:?}"),
                        None => "none".to_string(),
                    };
                    let lines = [
                        format!(
                            "FPS      {:.1} avg(1s)   {:.1} smoothed   {:.2} ms/frame",
                            self.fps_avg_1s, self.fps_smoothed, self.frame_ms_ema
                        ),
                        format!(
                            "Scale    {:.2} -> render {}x{}   screen {}x{}   preset {}",
                            self.render_scale,
                            self.last_render_size[0],
                            self.last_render_size[1],
                            self.viewport_px[0].round() as u32,
                            self.viewport_px[1].round() as u32,
                            self.config.quality
                        ),
                        format!(
                            "Scene    {} stars   {} line verts   {} meshes   density {:.2}",
                            self.last_stats.stars,
                            self.last_stats.lines,
                            self.last_stats.meshes,
                            self.last_density
                        ),
                        format!(
                            "Docs     {} total   selected {}   overlay {}",
                            self.universe.docs.len(),
                            self.selected_doc
                                .map(|id| id.to_string().chars().take(8).collect::<String>())
                                .unwrap_or_else(|| "none".to_string()),
                            overlay_note
                        ),
                        format!(
                            "Camera   dist {:.1}   target ({:.2}, {:.2}, {:.2})   yaw {:.1} deg   pitch {:.1} deg",
                            pose.distance,
                            pose.target.x,
                            pose.target.y,
                            pose.target.z,
                            pose.yaw.to_degrees(),
                            pose.pitch.to_degrees()
                        ),
                        format!(
                            "GPU      {}  ·  {}  ·  {}",
                            self.adapter_name, self.backend, self.driver
                        ),
                        format!("Audio    {audio_note}"),
                    ];
                    let galley = painter.layout_no_wrap(
                        lines.join("\n"),
                        FontId::monospace(12.0),
                        Color32::from_rgb(226, 228, 235),
                    );
                    let size = galley.size();
                    let pos = Pos2::new(screen.left() + 20.0, screen.top() + 18.0);
                    let bg = Rect::from_min_size(
                        pos - Vec2::new(12.0, 9.0),
                        size + Vec2::new(24.0, 18.0),
                    );
                    painter.rect_filled(
                        bg,
                        CornerRadius::same(8),
                        Color32::from_rgba_unmultiplied(6, 8, 13, 205),
                    );
                    painter.rect_stroke(
                        bg,
                        CornerRadius::same(8),
                        Stroke::new(1.0_f32, theme::hairline()),
                        StrokeKind::Inside,
                    );
                    painter.galley(pos, galley, Color32::from_rgb(226, 228, 235));
                }
            });

        // ---- Hover tooltip (Order::Tooltip, non-interactive) --------------
        if !self.locked && self.overlay.is_none() && self.radial.is_none() {
            if let Some(h) = self.hover.clone() {
                if !h.title.is_empty() {
                    let pointer = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(h.pos);
                    self.draw_hover_tooltip(ctx, screen, pointer, &h);
                }
            }
        }

        // ---- Portal / new-year full-screen flash --------------------------
        if let Some(t0) = self.portal_flash {
            let elapsed = now.saturating_duration_since(t0).as_secs_f32();
            if elapsed < 0.8 {
                let k = (1.0 - elapsed / 0.8).clamp(0.0, 1.0);
                let alpha = (k * k * 150.0) as u8;
                egui::Area::new(egui::Id::new("quazar-flash"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(Pos2::ZERO)
                    .interactable(false)
                    .show(ctx, |ui| {
                        ui.set_min_size(screen.size());
                        let painter = ui.painter();
                        painter.rect_filled(
                            screen,
                            0,
                            Color32::from_rgba_unmultiplied(255, 236, 198, alpha),
                        );
                        painter.rect_stroke(
                            screen.shrink(1.0),
                            CornerRadius::ZERO,
                            Stroke::new(
                                10.0_f32,
                                Color32::from_rgba_unmultiplied(255, 226, 170, alpha),
                            ),
                            StrokeKind::Inside,
                        );
                    });
            }
        }
    }

    /// Constellation names projected onto the 3D scene (painted in the
    /// background layer, under all floating windows).
    pub(crate) fn draw_scene_labels(&self, ui: &egui::Ui, clip: egui::Rect, ppp: f32) {
        let ppp = ppp.max(0.1);
        let screen = ui.ctx().screen_rect();
        let screen_px = GVec2::new(self.viewport_px[0], self.viewport_px[1]);
        let aspect = screen_px.x / screen_px.y.max(1.0);
        let active = self
            .selected_doc
            .or(self.open_doc)
            .or_else(|| self.hover.as_ref().and_then(|h| h.doc_id()));
        let painter = ui.painter().with_clip_rect(clip);
        for c in &self.layout.constellations {
            let world = c.center + Vec3::new(0.0, 2.0 + 2.3, 0.0);
            let Some(sp) = self.camera.world_to_screen(world, aspect, screen_px) else {
                continue;
            };
            if !sp.in_front {
                continue;
            }
            let mut pos = Pos2::new(sp.pos.x / ppp, sp.pos.y / ppp);
            if !screen.expand(120.0).contains(pos) {
                continue;
            }
            pos.x = pos.x.clamp(screen.left() + 70.0, screen.right() - 70.0);
            pos.y = pos.y.clamp(screen.top() + 18.0, screen.bottom() - 18.0);
            let is_active = active.is_some_and(|a| c.members.contains(&a));
            let alpha = if is_active { 0.95 } else { 0.55 };
            let base = format::linear_to_color32(c.color);
            // Soften the color toward warm white for readability.
            let col = Color32::from_rgb(
                ((base.r() as u16 * 2 + 236) / 3) as u8,
                ((base.g() as u16 * 2 + 231) / 3) as u8,
                ((base.b() as u16 * 2 + 221) / 3) as u8,
            );
            let font = FontId::proportional(if is_active { 12.0 } else { 11.0 });
            theme::paint_tracked_text(
                &painter,
                pos + Vec2::new(0.7, 1.1),
                Align2::CENTER_CENTER,
                &c.name.to_uppercase(),
                font.clone(),
                Color32::from_rgba_unmultiplied(0, 0, 0, (150.0 * alpha) as u8),
                1.5,
            );
            theme::paint_tracked_text(
                &painter,
                pos,
                Align2::CENTER_CENTER,
                &c.name.to_uppercase(),
                font,
                theme::with_alpha(col, alpha),
                1.5,
            );
        }
    }

    fn draw_hover_tooltip(
        &self,
        ctx: &egui::Context,
        screen: Rect,
        pointer: Pos2,
        h: &crate::ui::HoverInfo,
    ) {
        egui::Area::new(egui::Id::new("quazar-tooltip"))
            .order(egui::Order::Tooltip)
            .fixed_pos(Pos2::ZERO)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                let painter = ui.painter().clone();
                let max_text_w = 280.0_f32;
                let title_galley = painter.layout(
                    h.title.clone(),
                    FontId::proportional(14.5),
                    GOLD_BRIGHT,
                    max_text_w,
                );
                let preview_text = if h.preview.trim().is_empty() {
                    String::new()
                } else {
                    h.preview.clone()
                };
                let preview_galley = if preview_text.is_empty() {
                    None
                } else {
                    Some(painter.layout(
                        preview_text,
                        FontId::proportional(12.0),
                        MUTED,
                        max_text_w,
                    ))
                };
                let badge_font = FontId::proportional(11.0);
                let badge_galley =
                    painter.layout_no_wrap(h.badge.clone(), badge_font, h.badge_color);
                let w = (title_galley
                    .size()
                    .x
                    .max(preview_galley.as_ref().map_or(0.0, |g| g.size().x))
                    .max(badge_galley.size().x + 14.0)
                    + 24.0)
                    .clamp(150.0, 310.0);
                let h_total = 10.0
                    + title_galley.size().y
                    + 4.0
                    + 16.0
                    + preview_galley.as_ref().map_or(0.0, |g| g.size().y + 5.0)
                    + 8.0;
                let mut pos = pointer + Vec2::new(18.0, 20.0);
                if pos.x + w > screen.right() - 8.0 {
                    pos.x = pointer.x - w - 14.0;
                }
                if pos.y + h_total > screen.bottom() - 8.0 {
                    pos.y = pointer.y - h_total - 12.0;
                }
                pos.x = pos.x.max(screen.left() + 8.0);
                pos.y = pos.y.max(screen.top() + 8.0);
                let rect = Rect::from_min_size(pos, Vec2::new(w, h_total));
                painter.rect_filled(
                    rect,
                    CornerRadius::same(10),
                    Color32::from_rgba_unmultiplied(10, 12, 22, 238),
                );
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(10),
                    Stroke::new(1.0_f32, theme::gold_alpha(0.5)),
                    StrokeKind::Inside,
                );
                let mut y = rect.top() + 9.0;
                painter.galley(
                    Pos2::new(rect.left() + 12.0, y),
                    title_galley.clone(),
                    GOLD_BRIGHT,
                );
                y += title_galley.size().y + 4.0;
                // Badge: colored dot + label.
                painter.circle_filled(Pos2::new(rect.left() + 17.0, y + 7.0), 3.4, h.badge_color);
                painter.galley(
                    Pos2::new(rect.left() + 25.0, y),
                    badge_galley,
                    h.badge_color,
                );
                y += 16.0;
                if let Some(galley) = preview_galley {
                    let gh = galley.size().y;
                    let color_galley = painter.layout(
                        h.preview.clone(),
                        FontId::proportional(12.0),
                        MUTED,
                        max_text_w,
                    );
                    painter.galley(Pos2::new(rect.left() + 12.0, y), color_galley, MUTED);
                    let _ = gh;
                }
            });
    }
}

/// Paint a glass pill centred horizontally at `center` (its vertical centre).
/// Returns the pill rect.
fn paint_pill(
    painter: &egui::Painter,
    center: Pos2,
    text: &str,
    color: Color32,
    font_size: f32,
) -> (Pos2, Rect) {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(font_size), color);
    let text_size = galley.size();
    let pill = Rect::from_center_size(center, Vec2::new(text_size.x + 36.0, text_size.y + 16.0));
    // Soft shadow + glass background.
    let shadow = pill.translate(Vec2::new(0.0, 4.0));
    painter.rect_filled(
        shadow,
        CornerRadius::same(18),
        Color32::from_rgba_unmultiplied(0, 0, 0, 70),
    );
    painter.rect_filled(
        pill,
        CornerRadius::same(18),
        Color32::from_rgba_unmultiplied(10, 12, 22, 230),
    );
    painter.rect_stroke(
        pill,
        CornerRadius::same(18),
        Stroke::new(1.0_f32, theme::gold_alpha(0.35)),
        StrokeKind::Inside,
    );
    let text_pos = Pos2::new(
        pill.center().x - text_size.x * 0.5,
        pill.center().y - text_size.y * 0.5,
    );
    painter.galley(text_pos, galley, color);
    (pill.min, pill)
}

#[allow(dead_code)]
fn _music_track_label(t: MusicTrack) -> &'static str {
    t.label()
}
