//! Radial menu around the black hole: the only global navigation.
//!
//! Inner ring (create): New Note, New Journal, New Plan, New Task, New Event.
//! Outer ring (open): Calendar, Search, Missions, Projects, Universes, Settings.

use std::time::Instant;

use chrono::{Duration as ChronoDuration, Local, Utc};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use quazar_core::{DailyKind, DocType, EventData, TaskData};

use crate::app::QuazarApp;
use crate::audio::Sfx;
use crate::format;
use crate::theme::{self, Icon, GOLD, GOLD_BRIGHT, MUTED, TEXT};
use crate::ui::{Overlay, SettingsTab, ToastKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RadialAction {
    NewNote,
    NewJournal,
    NewPlan,
    NewTask,
    NewEvent,
    Calendar,
    Search,
    Missions,
    Projects,
    Universes,
    Settings,
}

#[derive(Clone, Copy, Debug)]
struct RadialItem {
    action: RadialAction,
    label: &'static str,
    icon: Icon,
    /// `true` = outer ring (open), `false` = inner ring (create).
    outer: bool,
    /// Angle in radians (0 = right, -π/2 = top).
    angle: f32,
    /// Circle radius in points (before hover scale).
    radius: f32,
}

fn radial_items() -> [RadialItem; 11] {
    let deg = |d: f32| d.to_radians();
    [
        RadialItem {
            action: RadialAction::NewNote,
            label: "New Note",
            icon: Icon::Document,
            outer: false,
            angle: deg(-90.0),
            radius: 25.0,
        },
        RadialItem {
            action: RadialAction::NewJournal,
            label: "New Journal",
            icon: Icon::Book,
            outer: false,
            angle: deg(-18.0),
            radius: 25.0,
        },
        RadialItem {
            action: RadialAction::NewPlan,
            label: "New Plan",
            icon: Icon::PlanList,
            outer: false,
            angle: deg(54.0),
            radius: 25.0,
        },
        RadialItem {
            action: RadialAction::NewTask,
            label: "New Task",
            icon: Icon::CheckSquare,
            outer: false,
            angle: deg(126.0),
            radius: 25.0,
        },
        RadialItem {
            action: RadialAction::NewEvent,
            label: "New Event",
            icon: Icon::CalendarPlus,
            outer: false,
            angle: deg(198.0),
            radius: 25.0,
        },
        RadialItem {
            action: RadialAction::Calendar,
            label: "Calendar",
            icon: Icon::Calendar,
            outer: true,
            angle: deg(-60.0),
            radius: 28.0,
        },
        RadialItem {
            action: RadialAction::Search,
            label: "Search",
            icon: Icon::Search,
            outer: true,
            angle: deg(0.0),
            radius: 28.0,
        },
        RadialItem {
            action: RadialAction::Missions,
            label: "Missions",
            icon: Icon::Flag,
            outer: true,
            angle: deg(60.0),
            radius: 28.0,
        },
        RadialItem {
            action: RadialAction::Projects,
            label: "Projects",
            icon: Icon::Planet,
            outer: true,
            angle: deg(120.0),
            radius: 28.0,
        },
        RadialItem {
            action: RadialAction::Universes,
            label: "Universes",
            icon: Icon::Spark,
            outer: true,
            angle: deg(180.0),
            radius: 28.0,
        },
        RadialItem {
            action: RadialAction::Settings,
            label: "Settings",
            icon: Icon::Gear,
            outer: true,
            angle: deg(240.0),
            radius: 28.0,
        },
    ]
}

fn ease_out(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    1.0 - (1.0 - k) * (1.0 - k)
}

impl QuazarApp {
    pub(crate) fn draw_radial(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(radial) = self.radial.clone() else {
            return;
        };
        let screen = ctx.screen_rect();
        let ppp = ctx.pixels_per_point();
        // Anchor on the projected black hole (fall back to screen centre).
        let bh = self
            .bh_screen(ppp)
            .map(|(p, _)| p)
            .unwrap_or_else(|| screen.center());
        let fit = ((screen.width() * 0.5 - 28.0) / 285.0)
            .min((screen.height() * 0.5 - 24.0) / 285.0)
            .clamp(0.55, 1.0);
        let r_inner = 150.0 * fit;
        let r_outer = 285.0 * fit;
        let center = Pos2::new(
            bh.x.clamp(
                screen.left() + r_outer + 60.0 * fit,
                (screen.right() - r_outer - 60.0 * fit).max(screen.left() + r_outer + 60.0 * fit),
            ),
            bh.y.clamp(
                screen.top() + r_outer + 26.0,
                (screen.bottom() - r_outer - 60.0 * fit).max(screen.top() + r_outer + 26.0),
            ),
        );

        let reduce_motion = self.config.reduce_motion;
        let elapsed = now
            .saturating_duration_since(radial.opened_at)
            .as_secs_f32();
        let t = if reduce_motion {
            1.0
        } else {
            ease_out(elapsed / 0.15)
        };
        let alpha = t.clamp(0.0, 1.0);
        let ring_scale = 0.86 + 0.14 * t;

        let items = radial_items();
        // Precompute screen positions so click-outside tests have them.
        let positions: Vec<Pos2> = items
            .iter()
            .map(|it| {
                let r = if it.outer { r_outer } else { r_inner } * ring_scale;
                center + Vec2::new(it.angle.cos(), it.angle.sin()) * r
            })
            .collect();

        let mut action: Option<RadialAction> = None;
        let mut close_requested = false;

        egui::Area::new(egui::Id::new("quazar-radial"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                let (rect, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                let painter = ui.painter().clone();

                // Dim backdrop + translucent radial backdrop rings.
                painter.rect_filled(
                    rect,
                    0,
                    Color32::from_rgba_unmultiplied(3, 4, 9, (105.0 * alpha) as u8),
                );
                painter.circle_filled(
                    center,
                    r_outer * ring_scale + 30.0,
                    Color32::from_rgba_unmultiplied(8, 10, 18, (96.0 * alpha) as u8),
                );
                painter.circle_stroke(
                    center,
                    r_inner * ring_scale,
                    Stroke::new(1.0_f32, theme::gold_alpha(0.22 * alpha)),
                );
                painter.circle_stroke(
                    center,
                    r_outer * ring_scale,
                    Stroke::new(1.0_f32, theme::gold_alpha(0.16 * alpha)),
                );
                // Dashed tick marks between rings.
                for i in 0..24 {
                    let a = i as f32 / 24.0 * std::f32::consts::TAU + elapsed * 0.05;
                    let r1 = r_inner * ring_scale + 10.0;
                    let r2 = r1 + 8.0;
                    painter.line_segment(
                        [
                            center + Vec2::new(a.cos(), a.sin()) * r1,
                            center + Vec2::new(a.cos(), a.sin()) * r2,
                        ],
                        Stroke::new(1.0_f32, theme::gold_alpha(0.14 * alpha)),
                    );
                }

                // Central singularity glyph.
                painter.circle_stroke(
                    center,
                    30.0 * fit,
                    Stroke::new(1.3_f32, theme::gold_alpha(0.55 * alpha)),
                );
                painter.circle_filled(
                    center,
                    14.0 * fit,
                    Color32::from_rgba_unmultiplied(3, 4, 8, (230.0 * alpha) as u8),
                );
                painter.circle_filled(center, 2.6, theme::gold_alpha(0.95 * alpha));
                theme::paint_tracked_text(
                    &painter,
                    center + Vec2::new(0.0, 45.0 * fit),
                    Align2::CENTER_TOP,
                    "SINGULARITY",
                    egui::FontId::proportional(9.5),
                    theme::gold_alpha(0.5 * alpha),
                    1.6,
                );

                let mut hovered_index: Option<usize> = None;
                let mut clicked_index: Option<usize> = None;
                for (idx, item) in items.iter().enumerate() {
                    let pos = positions[idx];
                    let btn_r = item.radius * fit;
                    let hit = Rect::from_center_size(pos, Vec2::splat(btn_r * 2.0));
                    let resp = ui.interact(hit, ui.id().with(("radial-item", idx)), Sense::click());
                    if resp.hovered() {
                        hovered_index = Some(idx);
                    }
                    if resp.clicked() {
                        clicked_index = Some(idx);
                    }
                }
                // Labels also count as hover/click targets via slightly larger rects.
                for (idx, item) in items.iter().enumerate() {
                    let pos = positions[idx];
                    let btn_r = item.radius * fit;
                    let hovered = hovered_index == Some(idx);
                    let scale = if hovered { 1.14 } else { 1.0 }
                        + if reduce_motion { 0.0 } else { 0.04 * (1.0 - t) };
                    let rr = btn_r * scale;
                    if hovered {
                        painter.circle_filled(pos, rr + 10.0, theme::gold_alpha(0.15 * alpha));
                    }
                    painter.circle_filled(
                        pos,
                        rr,
                        if hovered {
                            Color32::from_rgba_unmultiplied(38, 30, 22, (240.0 * alpha) as u8)
                        } else {
                            Color32::from_rgba_unmultiplied(14, 16, 28, (228.0 * alpha) as u8)
                        },
                    );
                    painter.circle_stroke(
                        pos,
                        rr,
                        Stroke::new(
                            if hovered { 1.7_f32 } else { 1.0_f32 },
                            if hovered {
                                theme::with_alpha(GOLD_BRIGHT, alpha)
                            } else {
                                theme::gold_alpha(0.48 * alpha)
                            },
                        ),
                    );
                    let icon_col = if hovered {
                        theme::with_alpha(Color32::from_rgb(255, 228, 186), alpha)
                    } else {
                        theme::with_alpha(GOLD, alpha)
                    };
                    theme::draw_icon(&painter, item.icon, pos, rr * 0.5, icon_col);
                    // Label under the button.
                    let label_pos = pos + Vec2::new(0.0, rr + 9.0);
                    let font = egui::FontId::proportional(if hovered { 14.5 } else { 13.5 });
                    let color = if hovered {
                        theme::with_alpha(GOLD_BRIGHT, alpha)
                    } else {
                        theme::with_alpha(TEXT, alpha * 0.92)
                    };
                    let galley = painter.layout_no_wrap(item.label.to_owned(), font, color);
                    let w = galley.size().x;
                    let h = galley.size().y;
                    let label_rect = Rect::from_min_size(
                        Pos2::new(label_pos.x - w * 0.5, label_pos.y),
                        Vec2::new(w, h),
                    );
                    // Subtle text shadow for contrast over the scene.
                    let shadow_galley = painter.layout_no_wrap(
                        item.label.to_owned(),
                        egui::FontId::proportional(if hovered { 14.5 } else { 13.5 }),
                        Color32::from_rgba_unmultiplied(0, 0, 0, (170.0 * alpha) as u8),
                    );
                    painter.galley(label_rect.min + Vec2::new(0.8, 1.2), shadow_galley, color);
                    painter.galley(label_rect.min, galley, color);
                    if hovered {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let _ = (item.outer, GOLD, MUTED);
                }

                // Resolve click: items first, otherwise a click outside closes.
                if let Some(idx) = clicked_index {
                    action = Some(items[idx].action);
                } else if bg_resp.clicked() {
                    close_requested = true;
                }
                let _ = hovered_index;
            });

        if let Some(act) = action {
            self.audio.sfx(Sfx::Click);
            self.perform_radial_action(ctx, act);
        } else if close_requested {
            self.radial = None;
            self.audio.sfx(Sfx::Click);
        }
    }

    fn perform_radial_action(&mut self, ctx: &egui::Context, action: RadialAction) {
        match action {
            RadialAction::NewNote => {
                self.create_doc_open(ctx, DocType::Note, "Untitled note", "## Notes\n\n", |_| {});
            }
            RadialAction::NewJournal => self.open_daily_doc(ctx, DailyKind::Journal),
            RadialAction::NewPlan => self.open_daily_doc(ctx, DailyKind::Plan),
            RadialAction::NewTask => {
                self.create_doc_open(
                    ctx,
                    DocType::Task,
                    "Untitled task",
                    "## Notes\n\n- [ ] ",
                    |doc| {
                        if doc.task.is_none() {
                            doc.task = Some(TaskData::default());
                        }
                    },
                );
            }
            RadialAction::NewEvent => {
                let start_local = format::next_local_full_hour(Local::now());
                let end_local = start_local + ChronoDuration::hours(1);
                let start = start_local.with_timezone(&Utc);
                let end = end_local.with_timezone(&Utc);
                self.create_doc_open(ctx, DocType::Event, "Untitled event", "", move |doc| {
                    doc.event = Some(EventData {
                        start,
                        end,
                        all_day: false,
                        location: None,
                        reminders: Vec::new(),
                        recurrence: None,
                    });
                });
            }
            RadialAction::Calendar => self.open_overlay(Overlay::Calendar),
            RadialAction::Search => self.open_search(None),
            RadialAction::Missions => self.open_overlay(Overlay::Missions),
            RadialAction::Projects => self.open_overlay(Overlay::Projects),
            RadialAction::Universes => self.open_overlay(Overlay::Universes),
            RadialAction::Settings => self.open_overlay(Overlay::Settings(SettingsTab::General)),
        }
    }

    /// Ensure today's journal or plan exists (birth effect if newly created)
    /// and open it in the editor.
    pub(crate) fn open_daily_doc(&mut self, ctx: &egui::Context, kind: DailyKind) {
        let date = self.today;
        let existed = self
            .universe
            .docs
            .iter()
            .any(|d| d.doc_type == kind.doc_type() && d.daily_date == Some(date));
        match self.universe.ensure_daily_doc(date, kind) {
            Ok(id) => {
                if !existed {
                    self.births.insert(id, Instant::now());
                    self.audio.sfx(Sfx::Create);
                }
                self.mark_layout_dirty();
                self.rebuild_layout_if_dirty();
                self.radial = None;
                self.overlay = None;
                self.open_doc_by_id(ctx, id);
            }
            Err(e) => self.push_toast(
                format!("Could not open daily document: {e}"),
                ToastKind::Error,
            ),
        }
    }
}
