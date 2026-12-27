//! Search palette: auto-focused query field, type filter, live FTS results.
//! Enter (or clicking a row) closes the palette, flies to the star and
//! highlights it with its links; a second Enter / click on the star / `Open`
//! opens the editor.

use macroquad::prelude::*;
use quazar_core::{DocType, SearchHit};
use uuid::Uuid;

use crate::app::{OverlayKind, QuazarApp, ToastKind};
use crate::audio::Sfx;
use crate::camera::{Camera, CameraPose};
use crate::gfx::{
    text_field, with_alpha, BtnStyle, FieldStyle, FontKind, Ui, C_BORDER_DARK, C_DIM, C_GOLD,
    C_GOLD_BRIGHT, C_INSET, C_LAVENDER, C_MUTED, C_PANEL_3, C_PINK, C_PURPLE_DIM, C_TEXT,
};
use crate::input::TextEdit;
use crate::ui::editor::doc_icon;
use crate::world::doc_pos;

pub const FOCUS_SEARCH_QUERY: u64 = 40;
/// Palette rectangle (floating near the top center).
pub const SEARCH_RECT: Rect = Rect {
    x: 136.0,
    y: 24.0,
    w: 448.0,
    h: 322.0,
};
pub const SEARCH_ROW_H: f32 = 26.0;
pub const SEARCH_VISIBLE_ROWS: usize = 8;

/// Search palette state.
#[derive(Clone, Debug, Default)]
pub struct SearchState {
    pub query: TextEdit,
    /// 0 = Any type, 1..=11 = `DocType::ALL[i - 1]`.
    pub filter_idx: usize,
    pub results: Vec<SearchHit>,
    pub last_key: String,
    pub selected: usize,
    pub scroll: f32,
    /// Document highlighted in the scene from a previous search activation.
    pub sel_doc: Option<Uuid>,
    /// Camera pose before search flew anywhere (used as return pose).
    pub saved_pose: Option<CameraPose>,
    pub error: Option<String>,
}

impl SearchState {
    pub fn filter(&self) -> Option<DocType> {
        if self.filter_idx == 0 {
            None
        } else {
            DocType::ALL.get(self.filter_idx - 1).copied()
        }
    }

    pub fn filter_label(&self) -> &'static str {
        match self.filter() {
            None => "Any type",
            Some(t) => t.label(),
        }
    }
}

impl QuazarApp {
    /// Open the search palette (flushes the editor first; aborts on failure).
    pub(crate) fn open_search(&mut self, ui: &mut Ui) {
        let _ = ui;
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast("Save failed — search not opened", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        if self.overlay == Some(OverlayKind::Search) {
            return;
        }
        self.radial.close();
        self.focus = None;
        self.overlay = Some(OverlayKind::Search);
        self.search.query = TextEdit::single();
        self.search.filter_idx = 0;
        self.search.selected = 0;
        self.search.scroll = 0.0;
        self.search.error = None;
        self.search.sel_doc = None;
        if self.return_pose.is_none() {
            self.search.saved_pose = Some(self.camera.target);
        } else {
            self.search.saved_pose = None;
        }
        self.focus = Some(FOCUS_SEARCH_QUERY);
        self.search.query.blink = 0.0;
        self.run_search();
        self.play(Sfx::Open);
    }

    /// Re-run the live search for the current query and filter.
    pub(crate) fn run_search(&mut self) {
        let key = format!("{}|{}", self.search.query.text, self.search.filter_idx);
        if key == self.search.last_key && !self.search.results.is_empty() {
            // Still re-run for empty queries where recency may change.
        }
        self.search.last_key = key;
        match self
            .universe
            .search(self.search.query.text.trim(), self.search.filter())
        {
            Ok(hits) => {
                self.search.results = hits;
                self.search.error = None;
            }
            Err(e) => {
                self.search.results.clear();
                self.search.error = Some(format!("Search failed: {e}"));
            }
        }
        self.search.selected = self
            .search
            .selected
            .min(self.search.results.len().saturating_sub(1));
        self.search.scroll = 0.0;
    }

    fn ensure_search_pose(&mut self) {
        if self.return_pose.is_none() {
            self.return_pose = self.search.saved_pose.or(Some(self.camera.target));
        }
    }

    /// First stage: close search, fly to the hit, highlight it and its links.
    fn highlight_search_hit(&mut self, hit: &SearchHit, ui: &mut Ui) {
        let _ = ui;
        self.ensure_search_pose();
        self.selection = Some(hit.id);
        self.search.sel_doc = Some(hit.id);
        self.overlay = None;
        self.focus = None;
        self.ensure_layout();
        if let Some(pos) = doc_pos(&self.layout, hit.id) {
            let pose = Camera::pose_looking_at(pos, Vec2::new(360.0, 225.0), 1.25);
            self.camera.fly_to(pose, 0.7, self.config.reduce_motion);
        }
        self.play(Sfx::Select);
    }

    /// Open the editor for a hit directly (Open button / second activation).
    fn open_search_hit(&mut self, hit: &SearchHit, ui: &mut Ui) {
        self.ensure_search_pose();
        self.search.sel_doc = None;
        self.overlay = None;
        self.focus = None;
        self.open_doc_flow(hit.id, ui);
    }

    /// Enter / click-row activation.
    fn activate_search_selection(&mut self, ui: &mut Ui) {
        let Some(hit) = self.search.results.get(self.search.selected).cloned() else {
            return;
        };
        if self.search.sel_doc == Some(hit.id) || self.selection == Some(hit.id) {
            // Second activation on the same document opens the editor.
            self.open_search_hit(&hit, ui);
        } else {
            self.highlight_search_hit(&hit, ui);
        }
    }

    pub(crate) fn draw_search(&mut self, ui: &mut Ui) {
        let rect = SEARCH_RECT;
        let mut close = false;
        let mut open_clicked = false;
        let mut activate = false;
        let mut filter_delta: Option<i32> = None;

        if ui.window_frame(rect, "search", "Search") {
            close = true;
        }

        // Query + type filter row.
        let row_y = rect.y + 38.0;
        let filter_w = 106.0;
        let query_rect = Rect::new(rect.x + 12.0, row_y, rect.w - 24.0 - filter_w - 6.0, 24.0);
        let style = FieldStyle {
            font: FontKind::Label,
            size: 11,
            text: C_TEXT,
            placeholder: C_DIM,
            line_h: 14.0,
            pad: 5.0,
        };
        let out = text_field(
            ui,
            &mut self.search.query,
            &mut self.focus,
            FOCUS_SEARCH_QUERY,
            query_rect,
            "Search notes, tasks, events...",
            &style,
            true,
        );
        let query_changed = out.changed;
        let filter_rect = Rect::new(query_rect.x + query_rect.w + 6.0, row_y, filter_w, 24.0);
        if let Some(d) = ui.cycle_selector(filter_rect, self.search.filter_label(), true) {
            filter_delta = Some(d);
        }
        if let Some(d) = filter_delta {
            let n = DocType::ALL.len() as i32 + 1;
            self.search.filter_idx = (((self.search.filter_idx as i32 + d) % n + n) % n) as usize;
            self.search.selected = 0;
            self.run_search();
            self.play(Sfx::Click);
        } else if query_changed {
            self.search.selected = 0;
            self.run_search();
        }

        // Keyboard navigation.
        let enter = out.submitted
            || ui.input.key_pressed(KeyCode::Enter)
            || ui.input.key_pressed(KeyCode::KpEnter);
        if !self.search.results.is_empty() {
            if ui.input.key_pressed(KeyCode::Down) {
                self.search.selected =
                    (self.search.selected + 1).min(self.search.results.len() - 1);
            }
            if ui.input.key_pressed(KeyCode::Up) {
                self.search.selected = self.search.selected.saturating_sub(1);
            }
        }
        if enter {
            activate = true;
        }

        // Results list.
        let list = Rect::new(
            rect.x + 10.0,
            rect.y + 70.0,
            rect.w - 20.0,
            SEARCH_VISIBLE_ROWS as f32 * SEARCH_ROW_H,
        );
        ui.inset(list);
        let content_h = self.search.results.len() as f32 * SEARCH_ROW_H;
        // Keep the selected row in view before clamping scroll.
        let view_h = SEARCH_VISIBLE_ROWS as f32 * SEARCH_ROW_H;
        if self.search.results.is_empty() {
            self.search.scroll = 0.0;
        } else {
            let sel_top = self.search.selected as f32 * SEARCH_ROW_H;
            if sel_top < self.search.scroll {
                self.search.scroll = sel_top;
            }
            if sel_top + SEARCH_ROW_H > self.search.scroll + view_h {
                self.search.scroll = sel_top + SEARCH_ROW_H - view_h;
            }
        }
        let offset = ui.scroll_region(list, content_h, view_h, &mut self.search.scroll);
        if self.search.results.is_empty() {
            let msg = if let Some(err) = &self.search.error {
                err.clone()
            } else if self.search.query.text.trim().is_empty() {
                "No documents yet — create one from New Note.".to_string()
            } else {
                format!("No matches for \"{}\"", self.search.query.text.trim())
            };
            ui.text_center_in(
                FontKind::Label,
                10,
                C_MUTED,
                Rect::new(list.x, list.y + 40.0, list.w, 16.0),
                &msg,
            );
        }
        let mut row_click: Option<(usize, bool)> = None;
        for (i, hit) in self.search.results.iter().enumerate() {
            let ry = list.y + 1.0 + i as f32 * SEARCH_ROW_H - offset;
            if ry < list.y + 0.5 || ry + SEARCH_ROW_H > list.y + list.h - 0.5 {
                // Partially visible rows are skipped to keep text inside the panel.
                continue;
            }
            let row = Rect::new(list.x + 1.0, ry.round(), list.w - 5.0, SEARCH_ROW_H - 1.0);
            let selected = i == self.search.selected;
            let hovered = row.contains(ui.input.mouse);
            if selected {
                draw_rectangle(row.x, row.y, row.w, row.h, C_PANEL_3);
                draw_rectangle(row.x, row.y, 2.0, row.h, C_GOLD);
            } else if hovered {
                draw_rectangle(row.x, row.y, row.w, row.h, with_alpha(C_PANEL_3, 0.55));
            }
            if hovered {
                ui.hover_hand = true;
            }
            let accent = crate::scene::doc_color(hit.doc_type);
            ui.icon(
                doc_icon(hit.doc_type),
                row.x + 5.0,
                row.y + 5.0,
                16.0,
                accent,
            );
            let type_w = 64.0;
            let title_avail = row.w - 28.0 - type_w;
            let title = ui.truncate(FontKind::LabelBold, 10, &hit.title, title_avail);
            ui.text(
                FontKind::LabelBold,
                10,
                if selected { C_GOLD_BRIGHT } else { C_TEXT },
                row.x + 25.0,
                row.y + 3.0,
                &title,
            );
            let type_shown = ui.truncate(FontKind::Label, 8, hit.doc_type.label(), type_w);
            ui.text_right(
                FontKind::Label,
                8,
                with_alpha(accent, 0.9),
                row.x + row.w - 4.0,
                row.y + 4.0,
                &type_shown,
            );
            if !hit.snippet.is_empty() {
                let excerpt = ui.truncate(FontKind::Body, 11, &hit.snippet, row.w - 30.0);
                ui.text(
                    FontKind::Body,
                    11,
                    C_MUTED,
                    row.x + 25.0,
                    row.y + 13.0,
                    &excerpt,
                );
            }
            if hovered && ui.input.left_pressed && !ui.click_consumed {
                ui.click_consumed = true;
                ui.click_this_frame = true;
                row_click = Some((i, selected));
            }
        }
        ui.scrollbar(
            Rect::new(list.x + list.w - 4.0, list.y + 1.0, 4.0, list.h - 2.0),
            content_h,
            view_h,
            offset,
        );

        // Footer: hint + Open button.
        let hint_y = rect.y + rect.h - 26.0;
        ui.text(
            FontKind::Label,
            8,
            C_MUTED,
            rect.x + 12.0,
            hint_y + 6.0,
            "Enter fly & select  ·  Open edits",
        );
        let open_rect = Rect::new(rect.x + rect.w - 74.0, hint_y, 62.0, 22.0);
        if ui.button(
            open_rect,
            "Open",
            Some("eye"),
            BtnStyle::Gold,
            !self.search.results.is_empty(),
        ) {
            open_clicked = true;
        }
        let _ = (C_BORDER_DARK, C_INSET, C_LAVENDER, C_PINK, C_PURPLE_DIM);

        // Apply actions after drawing.
        if let Some((idx, was_selected)) = row_click {
            if let Some(hit) = self.search.results.get(idx).cloned() {
                self.search.selected = idx;
                if was_selected && self.search.sel_doc == Some(hit.id) {
                    self.open_search_hit(&hit, ui);
                } else {
                    self.highlight_search_hit(&hit, ui);
                }
                return;
            }
        }
        if open_clicked {
            if let Some(hit) = self.search.results.get(self.search.selected).cloned() {
                self.open_search_hit(&hit, ui);
            }
            return;
        }
        if activate {
            self.activate_search_selection(ui);
            return;
        }
        if close {
            self.overlay = None;
            self.focus = None;
            self.play(Sfx::Whoosh);
        }
    }
}

/// Bottom chip shown when a star is highlighted: `Enter — open · Esc — back`.
pub fn draw_selection_chip(ui: &Ui) {
    let text = "Enter — open  ·  Esc — back";
    let w = ui.text_width(FontKind::Label, 10, text) + 20.0;
    let x = ((crate::gfx::W - w) * 0.5).round();
    let y = crate::gfx::H - 52.0;
    draw_rectangle(x, y, w, 20.0, with_alpha(C_BORDER_DARK, 0.92));
    draw_rectangle(x + 1.0, y + 1.0, w - 2.0, 18.0, with_alpha(C_INSET, 0.95));
    draw_rectangle(x, y, w, 1.0, C_GOLD);
    draw_rectangle(x, y + 19.0, w, 1.0, C_PINK);
    ui.text_center_in(
        FontKind::Label,
        10,
        C_GOLD_BRIGHT,
        Rect::new(x, y, w, 20.0),
        text,
    );
}
