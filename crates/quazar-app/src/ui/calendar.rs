//! Calendar month grid and the Day window (events, tasks, journal, plan).
//!
//! Opening the Calendar (or the Day window) makes Temporal Space visible and
//! persists that in `universe.toml`. Daily journal/plan docs are created
//! lazily on first edit via `Universe::ensure_daily_doc`.

use std::collections::HashMap;
use std::time::Instant;

use chrono::{Datelike, Duration as ChronoDuration, NaiveDate, Utc};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Pos2, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};
use quazar_core::{DailyKind, DocType, EventData, EventOccurrence, Priority, Universe};
use uuid::Uuid;

use crate::app::QuazarApp;
use crate::format;
use crate::layout;
use crate::theme::{self, Icon, DANGER, GOLD, GOLD_BRIGHT, MUTED, TEXT};
use crate::ui::{centered_x, glass_window, Overlay, ToastKind};

// ---------------------------------------------------------------------------
// Day window state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct DayBuf {
    pub loaded: bool,
    pub doc_id: Option<Uuid>,
    pub text: String,
    pub saved_text: String,
    pub dirty_since: Option<Instant>,
    pub error: Option<String>,
    pub failed_text: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DayState {
    pub date: NaiveDate,
    pub journal: DayBuf,
    pub plan: DayBuf,
    pub new_task: String,
}

impl DayState {
    pub fn new(date: NaiveDate) -> Self {
        Self {
            date,
            journal: DayBuf::default(),
            plan: DayBuf::default(),
            new_task: String::new(),
        }
    }
}

/// Priority dot color.
pub fn priority_color(p: Priority) -> Color32 {
    match p {
        Priority::None => MUTED,
        Priority::Low => Color32::from_rgb(110, 168, 254),
        Priority::Medium => Color32::from_rgb(244, 200, 110),
        Priority::High => Color32::from_rgb(244, 162, 97),
        Priority::Urgent => Color32::from_rgb(255, 107, 107),
    }
}

#[derive(Clone, Debug)]
enum DayCmd {
    Close,
    OpenDoc(Uuid),
    CompleteTask(Uuid),
    AddEvent,
    AddTask(String),
    OpenDaily(DailyKind),
    SwitchDate(NaiveDate),
}

#[derive(Clone, Debug)]
enum CalendarCmd {
    Close,
    MonthDelta(i32),
    Today,
    OpenDay(NaiveDate),
    OpenEvent(Uuid),
}

/// Save one Day buffer. Returns `true` when the buffer has no unsaved changes
/// after this call (already clean or successfully saved), `false` when it is
/// still dirty (debounced, or the write failed — text and error are preserved
/// so a later forced call can retry).
pub(crate) fn save_day_buffer(
    universe: &mut Universe,
    date: NaiveDate,
    kind: DailyKind,
    buf: &mut DayBuf,
    force: bool,
) -> bool {
    if !buf.loaded {
        return true;
    }
    if buf.text == buf.saved_text {
        buf.dirty_since = None;
        buf.error = None;
        buf.failed_text = None;
        return true;
    }
    let failed_same = buf.failed_text.as_deref() == Some(buf.text.as_str());
    let debounce_ok = force
        || buf
            .dirty_since
            .is_none_or(|t| t.elapsed().as_secs_f32() >= 0.6);
    // Automatic debounce waits for the next edit after a failure; a forced
    // flush always retries so the user can close/lock once the disk is fixed.
    if (!force && failed_same) || !debounce_ok {
        return false;
    }
    let text = buf.text.clone();

    // Lazily create the daily doc on first save.
    let id = match buf.doc_id {
        Some(id) => id,
        None => match universe.ensure_daily_doc(date, kind) {
            Ok(id) => {
                buf.doc_id = Some(id);
                id
            }
            Err(e) => {
                buf.error = Some(format!("Could not save: {e}"));
                buf.failed_text = Some(text);
                buf.dirty_since = None;
                return false;
            }
        },
    };
    let Some(mut doc) = universe.get(id).cloned() else {
        buf.error = Some("Could not save: document is missing".to_string());
        buf.failed_text = Some(text);
        buf.dirty_since = None;
        return false;
    };
    doc.body = text.clone();
    match universe.upsert_doc(doc) {
        Ok(()) => {
            buf.saved_text = text;
            buf.dirty_since = None;
            buf.error = None;
            buf.failed_text = None;
            true
        }
        Err(e) => {
            buf.error = Some(format!("Could not save: {e}"));
            buf.failed_text = Some(text);
            buf.dirty_since = None;
            false
        }
    }
}

impl QuazarApp {
    // -----------------------------------------------------------------------
    // Day buffer helpers
    // -----------------------------------------------------------------------

    fn ensure_day_loaded(&mut self) {
        let date = self.day.date;
        for kind in [DailyKind::Journal, DailyKind::Plan] {
            let loaded = match kind {
                DailyKind::Journal => self.day.journal.loaded,
                DailyKind::Plan => self.day.plan.loaded,
            };
            if loaded {
                continue;
            }
            let existing = self
                .universe
                .docs
                .iter()
                .find(|d| d.doc_type == kind.doc_type() && d.daily_date == Some(date))
                .map(|d| (d.id, d.body.clone()));
            let buf = match kind {
                DailyKind::Journal => &mut self.day.journal,
                DailyKind::Plan => &mut self.day.plan,
            };
            match existing {
                Some((id, body)) => {
                    buf.doc_id = Some(id);
                    buf.text = body.clone();
                    buf.saved_text = body;
                }
                None => {
                    buf.doc_id = None;
                    buf.text.clear();
                    buf.saved_text.clear();
                }
            }
            buf.loaded = true;
            buf.dirty_since = None;
            buf.error = None;
            buf.failed_text = None;
        }
    }

    fn tick_day_buffers(&mut self, now: Instant) {
        for kind in [DailyKind::Journal, DailyKind::Plan] {
            let buf = match kind {
                DailyKind::Journal => &mut self.day.journal,
                DailyKind::Plan => &mut self.day.plan,
            };
            if buf.text == buf.saved_text {
                buf.dirty_since = None;
                buf.error = None;
                buf.failed_text = None;
            } else {
                if buf.dirty_since.is_none() {
                    buf.dirty_since = Some(now);
                }
                if buf.error.is_some() && buf.failed_text.as_deref() != Some(buf.text.as_str()) {
                    buf.error = None;
                    buf.failed_text = None;
                }
            }
        }
    }

    /// Save dirty journal/plan buffers. `force = false` respects the 0.6 s
    /// debounce; `force = true` writes immediately and retries even a buffer
    /// whose previous save failed.
    ///
    /// Returns `true` only when every loaded buffer has no unsaved changes
    /// afterwards. Callers performing a destructive transition (closing or
    /// switching the Day window, locking, switching universes, opening another
    /// overlay) must abort when this returns `false` and keep the Day window
    /// and its buffers intact.
    pub(crate) fn flush_day_buffers(&mut self, force: bool) -> bool {
        let date = self.day.date;
        let mut changed_layout = false;
        for kind in [DailyKind::Journal, DailyKind::Plan] {
            let buf = match kind {
                DailyKind::Journal => &mut self.day.journal,
                DailyKind::Plan => &mut self.day.plan,
            };
            let saved_before = buf.saved_text.clone();
            let _ = save_day_buffer(&mut self.universe, date, kind, buf, force);
            if buf.saved_text != saved_before {
                changed_layout = true;
            }
        }
        let all_saved = [DailyKind::Journal, DailyKind::Plan].iter().all(|kind| {
            let buf = match kind {
                DailyKind::Journal => &self.day.journal,
                DailyKind::Plan => &self.day.plan,
            };
            !buf.loaded || buf.text == buf.saved_text
        });
        if changed_layout {
            self.mark_layout_dirty();
            self.rebuild_layout_if_dirty();
        }
        all_saved
    }

    // -----------------------------------------------------------------------
    // Calendar window
    // -----------------------------------------------------------------------

    pub(crate) fn draw_calendar(&mut self, ctx: &egui::Context, now: Instant) {
        if self.overlay != Some(Overlay::Calendar) {
            return;
        }
        let screen = ctx.screen_rect();
        let outer_w = 700.0;
        let alpha = theme::anim_alpha(now, self.ui_opened_at, self.config.reduce_motion);
        let pos = Pos2::new(
            centered_x(screen, outer_w),
            (screen.center().y - 330.0).max(40.0),
        );
        let cal = self.calendar;
        let today = self.today;

        let first = NaiveDate::from_ymd_opt(cal.year, cal.month, 1)
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).unwrap_or_default());
        let lead = layout::monday_index(first);
        let grid_start = first - ChronoDuration::days(lead as i64);
        let grid_end = grid_start + ChronoDuration::days(41);

        // Marks per day: (events, open tasks).
        let mut marks: HashMap<NaiveDate, (usize, usize)> = HashMap::new();
        for occ in self.universe.events_between(grid_start, grid_end) {
            let d = format::occurrence_date(occ.start, occ.all_day);
            if d >= grid_start && d <= grid_end {
                marks.entry(d).or_default().0 += 1;
            }
        }
        for doc in &self.universe.docs {
            if let Some(task) = &doc.task {
                if task.status.is_open() {
                    let mut add = |d: NaiveDate| {
                        if d >= grid_start && d <= grid_end {
                            marks.entry(d).or_default().1 += 1;
                        }
                    };
                    if let Some(d) = task.scheduled_date {
                        add(d);
                    }
                    if let Some(due) = task.due {
                        let ld = format::local_date_of(due);
                        if task.scheduled_date != Some(ld) {
                            add(ld);
                        }
                    }
                }
            }
        }

        // Upcoming events: next 6 from today (skip past timed events).
        let now_utc = Utc::now();
        let upcoming: Vec<EventOccurrence> = self
            .universe
            .events_between(today, today + ChronoDuration::days(120))
            .into_iter()
            .filter(|occ| {
                if occ.all_day {
                    format::occurrence_date(occ.start, true) >= today
                } else {
                    occ.start >= now_utc
                }
            })
            .take(6)
            .collect();

        let mut cmds: Vec<CalendarCmd> = Vec::new();
        let _ = glass_window(
            ctx,
            "calendar",
            pos,
            outer_w,
            alpha,
            self.config.reduce_motion,
            |ui| {
                // --- Header ----------------------------------------------------
                ui.horizontal(|ui| {
                    if theme::icon_button(ui, Icon::ChevronLeft, 28.0)
                        .on_hover_text("Previous month")
                        .clicked()
                    {
                        cmds.push(CalendarCmd::MonthDelta(-1));
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format::fmt_month_year(cal.year, cal.month))
                            .size(20.0)
                            .strong()
                            .color(TEXT),
                    );
                    ui.add_space(4.0);
                    if theme::icon_button(ui, Icon::ChevronRight, 28.0)
                        .on_hover_text("Next month")
                        .clicked()
                    {
                        cmds.push(CalendarCmd::MonthDelta(1));
                    }
                    ui.add_space(10.0);
                    if ui.add(theme::ghost_button("Today")).clicked() {
                        cmds.push(CalendarCmd::Today);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, Icon::Close, 26.0)
                            .on_hover_text("Close (Esc)")
                            .clicked()
                        {
                            cmds.push(CalendarCmd::Close);
                        }
                    });
                });
                ui.add_space(4.0);

                // --- Weekday header + grid ------------------------------------
                let spacing = 4.0;
                let cell_w = ((ui.available_width() - spacing * 6.0) / 7.0).max(40.0);
                let cell_h = 56.0;
                egui::Grid::new("cal-grid")
                    .num_columns(7)
                    .spacing(Vec2::new(spacing, spacing))
                    .show(ui, |ui| {
                        for name in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
                            ui.allocate_ui_with_layout(
                                Vec2::new(cell_w, 18.0),
                                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                                |ui| {
                                    ui.label(RichText::new(name).color(MUTED).size(11.5));
                                },
                            );
                        }
                        ui.end_row();
                        for week in 0..6 {
                            for dow in 0..7 {
                                let date =
                                    grid_start + ChronoDuration::days((week * 7 + dow) as i64);
                                let (rect, resp) = ui
                                    .allocate_exact_size(Vec2::new(cell_w, cell_h), Sense::click());
                                let in_month = date.month() == cal.month && date.year() == cal.year;
                                let is_today = date == today;
                                let hovered = resp.hovered();
                                if hovered {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let painter = ui.painter();
                                let bg = if is_today {
                                    Color32::from_rgba_unmultiplied(246, 193, 119, 34)
                                } else if hovered {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 16)
                                } else if in_month {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 6)
                                } else {
                                    Color32::TRANSPARENT
                                };
                                if bg != Color32::TRANSPARENT {
                                    painter.rect_filled(rect, CornerRadius::same(7), bg);
                                }
                                if is_today {
                                    painter.rect_stroke(
                                        rect,
                                        CornerRadius::same(7),
                                        Stroke::new(1.2_f32, theme::gold_alpha(0.75)),
                                        StrokeKind::Inside,
                                    );
                                }
                                let num_color = if is_today {
                                    GOLD_BRIGHT
                                } else if in_month {
                                    TEXT
                                } else {
                                    theme::with_alpha(MUTED, 0.45)
                                };
                                painter.text(
                                    rect.left_top() + Vec2::new(8.0, 5.0),
                                    Align2::LEFT_TOP,
                                    format!("{}", date.day()),
                                    FontId::proportional(14.0),
                                    num_color,
                                );
                                let m = marks.get(&date).copied().unwrap_or((0, 0));
                                if m.0 > 0 || m.1 > 0 {
                                    let mut x = rect.left() + 10.0;
                                    let y = rect.bottom() - 12.0;
                                    let ev_color = format::linear_to_color32(layout::doc_color(
                                        DocType::Event,
                                    ));
                                    for _ in 0..m.0.min(4) {
                                        let c = if in_month {
                                            ev_color
                                        } else {
                                            theme::with_alpha(ev_color, 0.4)
                                        };
                                        painter.circle_filled(Pos2::new(x, y), 2.7, c);
                                        x += 8.0;
                                    }
                                    if m.1 > 0 {
                                        let tc = format::linear_to_color32(layout::doc_color(
                                            DocType::Task,
                                        ));
                                        let c = if in_month {
                                            tc
                                        } else {
                                            theme::with_alpha(tc, 0.4)
                                        };
                                        painter.circle_filled(Pos2::new(x, y), 2.7, c);
                                        x += 7.0;
                                        painter.text(
                                            Pos2::new(x, y),
                                            Align2::LEFT_CENTER,
                                            format!("{}", m.1),
                                            FontId::proportional(10.5),
                                            if in_month {
                                                theme::with_alpha(TEXT, 0.85)
                                            } else {
                                                theme::with_alpha(MUTED, 0.5)
                                            },
                                        );
                                    }
                                }
                                if resp.clicked() {
                                    cmds.push(CalendarCmd::OpenDay(date));
                                }
                            }
                            ui.end_row();
                        }
                    });

                // --- Upcoming --------------------------------------------------
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(2.0);
                ui.label(RichText::new("Upcoming").color(GOLD).size(12.5).strong());
                ui.add_space(2.0);
                if upcoming.is_empty() {
                    theme::hint_text(ui, "No upcoming events in the next 120 days.");
                } else {
                    for occ in &upcoming {
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 26.0),
                            Sense::click(),
                        );
                        let hovered = resp.hovered();
                        if hovered {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let painter = ui.painter();
                        if hovered {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(6),
                                Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                            );
                        }
                        let when = if occ.all_day {
                            format!(
                                "{} · All day",
                                format::fmt_date(format::occurrence_date(occ.start, true))
                            )
                        } else {
                            format!(
                                "{} · {}–{}",
                                format::fmt_date(format::occurrence_date(occ.start, false)),
                                format::fmt_time_utc(occ.start),
                                format::fmt_time_utc(occ.end)
                            )
                        };
                        painter.text(
                            Pos2::new(rect.left() + 6.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            when,
                            FontId::proportional(12.0),
                            GOLD,
                        );
                        painter.text(
                            Pos2::new(rect.left() + 214.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &occ.title,
                            FontId::proportional(13.0),
                            if hovered { GOLD_BRIGHT } else { TEXT },
                        );
                        if resp.clicked() {
                            cmds.push(CalendarCmd::OpenEvent(occ.doc_id));
                        }
                    }
                }
            },
        );

        for cmd in cmds {
            match cmd {
                CalendarCmd::Close => self.close_overlay(),
                CalendarCmd::MonthDelta(delta) => {
                    let total = cal.year * 12 + (cal.month as i32 - 1) + delta;
                    let year = total.div_euclid(12);
                    let month = total.rem_euclid(12) as u32 + 1;
                    self.calendar = crate::ui::CalendarState { year, month };
                }
                CalendarCmd::Today => {
                    self.calendar = crate::ui::CalendarState::from_date(self.today);
                    self.temporal_anchor = self.today;
                    self.mark_layout_dirty();
                    self.rebuild_layout_if_dirty();
                }
                CalendarCmd::OpenDay(date) => {
                    // open_day flushes the editor/Day buffers and aborts on
                    // failure, in which case Calendar stays open.
                    let _ = self.open_day(date);
                }
                CalendarCmd::OpenEvent(id) => {
                    // Flush any open editor first; a failed save keeps Calendar open.
                    if self.editor.is_some() && !self.flush_editor() {
                        self.push_toast("Could not save the open document", ToastKind::Error);
                    } else {
                        self.overlay = None;
                        self.open_doc_by_id(ctx, id);
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Day window
    // -----------------------------------------------------------------------

    pub(crate) fn draw_day(&mut self, ctx: &egui::Context, now: Instant, date: NaiveDate) {
        if self.overlay != Some(Overlay::Day(date)) {
            return;
        }
        if self.day.date != date {
            // Normally open_day() swaps the DayState atomically; if a mismatch
            // ever occurs, never discard dirty text on a failed flush.
            if !self.flush_day_buffers(true) {
                return;
            }
            self.day = DayState::new(date);
        }
        self.ensure_day_loaded();
        self.tick_day_buffers(now);
        let _ = self.flush_day_buffers(false);

        let screen = ctx.screen_rect();
        let outer_w = 560.0;
        let max_x = (screen.width() - outer_w - 16.0).max(16.0);
        let pos = Pos2::new(
            (screen.center().x - outer_w * 0.5 + 150.0).clamp(16.0, max_x),
            54.0,
        );
        let alpha = theme::anim_alpha(now, self.ui_opened_at, self.config.reduce_motion);
        let today = self.today;

        let events = self.universe.events_on(date);
        let task_ids = self.universe.tasks_for_date(date);
        let tasks: Vec<(Uuid, String, Priority, Option<String>)> = task_ids
            .iter()
            .filter_map(|id| {
                let doc = self.universe.get(*id)?;
                let task = doc.task.as_ref()?;
                Some((
                    *id,
                    doc.title.clone(),
                    task.priority,
                    task.due.map(format::fmt_datetime_utc),
                ))
            })
            .collect();

        let mut day = std::mem::replace(&mut self.day, DayState::new(date));
        let mut cmds: Vec<DayCmd> = Vec::new();
        let reduce = self.config.reduce_motion;
        // Left/Right arrows navigate days when no text field has focus.
        if !ctx.wants_keyboard_input() {
            let (left, right) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                )
            });
            if left {
                cmds.push(DayCmd::SwitchDate(date - ChronoDuration::days(1)));
            }
            if right {
                cmds.push(DayCmd::SwitchDate(date + ChronoDuration::days(1)));
            }
        }

        let _ = glass_window(ctx, "day", pos, outer_w, alpha, reduce, |ui| {
            // --- Header ----------------------------------------------------
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format::fmt_date(date))
                        .size(20.0)
                        .strong()
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(format::fmt_weekday(date))
                        .size(13.0)
                        .color(MUTED),
                );
                if let Some(badge) = format::relative_day_badge(date, today) {
                    theme::chip_frame().show(ui, |ui| {
                        ui.label(RichText::new(badge).size(11.0).strong().color(GOLD_BRIGHT));
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(ui, Icon::Close, 26.0)
                        .on_hover_text("Close (Esc)")
                        .clicked()
                    {
                        cmds.push(DayCmd::Close);
                    }
                    if theme::icon_button(ui, Icon::ChevronRight, 26.0)
                        .on_hover_text("Next day")
                        .clicked()
                    {
                        cmds.push(DayCmd::SwitchDate(date + ChronoDuration::days(1)));
                    }
                    if theme::icon_button(ui, Icon::ChevronLeft, 26.0)
                        .on_hover_text("Previous day")
                        .clicked()
                    {
                        cmds.push(DayCmd::SwitchDate(date - ChronoDuration::days(1)));
                    }
                });
            });
            ui.add_space(4.0);

            let avail_h = (screen.height() - 160.0).max(200.0);
            egui::ScrollArea::vertical()
                .id_salt("day-scroll")
                .max_height(avail_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    // --- Events --------------------------------------------
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Events").color(GOLD).size(13.5).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(theme::ghost_button("+ Event")).clicked() {
                                cmds.push(DayCmd::AddEvent);
                            }
                        });
                    });
                    if events.is_empty() {
                        theme::hint_text(ui, "No events on this day.");
                    }
                    for occ in &events {
                        ui.horizontal(|ui| {
                            let when = if occ.all_day {
                                "All day".to_string()
                            } else {
                                format!(
                                    "{}–{}",
                                    format::fmt_time_utc(occ.start),
                                    format::fmt_time_utc(occ.end)
                                )
                            };
                            ui.label(RichText::new(when).color(GOLD).size(12.5));
                            let link = ui.add(
                                egui::Label::new(RichText::new(&occ.title).color(TEXT).size(13.0))
                                    .sense(Sense::click()),
                            );
                            if link.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if link.clicked() {
                                cmds.push(DayCmd::OpenDoc(occ.doc_id));
                            }
                        });
                    }
                    ui.add_space(8.0);
                    ui.separator();

                    // --- Tasks ---------------------------------------------
                    ui.label(RichText::new("Tasks").color(GOLD).size(13.5).strong());
                    if tasks.is_empty() {
                        theme::hint_text(ui, "No open tasks scheduled for this day.");
                    }
                    for (id, title, priority, due) in &tasks {
                        ui.horizontal(|ui| {
                            let mut checked = false;
                            if ui.checkbox(&mut checked, "").changed() {
                                cmds.push(DayCmd::CompleteTask(*id));
                            }
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(
                                dot_rect.center(),
                                3.6,
                                priority_color(*priority),
                            );
                            let link = ui.add(
                                egui::Label::new(RichText::new(title).color(TEXT).size(13.0))
                                    .sense(Sense::click()),
                            );
                            if link.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if link.clicked() {
                                cmds.push(DayCmd::OpenDoc(*id));
                            }
                            if let Some(due) = due {
                                ui.label(
                                    RichText::new(format!("due {due}")).color(MUTED).size(11.5),
                                );
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut day.new_task)
                                .hint_text("Add task…")
                                .desired_width((ui.available_width() - 64.0).max(120.0)),
                        );
                        let enter =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.add(theme::ghost_button("Add")).clicked() || enter {
                            let title = day.new_task.trim().to_string();
                            if !title.is_empty() {
                                cmds.push(DayCmd::AddTask(title));
                                day.new_task.clear();
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.separator();

                    // --- Journal -------------------------------------------
                    let mut open_journal = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Journal").color(GOLD).size(13.5).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(theme::ghost_button("Open journal")).clicked() {
                                open_journal = true;
                            }
                        });
                    });
                    ui.scope(|ui| {
                        ui.visuals_mut().extreme_bg_color = theme::input_fill();
                        ui.add(
                            egui::TextEdit::multiline(&mut day.journal.text)
                                .font(FontId::proportional(13.5))
                                .desired_width(f32::INFINITY)
                                .desired_rows(5)
                                .hint_text("Write today's journal…")
                                .margin(Margin::same(8)),
                        );
                    });
                    if let Some(err) = &day.journal.error {
                        ui.label(RichText::new(err).color(DANGER).size(11.5));
                    }
                    if open_journal {
                        cmds.push(DayCmd::OpenDaily(DailyKind::Journal));
                    }
                    ui.add_space(8.0);
                    ui.separator();

                    // --- Plan ----------------------------------------------
                    let mut open_plan = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Plan").color(GOLD).size(13.5).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(theme::ghost_button("Open plan")).clicked() {
                                open_plan = true;
                            }
                        });
                    });
                    ui.scope(|ui| {
                        ui.visuals_mut().extreme_bg_color = theme::input_fill();
                        ui.add(
                            egui::TextEdit::multiline(&mut day.plan.text)
                                .font(FontId::proportional(13.5))
                                .desired_width(f32::INFINITY)
                                .desired_rows(5)
                                .hint_text("Write today's plan…")
                                .margin(Margin::same(8)),
                        );
                    });
                    if let Some(err) = &day.plan.error {
                        ui.label(RichText::new(err).color(DANGER).size(11.5));
                    }
                    if open_plan {
                        cmds.push(DayCmd::OpenDaily(DailyKind::Plan));
                    }
                    ui.add_space(6.0);
                });
        });

        self.day = day;

        for cmd in cmds {
            match cmd {
                DayCmd::Close => {
                    // close_overlay flushes and aborts (keeping the window and
                    // dirty buffers) when saving fails.
                    self.close_overlay();
                    break;
                }
                DayCmd::OpenDoc(id) => {
                    // Flush everything first; abort and keep the Day window on failure.
                    if !self.flush_day_buffers(true) {
                        self.push_toast("Could not save the day notes", ToastKind::Error);
                        break;
                    }
                    self.day = DayState::new(self.today);
                    self.overlay = None;
                    self.open_doc_by_id(ctx, id);
                    break;
                }
                DayCmd::CompleteTask(id) => {
                    // Completing a task does not discard the Day buffers; any
                    // dirty notes stay in place and keep autosaving.
                    self.complete_task_flow(id);
                }
                DayCmd::AddEvent => {
                    if !self.flush_day_buffers(true) {
                        self.push_toast("Could not save the day notes", ToastKind::Error);
                        break;
                    }
                    let start = format::local_datetime_to_utc(date, 9, 0);
                    let end = format::local_datetime_to_utc(date, 10, 0);
                    self.day = DayState::new(self.today);
                    self.overlay = None;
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
                    break;
                }
                DayCmd::AddTask(title) => {
                    let id = match self.universe.create_doc(DocType::Task, &title) {
                        Ok(id) => id,
                        Err(e) => {
                            self.push_toast(format!("Could not add task: {e}"), ToastKind::Error);
                            continue;
                        }
                    };
                    if let Some(mut doc) = self.universe.get(id).cloned() {
                        doc.body = "## Notes\n\n- [ ] ".to_string();
                        if let Some(task) = doc.task.as_mut() {
                            task.scheduled_date = Some(date);
                        }
                        if let Err(e) = self.universe.upsert_doc(doc) {
                            self.push_toast(format!("Could not save task: {e}"), ToastKind::Error);
                        }
                    }
                    self.births.insert(id, Instant::now());
                    self.audio.sfx(crate::audio::Sfx::Create);
                    self.mark_layout_dirty();
                    self.rebuild_layout_if_dirty();
                    self.push_toast("Task added", ToastKind::Success);
                }
                DayCmd::OpenDaily(kind) => {
                    // Flush Day buffers first (abort on failure), close Day,
                    // then open the daily doc from the freshly saved universe.
                    if !self.flush_day_buffers(true) {
                        self.push_toast("Could not save the day notes", ToastKind::Error);
                        break;
                    }
                    let existed = self
                        .universe
                        .docs
                        .iter()
                        .any(|d| d.doc_type == kind.doc_type() && d.daily_date == Some(date));
                    match self.universe.ensure_daily_doc(date, kind) {
                        Ok(id) => {
                            if !existed {
                                self.births.insert(id, Instant::now());
                                self.audio.sfx(crate::audio::Sfx::Create);
                            }
                            self.mark_layout_dirty();
                            self.rebuild_layout_if_dirty();
                            self.day = DayState::new(self.today);
                            self.overlay = None;
                            self.open_doc_by_id(ctx, id);
                        }
                        Err(e) => self.push_toast(
                            format!("Could not open daily document: {e}"),
                            ToastKind::Error,
                        ),
                    }
                    break;
                }
                DayCmd::SwitchDate(new_date) => {
                    // Same re-anchor + flush + camera fly path as clicking a
                    // date in Calendar, so crossing the ±30/+90 window works.
                    let _ = self.open_day(new_date);
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn failed_day_flush_preserves_text_and_retries_after_fix() {
        let root = std::env::temp_dir().join(format!("quazar-day-flush-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut universe = Universe::create(&root.join("vault"), "Test", "gargantua").unwrap();
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();

        // First save lazily creates the daily doc.
        let mut buf = DayBuf {
            loaded: true,
            text: "first".into(),
            ..Default::default()
        };
        assert!(save_day_buffer(
            &mut universe,
            date,
            DailyKind::Journal,
            &mut buf,
            true
        ));
        let id = buf.doc_id.expect("daily doc lazily created");
        assert_eq!(universe.get(id).unwrap().body, "first");

        // Make the vault docs directory read-only so the next write fails.
        let docs_dir = universe.docs_dir();
        let vault_dir = universe.dir.clone();
        std::fs::set_permissions(&docs_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        std::fs::set_permissions(&vault_dir, std::fs::Permissions::from_mode(0o555)).unwrap();

        buf.text = "second".into();
        buf.dirty_since = None;
        buf.error = None;
        let saved = save_day_buffer(&mut universe, date, DailyKind::Journal, &mut buf, true);

        // Restore permissions before asserting so cleanup always works.
        std::fs::set_permissions(&vault_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&docs_dir, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert!(!saved, "write to a read-only vault must fail");
        assert_eq!(buf.text, "second", "buffer text must be preserved");
        assert_eq!(buf.saved_text, "first");
        assert_ne!(buf.text, buf.saved_text, "failed buffer stays dirty");
        assert!(
            buf.error
                .as_deref()
                .is_some_and(|e| e.starts_with("Could not save")),
            "error surfaced: {:?}",
            buf.error
        );
        assert_eq!(universe.get(id).unwrap().body, "first");

        // A forced flush retries (even though the same text failed before) and
        // succeeds once the vault is writable again.
        let saved = save_day_buffer(&mut universe, date, DailyKind::Journal, &mut buf, true);
        assert!(saved, "forced retry must succeed: {:?}", buf.error);
        assert_eq!(buf.saved_text, "second");
        assert!(buf.error.is_none());
        assert_eq!(universe.get(id).unwrap().body, "second");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lazy_daily_creation_failure_keeps_buffer_retryable() {
        let root = std::env::temp_dir().join(format!("quazar-day-lazy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut universe = Universe::create(&root.join("vault"), "Test", "gargantua").unwrap();
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let docs_dir = universe.docs_dir();
        std::fs::set_permissions(&docs_dir, std::fs::Permissions::from_mode(0o555)).unwrap();

        let mut buf = DayBuf {
            loaded: true,
            text: "new draft".into(),
            dirty_since: None,
            ..Default::default()
        };
        let saved = save_day_buffer(&mut universe, date, DailyKind::Plan, &mut buf, true);
        std::fs::set_permissions(&docs_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!saved);
        assert!(buf.doc_id.is_none());
        assert_eq!(buf.text, "new draft");
        assert!(buf.error.is_some());

        let saved = save_day_buffer(&mut universe, date, DailyKind::Plan, &mut buf, true);
        assert!(saved, "retry creates doc: {:?}", buf.error);
        let id = buf.doc_id.expect("doc created on retry");
        assert_eq!(universe.get(id).unwrap().body, "new draft");
        let _ = std::fs::remove_dir_all(&root);
    }
}
