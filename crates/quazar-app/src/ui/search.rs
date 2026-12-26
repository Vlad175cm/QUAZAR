//! Floating search palette (FTS5 via `quazar-core`, live results, type filter).

use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use quazar_core::DocType;

use crate::app::QuazarApp;
use crate::format;
use crate::layout;
use crate::theme::{self, Icon, GOLD, GOLD_BRIGHT, MUTED, TEXT};
use crate::ui::{centered_x, glass_window, Overlay};

const OUTER_W: f32 = 680.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchCmd {
    Select(Uuid),
    OpenEditor(Uuid),
}

use uuid::Uuid;

impl QuazarApp {
    pub(crate) fn draw_search(&mut self, ctx: &egui::Context, now: Instant) {
        if self.overlay != Some(Overlay::Search) {
            return;
        }
        let screen = ctx.screen_rect();
        let alpha = theme::anim_alpha(now, self.ui_opened_at, self.config.reduce_motion);
        let pos = Pos2::new(centered_x(screen, OUTER_W), screen.top() + 66.0);
        let mut search = std::mem::take(&mut self.search);
        let mut cmd: Option<SearchCmd> = None;

        let keys = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Enter),
            )
        });

        let _ = glass_window(
            ctx,
            "search",
            pos,
            OUTER_W,
            alpha,
            self.config.reduce_motion,
            |ui| {
                // --- Input row -------------------------------------------------
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                    theme::draw_icon(ui.painter(), Icon::Search, icon_rect.center(), 9.5, GOLD);
                    let edit = egui::TextEdit::singleline(&mut search.query)
                        .hint_text("Search documents…")
                        .font(FontId::proportional(17.0))
                        .desired_width(ui.available_width() - 150.0)
                        .margin(egui::Margin::symmetric(8, 7))
                        .frame(false);
                    let resp = ui.add(edit);
                    if search.focus_requested {
                        resp.request_focus();
                        search.focus_requested = false;
                    }
                    if resp.changed() {
                        search.dirty = true;
                        search.selected = 0;
                    }
                    // Type filter.
                    let before = search.filter;
                    egui::ComboBox::from_id_salt("search-filter")
                        .selected_text(match search.filter {
                            Some(t) => t.label(),
                            None => "Any type",
                        })
                        .width(112.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut search.filter, None, "Any type");
                            for t in DocType::ALL {
                                ui.selectable_value(&mut search.filter, Some(t), t.label());
                            }
                        });
                    if search.filter != before {
                        search.dirty = true;
                        search.selected = 0;
                    }
                });
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // --- Query / results ------------------------------------------
                if search.dirty {
                    match self.universe.search(&search.query, search.filter) {
                        Ok(hits) => search.results = hits,
                        Err(e) => {
                            log::warn!("search failed: {e}");
                            search.results.clear();
                        }
                    }
                    search.dirty = false;
                    if search.results.is_empty() {
                        search.selected = 0;
                    } else {
                        search.selected = search.selected.min(search.results.len() - 1);
                    }
                }
                if !search.results.is_empty() {
                    let len = search.results.len();
                    if keys.0 {
                        search.selected = if search.selected == 0 {
                            len - 1
                        } else {
                            search.selected - 1
                        };
                    }
                    if keys.1 {
                        search.selected = (search.selected + 1) % len;
                    }
                }
                if keys.2 && !search.results.is_empty() {
                    if let Some(hit) = search.results.get(search.selected) {
                        cmd = Some(SearchCmd::Select(hit.id));
                    }
                }

                if search.results.is_empty() {
                    ui.add_space(18.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new(if search.query.trim().is_empty() {
                                "No documents yet — open the radial menu to create one"
                            } else {
                                "No documents match your search"
                            })
                            .color(MUTED)
                            .size(14.0),
                        );
                    });
                    ui.add_space(18.0);
                } else {
                    let avail_w = ui.available_width();
                    egui::ScrollArea::vertical()
                        .id_salt("search-results")
                        .max_height(8.0 * 64.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            for (idx, hit) in search.results.iter().enumerate() {
                                let selected = idx == search.selected;
                                let (rect, resp) = ui
                                    .allocate_exact_size(Vec2::new(avail_w, 60.0), Sense::click());
                                let hovered = resp.hovered();
                                if hovered || selected {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let painter = ui.painter();
                                if selected || hovered {
                                    painter.rect_filled(
                                        rect,
                                        CornerRadius::same(8),
                                        Color32::from_rgba_unmultiplied(
                                            246,
                                            193,
                                            119,
                                            if selected { 30 } else { 16 },
                                        ),
                                    );
                                }
                                if selected {
                                    painter.rect_stroke(
                                        rect,
                                        CornerRadius::same(8),
                                        Stroke::new(1.0_f32, theme::gold_alpha(0.55)),
                                        StrokeKind::Inside,
                                    );
                                }
                                let dot_color =
                                    format::linear_to_color32(layout::doc_color(hit.doc_type));
                                painter.circle_filled(
                                    Pos2::new(rect.left() + 18.0, rect.top() + 19.0),
                                    4.5,
                                    dot_color,
                                );
                                painter.text(
                                    Pos2::new(rect.left() + 34.0, rect.top() + 8.0),
                                    Align2::LEFT_TOP,
                                    &hit.title,
                                    FontId::proportional(14.5),
                                    if selected || hovered {
                                        GOLD_BRIGHT
                                    } else {
                                        TEXT
                                    },
                                );
                                painter.text(
                                    Pos2::new(rect.right() - 12.0, rect.top() + 10.0),
                                    Align2::RIGHT_TOP,
                                    hit.doc_type.label(),
                                    FontId::proportional(11.0),
                                    MUTED,
                                );
                                let snippet = if hit.snippet.trim().is_empty() {
                                    "No content yet"
                                } else {
                                    hit.snippet.trim()
                                };
                                let clip = Rect::from_min_max(
                                    Pos2::new(rect.left() + 34.0, rect.top() + 27.0),
                                    Pos2::new(rect.right() - 12.0, rect.bottom() - 4.0),
                                );
                                let p = painter.with_clip_rect(clip);
                                let galley = p.layout(
                                    snippet.to_owned(),
                                    FontId::proportional(12.0),
                                    MUTED,
                                    (avail_w - 48.0).max(40.0),
                                );
                                p.galley(clip.min, galley, MUTED);
                                if resp.clicked() {
                                    search.selected = idx;
                                }
                                if resp.double_clicked() {
                                    search.selected = idx;
                                    cmd = Some(SearchCmd::OpenEditor(hit.id));
                                }
                            }
                        });
                    // Keep the selected row visible while navigating with arrows.
                    if keys.0 || keys.1 {
                        let row = search.selected as f32 * 63.0;
                        let target = row - 2.0 * 63.0;
                        ui.scroll_to_rect(
                            Rect::from_min_size(
                                Pos2::new(0.0, target.max(0.0)),
                                Vec2::new(avail_w, 63.0 * 4.0),
                            ),
                            Some(egui::Align::Min),
                        );
                    }
                }

                // --- Footer ----------------------------------------------------
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(
                            "Enter — fly to star · Esc — close · double-click to edit",
                        )
                        .color(MUTED)
                        .size(11.5),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_open = !search.results.is_empty();
                        let btn = theme::ghost_button("Open");
                        if ui.add_enabled(can_open, btn).clicked() {
                            if let Some(hit) = search.results.get(search.selected) {
                                cmd = Some(SearchCmd::OpenEditor(hit.id));
                            }
                        }
                    });
                });
            },
        );

        self.search = search;
        match cmd {
            Some(SearchCmd::Select(id)) => {
                // search_select already plays Sfx::Select.
                self.search_select(id);
            }
            Some(SearchCmd::OpenEditor(id)) => {
                // Flush the previous editor (if any) then open directly.
                if self.flush_editor() {
                    self.editor = None;
                    self.open_doc = None;
                    self.overlay = None;
                    self.open_doc_by_id(ctx, id);
                } else {
                    self.push_toast(
                        "Could not save the open document",
                        crate::ui::ToastKind::Error,
                    );
                }
            }
            None => {}
        }
        let _ = GOLD;
    }
}
