//! Overlay windows: Tasks, Missions, Planetary Systems (Projects), Universes
//! and Help — plus generic overlay open/close routing.

use std::path::PathBuf;

use chrono::{Duration, Local, Utc};
use macroquad::prelude::*;
use quazar_core::{
    seed_demo_universe, DocType, Document, ProjectStatus, TaskCompletion, TaskStatus, Universe,
    UniverseSummary,
};
use uuid::Uuid;

use crate::app::{create_universe, OverlayKind, QuazarApp, ToastKind};
use crate::audio::{ambient_for_palette, Sfx};
use crate::camera::CameraPose;
use crate::effects::{Effect, EffectKind};
use crate::format::{date_to_input, fmt_date, fmt_datetime_utc, fmt_time_utc, local_date_of};
use crate::gfx::{
    text_field, with_alpha, BtnStyle, FieldStyle, FontKind, Ui, C_BORDER_DARK, C_CYAN, C_DIM,
    C_GOLD, C_GOLD_BRIGHT, C_GREEN, C_INSET, C_LAVENDER, C_MUTED, C_PANEL_3, C_PEACH, C_PINK,
    C_PURPLE, C_PURPLE_DIM, C_RED, C_TEXT, C_VIOLET,
};
use crate::input::TextEdit;
use crate::scene::priority_color;

pub const FOCUS_TASKS_QUICK: u64 = 60;
pub const FOCUS_UNIV_NAME: u64 = 70;

pub const TASKS_RECT: Rect = Rect {
    x: 160.0,
    y: 26.0,
    w: 400.0,
    h: 398.0,
};
pub const MISSIONS_RECT: Rect = Rect {
    x: 180.0,
    y: 38.0,
    w: 360.0,
    h: 368.0,
};
pub const PROJECTS_RECT: Rect = Rect {
    x: 168.0,
    y: 34.0,
    w: 384.0,
    h: 378.0,
};
pub const UNIVERSES_RECT: Rect = Rect {
    x: 150.0,
    y: 26.0,
    w: 420.0,
    h: 398.0,
};
pub const HELP_RECT: Rect = Rect {
    x: 150.0,
    y: 22.0,
    w: 420.0,
    h: 406.0,
};
/// Title shown in the Help window frame.
pub const HELP_TITLE: &str = "Hotkeys — Controls";

pub const PALETTES: [&str; 4] = ["gargantua", "quasar", "crimson", "monochrome"];

/// Tasks window state.
#[derive(Clone, Debug, Default)]
pub struct TasksState {
    pub quick: TextEdit,
    pub scroll: f32,
}

/// Missions window state.
#[derive(Clone, Debug, Default)]
pub struct MissionsState {
    pub scroll: f32,
}

/// Projects window state.
#[derive(Clone, Debug, Default)]
pub struct ProjectsState {
    pub scroll: f32,
}

/// Universes window state.
#[derive(Clone, Debug)]
pub struct UniversesState {
    pub name_edit: TextEdit,
    pub palette_idx: usize,
    pub scroll: f32,
}

impl Default for UniversesState {
    fn default() -> Self {
        UniversesState {
            name_edit: TextEdit::single(),
            palette_idx: 0,
            scroll: 0.0,
        }
    }
}

/// Help window state.
#[derive(Clone, Debug, Default)]
pub struct HelpState {
    pub scroll: f32,
}

fn small_field_style() -> FieldStyle {
    FieldStyle {
        font: FontKind::Label,
        size: 10,
        text: C_TEXT,
        placeholder: C_DIM,
        line_h: 14.0,
        pad: 5.0,
    }
}

/// Clamped scrollbar helper entry: returns true when the row at `y` (content
/// coordinates) is fully inside the viewport `[top, bottom]`.
fn row_visible(y: f32, h: f32, top: f32, bottom: f32) -> bool {
    y >= top - 0.01 && y + h <= bottom + 0.01
}

impl QuazarApp {
    // -----------------------------------------------------------------------
    // Overlay routing
    // -----------------------------------------------------------------------

    pub(crate) fn open_overlay(&mut self, kind: OverlayKind, ui: &mut Ui) {
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast(
                "Save failed — close or fix the editor first",
                ToastKind::Error,
            );
            self.play(Sfx::Error);
            return;
        }
        match kind {
            OverlayKind::Calendar => {
                self.open_calendar_flow();
                return;
            }
            OverlayKind::Search => {
                self.open_search(ui);
                return;
            }
            OverlayKind::Day => {
                let today = self.today();
                self.open_day_flow(today, ui);
                return;
            }
            _ => {}
        }
        self.radial.close();
        self.focus = None;
        self.scene_press = None;
        match kind {
            OverlayKind::Tasks => {
                self.tasks_win.quick.clear();
                self.tasks_win.scroll = 0.0;
            }
            OverlayKind::Missions => self.missions_win.scroll = 0.0,
            OverlayKind::Projects => self.projects_win.scroll = 0.0,
            OverlayKind::Universes => {
                self.universes_win.name_edit.clear();
                self.universes_win.scroll = 0.0;
            }
            OverlayKind::Help => self.help_win.scroll = 0.0,
            OverlayKind::Settings => self.on_settings_open(),
            _ => {}
        }
        self.overlay = Some(kind);
        self.play(Sfx::Open);
    }

    /// Close the current overlay (flushing Day / clearing sensitive fields).
    pub(crate) fn close_overlay_flow(&mut self, ui: &mut Ui) {
        let _ = ui;
        let _ = self.close_overlay_state();
    }

    /// Ui-free overlay close used by [`Self::close_overlay_flow`] and the Help
    /// toggle. Returns false when the close was aborted (Day flush failure).
    pub(crate) fn close_overlay_state(&mut self) -> bool {
        match self.overlay {
            Some(OverlayKind::Day) => return self.close_day(),
            Some(OverlayKind::Settings) => self.on_settings_close(),
            _ => {}
        }
        self.overlay = None;
        self.focus = None;
        self.play(Sfx::Whoosh);
        true
    }

    /// F1 / Ctrl+H: toggle the Help window.
    pub(crate) fn toggle_help(&mut self, ui: &mut Ui) {
        let _ = ui;
        self.toggle_help_state();
    }

    /// Ui-free implementation of the Help toggle (testable without a GPU).
    /// When another overlay is open it is closed through the proper close
    /// path first (Day flush, Settings password wipe); if that fails the
    /// current overlay stays open and Help is not opened.
    pub(crate) fn toggle_help_state(&mut self) {
        if self.overlay == Some(OverlayKind::Help) {
            self.overlay = None;
            self.focus = None;
            return;
        }
        if self.overlay.is_some() && !self.close_overlay_state() {
            return;
        }
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast("Save failed — help not opened", ToastKind::Error);
            return;
        }
        self.radial.close();
        self.help_win.scroll = 0.0;
        self.overlay = Some(OverlayKind::Help);
        self.play(Sfx::Open);
    }

    pub(crate) fn draw_overlay(&mut self, ui: &mut Ui) {
        match self.overlay {
            Some(OverlayKind::Search) => self.draw_search(ui),
            Some(OverlayKind::Calendar) => self.draw_calendar(ui),
            Some(OverlayKind::Day) => self.draw_day(ui),
            Some(OverlayKind::Tasks) => self.draw_tasks_window(ui),
            Some(OverlayKind::Missions) => self.draw_missions_window(ui),
            Some(OverlayKind::Projects) => self.draw_projects_window(ui),
            Some(OverlayKind::Universes) => self.draw_universes_window(ui),
            Some(OverlayKind::Settings) => self.draw_settings(ui),
            Some(OverlayKind::Help) => self.draw_help_window(ui),
            None => {}
        }
    }

    // -----------------------------------------------------------------------
    // Tasks window
    // -----------------------------------------------------------------------

    fn complete_task_from_list(&mut self, id: Uuid) {
        match self.universe.complete_task(id) {
            Ok(completion) => {
                let msg = match completion {
                    TaskCompletion::Done => "Task completed".to_string(),
                    TaskCompletion::Recurred {
                        next_due,
                        next_scheduled,
                    } => match (next_due, next_scheduled) {
                        (Some(d), _) => format!("Recurred: {}", fmt_datetime_utc(d)),
                        (None, Some(d)) => format!("Recurred: {}", date_to_input(d)),
                        _ => "Recurred".to_string(),
                    },
                };
                self.toast(msg, ToastKind::Success);
                self.touch_layout();
                self.play(Sfx::Select);
            }
            Err(e) => {
                self.toast(format!("Complete failed: {e}"), ToastKind::Error);
                self.play(Sfx::Error);
            }
        }
    }

    pub(crate) fn draw_tasks_window(&mut self, ui: &mut Ui) {
        let rect = TASKS_RECT;
        let now = Utc::now();
        let today = self.today();
        let mut close = false;
        if ui.window_frame(rect, "tasks", "Tasks") {
            close = true;
        }

        // Quick add row.
        let inner_x = rect.x + 12.0;
        let inner_w = rect.w - 24.0;
        let qy = rect.y + 38.0;
        let field_rect = Rect::new(inner_x, qy, inner_w - 58.0, 22.0);
        let style = small_field_style();
        let out = text_field(
            ui,
            &mut self.tasks_win.quick,
            &mut self.focus,
            FOCUS_TASKS_QUICK,
            field_rect,
            "New task...",
            &style,
            true,
        );
        let mut add = out.submitted;
        if ui.button(
            Rect::new(field_rect.x + field_rect.w + 4.0, qy, 54.0, 22.0),
            "Add",
            Some("plus"),
            BtnStyle::Primary,
            true,
        ) {
            add = true;
        }
        if add {
            let title = self.tasks_win.quick.text.trim().to_string();
            if !title.is_empty() {
                match self.universe.create_doc(DocType::Task, &title) {
                    Ok(_) => {
                        self.tasks_win.quick.clear();
                        self.focus = None;
                        self.touch_layout();
                        self.play(Sfx::Create);
                    }
                    Err(e) => self.toast(format!("Could not create task: {e}"), ToastKind::Error),
                }
            }
        }

        // Group open tasks.
        let mut overdue: Vec<Document> = Vec::new();
        let mut today_v: Vec<Document> = Vec::new();
        let mut upcoming: Vec<Document> = Vec::new();
        let mut nodate: Vec<Document> = Vec::new();
        for doc in &self.universe.docs {
            if doc.doc_type != DocType::Task {
                continue;
            }
            let Some(t) = &doc.task else { continue };
            if !t.status.is_open() {
                continue;
            }
            let due_past = t.due.is_some_and(|d| d < now);
            let sched_past = t.scheduled_date.is_some_and(|d| d < today);
            if due_past || sched_past {
                overdue.push(doc.clone());
            } else if t.due.is_some_and(|d| local_date_of(d) == today)
                || t.scheduled_date == Some(today)
            {
                today_v.push(doc.clone());
            } else if t.due.is_some() || t.scheduled_date.is_some() {
                upcoming.push(doc.clone());
            } else {
                nodate.push(doc.clone());
            }
        }
        let key_due = |d: &Document| -> (i64, std::cmp::Reverse<u8>, String) {
            let t = d.task.clone().unwrap_or_default();
            let ts = t
                .due
                .map(|x| x.timestamp())
                .or_else(|| {
                    t.scheduled_date
                        .and_then(|sd| sd.and_hms_opt(0, 0, 0))
                        .map(|ndt| ndt.and_utc().timestamp())
                })
                .unwrap_or(i64::MAX);
            (
                ts,
                std::cmp::Reverse(t.priority as u8),
                d.title.to_lowercase(),
            )
        };
        overdue.sort_by_key(key_due);
        today_v.sort_by_key(key_due);
        upcoming.sort_by_key(key_due);
        nodate.sort_by_key(|a| a.title.to_lowercase());

        #[derive(Clone)]
        enum Entry {
            Header(&'static str, usize),
            Task(Box<Document>),
            Empty(&'static str),
        }
        let mut entries: Vec<Entry> = Vec::new();
        let groups: [(&'static str, &Vec<Document>); 4] = [
            ("OVERDUE", &overdue),
            ("TODAY", &today_v),
            ("UPCOMING", &upcoming),
            ("NO DATE", &nodate),
        ];
        let total_open = overdue.len() + today_v.len() + upcoming.len() + nodate.len();
        if total_open == 0 {
            entries.push(Entry::Empty(
                "No open tasks. Add one above or from New Note → Task.",
            ));
        } else {
            for (title, list) in groups {
                if list.is_empty() {
                    continue;
                }
                entries.push(Entry::Header(title, list.len()));
                for d in list {
                    entries.push(Entry::Task(Box::new(d.clone())));
                }
            }
        }
        let content_h: f32 = entries
            .iter()
            .map(|e| match e {
                Entry::Header(_, _) => 18.0,
                Entry::Task(_) => 28.0,
                Entry::Empty(_) => 36.0,
            })
            .sum::<f32>()
            + 6.0;

        // List viewport.
        let list = Rect::new(inner_x, rect.y + 68.0, inner_w, rect.h - 68.0 - 12.0);
        ui.inset(list);
        let view = Rect::new(list.x + 1.0, list.y + 1.0, list.w - 8.0, list.h - 2.0);
        let offset = ui.scroll_region(list, content_h, view.h, &mut self.tasks_win.scroll);
        let project_title = |pid: Option<Uuid>| -> Option<String> {
            pid.and_then(|p| self.universe.get(p).map(|d| d.title.clone()))
        };
        let mut complete: Option<Uuid> = None;
        let mut open_doc: Option<Uuid> = None;
        let mut y = view.y - offset;
        for entry in &entries {
            match entry {
                Entry::Header(title, n) => {
                    if row_visible(y, 18.0, view.y, view.y + view.h) {
                        ui.text(FontKind::LabelBold, 9, C_GOLD, view.x + 6.0, y + 4.0, title);
                        ui.text_right(
                            FontKind::Label,
                            8,
                            C_MUTED,
                            view.x + view.w - 4.0,
                            y + 5.0,
                            &format!("{n}"),
                        );
                    }
                    y += 18.0;
                }
                Entry::Empty(msg) => {
                    if row_visible(y, 36.0, view.y, view.y + view.h) {
                        let shown = ui.truncate(FontKind::Body, 13, msg, view.w - 16.0);
                        ui.text_center_in(
                            FontKind::Body,
                            13,
                            C_DIM,
                            Rect::new(view.x, y + 8.0, view.w, 18.0),
                            &shown,
                        );
                    }
                    y += 36.0;
                }
                Entry::Task(doc) => {
                    let h = 28.0;
                    if row_visible(y, h, view.y, view.y + view.h) {
                        let row = Rect::new(view.x + 2.0, y + 1.0, view.w - 4.0, h - 2.0);
                        let task = doc.task.clone().unwrap_or_default();
                        let hovered = row.contains(ui.input.mouse);
                        if hovered {
                            draw_rectangle(row.x, row.y, row.w, row.h, with_alpha(C_PANEL_3, 0.65));
                        }
                        // Checkbox → complete.
                        let cb = Rect::new(row.x + 4.0, row.y + 6.0, 13.0, 13.0);
                        let cb_hit = Rect::new(row.x, row.y, 22.0, row.h);
                        let cb_hover = cb_hit.contains(ui.input.mouse);
                        ui.checkbox_visual(cb, false, cb_hover);
                        if cb_hover {
                            ui.hover_hand = true;
                            if ui.input.left_pressed && !ui.click_consumed {
                                ui.click_consumed = true;
                                ui.click_this_frame = true;
                                complete = Some(doc.id);
                            }
                        }
                        draw_rectangle(
                            row.x + 24.0,
                            row.y + 5.0,
                            5.0,
                            5.0,
                            priority_color(task.priority),
                        );
                        let right_w = 108.0;
                        let title_rect =
                            Rect::new(row.x + 34.0, row.y, row.w - 34.0 - right_w, row.h);
                        let title = ui.truncate(FontKind::Body, 13, &doc.title, title_rect.w - 4.0);
                        ui.text(
                            FontKind::Body,
                            13,
                            C_TEXT,
                            title_rect.x,
                            title_rect.y + 2.0,
                            &title,
                        );
                        // Second line: project badge + status.
                        let mut bx = title_rect.x;
                        if let Some(pt) = project_title(doc.project_id) {
                            let badge = ui.truncate(
                                FontKind::Label,
                                8,
                                &format!("project: {pt}"),
                                title_rect.w - 56.0,
                            );
                            ui.icon("planet", bx, title_rect.y + 14.0, 10.0, C_PEACH);
                            ui.text(
                                FontKind::Label,
                                8,
                                C_PEACH,
                                bx + 13.0,
                                title_rect.y + 15.0,
                                &badge,
                            );
                            bx += 13.0;
                        }
                        let _ = bx;
                        // Right column: due / scheduled.
                        let (line1, col1) = if let Some(due) = task.due {
                            (
                                fmt_datetime_utc(due),
                                if due < now { C_RED } else { C_LAVENDER },
                            )
                        } else if let Some(sd) = task.scheduled_date {
                            (fmt_date(sd), C_LAVENDER)
                        } else {
                            ("No date".to_string(), C_DIM)
                        };
                        let shown1 = ui.truncate(FontKind::Label, 8, &line1, right_w - 4.0);
                        ui.text_right(
                            FontKind::Label,
                            8,
                            col1,
                            row.x + row.w - 4.0,
                            row.y + 4.0,
                            &shown1,
                        );
                        if task.status == TaskStatus::InProgress {
                            ui.text_right(
                                FontKind::Label,
                                8,
                                C_CYAN,
                                row.x + row.w - 4.0,
                                row.y + 15.0,
                                "in progress",
                            );
                        }
                        if hovered && ui.input.left_pressed && !ui.click_consumed {
                            ui.click_consumed = true;
                            ui.click_this_frame = true;
                            open_doc = Some(doc.id);
                        }
                    }
                    y += h;
                }
            }
        }
        ui.scrollbar(
            Rect::new(list.x + list.w - 4.0, list.y + 1.0, 4.0, list.h - 2.0),
            content_h,
            view.h,
            offset,
        );

        if let Some(id) = complete {
            self.complete_task_from_list(id);
        }
        if let Some(id) = open_doc {
            self.overlay = None;
            self.focus = None;
            self.open_doc_flow(id, ui);
        }
        if close {
            self.overlay = None;
            self.focus = None;
            self.play(Sfx::Whoosh);
        }
    }

    // -----------------------------------------------------------------------
    // Missions window
    // -----------------------------------------------------------------------

    pub(crate) fn draw_missions_window(&mut self, ui: &mut Ui) {
        let rect = MISSIONS_RECT;
        let mut close = false;
        if ui.window_frame(rect, "missions", "Missions") {
            close = true;
        }
        let inner_x = rect.x + 12.0;
        let inner_w = rect.w - 24.0;
        let top_y = rect.y + 38.0;
        let mut new_mission = false;
        if ui.button(
            Rect::new(inner_x + inner_w - 118.0, top_y, 118.0, 22.0),
            "New Mission",
            Some("plus"),
            BtnStyle::Gold,
            true,
        ) {
            new_mission = true;
        }
        ui.text(
            FontKind::Label,
            9,
            C_MUTED,
            inner_x + 2.0,
            top_y + 7.0,
            "Staged goals across your universe",
        );

        let mut missions: Vec<Document> = self
            .universe
            .docs
            .iter()
            .filter(|d| d.doc_type == DocType::Mission)
            .cloned()
            .collect();
        missions.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.title.cmp(&b.title))
        });

        let list = Rect::new(inner_x, rect.y + 68.0, inner_w, rect.h - 68.0 - 12.0);
        ui.inset(list);
        let view = Rect::new(list.x + 1.0, list.y + 1.0, list.w - 8.0, list.h - 2.0);
        let row_h = 44.0;
        let content_h = (missions.len().max(1) as f32) * row_h + 6.0;
        let offset = ui.scroll_region(list, content_h, view.h, &mut self.missions_win.scroll);
        let mut open_doc: Option<Uuid> = None;
        if missions.is_empty() {
            ui.text_center_in(
                FontKind::Body,
                13,
                C_DIM,
                Rect::new(view.x, view.y + view.h * 0.35, view.w, 18.0),
                "No missions yet. Create your first mission.",
            );
        }
        for (i, doc) in missions.iter().enumerate() {
            let y = view.y + 4.0 + i as f32 * row_h - offset;
            if !row_visible(y, row_h - 4.0, view.y, view.y + view.h) {
                continue;
            }
            let row = Rect::new(view.x + 2.0, y, view.w - 4.0, row_h - 4.0);
            let hovered = row.contains(ui.input.mouse);
            if hovered {
                draw_rectangle(row.x, row.y, row.w, row.h, with_alpha(C_PANEL_3, 0.7));
                ui.hover_hand = true;
            }
            let mission = doc.mission.clone().unwrap_or_default();
            let (done, total) = mission.progress_counts();
            ui.icon("missions", row.x + 5.0, row.y + 5.0, 16.0, C_PINK);
            let title = ui.truncate(FontKind::LabelBold, 11, &doc.title, row.w - 120.0);
            ui.text(
                FontKind::LabelBold,
                11,
                if hovered { C_GOLD_BRIGHT } else { C_TEXT },
                row.x + 26.0,
                row.y + 5.0,
                &title,
            );
            let st = if mission.completed_at.is_some() && mission.progress() >= 1.0 {
                "Completed"
            } else {
                "Active"
            };
            ui.text_right(
                FontKind::Label,
                8,
                if st == "Completed" { C_GREEN } else { C_GOLD },
                row.x + row.w - 6.0,
                row.y + 6.0,
                st,
            );
            // Progress bar + counts.
            let bar = Rect::new(row.x + 26.0, row.y + 22.0, row.w - 86.0, 8.0);
            ui.inset(bar);
            let fw = ((bar.w - 2.0) * mission.progress()).round();
            if fw > 0.0 {
                draw_rectangle(bar.x + 1.0, bar.y + 1.0, fw, bar.h - 2.0, C_VIOLET);
                draw_rectangle(bar.x + 1.0, bar.y + 1.0, fw, 1.0, C_PINK);
            }
            ui.text_right(
                FontKind::Label,
                9,
                C_LAVENDER,
                row.x + row.w - 6.0,
                row.y + 22.0,
                &format!("{done}/{total}"),
            );
            if hovered && ui.input.left_pressed && !ui.click_consumed {
                ui.click_consumed = true;
                ui.click_this_frame = true;
                open_doc = Some(doc.id);
            }
        }
        ui.scrollbar(
            Rect::new(list.x + list.w - 4.0, list.y + 1.0, 4.0, list.h - 2.0),
            content_h,
            view.h,
            offset,
        );

        if new_mission {
            match self
                .universe
                .create_doc(DocType::Mission, "Untitled mission")
            {
                Ok(id) => {
                    self.touch_layout();
                    self.play(Sfx::Create);
                    self.overlay = None;
                    self.open_new_doc_flow(id, ui);
                    return;
                }
                Err(e) => self.toast(format!("Could not create mission: {e}"), ToastKind::Error),
            }
        }
        if let Some(id) = open_doc {
            self.overlay = None;
            self.focus = None;
            self.open_doc_flow(id, ui);
            return;
        }
        if close {
            self.overlay = None;
            self.focus = None;
            self.play(Sfx::Whoosh);
        }
    }

    // -----------------------------------------------------------------------
    // Projects window (Planetary Systems)
    // -----------------------------------------------------------------------

    pub(crate) fn draw_projects_window(&mut self, ui: &mut Ui) {
        let rect = PROJECTS_RECT;
        let mut close = false;
        if ui.window_frame(rect, "projects", "Planetary Systems") {
            close = true;
        }
        let inner_x = rect.x + 12.0;
        let inner_w = rect.w - 24.0;
        let top_y = rect.y + 38.0;
        let mut new_project = false;
        if ui.button(
            Rect::new(inner_x + inner_w - 114.0, top_y, 114.0, 22.0),
            "New Project",
            Some("plus"),
            BtnStyle::Gold,
            true,
        ) {
            new_project = true;
        }
        ui.text(
            FontKind::Label,
            9,
            C_MUTED,
            inner_x + 2.0,
            top_y + 7.0,
            "Every project is a planet",
        );

        let mut projects: Vec<Document> = self
            .universe
            .docs
            .iter()
            .filter(|d| d.doc_type == DocType::Project)
            .cloned()
            .collect();
        projects.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });

        let list = Rect::new(inner_x, rect.y + 68.0, inner_w, rect.h - 68.0 - 12.0);
        ui.inset(list);
        let view = Rect::new(list.x + 1.0, list.y + 1.0, list.w - 8.0, list.h - 2.0);
        let row_h = 46.0;
        let content_h = (projects.len().max(1) as f32) * row_h + 6.0;
        let offset = ui.scroll_region(list, content_h, view.h, &mut self.projects_win.scroll);
        let mut open_doc: Option<Uuid> = None;
        if projects.is_empty() {
            ui.text_center_in(
                FontKind::Body,
                13,
                C_DIM,
                Rect::new(view.x, view.y + view.h * 0.35, view.w, 18.0),
                "No projects yet. Create a planet of your own.",
            );
        }
        for (i, doc) in projects.iter().enumerate() {
            let y = view.y + 4.0 + i as f32 * row_h - offset;
            if !row_visible(y, row_h - 4.0, view.y, view.y + view.h) {
                continue;
            }
            let row = Rect::new(view.x + 2.0, y, view.w - 4.0, row_h - 4.0);
            let hovered = row.contains(ui.input.mouse);
            if hovered {
                draw_rectangle(row.x, row.y, row.w, row.h, with_alpha(C_PANEL_3, 0.7));
                ui.hover_hand = true;
            }
            let sprite = if i % 2 == 0 {
                "planet_terran"
            } else {
                "planet_ringed"
            };
            ui.sprite_center(
                sprite,
                row.x + 20.0,
                row.y + 21.0,
                Some(Vec2::new(28.0, 26.0)),
                Color::new(1.0, 1.0, 1.0, 1.0),
            );
            let title = ui.truncate(FontKind::LabelBold, 11, &doc.title, row.w - 150.0);
            ui.text(
                FontKind::LabelBold,
                11,
                if hovered { C_GOLD_BRIGHT } else { C_TEXT },
                row.x + 42.0,
                row.y + 5.0,
                &title,
            );
            let (done, total) = self.universe.project_progress(doc.id);
            let status = doc
                .project
                .as_ref()
                .map(|p| p.status)
                .unwrap_or(ProjectStatus::Active);
            let st = if status == ProjectStatus::Completed {
                "Completed"
            } else {
                "Active"
            };
            ui.text_right(
                FontKind::Label,
                8,
                if status == ProjectStatus::Completed {
                    C_GREEN
                } else {
                    C_GOLD
                },
                row.x + row.w - 6.0,
                row.y + 6.0,
                st,
            );
            let line = format!("{done}/{total} tasks done");
            ui.text(
                FontKind::Label,
                8,
                C_MUTED,
                row.x + 42.0,
                row.y + 22.0,
                &line,
            );
            // Mini progress bar.
            let bar = Rect::new(row.x + row.w - 70.0, row.y + 23.0, 64.0, 6.0);
            ui.inset(bar);
            let frac = if total > 0 {
                done as f32 / total as f32
            } else {
                0.0
            };
            let fw = ((bar.w - 2.0) * frac).round();
            if fw > 0.0 {
                draw_rectangle(bar.x + 1.0, bar.y + 1.0, fw, bar.h - 2.0, C_GOLD);
            }
            if hovered && ui.input.left_pressed && !ui.click_consumed {
                ui.click_consumed = true;
                ui.click_this_frame = true;
                open_doc = Some(doc.id);
            }
        }
        ui.scrollbar(
            Rect::new(list.x + list.w - 4.0, list.y + 1.0, 4.0, list.h - 2.0),
            content_h,
            view.h,
            offset,
        );

        if new_project {
            match self
                .universe
                .create_doc(DocType::Project, "Untitled project")
            {
                Ok(id) => {
                    self.touch_layout();
                    self.play(Sfx::Create);
                    self.overlay = None;
                    self.open_new_doc_flow(id, ui);
                    return;
                }
                Err(e) => self.toast(format!("Could not create project: {e}"), ToastKind::Error),
            }
        }
        if let Some(id) = open_doc {
            self.overlay = None;
            self.focus = None;
            self.open_doc_flow(id, ui);
            return;
        }
        if close {
            self.overlay = None;
            self.focus = None;
            self.play(Sfx::Whoosh);
        }
    }

    // -----------------------------------------------------------------------
    // Universes window
    // -----------------------------------------------------------------------

    /// Adopt an already opened universe: reset UI, roll over recurring tasks,
    /// save config/state, portal flash + music switch + toast.
    pub(crate) fn adopt_universe(&mut self, mut universe: Universe) {
        let _ = universe.roll_over_recurring(Utc::now());
        self.universe = universe;
        self.config.current_universe = Some(self.universe.meta.id);
        self.persist_config();
        self.editor = None;
        self.day = None;
        self.overlay = None;
        self.radial.close();
        self.selection = None;
        self.return_pose = None;
        self.focus = None;
        self.scene_press = None;
        self.temporal_anchor = self.today();
        self.touch_layout();
        self.ensure_layout();
        // Camera back to home (instant reset of the target, short flight).
        self.camera
            .fly_to(CameraPose::home(), 0.7, self.config.reduce_motion);
        // Portal flash + SFX.
        let seed = self.time.to_bits().wrapping_add(self.frame_count);
        self.effects.push(Effect::new(
            EffectKind::Portal,
            self.now,
            Vec2::ZERO,
            C_PEACH,
            seed,
        ));
        self.play(Sfx::Portal);
        // Ambient music for the palette.
        let track = ambient_for_palette(&self.universe.meta.palette);
        self.audio.stop_ambient();
        self.audio.set_ambient(track);
        self.save_ui_state();
        self.toast(
            format!("Entered {}", self.universe.meta.name),
            ToastKind::Success,
        );
    }

    fn switch_universe_to(&mut self, dir: PathBuf, ui: &mut Ui) {
        let _ = ui;
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast("Save failed — staying in this universe", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        if self.day.is_some() && !self.flush_day(false) {
            self.toast("Save failed — staying in this universe", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        match Universe::open(&dir) {
            Ok(u) => self.adopt_universe(u),
            Err(e) => {
                self.toast(format!("Could not open universe: {e}"), ToastKind::Error);
                self.play(Sfx::Error);
            }
        }
    }

    fn create_universe_flow(&mut self, ui: &mut Ui) {
        let _ = ui;
        let name = self.universes_win.name_edit.text.trim().to_string();
        if name.is_empty() {
            self.toast("Enter a universe name first", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast("Save failed — staying in this universe", ToastKind::Error);
            return;
        }
        let palette = PALETTES[self.universes_win.palette_idx % PALETTES.len()];
        match create_universe(&self.config.vault_root, &name, palette) {
            Ok(u) => {
                self.universes_win.name_edit.clear();
                self.focus = None;
                self.adopt_universe(u);
            }
            Err(e) => {
                self.toast(e, ToastKind::Error);
                self.play(Sfx::Error);
            }
        }
    }

    fn create_demo_universe_flow(&mut self, ui: &mut Ui) {
        let _ = ui;
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast("Save failed — staying in this universe", ToastKind::Error);
            return;
        }
        match create_universe(&self.config.vault_root, "Demo Universe", "gargantua") {
            Ok(mut u) => {
                let seeded = seed_demo_universe(&mut u);
                let n = seeded.as_ref().copied().unwrap_or(0);
                self.adopt_universe(u);
                match seeded {
                    Ok(_) => self.toast(
                        format!("Demo universe created ({n} documents)"),
                        ToastKind::Success,
                    ),
                    Err(e) => self.toast(format!("Demo seeding failed: {e}"), ToastKind::Error),
                }
            }
            Err(e) => {
                self.toast(e, ToastKind::Error);
                self.play(Sfx::Error);
            }
        }
    }

    fn backup_current_flow(&mut self) {
        match self.universe.backup_now() {
            Ok(path) => {
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "backup.zip".into());
                self.toast(format!("Backup created: {name}"), ToastKind::Success);
                self.play(Sfx::Save);
            }
            Err(e) => {
                self.toast(format!("Backup failed: {e}"), ToastKind::Error);
                self.play(Sfx::Error);
            }
        }
    }

    pub(crate) fn draw_universes_window(&mut self, ui: &mut Ui) {
        let rect = UNIVERSES_RECT;
        let mut close = false;
        if ui.window_frame(rect, "universes", "Universes") {
            close = true;
        }
        let inner_x = rect.x + 12.0;
        let inner_w = rect.w - 24.0;

        let summaries: Vec<UniverseSummary> =
            Universe::list(&self.config.vault_root).unwrap_or_default();
        // List.
        let list = Rect::new(inner_x, rect.y + 38.0, inner_w, 150.0);
        ui.inset(list);
        let view = Rect::new(list.x + 1.0, list.y + 1.0, list.w - 8.0, list.h - 2.0);
        let row_h = 42.0;
        let content_h = (summaries.len().max(1) as f32) * row_h + 4.0;
        let offset = ui.scroll_region(list, content_h, view.h, &mut self.universes_win.scroll);
        let mut enter_dir: Option<PathBuf> = None;
        if summaries.is_empty() {
            ui.text_center_in(
                FontKind::Label,
                10,
                C_DIM,
                Rect::new(view.x, view.y + 50.0, view.w, 16.0),
                "No universes found in the vault root.",
            );
        }
        let active_id = self.universe.meta.id;
        for (i, s) in summaries.iter().enumerate() {
            let y = view.y + 3.0 + i as f32 * row_h - offset;
            if !row_visible(y, row_h - 3.0, view.y, view.y + view.h) {
                continue;
            }
            let row = Rect::new(view.x + 2.0, y, view.w - 4.0, row_h - 4.0);
            let active = s.id == active_id;
            if active {
                draw_rectangle(row.x, row.y, row.w, row.h, with_alpha(C_PANEL_3, 0.85));
                draw_rectangle(row.x, row.y, 2.0, row.h, C_GOLD);
            }
            ui.sprite_center(
                "logo",
                row.x + 20.0,
                row.y + 18.0,
                Some(Vec2::new(24.0, 24.0)),
                Color::new(1.0, 1.0, 1.0, 1.0),
            );
            let name = ui.truncate(FontKind::LabelBold, 11, &s.name, row.w - 140.0);
            ui.text(
                FontKind::LabelBold,
                11,
                if active { C_GOLD_BRIGHT } else { C_TEXT },
                row.x + 38.0,
                row.y + 6.0,
                &name,
            );
            let sub = format!("{} docs · {}", s.doc_count, s.palette);
            ui.text(
                FontKind::Label,
                8,
                C_MUTED,
                row.x + 38.0,
                row.y + 22.0,
                &sub,
            );
            if active {
                ui.badge(
                    row.x + row.w - 122.0,
                    row.y + 9.0,
                    "ACTIVE",
                    C_GOLD,
                    C_BORDER_DARK,
                );
            } else if ui.button(
                Rect::new(row.x + row.w - 68.0, row.y + 8.0, 62.0, 22.0),
                "Enter",
                Some("eye"),
                BtnStyle::Primary,
                true,
            ) {
                enter_dir = Some(s.dir.clone());
            }
        }
        ui.scrollbar(
            Rect::new(list.x + list.w - 4.0, list.y + 1.0, 4.0, list.h - 2.0),
            content_h,
            view.h,
            offset,
        );

        // New universe: name + palette + Create.
        let ny = list.y + list.h + 12.0;
        ui.text(
            FontKind::LabelBold,
            10,
            C_GOLD_BRIGHT,
            inner_x,
            ny,
            "New universe",
        );
        let fy = ny + 16.0;
        let pal_w = 116.0;
        let create_w = 58.0;
        let name_rect = Rect::new(inner_x, fy, inner_w - pal_w - create_w - 8.0, 22.0);
        let style = small_field_style();
        let _ = text_field(
            ui,
            &mut self.universes_win.name_edit,
            &mut self.focus,
            FOCUS_UNIV_NAME,
            name_rect,
            "Universe name",
            &style,
            true,
        );
        let pal_rect = Rect::new(name_rect.x + name_rect.w + 4.0, fy, pal_w, 22.0);
        let pal_name = PALETTES[self.universes_win.palette_idx % PALETTES.len()];
        if let Some(d) = ui.cycle_selector(pal_rect, pal_name, true) {
            let n = PALETTES.len() as i32;
            self.universes_win.palette_idx =
                (((self.universes_win.palette_idx as i32 + d) % n + n) % n) as usize;
        }
        let mut create_clicked = false;
        if ui.button(
            Rect::new(pal_rect.x + pal_rect.w + 4.0, fy, create_w, 22.0),
            "Create",
            None,
            BtnStyle::Gold,
            true,
        ) {
            create_clicked = true;
        }

        // Actions: demo, backup.
        let ay = fy + 34.0;
        let mut demo_clicked = false;
        let mut backup_clicked = false;
        if ui.button(
            Rect::new(inner_x, ay, 172.0, 26.0),
            "Create Demo Universe",
            Some("universes"),
            BtnStyle::Primary,
            true,
        ) {
            demo_clicked = true;
        }
        if ui.button(
            Rect::new(inner_x + 180.0, ay, 132.0, 26.0),
            "Backup Current",
            Some("backup"),
            BtnStyle::Normal,
            true,
        ) {
            backup_clicked = true;
        }
        // Info line.
        let info = format!("Vault root: {}", self.config.vault_root.display());
        let shown = ui.truncate(FontKind::Label, 8, &info, inner_w);
        ui.text(
            FontKind::Label,
            8,
            C_DIM,
            inner_x,
            rect.y + rect.h - 24.0,
            &shown,
        );
        let _ = (
            C_CYAN,
            C_INSET,
            C_LAVENDER,
            C_PINK,
            C_PURPLE,
            C_PURPLE_DIM,
            C_VIOLET,
        );

        if let Some(dir) = enter_dir {
            self.switch_universe_to(dir, ui);
            return;
        }
        if create_clicked {
            self.create_universe_flow(ui);
            return;
        }
        if demo_clicked {
            self.create_demo_universe_flow(ui);
            return;
        }
        if backup_clicked {
            self.backup_current_flow();
        }
        if close {
            self.overlay = None;
            self.focus = None;
            self.play(Sfx::Whoosh);
        }
    }

    // -----------------------------------------------------------------------
    // Help window
    // -----------------------------------------------------------------------

    pub(crate) fn draw_help_window(&mut self, ui: &mut Ui) {
        let rect = HELP_RECT;
        let mut close = false;
        if ui.window_frame(rect, "help", HELP_TITLE) {
            close = true;
        }
        let inner_x = rect.x + 12.0;
        let inner_w = rect.w - 24.0;
        let key_w = 128.0;
        let view_rect = Rect::new(inner_x, rect.y + 38.0, inner_w, rect.h - 38.0 - 12.0);
        // Column positions relative to the inset viewport (x + 1): the key
        // column is followed by the description column, whose wrap width must
        // end inside the viewport (leaving room for the pixel scrollbar).
        let desc_off = key_w + 5.0;
        let view_w = inner_w - 8.0;
        let desc_w = (view_w - desc_off - 12.0).max(80.0);
        let desc_x = inner_x + 1.0 + desc_off;

        // Build wrapped rows.
        enum HelpRow {
            Header(&'static str),
            Row {
                key: &'static str,
                lines: Vec<String>,
                h: f32,
            },
        }
        let mut rows: Vec<HelpRow> = Vec::new();
        for (section, items) in HELP_SECTIONS {
            rows.push(HelpRow::Header(section));
            for (key, desc) in *items {
                let lines = ui.wrap(FontKind::Body, 12, desc, desc_w);
                let h = (lines.len() as f32 * 14.0).max(14.0) + 4.0;
                rows.push(HelpRow::Row { key, lines, h });
            }
        }
        let content_h: f32 = rows
            .iter()
            .map(|r| match r {
                HelpRow::Header(_) => 22.0,
                HelpRow::Row { h, .. } => *h,
            })
            .sum::<f32>()
            + 16.0;

        ui.inset(view_rect);
        let view = Rect::new(
            view_rect.x + 1.0,
            view_rect.y + 1.0,
            view_w,
            view_rect.h - 2.0,
        );
        let offset = ui.scroll_region(view_rect, content_h, view.h, &mut self.help_win.scroll);
        let mut y = view.y + 4.0 - offset;
        for row in &rows {
            match row {
                HelpRow::Header(title) => {
                    if row_visible(y, 22.0, view.y, view.y + view.h) {
                        draw_rectangle(
                            view.x + 4.0,
                            y + 8.0,
                            view.w - 8.0,
                            1.0,
                            with_alpha(C_PURPLE_DIM, 0.9),
                        );
                        ui.text(
                            FontKind::LabelBold,
                            10,
                            C_GOLD_BRIGHT,
                            view.x + 6.0,
                            y + 2.0,
                            &title.to_uppercase(),
                        );
                    }
                    y += 22.0;
                }
                HelpRow::Row { key, lines, h } => {
                    if row_visible(y, *h, view.y, view.y + view.h) {
                        ui.text(FontKind::Label, 9, C_GOLD, view.x + 6.0, y + 3.0, key);
                        for (i, l) in lines.iter().enumerate() {
                            ui.text(
                                FontKind::Body,
                                12,
                                C_LAVENDER,
                                desc_x,
                                y + 1.0 + i as f32 * 14.0,
                                l,
                            );
                        }
                    }
                    y += *h;
                }
            }
        }
        ui.scrollbar(
            Rect::new(
                view_rect.x + view_rect.w - 4.0,
                view_rect.y + 1.0,
                4.0,
                view_rect.h - 2.0,
            ),
            content_h,
            view.h,
            offset,
        );
        let _ = (fmt_time_utc, Duration::seconds(0), Local::now());

        if close {
            self.overlay = None;
            self.focus = None;
            self.play(Sfx::Whoosh);
        }
    }
}

/// Controls reference shown in the Help window (F1) and summarised in the
/// crate README. Keep in sync with `handle_global_keys` and the windows.
pub const HELP_SECTIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "Exploring space",
        &[
            (
                "Click singularity",
                "Open the radial menu around the black hole",
            ),
            ("WASD / arrows", "Move the camera (hold Shift to go faster)"),
            (
                "Drag on space",
                "Pan the camera; a click without drag selects",
            ),
            (
                "Mouse wheel",
                "Zoom in / out in quantized steps, anchored at the cursor",
            ),
            ("Home", "Fly back to the black hole"),
            ("Click star / planet", "Fly to it and open the editor"),
            ("Hover", "Pixel tooltip with title, type and preview"),
            (
                "F1 / Ctrl+H",
                "Toggle this Hotkeys panel (from anywhere except the lock screen)",
            ),
            (
                "Alt+H",
                "Hide / show the HUD: logo, QUAZAR title, clock/date, key hints, planet emblem",
            ),
            ("F3 / F11", "Diagnostics overlay / fullscreen"),
        ],
    ),
    (
        "Radial menu",
        &[
            (
                "New Note",
                "Submenu: Note, Journal, Plan, Task, Event, Diary, Knowledge, List",
            ),
            (
                "Calendar",
                "Month grid and Temporal Space (reveals it on first open)",
            ),
            (
                "Tasks",
                "Open tasks grouped Overdue / Today / Upcoming / No date",
            ),
            ("Search", "Full-text search palette (Ctrl+F or / when idle)"),
            ("Universes", "Switch, create, create demo, backup current"),
            ("Missions / Projects", "Mission stages, planetary systems"),
            (
                "Settings",
                "General, Audio, Security, Data, Constellations, About",
            ),
            (
                "Esc / click outside",
                "Close the submenu first, then the radial menu",
            ),
        ],
    ),
    (
        "Editor",
        &[
            (
                "Typing title / body",
                "Autosaves 0.5 s after the last change",
            ),
            (
                "Title field",
                "New docs start with the default title selected — the first key replaces it. A cleared title stays empty while you type; leaving the field or closing fills in the default (e.g. 'Untitled project').",
            ),
            ("Ctrl+A", "Select all text in the focused field"),
            (
                "Shift+arrows / Home/End",
                "Extend the selection (typing, Backspace or Delete replaces it)",
            ),
            ("Ctrl+E", "Toggle Markdown source / preview"),
            ("Ctrl+S", "Save now"),
            (
                "Click checkbox",
                "Toggle that task item in the Markdown source",
            ),
            (
                "Click [[Wikilink]]",
                "Open the linked document, or create it",
            ),
            ("Add subtask", "Append '- [ ] ' to a task body"),
            (
                "Close / Esc",
                "Flush changes and fly back; unsaved failures block closing",
            ),
        ],
    ),
    (
        "Search",
        &[
            (
                "Type",
                "Live FTS results; empty query lists recent documents",
            ),
            ("Up / Down", "Move through results; mouse wheel scrolls"),
            (
                "Enter or click row",
                "Fly to the star, highlight it and its links",
            ),
            ("Enter again / Open", "Open the editor for the selection"),
            ("Esc", "Close the palette without flying"),
        ],
    ),
    (
        "Calendar & Day",
        &[
            (
                "Arrows / month buttons",
                "Navigate months; Today returns to the current month",
            ),
            (
                "Click a date",
                "Re-anchor Temporal Space if needed, open Day, fly to the date star",
            ),
            (
                "Day: Left / Right",
                "Previous / next day when no text field is focused",
            ),
            (
                "Day: + Event / Add task",
                "Create an event 09:00-10:00 or a task scheduled that day",
            ),
            (
                "Journal & Plan",
                "Lazy daily docs, saved automatically; Open buttons edit them",
            ),
        ],
    ),
    (
        "Lock & security",
        &[
            ("Ctrl+L", "Lock the interface when a password is set"),
            (
                "Idle lock",
                "Settings > Security: Off / 5 / 15 / 30 / 60 minutes",
            ),
            (
                "Enter / Tab",
                "Submit password / move focus (password, Unlock, Quit)",
            ),
            ("Esc", "Ignored while locked (no bypass)"),
            (
                "Note",
                "The password locks this interface only; vault files stay plain Markdown",
            ),
        ],
    ),
    (
        "Temporal Space & effects",
        &[
            (
                "Date stars",
                "Past 30 days to future 90 days; today wears a gold ring",
            ),
            (
                "Comets",
                "Events near their date star; click to open the event",
            ),
            (
                "Links",
                "1 px pixel lines; links of the active document glow gold",
            ),
            ("Deadline pulse", "Open tasks due within 24 h pulse gold"),
            (
                "Idle dimming",
                "Documents untouched for N days dim (Settings > General)",
            ),
        ],
    ),
];

/// Ensure the parse helper import is considered used in non-test builds.
pub fn _unused(_d: NaiveDateAlias) {}

#[allow(non_camel_case_types)]
pub type NaiveDateAlias = chrono::NaiveDate;

/// Helper re-export for tests.
pub fn doc_is_open(d: &Document) -> bool {
    d.task.as_ref().is_some_and(|t| t.status.is_open())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_app;
    use crate::ui::calendar::DayState;

    #[test]
    fn four_palettes_are_offered() {
        assert_eq!(PALETTES, ["gargantua", "quasar", "crimson", "monochrome"]);
        for p in PALETTES {
            assert!(!ambient_for_palette(p).is_empty());
        }
    }

    #[test]
    fn help_sections_cover_all_features() {
        let text: String = HELP_SECTIONS
            .iter()
            .flat_map(|(s, items)| {
                std::iter::once(s.to_string()).chain(items.iter().map(|(k, v)| format!("{k} {v}")))
            })
            .collect::<Vec<_>>()
            .join("\n");
        for needle in [
            "New Note",
            "Ctrl+A",
            "Select all text in the focused field",
            "Shift+arrows / Home/End",
            "Extend the selection (typing, Backspace or Delete replaces it)",
            "Ctrl+E",
            "Ctrl+S",
            "Ctrl+L",
            "Enter",
            "wheel",
            "Temporal",
            "Unlock",
            "Alt+H",
            "Ctrl+H",
            "F1",
            "HUD",
            "Title field",
            "Untitled project",
        ] {
            assert!(text.contains(needle), "help should mention {needle}");
        }
        assert!(HELP_SECTIONS.len() >= 6);
    }

    #[test]
    fn help_window_title_matches_the_ui() {
        assert_eq!(HELP_TITLE, "Hotkeys — Controls");
    }

    #[test]
    fn row_visibility_check_clips_partial_rows() {
        assert!(row_visible(10.0, 20.0, 10.0, 100.0));
        assert!(!row_visible(5.0, 20.0, 10.0, 100.0));
        assert!(!row_visible(90.0, 20.0, 10.0, 100.0));
        assert!(row_visible(80.0, 20.0, 10.0, 100.0));
    }

    #[test]
    fn open_task_helper() {
        let mut d = Document::new(DocType::Task, "T");
        assert!(doc_is_open(&d));
        d.task.as_mut().unwrap().status = TaskStatus::Done;
        assert!(!doc_is_open(&d));
        let note = Document::new(DocType::Note, "N");
        assert!(!doc_is_open(&note));
    }

    #[test]
    fn help_toggle_from_day_flushes_dirty_journal_and_drops_stale_day() {
        let (mut app, _tmp) = test_app();
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let mut day = DayState::load(&app.universe, date);
        day.journal_edit.set_text("today was productive");
        day.journal_dirty = true;
        day.plan_edit.set_text("ship 0.3.0");
        day.plan_dirty = true;
        app.day = Some(day);
        app.overlay = Some(OverlayKind::Day);

        app.toggle_help_state();

        assert_eq!(app.overlay, Some(OverlayKind::Help));
        assert!(app.day.is_none(), "stale day state must be dropped");
        let mut journal = None;
        let mut plan = None;
        for doc in &app.universe.docs {
            if doc.daily_date == Some(date) {
                match doc.doc_type {
                    DocType::Journal => journal = Some(doc.body.clone()),
                    DocType::Plan => plan = Some(doc.body.clone()),
                    _ => {}
                }
            }
        }
        assert_eq!(journal.as_deref(), Some("today was productive"));
        assert_eq!(plan.as_deref(), Some("ship 0.3.0"));
        // Reopening the day loads the flushed text, not the pre-Help snapshot.
        let reloaded = DayState::load(&app.universe, date);
        assert_eq!(reloaded.journal_edit.text, "today was productive");
        assert_eq!(reloaded.plan_edit.text, "ship 0.3.0");
    }

    #[test]
    fn help_toggle_from_settings_clears_sensitive_buffers() {
        let (mut app, _tmp) = test_app();
        app.overlay = Some(OverlayKind::Settings);
        app.settings_win.cur_pw.set_text("old-secret");
        app.settings_win.new_pw.set_text("new-secret");
        app.settings_win.confirm_pw.set_text("new-secret");
        app.settings_win.sec_error = Some("bad password".into());
        app.settings_win.sec_msg = Some("password changed".into());

        app.toggle_help_state();

        assert_eq!(app.overlay, Some(OverlayKind::Help));
        assert!(app.settings_win.cur_pw.text.is_empty());
        assert!(app.settings_win.new_pw.text.is_empty());
        assert!(app.settings_win.confirm_pw.text.is_empty());
        assert!(app.settings_win.sec_error.is_none());
        assert!(app.settings_win.sec_msg.is_none());
    }

    #[test]
    fn help_toggle_twice_closes_and_resets_scroll() {
        let (mut app, _tmp) = test_app();
        assert_eq!(app.overlay, None);
        app.help_win.scroll = 42.0;
        app.toggle_help_state();
        assert_eq!(app.overlay, Some(OverlayKind::Help));
        assert_eq!(app.help_win.scroll, 0.0);

        app.help_win.scroll = 17.0;
        app.toggle_help_state();
        assert_eq!(app.overlay, None);
        assert!(app.focus.is_none());
    }
}
