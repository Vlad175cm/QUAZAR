//! Missions, Projects ("Planetary Systems"), Universes and the F1 help card.

use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};
use quazar_core::{DocType, ProjectData, ProjectStatus};
use uuid::Uuid;

use crate::app::QuazarApp;
use crate::layout;
use crate::theme::{self, Icon, GOLD, GOLD_BRIGHT, MUTED, SUCCESS, TEXT};
use crate::ui::{centered_x, glass_window, Overlay, ToastKind, UniversesState};

fn close_button(ui: &mut egui::Ui) -> bool {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        theme::icon_button(ui, Icon::Close, 26.0)
            .on_hover_text("Close (Esc)")
            .clicked()
    })
    .inner
}

impl QuazarApp {
    // -----------------------------------------------------------------------
    // Missions
    // -----------------------------------------------------------------------

    pub(crate) fn draw_missions(&mut self, ctx: &egui::Context, now: Instant) {
        if self.overlay != Some(Overlay::Missions) {
            return;
        }
        let screen = ctx.screen_rect();
        let outer_w = 640.0;
        let alpha = theme::anim_alpha(now, self.ui_opened_at, self.config.reduce_motion);
        let pos = Pos2::new(
            centered_x(screen, outer_w),
            (screen.center().y - 290.0).max(48.0),
        );

        struct MissionRow {
            id: Uuid,
            title: String,
            done: u32,
            total: u32,
            progress: f32,
            completed: bool,
        }
        let mut rows: Vec<MissionRow> = self
            .universe
            .docs
            .iter()
            .filter(|d| d.doc_type == DocType::Mission)
            .map(|d| {
                let m = d.mission.as_ref();
                let (done, total) = m.map(|m| m.progress_counts()).unwrap_or((0, 0));
                let progress = m.map(|m| m.progress()).unwrap_or(0.0);
                let completed =
                    m.and_then(|m| m.completed_at).is_some() || (total > 0 && done == total);
                MissionRow {
                    id: d.id,
                    title: d.title.clone(),
                    done,
                    total,
                    progress,
                    completed,
                }
            })
            .collect();
        rows.sort_by(|a, b| a.completed.cmp(&b.completed).then(a.title.cmp(&b.title)));

        let mut open: Option<Uuid> = None;
        let mut new_mission = false;
        let mut close = false;
        let _ = glass_window(
            ctx,
            "missions",
            pos,
            outer_w,
            alpha,
            self.config.reduce_motion,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Missions").size(20.0).strong().color(TEXT));
                    ui.label(
                        RichText::new("Long-horizon goals with stages and progress")
                            .size(12.0)
                            .color(MUTED),
                    );
                    if close_button(ui) {
                        close = true;
                    }
                });
                ui.add_space(6.0);

                if rows.is_empty() {
                    ui.add_space(14.0);
                    ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No missions yet.")
                            .size(15.0)
                            .color(TEXT),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Break a long-horizon goal into stages and watch the progress fill.")
                            .size(12.5)
                            .color(MUTED),
                    );
                    ui.add_space(10.0);
                    if ui.add(theme::primary_button("New Mission")).clicked() {
                        new_mission = true;
                    }
                });
                    ui.add_space(14.0);
                } else {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} mission(s)", rows.len()))
                                .color(MUTED)
                                .size(12.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(theme::primary_button("New Mission")).clicked() {
                                new_mission = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    let avail_w = ui.available_width();
                    egui::ScrollArea::vertical()
                        .id_salt("missions-list")
                        .max_height((screen.height() - 240.0).max(160.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for row in &rows {
                                let (rect, resp) = ui
                                    .allocate_exact_size(Vec2::new(avail_w, 64.0), Sense::click());
                                let hovered = resp.hovered();
                                if hovered {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let painter = ui.painter();
                                painter.rect_filled(
                                    rect,
                                    CornerRadius::same(9),
                                    if hovered {
                                        Color32::from_rgba_unmultiplied(246, 193, 119, 22)
                                    } else {
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 7)
                                    },
                                );
                                if hovered {
                                    painter.rect_stroke(
                                        rect,
                                        CornerRadius::same(9),
                                        Stroke::new(1.0_f32, theme::gold_alpha(0.5)),
                                        StrokeKind::Inside,
                                    );
                                }
                                painter.text(
                                    Pos2::new(rect.left() + 14.0, rect.top() + 10.0),
                                    Align2::LEFT_TOP,
                                    &row.title,
                                    FontId::proportional(15.0),
                                    if hovered { GOLD_BRIGHT } else { TEXT },
                                );
                                // Progress bar.
                                let bar_x = rect.left() + 14.0;
                                let bar_y = rect.top() + 36.0;
                                let bar_w = (rect.width() - 210.0).max(120.0);
                                let bar_rect = Rect::from_min_size(
                                    Pos2::new(bar_x, bar_y),
                                    Vec2::new(bar_w, 7.0),
                                );
                                painter.rect_filled(
                                    bar_rect,
                                    CornerRadius::same(4),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 22),
                                );
                                if row.progress > 0.0 {
                                    let fill = Rect::from_min_size(
                                        bar_rect.min,
                                        Vec2::new(bar_w * row.progress.clamp(0.0, 1.0), 7.0),
                                    );
                                    painter.rect_filled(
                                        fill,
                                        CornerRadius::same(4),
                                        if row.completed { SUCCESS } else { GOLD },
                                    );
                                }
                                painter.text(
                                    Pos2::new(bar_rect.right() + 10.0, bar_y + 3.5),
                                    Align2::LEFT_CENTER,
                                    format!(
                                        "{} / {} stages · {:.0}%",
                                        row.done,
                                        row.total,
                                        row.progress * 100.0
                                    ),
                                    FontId::proportional(11.5),
                                    MUTED,
                                );
                                if row.completed {
                                    let chip = Rect::from_min_size(
                                        Pos2::new(rect.right() - 96.0, rect.top() + 14.0),
                                        Vec2::new(82.0, 20.0),
                                    );
                                    painter.rect_filled(
                                        chip,
                                        CornerRadius::same(8),
                                        Color32::from_rgba_unmultiplied(143, 227, 176, 30),
                                    );
                                    painter.rect_stroke(
                                        chip,
                                        CornerRadius::same(8),
                                        Stroke::new(1.0_f32, theme::with_alpha(SUCCESS, 0.6)),
                                        StrokeKind::Inside,
                                    );
                                    painter.text(
                                        chip.center(),
                                        Align2::CENTER_CENTER,
                                        "Completed",
                                        FontId::proportional(11.0),
                                        SUCCESS,
                                    );
                                } else {
                                    painter.text(
                                        Pos2::new(rect.right() - 14.0, rect.top() + 16.0),
                                        Align2::RIGHT_TOP,
                                        "Active",
                                        FontId::proportional(11.5),
                                        GOLD,
                                    );
                                }
                                if resp.clicked() {
                                    open = Some(row.id);
                                }
                            }
                            ui.add_space(4.0);
                        });
                }
            },
        );

        if close {
            self.close_overlay();
            return;
        }
        if new_mission {
            self.create_doc_open(
                ctx,
                DocType::Mission,
                "Untitled mission",
                "## Objective\n\n## Notes\n",
                |doc| {
                    if doc.mission.is_none() {
                        doc.mission = Some(quazar_core::MissionData::default());
                    }
                },
            );
            return;
        }
        if let Some(id) = open {
            self.overlay = None;
            self.open_doc_by_id(ctx, id);
        }
    }

    // -----------------------------------------------------------------------
    // Projects ("Planetary Systems")
    // -----------------------------------------------------------------------

    pub(crate) fn draw_projects(&mut self, ctx: &egui::Context, now: Instant) {
        if self.overlay != Some(Overlay::Projects) {
            return;
        }
        let screen = ctx.screen_rect();
        let outer_w = 640.0;
        let alpha = theme::anim_alpha(now, self.ui_opened_at, self.config.reduce_motion);
        let pos = Pos2::new(
            centered_x(screen, outer_w),
            (screen.center().y - 280.0).max(48.0),
        );

        struct ProjectRow {
            id: Uuid,
            title: String,
            kind: layout::PlanetKind,
            status: ProjectStatus,
            done: u32,
            total: u32,
        }
        let mut rows: Vec<ProjectRow> = self
            .layout
            .projects
            .iter()
            .filter_map(|p| {
                let doc = self.universe.get(p.id)?;
                let status = doc
                    .project
                    .as_ref()
                    .map(|pr| pr.status)
                    .unwrap_or(ProjectStatus::Active);
                let (done, total) = self.universe.project_progress(p.id);
                Some(ProjectRow {
                    id: p.id,
                    title: doc.title.clone(),
                    kind: p.kind,
                    status,
                    done,
                    total,
                })
            })
            .collect();
        rows.sort_by_key(|a| a.title.to_lowercase());

        let mut open: Option<Uuid> = None;
        let mut new_project = false;
        let mut close = false;
        let _ = glass_window(
            ctx,
            "projects",
            pos,
            outer_w,
            alpha,
            self.config.reduce_motion,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Planetary Systems")
                            .size(20.0)
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new("Every project is a planet with its own orbit of documents")
                            .size(12.0)
                            .color(MUTED),
                    );
                    if close_button(ui) {
                        close = true;
                    }
                });
                ui.add_space(6.0);

                if rows.is_empty() {
                    ui.add_space(14.0);
                    ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No planetary systems yet.").size(15.0).color(TEXT));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Create a project and it becomes a planet with its own cluster of documents.")
                            .size(12.5)
                            .color(MUTED),
                    );
                    ui.add_space(10.0);
                    if ui.add(theme::primary_button("New Project")).clicked() {
                        new_project = true;
                    }
                });
                    ui.add_space(14.0);
                } else {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} planetary system(s)", rows.len()))
                                .color(MUTED)
                                .size(12.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(theme::primary_button("New Project")).clicked() {
                                new_project = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    let avail_w = ui.available_width();
                    egui::ScrollArea::vertical()
                        .id_salt("projects-list")
                        .max_height((screen.height() - 240.0).max(160.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for row in &rows {
                                let (rect, resp) = ui
                                    .allocate_exact_size(Vec2::new(avail_w, 62.0), Sense::click());
                                let hovered = resp.hovered();
                                if hovered {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let painter = ui.painter();
                                painter.rect_filled(
                                    rect,
                                    CornerRadius::same(9),
                                    if hovered {
                                        Color32::from_rgba_unmultiplied(246, 193, 119, 22)
                                    } else {
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 7)
                                    },
                                );
                                if hovered {
                                    painter.rect_stroke(
                                        rect,
                                        CornerRadius::same(9),
                                        Stroke::new(1.0_f32, theme::gold_alpha(0.5)),
                                        StrokeKind::Inside,
                                    );
                                }
                                // Planet glyph (colored by model family).
                                let planet_color = match row.kind {
                                    layout::PlanetKind::Terran => Color32::from_rgb(110, 168, 254),
                                    layout::PlanetKind::Ringed => Color32::from_rgb(244, 178, 108),
                                };
                                theme::draw_icon(
                                    painter,
                                    Icon::Planet,
                                    Pos2::new(rect.left() + 28.0, rect.center().y),
                                    12.0,
                                    planet_color,
                                );
                                painter.text(
                                    Pos2::new(rect.left() + 56.0, rect.top() + 10.0),
                                    Align2::LEFT_TOP,
                                    &row.title,
                                    FontId::proportional(15.0),
                                    if hovered { GOLD_BRIGHT } else { TEXT },
                                );
                                painter.text(
                                    Pos2::new(rect.left() + 56.0, rect.top() + 34.0),
                                    Align2::LEFT_TOP,
                                    format!(
                                        "{} · {} / {} tasks done",
                                        row.kind.label(),
                                        row.done,
                                        row.total
                                    ),
                                    FontId::proportional(11.5),
                                    MUTED,
                                );
                                // Status badge.
                                let (label, color) = match row.status {
                                    ProjectStatus::Active => ("Active", GOLD),
                                    ProjectStatus::Completed => ("Completed", SUCCESS),
                                };
                                painter.text(
                                    Pos2::new(rect.right() - 14.0, rect.center().y),
                                    Align2::RIGHT_CENTER,
                                    label,
                                    FontId::proportional(12.0),
                                    color,
                                );
                                if resp.clicked() {
                                    open = Some(row.id);
                                }
                            }
                            ui.add_space(4.0);
                        });
                }
            },
        );

        if close {
            self.close_overlay();
            return;
        }
        if new_project {
            self.create_doc_open(
                ctx,
                DocType::Project,
                "Untitled project",
                "## Vision\n\n## Notes\n",
                |doc| {
                    if doc.project.is_none() {
                        doc.project = Some(ProjectData::default());
                    }
                },
            );
            return;
        }
        if let Some(id) = open {
            self.overlay = None;
            self.open_doc_by_id(ctx, id);
        }
    }

    // -----------------------------------------------------------------------
    // Universes
    // -----------------------------------------------------------------------

    pub(crate) fn draw_universes(&mut self, ctx: &egui::Context, now: Instant) {
        if self.overlay != Some(Overlay::Universes) {
            return;
        }
        let screen = ctx.screen_rect();
        let outer_w = 660.0;
        let alpha = theme::anim_alpha(now, self.ui_opened_at, self.config.reduce_motion);
        let pos = Pos2::new(
            centered_x(screen, outer_w),
            (screen.center().y - 310.0).max(44.0),
        );
        let current_id = self.config.current_universe;

        enum UnivCmd {
            Close,
            Enter(Uuid),
            Create,
            CreateDemo,
            Backup,
        }
        let mut universes: UniversesState = std::mem::take(&mut self.universes);
        let mut cmds: Vec<UnivCmd> = Vec::new();
        let _ = glass_window(
            ctx,
            "universes",
            pos,
            outer_w,
            alpha,
            self.config.reduce_motion,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Universes").size(20.0).strong().color(TEXT));
                    ui.label(
                        RichText::new("Independent vaults with their own palette and index")
                            .size(12.0)
                            .color(MUTED),
                    );
                    if close_button(ui) {
                        cmds.push(UnivCmd::Close);
                    }
                });
                ui.add_space(6.0);

                let avail_w = ui.available_width();
                egui::ScrollArea::vertical()
                    .id_salt("universes-list")
                    .max_height(220.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if universes.list.is_empty() {
                            theme::hint_text(ui, "No universes found in the vault folder.");
                        }
                        for summary in &universes.list {
                            let active = Some(summary.id) == current_id;
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::new(avail_w, 54.0), Sense::hover());
                            let painter = ui.painter();
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(9),
                                if active {
                                    Color32::from_rgba_unmultiplied(246, 193, 119, 26)
                                } else {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 7)
                                },
                            );
                            if active {
                                painter.rect_stroke(
                                    rect,
                                    CornerRadius::same(9),
                                    Stroke::new(1.0_f32, theme::gold_alpha(0.6)),
                                    StrokeKind::Inside,
                                );
                            }
                            painter.text(
                                Pos2::new(rect.left() + 14.0, rect.top() + 10.0),
                                Align2::LEFT_TOP,
                                &summary.name,
                                FontId::proportional(15.0),
                                if active { GOLD_BRIGHT } else { TEXT },
                            );
                            painter.text(
                                Pos2::new(rect.left() + 14.0, rect.top() + 31.0),
                                Align2::LEFT_TOP,
                                format!(
                                    "{} document(s) · palette {}",
                                    summary.doc_count, summary.palette
                                ),
                                FontId::proportional(11.5),
                                MUTED,
                            );
                            if active {
                                painter.text(
                                    Pos2::new(rect.right() - 14.0, rect.center().y),
                                    Align2::RIGHT_CENTER,
                                    "Active",
                                    FontId::proportional(12.0),
                                    SUCCESS,
                                );
                            } else {
                                // Clicking the row or the Enter button switches universes.
                                let row_resp = ui.interact(
                                    Rect::from_min_size(
                                        Pos2::new(rect.left(), rect.top()),
                                        Vec2::new(avail_w - 104.0, 54.0),
                                    ),
                                    ui.id().with(("univ-row", summary.id)),
                                    Sense::click(),
                                );
                                if row_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if row_resp.clicked() {
                                    cmds.push(UnivCmd::Enter(summary.id));
                                }
                                let btn_rect = Rect::from_min_size(
                                    Pos2::new(rect.right() - 100.0, rect.top() + 12.0),
                                    Vec2::new(86.0, 30.0),
                                );
                                let btn = ui.put(btn_rect, theme::ghost_button("Enter"));
                                if btn.clicked() {
                                    cmds.push(UnivCmd::Enter(summary.id));
                                }
                            }
                        }
                    });
                ui.add_space(6.0);
                ui.separator();

                // --- New universe ---------------------------------------------
                theme::section_heading(ui, "New universe");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut universes.name)
                            .hint_text("Universe name")
                            .desired_width(210.0),
                    );
                    egui::ComboBox::from_id_salt("new-universe-palette")
                        .selected_text(palette_label(&universes.palette))
                        .width(130.0)
                        .show_ui(ui, |ui| {
                            for (value, label) in [
                                ("gargantua", "Gargantua"),
                                ("quasar", "Quasar"),
                                ("crimson", "Crimson"),
                                ("monochrome", "Monochrome"),
                            ] {
                                ui.selectable_value(
                                    &mut universes.palette,
                                    value.to_string(),
                                    label,
                                );
                            }
                        });
                    if ui.add(theme::primary_button("Create")).clicked() {
                        cmds.push(UnivCmd::Create);
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add(theme::ghost_button("Create Demo Universe"))
                        .clicked()
                    {
                        cmds.push(UnivCmd::CreateDemo);
                    }
                    if ui.add(theme::ghost_button("Backup Current")).clicked() {
                        cmds.push(UnivCmd::Backup);
                    }
                    theme::hint_text(
                        ui,
                        "Demo creates a new universe with 36 showcase documents.",
                    );
                });
            },
        );

        for cmd in cmds {
            match cmd {
                UnivCmd::Close => {
                    self.close_overlay();
                    break;
                }
                UnivCmd::Enter(id) => {
                    if let Some(summary) = universes.list.iter().find(|s| s.id == id).cloned() {
                        self.switch_universe(ctx, &summary);
                    }
                }
                UnivCmd::Create => {
                    let name = universes.name.clone();
                    let palette = universes.palette.clone();
                    self.create_universe_flow(ctx, &name, &palette, false);
                }
                UnivCmd::CreateDemo => {
                    self.create_universe_flow(ctx, "Demo Universe", "gargantua", true);
                }
                UnivCmd::Backup => match self.universe.backup_now() {
                    Ok(path) => {
                        let name = path
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        self.push_toast(format!("Backup created: {name}"), ToastKind::Success);
                    }
                    Err(e) => {
                        self.push_toast(format!("Could not create backup: {e}"), ToastKind::Error)
                    }
                },
            }
        }
        self.refresh_universes_list();
        universes.list = self.universes.list.clone();
        self.universes = universes;
    }

    // -----------------------------------------------------------------------
    // Help (F1)
    // -----------------------------------------------------------------------

    pub(crate) fn draw_help(&mut self, ctx: &egui::Context, now: Instant) {
        if self.overlay != Some(Overlay::Help) {
            return;
        }
        let screen = ctx.screen_rect();
        let outer_w = 640.0;
        let alpha = theme::anim_alpha(now, self.ui_opened_at, self.config.reduce_motion);
        let pos = Pos2::new(
            centered_x(screen, outer_w),
            (screen.center().y - 330.0).max(36.0),
        );
        let mut close = false;
        let _ = glass_window(
            ctx,
            "help",
            pos,
            outer_w,
            alpha,
            self.config.reduce_motion,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Shortcuts").size(20.0).strong().color(TEXT));
                    ui.label(
                        RichText::new("Everything is on demand — press F1 to toggle this card")
                            .size(12.0)
                            .color(MUTED),
                    );
                    if close_button(ui) {
                        close = true;
                    }
                });
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .id_salt("help-scroll")
                    .max_height((screen.height() - 180.0).max(200.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let sections: &[(&str, &[(&str, &str)])] = &[
                            (
                                "Exploring space",
                                &[
                                    ("Left-drag", "Orbit camera around the current focus"),
                                    ("Middle-drag / Shift+left-drag", "Pan the focus"),
                                    ("Mouse wheel", "Zoom in / out"),
                                    ("W A S D", "Move the focus horizontally"),
                                    ("Q / E", "Move the focus down / up"),
                                    ("Shift (hold)", "Move 3× faster"),
                                    ("Space", "Brake camera momentum"),
                                    ("Home", "Fly back to the black hole"),
                                    ("Left-click a star", "Fly to the star and open its document"),
                                    ("Left-click the black hole", "Open the radial menu"),
                                    ("Esc", "Close the topmost layer, or fly back"),
                                    ("F11", "Toggle fullscreen"),
                                ],
                            ),
                            (
                                "Radial menu",
                                &[
                                    (
                                        "Inner ring",
                                        "New Note, New Journal, New Plan, New Task, New Event",
                                    ),
                                    (
                                        "Outer ring",
                                        "Calendar, Search, Missions, Projects, Universes, Settings",
                                    ),
                                    ("Click outside / Esc", "Close the menu"),
                                ],
                            ),
                            (
                                "Document editor",
                                &[
                                    ("Ctrl+E", "Toggle Markdown source / preview"),
                                    ("Ctrl+S", "Save immediately"),
                                    ("Esc or close button", "Save pending changes and fly back"),
                                    (
                                        "[[Wikilink]] in preview",
                                        "Open the linked document, or create it",
                                    ),
                                    ("Checkbox in preview", "Toggle the task item in Markdown"),
                                ],
                            ),
                            (
                                "Search",
                                &[
                                    ("Ctrl+F or / (not typing)", "Open the search palette"),
                                    ("Up / Down", "Move through results"),
                                    ("Enter", "Fly to the star and highlight its links"),
                                    ("Enter again or Open", "Open the selected document"),
                                    ("Esc", "Close search"),
                                ],
                            ),
                            (
                                "Calendar & Temporal Space",
                                &[
                                    (
                                        "Click a date",
                                        "Fly to the date star and open the Day window",
                                    ),
                                    ("Today", "Reset the temporal anchor to today"),
                                    ("Left / Right arrows in Day", "Previous / next day"),
                                ],
                            ),
                            (
                                "Lock & diagnostics",
                                &[
                                    ("Ctrl+L", "Lock the interface (if a password is set)"),
                                    ("Any input", "Resets the idle-lock timer"),
                                    ("Enter on lock screen", "Submit password"),
                                    ("F1", "Toggle this shortcut card"),
                                    ("F3", "Toggle diagnostics overlay"),
                                ],
                            ),
                        ];
                        for (title, rows) in sections {
                            ui.add_space(4.0);
                            ui.label(RichText::new(*title).color(GOLD).size(12.5).strong());
                            ui.add_space(2.0);
                            egui::Grid::new(("help-grid", *title))
                                .num_columns(2)
                                .spacing(Vec2::new(18.0, 4.0))
                                .show(ui, |ui| {
                                    for (key, action) in rows.iter() {
                                        ui.label(
                                            RichText::new(*key)
                                                .monospace()
                                                .size(12.0)
                                                .color(GOLD_BRIGHT),
                                        );
                                        ui.label(RichText::new(*action).size(12.5).color(TEXT));
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(4.0);
                        }
                    });
            },
        );
        if close {
            self.close_overlay();
        }
    }
}

fn palette_label(palette: &str) -> &'static str {
    match palette.trim().to_ascii_lowercase().as_str() {
        "quasar" => "Quasar",
        "crimson" => "Crimson",
        "monochrome" => "Monochrome",
        _ => "Gargantua",
    }
}
