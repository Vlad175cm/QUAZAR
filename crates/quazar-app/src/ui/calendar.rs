//! Calendar window (Monday-first month grid, event/task dots, upcoming
//! events) and the Day window (events, tasks, inline task add, Journal and
//! Plan buffers with lazy daily-document creation).

use std::collections::HashMap;

use chrono::{Datelike, Duration, Local, NaiveDate, Utc};
use macroquad::prelude::*;
use quazar_core::{DailyKind, DocType, Document, EventOccurrence, TaskCompletion, Universe};
use uuid::Uuid;

use crate::app::{OverlayKind, QuazarApp, ToastKind};
use crate::audio::Sfx;
use crate::camera::Camera;
use crate::format::{
    date_to_input, fmt_date, fmt_date_weekday, fmt_time_utc, local_date_of, local_datetime_to_utc,
    parse_local_datetime, relative_day_badge,
};
use crate::gfx::{
    text_field, with_alpha, BtnStyle, FieldStyle, FontKind, Ui, C_BORDER_DARK, C_DIM, C_GOLD,
    C_GOLD_BRIGHT, C_LAVENDER, C_MUTED, C_ORANGE, C_PANEL_3, C_PEACH, C_PINK, C_PURPLE, C_RED,
    C_TEXT, C_VIOLET,
};
use crate::input::TextEdit;
use crate::scene::priority_color;
use crate::world::{date_world_pos, TEMPORAL_FUTURE_DAYS, TEMPORAL_PAST_DAYS};

pub const FOCUS_DAY_TASK: u64 = 50;
pub const FOCUS_DAY_JOURNAL: u64 = 51;
pub const FOCUS_DAY_PLAN: u64 = 52;

/// Calendar window rectangle.
pub const CAL_RECT: Rect = Rect {
    x: 140.0,
    y: 22.0,
    w: 440.0,
    h: 394.0,
};
/// Day window rectangle.
pub const DAY_RECT: Rect = Rect {
    x: 184.0,
    y: 16.0,
    w: 352.0,
    h: 420.0,
};

/// Calendar view state.
#[derive(Clone, Debug)]
pub struct CalendarState {
    pub year: i32,
    pub month: u32,
    pub today: NaiveDate,
    pub selected: NaiveDate,
}

impl CalendarState {
    pub fn new(today: NaiveDate) -> Self {
        CalendarState {
            year: today.year(),
            month: today.month(),
            today,
            selected: today,
        }
    }

    pub fn prev_month(&mut self) {
        if self.month == 1 {
            self.month = 12;
            self.year -= 1;
        } else {
            self.month -= 1;
        }
    }

    pub fn next_month(&mut self) {
        if self.month == 12 {
            self.month = 1;
            self.year += 1;
        } else {
            self.month += 1;
        }
    }

    pub fn goto_today(&mut self) {
        self.year = self.today.year();
        self.month = self.today.month();
        self.selected = self.today;
    }
}

/// 42 Monday-first grid dates (6 weeks) for the given month.
pub fn month_grid(year: i32, month: u32) -> Vec<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(year, month.clamp(1, 12), 1).unwrap_or_default();
    let offset = first.weekday().num_days_from_monday() as i64;
    let start = first - Duration::days(offset);
    (0..42).map(|i| start + Duration::days(i)).collect()
}

/// Re-anchor the temporal window only when `date` falls outside the visible
/// `[today - 30, today + 90]` range.
pub fn reanchor_for(anchor: NaiveDate, today: NaiveDate, date: NaiveDate) -> NaiveDate {
    let delta = (date - today).num_days();
    if !(-TEMPORAL_PAST_DAYS..=TEMPORAL_FUTURE_DAYS).contains(&delta) {
        date
    } else {
        anchor
    }
}

/// Day window state: events/tasks are derived from the core each frame; the
/// editable buffers live here.
#[derive(Clone, Debug)]
pub struct DayState {
    pub date: NaiveDate,
    pub add_task_edit: TextEdit,
    pub journal_edit: TextEdit,
    pub plan_edit: TextEdit,
    pub journal_doc: Option<Uuid>,
    pub plan_doc: Option<Uuid>,
    pub journal_loaded: String,
    pub plan_loaded: String,
    pub journal_dirty: bool,
    pub plan_dirty: bool,
    pub dirty_since: f32,
    pub error: Option<String>,
}

impl DayState {
    pub fn load(universe: &Universe, date: NaiveDate) -> Self {
        let journal = universe
            .docs
            .iter()
            .find(|d| d.daily_date == Some(date) && d.doc_type == DocType::Journal);
        let plan = universe
            .docs
            .iter()
            .find(|d| d.daily_date == Some(date) && d.doc_type == DocType::Plan);
        let mut st = DayState {
            date,
            add_task_edit: TextEdit::single(),
            journal_edit: TextEdit::multi(),
            plan_edit: TextEdit::multi(),
            journal_doc: journal.map(|d| d.id),
            plan_doc: plan.map(|d| d.id),
            journal_loaded: journal.map(|d| d.body.clone()).unwrap_or_default(),
            plan_loaded: plan.map(|d| d.body.clone()).unwrap_or_default(),
            journal_dirty: false,
            plan_dirty: false,
            dirty_since: 0.0,
            error: None,
        };
        st.journal_edit.set_text(&st.journal_loaded);
        st.journal_edit.cursor = 0;
        st.plan_edit.set_text(&st.plan_loaded);
        st.plan_edit.cursor = 0;
        st
    }
}

impl QuazarApp {
    /// Open the Calendar overlay (makes Temporal Space visible + saves meta).
    pub(crate) fn open_calendar_flow(&mut self) {
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast("Save failed — calendar not opened", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        self.radial.close();
        self.focus = None;
        self.selection = None;
        let today = self.today();
        if !self.universe.meta.temporal_visible {
            self.universe.meta.temporal_visible = true;
            if let Err(e) = self.universe.save_meta() {
                log::warn!("could not save temporal_visible: {e}");
            }
            self.touch_layout();
        }
        self.temporal_anchor = today;
        self.calendar = CalendarState::new(today);
        self.overlay = Some(OverlayKind::Calendar);
        self.play(Sfx::Open);
    }

    /// Flush the Day window's Journal/Plan buffers (lazily creating the daily
    /// documents). Returns false when a save failed (buffers and window stay).
    pub(crate) fn flush_day(&mut self, _manual: bool) -> bool {
        let Some(day) = self.day.as_ref() else {
            return true;
        };
        let date = day.date;
        let jobs: [(DailyKind, Option<Uuid>, String, String, bool); 2] = [
            (
                DailyKind::Journal,
                day.journal_doc,
                day.journal_loaded.clone(),
                day.journal_edit.text.clone(),
                day.journal_dirty,
            ),
            (
                DailyKind::Plan,
                day.plan_doc,
                day.plan_loaded.clone(),
                day.plan_edit.text.clone(),
                day.plan_dirty,
            ),
        ];
        let mut ok = true;
        for (kind, doc_id, loaded, text, dirty) in jobs {
            let exists = doc_id.is_some();
            let needs_save = (dirty || text != loaded) && (exists || !text.is_empty());
            if !needs_save {
                // Keep flags in sync when the user typed back to the loaded text.
                if text == loaded {
                    if let Some(d) = self.day.as_mut() {
                        match kind {
                            DailyKind::Journal => d.journal_dirty = false,
                            DailyKind::Plan => d.plan_dirty = false,
                        }
                    }
                }
                continue;
            }
            let res = (|| -> Result<(Uuid, String), String> {
                let id = match doc_id {
                    Some(id) if self.universe.get(id).is_some() => id,
                    _ => self
                        .universe
                        .ensure_daily_doc(date, kind)
                        .map_err(|e| format!("Could not create daily doc: {e}"))?,
                };
                let mut doc = self
                    .universe
                    .get(id)
                    .cloned()
                    .ok_or_else(|| "Daily document missing".to_string())?;
                if doc.body != text {
                    doc.body = text.clone();
                    self.universe
                        .upsert_doc(doc)
                        .map_err(|e| format!("Save failed: {e}"))?;
                }
                Ok((id, text))
            })();
            match res {
                Ok((id, text)) => {
                    if let Some(d) = self.day.as_mut() {
                        match kind {
                            DailyKind::Journal => {
                                d.journal_doc = Some(id);
                                d.journal_loaded = text;
                                d.journal_dirty = false;
                            }
                            DailyKind::Plan => {
                                d.plan_doc = Some(id);
                                d.plan_loaded = text;
                                d.plan_dirty = false;
                            }
                        }
                        d.error = None;
                    }
                    self.touch_layout();
                }
                Err(e) => {
                    ok = false;
                    if let Some(d) = self.day.as_mut() {
                        d.error = Some(e);
                    }
                }
            }
        }
        ok
    }

    /// Open the Day window for `date` (closes calendar, re-anchors Temporal
    /// Space when needed, clears selection/return pose, flies to the date star).
    pub(crate) fn open_day_flow(&mut self, date: NaiveDate, ui: &mut Ui) {
        let _ = ui;
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast("Save failed — Day not opened", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        if self.overlay == Some(OverlayKind::Day) && !self.flush_day(false) {
            self.toast("Save failed — staying on this day", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        if !self.universe.meta.temporal_visible {
            self.universe.meta.temporal_visible = true;
            if let Err(e) = self.universe.save_meta() {
                log::warn!("could not save temporal_visible: {e}");
            }
            self.touch_layout();
        }
        let today = self.today();
        let new_anchor = reanchor_for(self.temporal_anchor, today, date);
        if new_anchor != self.temporal_anchor {
            self.temporal_anchor = new_anchor;
            self.touch_layout();
        }
        self.selection = None;
        self.return_pose = None;
        self.radial.close();
        self.focus = None;
        self.day = Some(DayState::load(&self.universe, date));
        self.overlay = Some(OverlayKind::Day);
        self.ensure_layout();
        let pos = date_world_pos(date, self.temporal_anchor);
        let pose = Camera::pose_looking_at(pos, Vec2::new(360.0, 225.0), 1.25);
        self.camera.fly_to(pose, 0.7, self.config.reduce_motion);
        self.play(Sfx::Open);
    }

    /// Close the Day window, flushing Journal/Plan buffers first.
    pub(crate) fn close_day_flow(&mut self, ui: &mut Ui) {
        let _ = ui;
        let _ = self.close_day();
    }

    /// Ui-free Day close used by overlay routing and tests. Returns false when
    /// the Journal/Plan flush failed (Day stays open with the typed text).
    pub(crate) fn close_day(&mut self) -> bool {
        if !self.flush_day(false) {
            self.toast("Save failed — Day stays open", ToastKind::Error);
            self.play(Sfx::Error);
            return false;
        }
        self.day = None;
        if self.overlay == Some(OverlayKind::Day) {
            self.overlay = None;
        }
        self.focus = None;
        self.play(Sfx::Whoosh);
        true
    }

    /// Flush Day, open (or create) the daily Journal/Plan doc in the editor.
    fn open_daily_in_editor(&mut self, kind: DailyKind, ui: &mut Ui) {
        if !self.flush_day(false) {
            self.toast(
                "Save failed — cannot open the daily document",
                ToastKind::Error,
            );
            self.play(Sfx::Error);
            return;
        }
        let Some(date) = self.day.as_ref().map(|d| d.date) else {
            return;
        };
        let doc_type = match kind {
            DailyKind::Journal => DocType::Journal,
            DailyKind::Plan => DocType::Plan,
        };
        let existed = self
            .universe
            .docs
            .iter()
            .any(|d| d.daily_date == Some(date) && d.doc_type == doc_type);
        let id = match self.universe.ensure_daily_doc(date, kind) {
            Ok(id) => id,
            Err(e) => {
                if let Some(d) = self.day.as_mut() {
                    d.error = Some(format!("Could not create daily doc: {e}"));
                }
                self.play(Sfx::Error);
                return;
            }
        };
        self.day = None;
        self.touch_layout();
        if existed {
            self.open_doc_flow(id, ui);
        } else {
            self.open_new_doc_flow(id, ui);
        }
    }

    /// Flush Day, create an event 09:00–10:00 for the current day and open it.
    fn add_event_for_day(&mut self, ui: &mut Ui) {
        if !self.flush_day(false) {
            self.toast("Save failed — cannot create the event", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        let Some(date) = self.day.as_ref().map(|d| d.date) else {
            return;
        };
        let id = match self.universe.create_doc(DocType::Event, "Untitled event") {
            Ok(id) => id,
            Err(e) => {
                if let Some(d) = self.day.as_mut() {
                    d.error = Some(format!("Could not create event: {e}"));
                }
                self.play(Sfx::Error);
                return;
            }
        };
        let mut doc = self
            .universe
            .get(id)
            .cloned()
            .unwrap_or_else(|| Document::new(DocType::Event, "Untitled event"));
        if let Some(ev) = doc.event.as_mut() {
            ev.start = local_datetime_to_utc(date, 9, 0);
            ev.end = local_datetime_to_utc(date, 10, 0);
            ev.all_day = false;
        } else {
            doc.event = Some(quazar_core::EventData {
                start: local_datetime_to_utc(date, 9, 0),
                end: local_datetime_to_utc(date, 10, 0),
                all_day: false,
                location: None,
                reminders: Vec::new(),
                recurrence: None,
            });
        }
        if let Err(e) = self.universe.upsert_doc(doc) {
            if let Some(d) = self.day.as_mut() {
                d.error = Some(format!("Could not save event: {e}"));
            }
            self.play(Sfx::Error);
            return;
        }
        self.touch_layout();
        self.play(Sfx::Create);
        self.day = None;
        self.open_new_doc_flow(id, ui);
    }

    /// Open any document from the Day window (flushing Day first).
    fn open_doc_from_day(&mut self, id: Uuid, ui: &mut Ui) {
        if !self.flush_day(false) {
            self.toast("Save failed — document not opened", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        self.day = None;
        self.open_doc_flow(id, ui);
    }

    // -----------------------------------------------------------------------
    // Calendar window
    // -----------------------------------------------------------------------

    pub(crate) fn draw_calendar(&mut self, ui: &mut Ui) {
        let rect = CAL_RECT;
        let today = self.today();
        self.calendar.today = today;
        let mut close = false;
        let mut select_date: Option<NaiveDate> = None;
        let mut open_event: Option<Uuid> = None;

        if ui.window_frame(rect, "calendar", "Calendar") {
            close = true;
        }

        // Arrow keys navigate months when no text field has focus.
        if self.focus.is_none() && self.overlay == Some(OverlayKind::Calendar) {
            if ui.input.key_pressed(KeyCode::Left) {
                self.calendar.prev_month();
            }
            if ui.input.key_pressed(KeyCode::Right) {
                self.calendar.next_month();
            }
        }

        // Header: prev / month title / next / Today.
        let hy = rect.y + 40.0;
        if ui.icon_button(
            Rect::new(rect.x + 12.0, hy, 26.0, 22.0),
            "prev",
            BtnStyle::Normal,
            true,
        ) {
            self.calendar.prev_month();
            self.play(Sfx::Click);
        }
        if ui.icon_button(
            Rect::new(rect.x + rect.w - 38.0, hy, 26.0, 22.0),
            "next",
            BtnStyle::Normal,
            true,
        ) {
            self.calendar.next_month();
            self.play(Sfx::Click);
        }
        let month_title = crate::format::fmt_month_year(self.calendar.year, self.calendar.month);
        ui.text_center(
            FontKind::LabelBold,
            13,
            C_GOLD_BRIGHT,
            rect.x + rect.w * 0.5,
            hy + 4.0,
            &month_title,
        );
        if ui.button(
            Rect::new(rect.x + rect.w - 104.0, hy, 60.0, 22.0),
            "Today",
            None,
            BtnStyle::Primary,
            true,
        ) {
            self.calendar.goto_today();
            self.play(Sfx::Click);
        }

        // Weekday headers (Monday first).
        let grid_x = rect.x + 13.0;
        let col_w = (rect.w - 26.0) / 7.0;
        let labels = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
        let wy = rect.y + 70.0;
        for (i, l) in labels.iter().enumerate() {
            ui.text_center(
                FontKind::Label,
                9,
                C_MUTED,
                grid_x + col_w * (i as f32 + 0.5),
                wy,
                l,
            );
        }
        // Dots data for the visible grid.
        let cells = month_grid(self.calendar.year, self.calendar.month);
        let range_start = cells[0];
        let range_end = cells[41];
        let occurrences = self.universe.events_between(range_start, range_end);
        let mut events_by_day: HashMap<NaiveDate, usize> = HashMap::new();
        for occ in &occurrences {
            let d = crate::format::occurrence_date(occ.start, occ.all_day);
            // Multi-day all-day events also mark the days between start and end.
            if occ.all_day {
                let end = occ.end.date_naive();
                let mut cur = d;
                while cur <= end && cur <= range_end {
                    if cur >= range_start {
                        *events_by_day.entry(cur).or_default() += 1;
                    }
                    cur += Duration::days(1);
                }
            } else {
                *events_by_day.entry(d).or_default() += 1;
            }
        }
        let mut tasks_by_day: HashMap<NaiveDate, usize> = HashMap::new();
        for doc in &self.universe.docs {
            if doc.doc_type == DocType::Task {
                if let Some(t) = &doc.task {
                    if t.status.is_open() {
                        if let Some(sd) = t.scheduled_date {
                            if sd >= range_start && sd <= range_end {
                                *tasks_by_day.entry(sd).or_default() += 1;
                            }
                        }
                        if let Some(due) = t.due {
                            let d = local_date_of(due);
                            if d >= range_start && d <= range_end && Some(d) != t.scheduled_date {
                                *tasks_by_day.entry(d).or_default() += 1;
                            }
                        }
                    }
                }
            }
        }

        // Grid.
        let grid_y = rect.y + 86.0;
        let cell_h = 30.0;
        for (i, date) in cells.iter().enumerate() {
            let col = (i % 7) as f32;
            let row = (i / 7) as f32;
            let cell = Rect::new(
                (grid_x + col * col_w).round(),
                (grid_y + row * cell_h).round(),
                col_w - 1.0,
                cell_h - 2.0,
            );
            let in_month = date.month() == self.calendar.month && date.year() == self.calendar.year;
            let is_today = *date == today;
            let is_selected = *date == self.calendar.selected;
            let hovered = cell.contains(ui.input.mouse) && !ui.click_consumed;
            if is_today {
                draw_rectangle(cell.x, cell.y, cell.w, cell.h, with_alpha(C_GOLD, 0.28));
                crate::gfx::frame(cell, C_GOLD, 1.0);
            } else if is_selected {
                crate::gfx::frame(cell, with_alpha(C_PINK, 0.85), 1.0);
            } else if hovered {
                draw_rectangle(cell.x, cell.y, cell.w, cell.h, with_alpha(C_PANEL_3, 0.85));
            }
            if hovered {
                ui.hover_hand = true;
            }
            let num = format!("{}", date.day());
            let num_col = if is_today {
                C_GOLD_BRIGHT
            } else if in_month {
                C_TEXT
            } else {
                C_DIM
            };
            let nw = ui.text_width(FontKind::Label, 10, &num);
            ui.text(
                FontKind::Label,
                10,
                num_col,
                cell.x + (cell.w - nw) * 0.5,
                cell.y + 4.0,
                &num,
            );
            // Event dots (purple) and task indicator (orange square).
            let ev_count = *events_by_day.get(date).unwrap_or(&0);
            let tk_count = *tasks_by_day.get(date).unwrap_or(&0);
            let mut dots: Vec<Color> = Vec::new();
            for k in 0..ev_count.min(2) {
                dots.push(if k == 0 { C_VIOLET } else { C_PINK });
            }
            if tk_count > 0 {
                dots.push(C_ORANGE);
            }
            let dots = &dots[..dots.len().min(3)];
            let total_w = dots.len() as f32 * 6.0 - 2.0;
            let dx = cell.x + (cell.w - total_w) * 0.5;
            for (k, c) in dots.iter().enumerate() {
                draw_rectangle(
                    (dx + k as f32 * 6.0).round(),
                    cell.y + 19.0,
                    4.0,
                    4.0,
                    if in_month { *c } else { with_alpha(*c, 0.4) },
                );
            }
            if hovered && ui.input.left_pressed && !ui.click_consumed {
                ui.click_consumed = true;
                ui.click_this_frame = true;
                self.calendar.selected = *date;
                select_date = Some(*date);
            }
        }

        // Upcoming events (next 5 from today).
        let up_y = grid_y + 6.0 * cell_h + 6.0;
        ui.text(
            FontKind::LabelBold,
            10,
            C_LAVENDER,
            rect.x + 14.0,
            up_y,
            "Upcoming",
        );
        let upcoming: Vec<EventOccurrence> = self
            .universe
            .events_between(today, today + Duration::days(60));
        let max_rows = (((rect.y + rect.h - 10.0) - (up_y + 16.0)) / 18.0)
            .floor()
            .max(0.0) as usize;
        if upcoming.is_empty() {
            ui.text(
                FontKind::Body,
                13,
                C_DIM,
                rect.x + 14.0,
                up_y + 16.0,
                "No upcoming events in the next 60 days.",
            );
        } else {
            for (i, occ) in upcoming.iter().take(max_rows.min(5)).enumerate() {
                let ry = up_y + 16.0 + i as f32 * 18.0;
                let row = Rect::new(rect.x + 12.0, ry, rect.w - 24.0, 18.0);
                let hovered = row.contains(ui.input.mouse);
                if hovered {
                    draw_rectangle(row.x, row.y, row.w, row.h, with_alpha(C_PANEL_3, 0.75));
                    ui.hover_hand = true;
                }
                let d = crate::format::occurrence_date(occ.start, occ.all_day);
                let when = if occ.all_day {
                    format!("{}", d.format("%d %b"))
                } else {
                    format!("{} {}", d.format("%d %b"), fmt_time_utc(occ.start))
                };
                ui.text(FontKind::Label, 9, C_GOLD, row.x + 6.0, row.y + 4.0, &when);
                let title_x = row.x + 96.0;
                let shown = ui.truncate(FontKind::Body, 13, &occ.title, row.w - 100.0);
                ui.text(FontKind::Body, 13, C_TEXT, title_x, row.y + 1.0, &shown);
                if hovered && ui.input.left_pressed && !ui.click_consumed {
                    ui.click_consumed = true;
                    ui.click_this_frame = true;
                    open_event = Some(occ.doc_id);
                }
            }
        }

        // Apply actions after drawing.
        if let Some(date) = select_date {
            self.open_day_flow(date, ui);
            return;
        }
        if let Some(doc_id) = open_event {
            // Close the calendar and open the event editor.
            self.overlay = None;
            self.focus = None;
            self.open_doc_flow(doc_id, ui);
            return;
        }
        if close {
            self.overlay = None;
            self.focus = None;
            self.play(Sfx::Whoosh);
        }
    }

    // -----------------------------------------------------------------------
    // Day window
    // -----------------------------------------------------------------------

    fn switch_day(&mut self, delta: i64, ui: &mut Ui) {
        if !self.flush_day(false) {
            self.toast("Save failed — staying on this day", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        let Some(date) = self.day.as_ref().map(|d| d.date) else {
            return;
        };
        let target = date + Duration::days(delta);
        self.open_day_flow(target, ui);
    }

    pub(crate) fn draw_day(&mut self, ui: &mut Ui) {
        let Some(mut day) = self.day.take() else {
            return;
        };
        let rect = DAY_RECT;
        let inner_x = rect.x + 12.0;
        let inner_w = rect.w - 24.0;
        let today = self.today();
        let date = day.date;
        let now = self.now;
        let mut close = false;
        let mut prev_day = false;
        let mut next_day = false;
        let mut goto_today = false;
        let mut add_event = false;
        let mut open_doc: Option<Uuid> = None;
        let mut complete_task: Option<Uuid> = None;
        let mut add_task = false;
        let mut open_journal = false;
        let mut open_plan = false;

        let title = fmt_date_weekday(date);
        if ui.window_frame(rect, "calendar", &title) {
            close = true;
        }

        // Header row: prev / date / next / Today / badge.
        let hy = rect.y + 38.0;
        if ui.icon_button(
            Rect::new(inner_x, hy, 24.0, 22.0),
            "prev",
            BtnStyle::Normal,
            true,
        ) {
            prev_day = true;
        }
        if ui.icon_button(
            Rect::new(inner_x + 152.0, hy, 24.0, 22.0),
            "next",
            BtnStyle::Normal,
            true,
        ) {
            next_day = true;
        }
        let date_text = fmt_date(date);
        ui.text(
            FontKind::LabelBold,
            11,
            C_GOLD_BRIGHT,
            inner_x + 29.0,
            hy + 5.0,
            &date_text,
        );
        // Today button only when viewing another day (the badge already says
        // TODAY on the current day, so a disabled button would be redundant).
        if date != today
            && ui.button(
                Rect::new(inner_x + 180.0, hy, 50.0, 22.0),
                "Today",
                None,
                BtnStyle::Normal,
                true,
            )
        {
            goto_today = true;
        }
        if let Some(badge) = relative_day_badge(date, today) {
            let bw = ui.text_width(FontKind::Label, 9, badge) + 8.0;
            let bx = inner_x + inner_w - bw;
            ui.badge(
                bx,
                hy + 4.0,
                badge,
                if badge == "Today" { C_GOLD } else { C_PURPLE },
                C_BORDER_DARK,
            );
        }
        // Arrow keys switch days when no text field has focus.
        if self.focus.is_none() && self.overlay == Some(OverlayKind::Day) {
            if ui.input.key_pressed(KeyCode::Left) {
                prev_day = true;
            }
            if ui.input.key_pressed(KeyCode::Right) {
                next_day = true;
            }
        }

        // --- Events -----------------------------------------------------------
        let events = self.universe.events_on(date);
        let ey = hy + 30.0;
        ui.text(FontKind::LabelBold, 10, C_LAVENDER, inner_x, ey, "Events");
        if ui.button(
            Rect::new(inner_x + inner_w - 62.0, ey - 4.0, 62.0, 19.0),
            "+ Event",
            None,
            BtnStyle::Primary,
            true,
        ) {
            add_event = true;
        }
        if events.len() > 3 {
            ui.text_right(
                FontKind::Label,
                8,
                C_MUTED,
                inner_x + inner_w - 68.0,
                ey + 4.0,
                &format!("+{} more", events.len() - 3),
            );
        }
        let ev_rows = 3usize;
        for i in 0..ev_rows {
            let ry = ey + 18.0 + i as f32 * 20.0;
            if let Some(occ) = events.get(i) {
                let row = Rect::new(inner_x, ry, inner_w, 19.0);
                let hovered = row.contains(ui.input.mouse);
                if hovered {
                    draw_rectangle(row.x, row.y, row.w, row.h, with_alpha(C_PANEL_3, 0.75));
                    ui.hover_hand = true;
                }
                let when = if occ.all_day {
                    "All day".to_string()
                } else {
                    fmt_time_utc(occ.start)
                };
                ui.text(FontKind::Label, 9, C_PINK, row.x + 4.0, row.y + 4.0, &when);
                let title = ui.truncate(FontKind::Body, 13, &occ.title, row.w - 62.0);
                ui.text(
                    FontKind::Body,
                    13,
                    C_TEXT,
                    row.x + 58.0,
                    row.y + 1.0,
                    &title,
                );
                if hovered && ui.input.left_pressed && !ui.click_consumed {
                    ui.click_consumed = true;
                    ui.click_this_frame = true;
                    open_doc = Some(occ.doc_id);
                }
            }
        }
        if events.is_empty() {
            ui.text(
                FontKind::Body,
                13,
                C_DIM,
                inner_x + 2.0,
                ey + 20.0,
                "No events for this day.",
            );
        }

        // --- Tasks ------------------------------------------------------------
        let tasks = self.universe.tasks_for_date(date);
        let ty = ey + 18.0 + 3.0 * 20.0 + 8.0; // ≈ ey + 86
        ui.text(FontKind::LabelBold, 10, C_LAVENDER, inner_x, ty, "Tasks");
        if tasks.len() > 3 {
            ui.text_right(
                FontKind::Label,
                8,
                C_MUTED,
                inner_x + inner_w,
                ty + 4.0,
                &format!("+{} more", tasks.len() - 3),
            );
        }
        let task_rows = 3usize;
        for i in 0..task_rows {
            let ry = ty + 17.0 + i as f32 * 20.0;
            if let Some(tid) = tasks.get(i) {
                if let Some(doc) = self.universe.get(*tid) {
                    let task = doc.task.clone().unwrap_or_default();
                    let row = Rect::new(inner_x, ry, inner_w, 19.0);
                    let hovered = row.contains(ui.input.mouse);
                    if hovered {
                        draw_rectangle(row.x, row.y, row.w, row.h, with_alpha(C_PANEL_3, 0.55));
                    }
                    // Priority dot.
                    draw_rectangle(
                        row.x + 2.0,
                        row.y + 8.0,
                        4.0,
                        4.0,
                        priority_color(task.priority),
                    );
                    // Complete checkbox.
                    let cb = Rect::new(row.x + 10.0, row.y + 3.0, 13.0, 13.0);
                    let cb_hit = Rect::new(row.x + 8.0, row.y, 18.0, 19.0);
                    let cb_hover = cb_hit.contains(ui.input.mouse);
                    ui.checkbox_visual(Rect::new(cb.x, cb.y, 13.0, 13.0), false, cb_hover);
                    if cb_hover {
                        ui.hover_hand = true;
                        if ui.input.left_pressed && !ui.click_consumed {
                            ui.click_consumed = true;
                            ui.click_this_frame = true;
                            complete_task = Some(*tid);
                        }
                    }
                    let title_rect = Rect::new(row.x + 30.0, row.y, row.w - 30.0 - 44.0, row.h);
                    let title = ui.truncate(FontKind::Body, 13, &doc.title, title_rect.w - 6.0);
                    if title_rect.contains(ui.input.mouse) && !ui.click_consumed {
                        ui.hover_hand = true;
                    }
                    ui.text(
                        FontKind::Body,
                        13,
                        C_TEXT,
                        title_rect.x,
                        title_rect.y + 1.0,
                        &title,
                    );
                    let when = task
                        .due
                        .map(fmt_time_utc)
                        .or_else(|| task.scheduled_date.map(|_| "sched".to_string()))
                        .unwrap_or_default();
                    ui.text_right(
                        FontKind::Label,
                        8,
                        C_MUTED,
                        row.x + row.w - 2.0,
                        row.y + 5.0,
                        &when,
                    );
                    if title_rect.contains(ui.input.mouse)
                        && ui.input.left_pressed
                        && !ui.click_consumed
                    {
                        ui.click_consumed = true;
                        ui.click_this_frame = true;
                        open_doc = Some(*tid);
                    }
                }
            }
        }
        if tasks.is_empty() {
            ui.text(
                FontKind::Body,
                13,
                C_DIM,
                inner_x + 2.0,
                ty + 19.0,
                "No tasks scheduled.",
            );
        }
        // Inline add task.
        let add_y = ty + 17.0 + 3.0 * 20.0 + 2.0;
        let fstyle = FieldStyle {
            font: FontKind::Label,
            size: 10,
            text: C_TEXT,
            placeholder: C_DIM,
            line_h: 14.0,
            pad: 4.0,
        };
        let task_field = Rect::new(inner_x, add_y, inner_w - 44.0, 20.0);
        let out = text_field(
            ui,
            &mut day.add_task_edit,
            &mut self.focus,
            FOCUS_DAY_TASK,
            task_field,
            "Add task for this day...",
            &fstyle,
            true,
        );
        if ui.button(
            Rect::new(task_field.x + task_field.w + 4.0, add_y, 40.0, 20.0),
            "Add",
            None,
            BtnStyle::Normal,
            true,
        ) {
            add_task = true;
        }
        if out.submitted {
            add_task = true;
        }

        // --- Journal & Plan ---------------------------------------------------
        let jy = add_y + 28.0;
        ui.text(FontKind::LabelBold, 10, C_LAVENDER, inner_x, jy, "Journal");
        if ui.button(
            Rect::new(inner_x + inner_w - 102.0, jy - 5.0, 102.0, 19.0),
            "Open journal",
            None,
            BtnStyle::Normal,
            true,
        ) {
            open_journal = true;
        }
        let jrect = Rect::new(inner_x, jy + 17.0, inner_w, 46.0);
        let body_style = FieldStyle {
            font: FontKind::Body,
            size: 13,
            text: C_TEXT,
            placeholder: C_DIM,
            line_h: 15.0,
            pad: 4.0,
        };
        let jout = text_field(
            ui,
            &mut day.journal_edit,
            &mut self.focus,
            FOCUS_DAY_JOURNAL,
            jrect,
            "How did this day feel?",
            &body_style,
            true,
        );
        if jout.changed {
            day.journal_dirty = day.journal_edit.text != day.journal_loaded;
            day.dirty_since = now;
        }
        let py = jrect.y + jrect.h + 8.0;
        ui.text(FontKind::LabelBold, 10, C_LAVENDER, inner_x, py, "Plan");
        if ui.button(
            Rect::new(inner_x + inner_w - 84.0, py - 5.0, 84.0, 19.0),
            "Open plan",
            None,
            BtnStyle::Normal,
            true,
        ) {
            open_plan = true;
        }
        let prect = Rect::new(inner_x, py + 17.0, inner_w, 46.0);
        let pout = text_field(
            ui,
            &mut day.plan_edit,
            &mut self.focus,
            FOCUS_DAY_PLAN,
            prect,
            "What matters most?",
            &body_style,
            true,
        );
        if pout.changed {
            day.plan_dirty = day.plan_edit.text != day.plan_loaded;
            day.dirty_since = now;
        }
        // Status / error line.
        let status_y = prect.y + prect.h + 3.0;
        if let Some(err) = &day.error {
            let shown = ui.truncate(FontKind::Label, 9, err, inner_w);
            ui.text(FontKind::Label, 9, C_RED, inner_x, status_y, &shown);
        } else if day.journal_dirty || day.plan_dirty {
            ui.text(FontKind::Label, 9, C_PEACH, inner_x, status_y, "Unsaved...");
        } else {
            ui.text(
                FontKind::Label,
                8,
                C_DIM,
                inner_x,
                status_y + 1.0,
                "Journal & Plan save automatically",
            );
        }

        self.day = Some(day);

        // Apply actions in order of destructiveness.
        if add_event {
            self.add_event_for_day(ui);
            return;
        }
        if let Some(id) = complete_task {
            self.handle_day_complete_task(id, ui);
        }
        if add_task {
            self.handle_day_add_task(ui);
        }
        if let Some(id) = open_doc {
            self.open_doc_from_day(id, ui);
            return;
        }
        if open_journal {
            self.open_daily_in_editor(DailyKind::Journal, ui);
            return;
        }
        if open_plan {
            self.open_daily_in_editor(DailyKind::Plan, ui);
            return;
        }
        if goto_today {
            self.open_day_flow(today, ui);
            return;
        }
        if prev_day {
            self.switch_day(-1, ui);
            return;
        }
        if next_day {
            self.switch_day(1, ui);
            return;
        }
        if close {
            self.close_day_flow(ui);
        }
    }

    fn handle_day_complete_task(&mut self, id: Uuid, ui: &mut Ui) {
        let _ = ui;
        if !self.flush_day(false) {
            self.toast("Save failed — task not completed", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        match self.universe.complete_task(id) {
            Ok(completion) => {
                let msg = match completion {
                    TaskCompletion::Done => "Task completed".to_string(),
                    TaskCompletion::Recurred {
                        next_scheduled,
                        next_due,
                    } => match (next_due, next_scheduled) {
                        (Some(d), _) => format!("Recurred: {}", crate::format::fmt_datetime_utc(d)),
                        (None, Some(d)) => format!("Recurred: {}", date_to_input(d)),
                        _ => "Recurred".to_string(),
                    },
                };
                self.toast(msg, ToastKind::Success);
                self.touch_layout();
                self.play(Sfx::Select);
            }
            Err(e) => {
                if let Some(d) = self.day.as_mut() {
                    d.error = Some(format!("Complete failed: {e}"));
                }
                self.play(Sfx::Error);
            }
        }
    }

    fn handle_day_add_task(&mut self, ui: &mut Ui) {
        let _ = ui;
        let Some(day) = self.day.as_mut() else { return };
        let title = day.add_task_edit.text.trim().to_string();
        if title.is_empty() {
            return;
        }
        let date = day.date;
        let res = (|| -> Result<Uuid, String> {
            let id = self
                .universe
                .create_doc(DocType::Task, &title)
                .map_err(|e| e.to_string())?;
            let mut doc = self
                .universe
                .get(id)
                .cloned()
                .ok_or_else(|| "new task missing".to_string())?;
            let task = doc.task.get_or_insert_with(Default::default);
            task.scheduled_date = Some(date);
            task.scheduled_anchor = Some(date);
            self.universe.upsert_doc(doc).map_err(|e| e.to_string())?;
            Ok(id)
        })();
        match res {
            Ok(_) => {
                if let Some(d) = self.day.as_mut() {
                    d.add_task_edit.clear();
                    d.error = None;
                }
                self.touch_layout();
                self.play(Sfx::Create);
            }
            Err(e) => {
                if let Some(d) = self.day.as_mut() {
                    d.error = Some(format!("Could not add task: {e}"));
                }
                self.play(Sfx::Error);
            }
        }
    }
}

/// Format a date for the Day window error/tests.
pub fn day_label(date: NaiveDate) -> String {
    fmt_date(date)
}

/// Local "now" helper kept for parity with the old app's day computation.
pub fn local_today() -> NaiveDate {
    Local::now().date_naive()
}

/// Parse a due string as a local datetime (re-exported for tests).
pub fn day_parse_due(s: &str) -> Result<chrono::DateTime<Utc>, String> {
    parse_local_datetime(s)
}

/// UTC now (for tests).
pub fn utc_now() -> chrono::DateTime<Utc> {
    Utc::now()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_grid_is_monday_first_and_has_six_weeks() {
        // December 2026 starts on a Tuesday → grid starts Monday 30 Nov 2026.
        let cells = month_grid(2026, 12);
        assert_eq!(cells.len(), 42);
        assert_eq!(cells[0], NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
        assert_eq!(cells[0].weekday(), chrono::Weekday::Mon);
        assert_eq!(cells[1], NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        assert_eq!(cells[41].weekday(), chrono::Weekday::Sun);
        assert!(cells.contains(&NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()));
        assert_eq!(cells[41], NaiveDate::from_ymd_opt(2027, 1, 10).unwrap());

        // February 2024 (leap year) starts on a Thursday.
        let feb = month_grid(2024, 2);
        assert_eq!(feb[0], NaiveDate::from_ymd_opt(2024, 1, 29).unwrap());
        assert!(feb.contains(&NaiveDate::from_ymd_opt(2024, 2, 29).unwrap()));
        assert_eq!(feb[0].weekday(), chrono::Weekday::Mon);

        // Month starting on Monday has no leading days from the previous month.
        let jun = month_grid(2026, 6);
        assert_eq!(jun[0], NaiveDate::from_ymd_opt(2026, 6, 1).unwrap());
        assert_eq!(jun[0].weekday(), chrono::Weekday::Mon);
    }

    #[test]
    fn calendar_month_navigation_wraps_years() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let mut c = CalendarState::new(today);
        assert_eq!((c.year, c.month), (2026, 12));
        c.next_month();
        assert_eq!((c.year, c.month), (2027, 1));
        c.prev_month();
        c.prev_month();
        assert_eq!((c.year, c.month), (2026, 11));
        for _ in 0..24 {
            c.prev_month();
        }
        assert_eq!((c.year, c.month), (2024, 11));
        c.goto_today();
        assert_eq!((c.year, c.month, c.selected), (2026, 12, today));
    }

    #[test]
    fn temporal_anchor_only_moves_when_date_outside_window() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let anchor = today;
        assert_eq!(reanchor_for(anchor, today, today), anchor);
        assert_eq!(
            reanchor_for(anchor, today, today - Duration::days(30)),
            anchor
        );
        assert_eq!(
            reanchor_for(anchor, today, today + Duration::days(90)),
            anchor
        );
        let far_past = today - Duration::days(31);
        assert_eq!(reanchor_for(anchor, today, far_past), far_past);
        let far_future = today + Duration::days(91);
        assert_eq!(reanchor_for(anchor, today, far_future), far_future);
    }

    #[test]
    fn helper_functions_do_not_panic() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        assert_eq!(day_label(d), "26 Dec 2026");
        assert_eq!(local_today(), Local::now().date_naive());
        assert!(day_parse_due("nope").is_err());
        let _ = utc_now();
        // Invalid month is clamped by month_grid via from_ymd_opt fallback.
        let _ = month_grid(2026, 0);
        let _ = month_grid(2026, 99);
        let _ = fmt_date(d);
        let _ = fmt_time_utc(Utc::now());
    }
}
