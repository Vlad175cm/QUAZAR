//! Document editor window (Write / Details tabs).
//!
//! The editor keeps a draft `Document` plus text-edit buffers. Every change
//! marks the draft dirty; autosave flushes 0.5 s after the last change.
//! Save failures keep the draft, show a persistent inline error and block
//! closing.

use chrono::{Local, NaiveDate, Utc};
use macroquad::prelude::*;
use quazar_core::{
    checklist_progress, DailyKind, DocType, Document, EventData, MissionData, MissionStage,
    Priority, ProjectData, ProjectStatus, Recurrence, RecurrenceFreq, Reminder, TaskData,
    TaskStatus,
};
use uuid::Uuid;

use crate::app::{QuazarApp, ToastKind, EDITOR_RECT};
use crate::audio::Sfx;
use crate::camera::Camera;
use crate::effects::{Effect, EffectKind};
use crate::format::{
    convert_all_day_to_timed, convert_timed_to_all_day, date_to_input, date_to_utc_midnight,
    fmt_bytes, fmt_datetime_utc, local_datetime_to_utc, parse_local_date, parse_local_datetime,
    utc_to_input_datetime, validate_event_range,
};
use crate::gfx::{
    text_field, with_alpha, BtnStyle, FieldStyle, FontKind, Ui, C_CYAN, C_DIM, C_GOLD,
    C_GOLD_BRIGHT, C_GREEN, C_LAVENDER, C_MUTED, C_ORANGE, C_PANEL_3, C_PEACH, C_PINK, C_RED,
    C_TEXT, C_VIOLET,
};
use crate::input::TextEdit;
use crate::ui::preview::{draw_markdown_preview, PreviewClick};
use crate::world::doc_pos;

pub const FOCUS_TITLE: u64 = 1;
pub const FOCUS_BODY: u64 = 2;
pub const FOCUS_TAGS: u64 = 3;
pub const FOCUS_NEW_CONST: u64 = 4;
pub const FOCUS_ATTACH: u64 = 5;
pub const FOCUS_TASK_DUE: u64 = 6;
pub const FOCUS_TASK_SCHED: u64 = 7;
pub const FOCUS_TASK_UNTIL: u64 = 8;
pub const FOCUS_TASK_REMINDER: u64 = 9;
pub const FOCUS_EV_START: u64 = 10;
pub const FOCUS_EV_END: u64 = 11;
pub const FOCUS_EV_LOC: u64 = 12;
pub const FOCUS_EV_UNTIL: u64 = 13;
pub const FOCUS_EV_REMINDER: u64 = 14;
pub const FOCUS_STAGE: u64 = 15;

/// Editor tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorTab {
    Write,
    Details,
}

/// Complete state of the open document editor.
#[derive(Clone, Debug)]
pub struct EditorState {
    pub id: Uuid,
    pub draft: Document,
    pub snapshot: Document,
    pub tab: EditorTab,
    pub preview: bool,
    pub title_edit: TextEdit,
    pub body_edit: TextEdit,
    pub tags_edit: TextEdit,
    pub dirty: bool,
    pub dirty_since: f32,
    pub saved_label: String,
    pub error: Option<String>,
    pub field_error: Option<String>,
    pub scroll_write: f32,
    pub scroll_details: f32,
    pub details_height: f32,
    pub due_edit: TextEdit,
    pub scheduled_edit: TextEdit,
    pub task_until_edit: TextEdit,
    pub task_reminder_edit: TextEdit,
    pub ev_start_edit: TextEdit,
    pub ev_end_edit: TextEdit,
    pub ev_loc_edit: TextEdit,
    pub ev_until_edit: TextEdit,
    pub ev_reminder_edit: TextEdit,
    pub attach_edit: TextEdit,
    pub new_const_edit: TextEdit,
    pub new_const_open: bool,
    pub stage_edit: Option<(usize, TextEdit)>,
    /// True for a newly created document: the next editor draw focuses the
    /// title field and selects its default title.
    pub focus_title_on_open: bool,
}

impl EditorState {
    pub fn new(doc: Document, now: f32) -> Self {
        Self::new_with_focus(doc, now, false)
    }

    /// New document variant: focuses the title field and selects all text on
    /// first draw so the first keystroke replaces the default title.
    pub fn new_focused(doc: Document, now: f32) -> Self {
        Self::new_with_focus(doc, now, true)
    }

    fn new_with_focus(doc: Document, now: f32, focus_title_on_open: bool) -> Self {
        let mut ed = EditorState {
            id: doc.id,
            draft: doc.clone(),
            snapshot: doc,
            tab: EditorTab::Write,
            preview: false,
            title_edit: TextEdit::single(),
            body_edit: TextEdit::multi(),
            tags_edit: TextEdit::single(),
            dirty: false,
            dirty_since: now,
            saved_label: "Saved".to_string(),
            error: None,
            field_error: None,
            scroll_write: 0.0,
            scroll_details: 0.0,
            details_height: 0.0,
            due_edit: TextEdit::single(),
            scheduled_edit: TextEdit::single(),
            task_until_edit: TextEdit::single(),
            task_reminder_edit: TextEdit::single(),
            ev_start_edit: TextEdit::single(),
            ev_end_edit: TextEdit::single(),
            ev_loc_edit: TextEdit::single(),
            ev_until_edit: TextEdit::single(),
            ev_reminder_edit: TextEdit::single(),
            attach_edit: TextEdit::single(),
            new_const_edit: TextEdit::single(),
            new_const_open: false,
            stage_edit: None,
            focus_title_on_open,
        };
        ed.title_edit.set_text(&ed.draft.title);
        ed.body_edit.set_text(&ed.draft.body);
        ed.tags_edit.set_text(&ed.draft.tags.join(", "));
        ed.sync_field_edits();
        ed
    }

    /// Consume the new-document flag. Returns true when the title field
    /// should be focused this frame (after selecting the whole title).
    pub fn take_pending_title_focus(&mut self) -> bool {
        if !self.focus_title_on_open {
            return false;
        }
        self.focus_title_on_open = false;
        self.title_edit.select_all();
        self.title_edit.blink = 0.0;
        true
    }

    /// Normalize the title buffer when the title field is not being edited:
    /// an empty/whitespace-only buffer becomes `doc_type.default_title()`
    /// and surrounding whitespace is trimmed. Returns true when changed.
    pub fn normalize_title_buffer(&mut self) -> bool {
        let raw = self.title_edit.text.clone();
        let trimmed = raw.trim();
        let want = if trimmed.is_empty() {
            self.draft.doc_type.default_title().to_string()
        } else {
            trimmed.to_string()
        };
        let mut changed = false;
        if want != raw {
            self.title_edit.set_text(&want);
            changed = true;
        }
        if self.draft.title != want {
            self.draft.title = want;
            changed = true;
        }
        changed
    }

    /// Reconcile the editor after a successful core save.
    ///
    /// While the title field is actively being edited an empty title buffer
    /// stays empty in the UI — the core persists `saved_title` (the type
    /// default), but the field is not refilled, so typing a name works and
    /// autosave never snaps the cleared field back. When the field is not
    /// active, empty/whitespace titles are filled with `saved_title` and the
    /// core's trimmed title is mirrored into the buffer. The snapshot always
    /// mirrors the flushed draft and `dirty` is cleared, so no autosave loop
    /// or stale-title overwrite can happen.
    pub fn apply_save_sync(
        &mut self,
        saved_title: &str,
        updated_at: chrono::DateTime<Utc>,
        title_active: bool,
    ) {
        let draft_title = self.draft.title.clone();
        if draft_title.trim().is_empty() {
            if !title_active {
                self.draft.title = saved_title.to_string();
                self.title_edit.set_text(saved_title);
            }
        } else if !title_active && draft_title != saved_title {
            self.draft.title = saved_title.to_string();
            self.title_edit.set_text(saved_title);
        }
        self.draft.updated_at = updated_at;
        self.snapshot = self.draft.clone();
        self.dirty = false;
        self.error = None;
        self.saved_label = format!("Saved {}", Local::now().format("%H:%M:%S"));
    }

    /// Refresh structured-field text buffers from the draft.
    pub fn sync_field_edits(&mut self) {
        let d = &self.draft;
        self.due_edit.set_text(
            &d.task
                .as_ref()
                .and_then(|t| t.due)
                .map(utc_to_input_datetime)
                .unwrap_or_default(),
        );
        self.scheduled_edit.set_text(
            &d.task
                .as_ref()
                .and_then(|t| t.scheduled_date)
                .map(date_to_input)
                .unwrap_or_default(),
        );
        self.task_until_edit.set_text(
            &d.task
                .as_ref()
                .and_then(|t| t.recurrence.as_ref())
                .and_then(|r| r.until)
                .map(date_to_input)
                .unwrap_or_default(),
        );
        self.task_reminder_edit.clear();
        if let Some(ev) = &d.event {
            self.ev_start_edit
                .set_text(&event_time_text(ev.start, ev.all_day));
            self.ev_end_edit
                .set_text(&event_time_text(ev.end, ev.all_day));
            self.ev_loc_edit
                .set_text(ev.location.as_deref().unwrap_or(""));
            self.ev_until_edit.set_text(
                &ev.recurrence
                    .as_ref()
                    .and_then(|r| r.until)
                    .map(date_to_input)
                    .unwrap_or_default(),
            );
        }
        self.ev_reminder_edit.clear();
        self.attach_edit.clear();
        self.new_const_edit.clear();
        self.stage_edit = None;
    }

    pub fn mark_dirty(&mut self, now: f32) {
        self.dirty = true;
        self.dirty_since = now;
    }
}

fn event_time_text(dt: chrono::DateTime<Utc>, all_day: bool) -> String {
    if all_day {
        date_to_input(dt.date_naive())
    } else {
        utc_to_input_datetime(dt)
    }
}

fn parse_event_time(text: &str, all_day: bool) -> Result<chrono::DateTime<Utc>, String> {
    if all_day {
        parse_local_date(text).map(date_to_utc_midnight)
    } else {
        parse_local_datetime(text)
    }
}

fn parse_tags(s: &str) -> Vec<String> {
    s.split(',')
        .map(|t| t.trim().trim_start_matches('#').trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

pub fn doc_icon(doc_type: DocType) -> &'static str {
    match doc_type {
        DocType::Note => "note",
        DocType::Journal => "journal",
        DocType::Diary => "diary",
        DocType::Event => "event",
        DocType::Task => "task",
        DocType::Plan => "plan",
        DocType::Project => "projects",
        DocType::Mission => "missions",
        DocType::Knowledge => "knowledge",
        DocType::List => "list",
        DocType::AttachmentDoc => "attachment",
    }
}

/// Convert a draft to a new document type: clear stale structured data and
/// initialize defaults for the new type.
pub fn convert_draft_type(draft: &mut Document, new_type: DocType) {
    draft.doc_type = new_type;
    draft.daily_date = None;
    draft.task = None;
    draft.event = None;
    draft.project = None;
    draft.mission = None;
    match new_type {
        DocType::Task => draft.task = Some(TaskData::default()),
        DocType::Event => draft.event = Some(EventData::default()),
        DocType::Project => draft.project = Some(ProjectData::default()),
        DocType::Mission => draft.mission = Some(MissionData::default()),
        _ => {}
    }
    if draft.title.trim().is_empty() {
        draft.title = new_type.default_title().to_string();
    }
}

const STATUS_ORDER: [TaskStatus; 4] = [
    TaskStatus::Todo,
    TaskStatus::InProgress,
    TaskStatus::Done,
    TaskStatus::Cancelled,
];
const PRIORITY_ORDER: [Priority; 5] = [
    Priority::None,
    Priority::Low,
    Priority::Medium,
    Priority::High,
    Priority::Urgent,
];
const FREQ_ORDER: [RecurrenceFreq; 4] = [
    RecurrenceFreq::Daily,
    RecurrenceFreq::Weekly,
    RecurrenceFreq::Monthly,
    RecurrenceFreq::Yearly,
];
const INTERVALS: [u32; 10] = [1, 2, 3, 4, 5, 6, 8, 12, 24, 52];
const CONST_COLORS: [&str; 6] = [
    "#9ecbff", "#ffc861", "#ff7ac6", "#7fe39a", "#b78cff", "#ffab6e",
];

fn status_label(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo => "Todo",
        TaskStatus::InProgress => "In progress",
        TaskStatus::Done => "Done",
        TaskStatus::Cancelled => "Cancelled",
    }
}

fn cycled<T: Copy + PartialEq>(order: &[T], cur: T, delta: i32) -> T {
    let idx = order.iter().position(|x| *x == cur).unwrap_or(0) as i32;
    let len = order.len() as i32;
    order[(((idx + delta) % len + len) % len) as usize]
}

fn cycled_u32(order: &[u32], cur: u32, delta: i32) -> u32 {
    let idx = order.iter().position(|x| *x == cur).unwrap_or(0) as i32;
    let len = order.len() as i32;
    order[(((idx + delta) % len + len) % len) as usize]
}

enum EditorAction {
    Save,
    Delete,
    OpenWiki(String),
    OpenDoc(Uuid),
    CompleteTask,
    CompleteProject,
    RemoveAttachment(String),
    AddAttachment(String),
    AssignConstellation(Option<Uuid>),
    CreateConstellation(String),
    AssignProject(Option<Uuid>),
    CreateProjectAndAssign,
    ChangeType(DocType),
}

/// How following a `[[wikilink]]` should present its target document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WikilinkOpenMode {
    /// The target is already open in the editor: only switch to source view.
    SameDoc,
    /// The target document already existed: open it without title autofocus.
    Existing,
    /// A new ghost document was created: open it with the title focused and
    /// fully selected so typing replaces the default title.
    NewGhost,
}

/// Pure decision for wikilink navigation: `existed` is whether the title
/// resolved before `create_ghost_doc`, `same_doc` whether the resolved target
/// is the document currently open in the editor.
pub(crate) fn wikilink_open_mode(existed: bool, same_doc: bool) -> WikilinkOpenMode {
    if same_doc {
        WikilinkOpenMode::SameDoc
    } else if existed {
        WikilinkOpenMode::Existing
    } else {
        WikilinkOpenMode::NewGhost
    }
}

/// Cursor for the Details tab: rows that are not fully visible inside the
/// scroll viewport are skipped (clipped) rather than drawn over the frame.
struct RowCur {
    y: f32,
    top: f32,
    bottom: f32,
    off: f32,
}

impl RowCur {
    fn new(top: f32, view_h: f32, off: f32) -> Self {
        RowCur {
            y: top,
            top,
            bottom: top + view_h,
            off,
        }
    }

    fn row(&mut self, h: f32, gap: f32) -> Option<f32> {
        let sy = self.y - self.off;
        let visible = sy >= self.top - 0.01 && sy + h <= self.bottom + 0.01;
        let out = visible.then_some(sy.round());
        self.y += h + gap;
        out
    }
}

impl QuazarApp {
    // -----------------------------------------------------------------------
    // Editor lifecycle
    // -----------------------------------------------------------------------

    /// Flush the editor draft to the core. Returns true on success.
    pub(crate) fn flush_editor(&mut self, manual: bool) -> bool {
        if self.editor.is_none() {
            return true;
        }
        // The title field is "active" only while it is focused. While active,
        // an empty title buffer is kept empty in the UI (the core stores the
        // type's default title); otherwise normalize empty/whitespace titles
        // to the default before writing so blur/close/save persist it.
        let title_active = self.focus == Some(FOCUS_TITLE);
        if !title_active {
            let now = self.now;
            if let Some(edm) = self.editor.as_mut() {
                if edm.normalize_title_buffer() {
                    edm.mark_dirty(now);
                }
            }
        }
        let Some(ed) = self.editor.as_ref() else {
            return true;
        };
        // Final validation (events must have a valid range).
        if let Some(ev) = &ed.draft.event {
            if let Err(msg) = validate_event_range(ev.start, ev.end, ev.all_day) {
                let err = format!("Event invalid: {msg}");
                if let Some(edm) = self.editor.as_mut() {
                    edm.error = Some(err);
                }
                return false;
            }
        }
        let draft = ed.draft.clone();
        let id = ed.id;
        match self.universe.upsert_doc(draft) {
            Ok(()) => {
                let saved = self.universe.get(id).cloned();
                if let Some(edm) = self.editor.as_mut() {
                    if let Some(saved) = &saved {
                        let updated_at = saved.updated_at;
                        let saved_title = saved.title.clone();
                        edm.apply_save_sync(&saved_title, updated_at, title_active);
                    } else {
                        edm.snapshot = edm.draft.clone();
                        edm.dirty = false;
                        edm.error = None;
                        edm.saved_label = format!("Saved {}", Local::now().format("%H:%M:%S"));
                    }
                }
                self.touch_layout();
                if manual {
                    self.play(Sfx::Save);
                }
                true
            }
            Err(e) => {
                if let Some(edm) = self.editor.as_mut() {
                    edm.error = Some(format!("Save failed: {e}"));
                    edm.dirty = true;
                }
                if manual {
                    self.toast(format!("Save failed: {e}"), ToastKind::Error);
                    self.play(Sfx::Error);
                }
                log::warn!("editor save failed: {e}");
                false
            }
        }
    }

    /// Create a new document from the `New Note` submenu (or daily doc for
    /// Journal/Plan), play the birth burst and open it in the editor.
    pub(crate) fn create_new_doc(&mut self, doc_type: DocType, ui: &mut Ui) {
        let today = self.today();
        let daily = matches!(doc_type, DocType::Journal | DocType::Plan);
        let existed = daily
            && self
                .universe
                .docs
                .iter()
                .any(|d| d.daily_date == Some(today) && d.doc_type == doc_type);
        let res = (|| -> Result<Uuid, String> {
            match doc_type {
                DocType::Journal | DocType::Plan => {
                    let kind = if doc_type == DocType::Journal {
                        DailyKind::Journal
                    } else {
                        DailyKind::Plan
                    };
                    self.universe
                        .ensure_daily_doc(today, kind)
                        .map_err(|e| format!("Could not create daily document: {e}"))
                }
                _ => {
                    let id = self
                        .universe
                        .create_doc(doc_type, "")
                        .map_err(|e| format!("Could not create document: {e}"))?;
                    let template = match doc_type {
                        DocType::Task | DocType::List => "## Notes\n\n- [ ] ",
                        DocType::Knowledge => "## Notes\n\n",
                        _ => "",
                    };
                    if !template.is_empty() {
                        if let Some(mut d) = self.universe.get(id).cloned() {
                            d.body = template.to_string();
                            if let Err(e) = self.universe.upsert_doc(d) {
                                log::warn!("template upsert failed: {e}");
                            }
                        }
                    }
                    Ok(id)
                }
            }
        })();
        match res {
            Ok(id) => {
                self.touch_layout();
                self.ensure_layout();
                let pos = doc_pos(&self.layout, id).unwrap_or(Vec2::ZERO);
                let seed = self.time.to_bits().wrapping_add(id.as_u128() as u32);
                self.effects.push(Effect::new(
                    EffectKind::Birth,
                    self.now,
                    pos,
                    C_GOLD_BRIGHT,
                    seed,
                ));
                self.play(Sfx::Create);
                if existed {
                    self.open_doc_flow(id, ui);
                } else {
                    self.open_new_doc_flow(id, ui);
                }
            }
            Err(e) => {
                self.toast(e, ToastKind::Error);
                self.play(Sfx::Error);
            }
        }
    }

    /// Force-normalize the title buffer (empty → type default, trimmed) before
    /// closing or exiting, regardless of which field currently has focus.
    pub(crate) fn normalize_editor_title(&mut self) {
        let now = self.now;
        if let Some(ed) = self.editor.as_mut() {
            if ed.normalize_title_buffer() {
                ed.mark_dirty(now);
            }
        }
    }

    /// Called once per frame after drawing: when the title field is not
    /// focused (blur to another field/button/tab, overlay opened, ...),
    /// fill an empty/whitespace title with the type default and trim it.
    pub(crate) fn normalize_unfocused_title(&mut self) {
        if self.focus == Some(FOCUS_TITLE) {
            return;
        }
        self.normalize_editor_title();
    }

    /// Open an existing document: flush the old draft, store the return pose,
    /// fly the camera to the star and show the editor.
    pub(crate) fn open_doc_flow(&mut self, id: Uuid, ui: &mut Ui) {
        let _ = ui;
        self.open_doc_with_focus(id, false);
    }

    /// Open a newly created document: like `open_doc_flow` but the title
    /// field is focused and its default title selected on first draw.
    pub(crate) fn open_new_doc_flow(&mut self, id: Uuid, ui: &mut Ui) {
        let _ = ui;
        self.open_doc_with_focus(id, true);
    }

    fn open_doc_with_focus(&mut self, id: Uuid, focus_title: bool) {
        if self.editor.as_ref().is_some_and(|e| e.id == id) {
            return;
        }
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast("Save failed — editor stays open", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        let Some(doc) = self.universe.get(id).cloned() else {
            self.toast("Document not found", ToastKind::Error);
            return;
        };
        if let Err(e) = self.universe.touch_opened(id) {
            log::warn!("touch_opened failed: {e}");
        }
        let doc = self.universe.get(id).cloned().unwrap_or(doc);
        if self.editor.is_none() && self.return_pose.is_none() {
            self.return_pose = Some(self.camera.target);
        }
        self.radial.close();
        self.overlay = None;
        self.selection = None;
        self.focus = None;
        self.touch_layout();
        self.ensure_layout();
        let is_planet = doc.doc_type == DocType::Project;
        self.editor = Some(if focus_title {
            EditorState::new_focused(doc, self.now)
        } else {
            EditorState::new(doc, self.now)
        });
        if let Some(pos) = doc_pos(&self.layout, id) {
            let screen = if is_planet {
                Vec2::new(176.0, 225.0)
            } else {
                Vec2::new(262.0, 225.0)
            };
            let pose = Camera::pose_looking_at(pos, screen, 1.25);
            self.camera.fly_to(pose, 0.7, self.config.reduce_motion);
        }
        self.play(Sfx::Open);
    }

    /// Flush and close the editor, flying back to the stored pose.
    pub(crate) fn close_editor_flow(&mut self, ui: &mut Ui) {
        let _ = ui;
        log::debug!(
            "close editor flow (doc {})",
            self.editor
                .as_ref()
                .map(|e| e.id)
                .map(|id| id.to_string())
                .unwrap_or_default()
        );
        // Closing always normalizes an empty title to the type default so
        // the saved file gets "Untitled ..." even while the field was focused.
        self.normalize_editor_title();
        if !self.flush_editor(false) {
            self.toast("Save failed — close aborted", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        self.editor = None;
        self.focus = None;
        self.selection = None;
        self.scene_press = None;
        if let Some(pose) = self.return_pose.take() {
            self.camera.fly_to(pose, 0.6, self.config.reduce_motion);
        }
        self.play(Sfx::Whoosh);
    }

    /// Reload the editor buffers from the core copy (after core-side changes).
    fn reload_editor_from_core(&mut self) {
        let Some(ed) = &self.editor else { return };
        let Some(saved) = self.universe.get(ed.id).cloned() else {
            return;
        };
        let tab = ed.tab;
        let scroll = ed.scroll_details;
        let preview = ed.preview;
        let title_active = self.focus == Some(FOCUS_TITLE);
        let title_text = ed.title_edit.text.clone();
        let title_cursor = ed.title_edit.cursor;
        let title_anchor = ed.title_edit.selection_anchor;
        let mut new_ed = EditorState::new(saved, self.now);
        new_ed.tab = tab;
        new_ed.scroll_details = scroll;
        new_ed.details_height = ed.details_height;
        new_ed.preview = preview;
        if title_active {
            // Never clobber an actively edited title buffer (including an
            // empty one) while reloading structured fields.
            let len = title_text.len();
            new_ed.title_edit.text = title_text;
            new_ed.title_edit.cursor = title_cursor.min(len);
            new_ed.title_edit.selection_anchor = title_anchor.map(|a| a.min(len));
            new_ed.draft.title = new_ed.title_edit.text.clone();
            new_ed.snapshot = new_ed.draft.clone();
        }
        new_ed.saved_label = format!("Saved {}", Local::now().format("%H:%M:%S"));
        self.editor = Some(new_ed);
        self.touch_layout();
    }

    fn complete_task_flow(&mut self, ui: &mut Ui) {
        let _ = ui;
        if !self.flush_editor(false) {
            self.toast("Save failed — task not completed", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        let Some(id) = self.editor.as_ref().map(|e| e.id) else {
            return;
        };
        match self.universe.complete_task(id) {
            Ok(completion) => {
                let msg = match completion {
                    quazar_core::TaskCompletion::Done => "Task completed".to_string(),
                    quazar_core::TaskCompletion::Recurred {
                        next_due,
                        next_scheduled,
                    } => match (next_due, next_scheduled) {
                        (Some(d), _) => {
                            format!("Recurring task rescheduled: {}", fmt_datetime_utc(d))
                        }
                        (None, Some(d)) => {
                            format!("Recurring task rescheduled: {}", date_to_input(d))
                        }
                        _ => "Recurring task rescheduled".to_string(),
                    },
                };
                self.reload_editor_from_core();
                self.toast(msg, ToastKind::Success);
                self.play(Sfx::Select);
            }
            Err(e) => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.error = Some(format!("Complete failed: {e}"));
                }
                self.toast(format!("Complete failed: {e}"), ToastKind::Error);
                self.play(Sfx::Error);
            }
        }
    }

    fn complete_project_flow(&mut self, ui: &mut Ui) {
        let _ = ui;
        if !self.flush_editor(false) {
            self.toast("Save failed — project not completed", ToastKind::Error);
            self.play(Sfx::Error);
            return;
        }
        let Some(id) = self.editor.as_ref().map(|e| e.id) else {
            return;
        };
        match self.universe.complete_project(id) {
            Ok(()) => {
                self.reload_editor_from_core();
                self.ensure_layout();
                let pos = doc_pos(&self.layout, id).unwrap_or(Vec2::new(155.0, 95.0));
                let seed = self.time.to_bits().wrapping_add(id.as_u128() as u32);
                self.effects.push(Effect::new(
                    EffectKind::Supernova,
                    self.now,
                    pos,
                    C_ORANGE,
                    seed,
                ));
                self.play(Sfx::Supernova);
                self.toast("Project complete — supernova!", ToastKind::Success);
            }
            Err(e) => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.error = Some(format!("Complete failed: {e}"));
                }
                self.toast(format!("Complete failed: {e}"), ToastKind::Error);
                self.play(Sfx::Error);
            }
        }
    }

    /// Follow a `[[wikilink]]`: flush the current draft, resolve/create the
    /// target and open it. Pre-existing documents (including wikilinks to an
    /// existing doc) open normally without title autofocus; only a freshly
    /// created ghost opens with the title focused and selected. A link to the
    /// open document switches to source view.
    fn follow_wikilink(&mut self, title: &str) {
        if !self.flush_editor(false) {
            self.toast("Save failed — cannot follow link", ToastKind::Error);
            return;
        }
        let existed = self.universe.resolve_by_title(title.trim()).is_some();
        match self.universe.create_ghost_doc(title) {
            Ok(target) => {
                self.touch_layout();
                let same_doc = self.editor.as_ref().is_some_and(|e| e.id == target);
                match wikilink_open_mode(existed, same_doc) {
                    WikilinkOpenMode::SameDoc => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.preview = false;
                        }
                    }
                    WikilinkOpenMode::Existing => self.open_doc_with_focus(target, false),
                    WikilinkOpenMode::NewGhost => self.open_doc_with_focus(target, true),
                }
            }
            Err(e) => {
                self.toast(format!("Cannot open link: {e}"), ToastKind::Error);
                self.play(Sfx::Error);
            }
        }
    }

    fn create_editor_action(&mut self, action: EditorAction, ui: &mut Ui) {
        match action {
            EditorAction::Save => {
                if self.flush_editor(true) {
                    self.toast("Saved", ToastKind::Success);
                }
            }
            EditorAction::Delete => {
                let Some(id) = self.editor.as_ref().map(|e| e.id) else {
                    return;
                };
                match self.universe.delete_doc(id) {
                    Ok(()) => {
                        self.editor = None;
                        self.focus = None;
                        self.selection = None;
                        self.scene_press = None;
                        if let Some(pose) = self.return_pose.take() {
                            self.camera.fly_to(pose, 0.6, self.config.reduce_motion);
                        }
                        self.touch_layout();
                        self.toast("Moved to trash", ToastKind::Info);
                        self.play(Sfx::Whoosh);
                    }
                    Err(e) => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.error = Some(format!("Delete failed: {e}"));
                        }
                        self.toast(format!("Delete failed: {e}"), ToastKind::Error);
                        self.play(Sfx::Error);
                    }
                }
            }
            EditorAction::OpenWiki(title) => self.follow_wikilink(&title),
            EditorAction::OpenDoc(id) => {
                if self.flush_editor(false) {
                    self.open_doc_flow(id, ui);
                }
            }
            EditorAction::CompleteTask => self.complete_task_flow(ui),
            EditorAction::CompleteProject => self.complete_project_flow(ui),
            EditorAction::RemoveAttachment(stored) => {
                if !self.flush_editor(false) {
                    return;
                }
                let Some(id) = self.editor.as_ref().map(|e| e.id) else {
                    return;
                };
                match self.universe.remove_attachment(id, &stored) {
                    Ok(()) => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.draft.attachments.retain(|a| a.stored_name != stored);
                            ed.snapshot.attachments.retain(|a| a.stored_name != stored);
                            ed.field_error = None;
                        }
                        self.toast("Attachment removed", ToastKind::Info);
                        self.play(Sfx::Whoosh);
                        self.touch_layout();
                    }
                    Err(e) => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.field_error = Some(format!("Remove attachment: {e}"));
                        }
                        self.play(Sfx::Error);
                    }
                }
            }
            EditorAction::AddAttachment(path) => {
                if !self.flush_editor(false) {
                    return;
                }
                let Some(id) = self.editor.as_ref().map(|e| e.id) else {
                    return;
                };
                match self
                    .universe
                    .add_attachment(id, std::path::Path::new(&path))
                {
                    Ok(att) => {
                        if let Some(ed) = self.editor.as_mut() {
                            if !ed
                                .draft
                                .attachments
                                .iter()
                                .any(|a| a.stored_name == att.stored_name)
                            {
                                ed.draft.attachments.push(att.clone());
                            }
                            ed.snapshot.attachments = ed.draft.attachments.clone();
                            ed.attach_edit.clear();
                            ed.field_error = None;
                        }
                        self.toast(format!("Attached {}", att.filename), ToastKind::Success);
                        self.play(Sfx::Save);
                    }
                    Err(e) => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.field_error = Some(format!("Attach: {e}"));
                        }
                        self.play(Sfx::Error);
                    }
                }
            }
            EditorAction::AssignConstellation(sel) => {
                if !self.flush_editor(false) {
                    return;
                }
                let Some(id) = self.editor.as_ref().map(|e| e.id) else {
                    return;
                };
                match self.universe.assign_constellation(id, sel) {
                    Ok(()) => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.draft.constellation_id = sel;
                            ed.snapshot.constellation_id = sel;
                            ed.new_const_open = false;
                            ed.new_const_edit.clear();
                        }
                        self.touch_layout();
                        self.play(Sfx::Select);
                    }
                    Err(e) => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.field_error = Some(format!("Constellation: {e}"));
                        }
                        self.play(Sfx::Error);
                    }
                }
            }
            EditorAction::CreateConstellation(name) => {
                if !self.flush_editor(false) {
                    return;
                }
                let Some(id) = self.editor.as_ref().map(|e| e.id) else {
                    return;
                };
                let color =
                    CONST_COLORS[self.universe.meta.constellations.len() % CONST_COLORS.len()];
                match self.universe.create_constellation(&name, color) {
                    Ok(cid) => {
                        match self.universe.assign_constellation(id, Some(cid)) {
                            Ok(()) => {
                                if let Some(ed) = self.editor.as_mut() {
                                    ed.draft.constellation_id = Some(cid);
                                    ed.snapshot.constellation_id = Some(cid);
                                    ed.new_const_open = false;
                                    ed.new_const_edit.clear();
                                    ed.field_error = None;
                                }
                                self.toast(
                                    format!("Constellation '{name}' created"),
                                    ToastKind::Success,
                                );
                                self.play(Sfx::Create);
                            }
                            Err(e) => {
                                if let Some(ed) = self.editor.as_mut() {
                                    ed.field_error = Some(format!("Constellation: {e}"));
                                }
                            }
                        }
                        self.touch_layout();
                    }
                    Err(e) => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.field_error = Some(format!("Constellation: {e}"));
                        }
                        self.play(Sfx::Error);
                    }
                }
            }
            EditorAction::AssignProject(sel) => {
                let Some(id) = self.editor.as_ref().map(|e| e.id) else {
                    return;
                };
                if self
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.draft.project_id != sel)
                {
                    if let Some(ed) = self.editor.as_mut() {
                        ed.draft.project_id = sel;
                        ed.mark_dirty(self.now);
                    }
                    if self.flush_editor(false) {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.snapshot.project_id = sel;
                        }
                        self.touch_layout();
                        self.ensure_layout();
                        self.play(Sfx::Select);
                    }
                }
                let _ = id;
            }
            EditorAction::CreateProjectAndAssign => {
                if !self.flush_editor(false) {
                    return;
                }
                match self
                    .universe
                    .create_doc(DocType::Project, "Untitled project")
                {
                    Ok(pid) => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.draft.project_id = Some(pid);
                            ed.mark_dirty(self.now);
                        }
                        if self.flush_editor(false) {
                            if let Some(ed) = self.editor.as_mut() {
                                ed.snapshot.project_id = Some(pid);
                            }
                            self.touch_layout();
                            self.ensure_layout();
                            self.toast("New project created", ToastKind::Success);
                            self.play(Sfx::Create);
                        }
                    }
                    Err(e) => {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.field_error = Some(format!("Project: {e}"));
                        }
                        self.play(Sfx::Error);
                    }
                }
            }
            EditorAction::ChangeType(new_type) => {
                let Some(ed) = self.editor.as_mut() else {
                    return;
                };
                if ed.draft.doc_type == new_type {
                    return;
                }
                convert_draft_type(&mut ed.draft, new_type);
                ed.mark_dirty(self.now);
                if self.flush_editor(false) {
                    self.reload_editor_from_core();
                    if let Some(ed) = self.editor.as_mut() {
                        ed.tab = EditorTab::Details;
                    }
                    self.toast(
                        format!("Type changed to {}", new_type.label()),
                        ToastKind::Info,
                    );
                    self.play(Sfx::Select);
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Drawing
    // -----------------------------------------------------------------------

    pub(crate) fn draw_editor(&mut self, ui: &mut Ui) {
        if self.editor.is_none() {
            return;
        }
        let mut ed = self.editor.take().unwrap();
        let rect = EDITOR_RECT;
        let now = self.now;
        let mut action: Option<EditorAction> = None;

        // A brand-new document focuses the title field and selects its
        // default title so the first keystroke replaces it.
        if ed.take_pending_title_focus() {
            self.focus = Some(FOCUS_TITLE);
        }

        // Window frame + title bar (an in-progress empty title shows the
        // type default in the bar while the field itself stays empty).
        let shown_title = if ed.draft.title.trim().is_empty() {
            ed.draft.doc_type.default_title()
        } else {
            ed.draft.title.as_str()
        };
        let window_title = format!("{} — {}", ed.draft.doc_type.label(), shown_title);
        if ui.window_frame(rect, doc_icon(ed.draft.doc_type), &window_title) {
            self.editor = Some(ed);
            self.close_editor_flow(ui);
            return;
        }

        let inner_x = rect.x + 12.0;
        let inner_w = rect.w - 24.0;
        let tabs_y = rect.y + 36.0;

        // Tabs: Write | Details.
        let write_rect = Rect::new(inner_x, tabs_y, 86.0, 20.0);
        let details_rect = Rect::new(inner_x + 90.0, tabs_y, 86.0, 20.0);
        if ui.button(
            write_rect,
            "Write",
            Some("edit"),
            if ed.tab == EditorTab::Write {
                BtnStyle::TabActive
            } else {
                BtnStyle::Tab
            },
            true,
        ) {
            ed.tab = EditorTab::Write;
            self.focus = None;
        }
        if ui.button(
            details_rect,
            "Details",
            Some("info"),
            if ed.tab == EditorTab::Details {
                BtnStyle::TabActive
            } else {
                BtnStyle::Tab
            },
            true,
        ) {
            if ed.tab != EditorTab::Details {
                ed.sync_field_edits();
            }
            ed.tab = EditorTab::Details;
            self.focus = None;
        }
        // Small doc-type indicator on the right of the tab row.
        let type_text = ed.draft.doc_type.label().to_uppercase();
        let shown = ui.truncate(FontKind::Label, 8, &type_text, 80.0);
        let tw = ui.text_width(FontKind::Label, 8, &shown);
        ui.text(
            FontKind::Label,
            8,
            with_alpha(C_LAVENDER, 0.65),
            inner_x + inner_w - tw,
            tabs_y + 6.0,
            &shown,
        );

        match ed.tab {
            EditorTab::Write => {
                // Title field.
                let title_rect = Rect::new(inner_x, rect.y + 60.0, inner_w, 22.0);
                let style = FieldStyle::heading();
                let out = text_field(
                    ui,
                    &mut ed.title_edit,
                    &mut self.focus,
                    FOCUS_TITLE,
                    title_rect,
                    "Untitled",
                    &style,
                    true,
                );
                if out.changed {
                    ed.draft.title = ed.title_edit.text.clone();
                    ed.mark_dirty(now);
                }
                // Toolbar: Source / Preview / Save / Add subtask.
                let tb_y = rect.y + 86.0;
                let src_rect = Rect::new(inner_x, tb_y, 62.0, 20.0);
                let prev_rect = Rect::new(inner_x + 65.0, tb_y, 64.0, 20.0);
                let save_rect = Rect::new(inner_x + 133.0, tb_y, 52.0, 20.0);
                if ui.button(
                    src_rect,
                    "Source",
                    None,
                    if !ed.preview {
                        BtnStyle::TabActive
                    } else {
                        BtnStyle::Tab
                    },
                    true,
                ) {
                    ed.preview = false;
                }
                if ui.button(
                    prev_rect,
                    "Preview",
                    None,
                    if ed.preview {
                        BtnStyle::TabActive
                    } else {
                        BtnStyle::Tab
                    },
                    true,
                ) {
                    ed.preview = true;
                    self.focus = None;
                }
                if ui.button(save_rect, "Save", None, BtnStyle::Gold, true) {
                    action = Some(EditorAction::Save);
                }
                if ed.draft.doc_type == DocType::Task {
                    let add_rect = Rect::new(inner_x + 189.0, tb_y, inner_w - 189.0, 20.0);
                    if ui.button(
                        add_rect,
                        "Add subtask",
                        Some("plus"),
                        BtnStyle::Normal,
                        true,
                    ) {
                        if !ed.draft.body.is_empty() && !ed.draft.body.ends_with('\n') {
                            ed.draft.body.push('\n');
                        }
                        ed.draft.body.push_str("- [ ] ");
                        ed.body_edit.text = ed.draft.body.clone();
                        ed.body_edit.cursor = ed.body_edit.text.len();
                        ed.body_edit.blink = 0.0;
                        ed.mark_dirty(now);
                        ed.preview = false;
                        self.focus = Some(FOCUS_BODY);
                        self.play(Sfx::Click);
                    }
                }

                // Content area.
                let content = Rect::new(inner_x, rect.y + 110.0, inner_w, 264.0);
                if ed.preview {
                    let universe = &self.universe;
                    let doc_id = ed.id;
                    let attachments = ed.draft.attachments.clone();
                    let resolve = |dest: &str| -> Option<std::path::PathBuf> {
                        let name = if let Some(rest) = dest.strip_prefix("quazar://attachment/") {
                            crate::markdown_view::percent_decode(rest)
                        } else if dest.contains("://")
                            || dest.starts_with('/')
                            || dest.contains("..")
                        {
                            return None;
                        } else {
                            dest.to_string()
                        };
                        let att = attachments
                            .iter()
                            .find(|a| a.filename == name || a.stored_name == name)?;
                        universe.attachment_path(doc_id, att)
                    };
                    let click = draw_markdown_preview(
                        ui,
                        content,
                        &ed.draft.body,
                        &mut ed.scroll_write,
                        &resolve,
                    );
                    match click {
                        Some(PreviewClick::ToggleTask(idx)) => {
                            if let Some(new_body) =
                                crate::format::toggle_checklist_item(&ed.draft.body, idx)
                            {
                                ed.draft.body = new_body;
                                let cursor = ed.body_edit.cursor.min(ed.draft.body.len());
                                ed.body_edit.text = ed.draft.body.clone();
                                ed.body_edit.cursor = cursor.min(ed.body_edit.text.len());
                                ed.mark_dirty(now);
                                self.play(Sfx::Select);
                            }
                        }
                        Some(PreviewClick::OpenWiki(title)) => {
                            action = Some(EditorAction::OpenWiki(title))
                        }
                        Some(PreviewClick::OpenAttachment(name))
                            if !ed
                                .draft
                                .attachments
                                .iter()
                                .any(|a| a.filename == name || a.stored_name == name) =>
                        {
                            ed.field_error = Some(format!("Attachment not found: {name}"));
                        }
                        _ => {}
                    }
                } else {
                    let style = FieldStyle::body();
                    let out = text_field(
                        ui,
                        &mut ed.body_edit,
                        &mut self.focus,
                        FOCUS_BODY,
                        content,
                        "Write Markdown or [[Wikilinks]]...",
                        &style,
                        true,
                    );
                    if out.changed {
                        ed.draft.body = ed.body_edit.text.clone();
                        ed.mark_dirty(now);
                    }
                }
            }
            EditorTab::Details => {
                // Snapshot data needed for rows before drawing.
                let doc_id = ed.id;
                let projects: Vec<(Uuid, String)> = {
                    let mut v: Vec<(Uuid, String)> = self
                        .universe
                        .docs
                        .iter()
                        .filter(|d| d.doc_type == DocType::Project)
                        .map(|d| (d.id, d.title.clone()))
                        .collect();
                    v.sort_by_key(|a| a.1.to_lowercase());
                    v
                };
                let constellations: Vec<(Uuid, String)> = self
                    .universe
                    .meta
                    .constellations
                    .iter()
                    .map(|c| (c.id, c.name.clone()))
                    .collect();
                let backlinks: Vec<(Uuid, String)> = {
                    let mut v: Vec<(Uuid, String)> = self
                        .universe
                        .backlinks(doc_id)
                        .into_iter()
                        .filter_map(|id| self.universe.get(id).map(|d| (id, d.title.clone())))
                        .collect();
                    v.sort_by_key(|a| a.1.to_lowercase());
                    v
                };
                let project_progress = self.universe.project_progress(doc_id);

                let content = Rect::new(inner_x, rect.y + 60.0, inner_w, rect.h - 82.0);
                let view_w = content.w - 7.0;
                // Scroll.
                let max_off = (ed.details_height - content.h).max(0.0);
                if ui.input.wheel != 0.0 && content.contains(ui.input.mouse) {
                    ed.scroll_details -= ui.input.wheel * 28.0;
                    ui.wheel_consumed = true;
                }
                ed.scroll_details = ed.scroll_details.clamp(0.0, max_off);
                let off = ed.scroll_details;
                let x0 = content.x.round();
                let lx = x0;
                let label_w = 70.0;
                let cx = x0 + label_w;
                let cw = view_w - label_w;
                let field_style = FieldStyle {
                    font: FontKind::Label,
                    size: 10,
                    text: C_TEXT,
                    placeholder: C_DIM,
                    line_h: 14.0,
                    pad: 4.0,
                };
                let mut cur = RowCur::new(content.y, content.h, off);

                // --- Type row -------------------------------------------------
                let type_idx = DocType::ALL
                    .iter()
                    .position(|t| *t == ed.draft.doc_type)
                    .unwrap_or(0);
                if let Some(y) = cur.row(20.0, 4.0) {
                    ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Type");
                    if let Some(d) = ui.cycle_selector(
                        Rect::new(cx, y, cw, 20.0),
                        ed.draft.doc_type.label(),
                        true,
                    ) {
                        let n = DocType::ALL.len() as i32;
                        let new_type = DocType::ALL[(((type_idx as i32 + d) % n + n) % n) as usize];
                        action = Some(EditorAction::ChangeType(new_type));
                    }
                }
                // --- Tags row -------------------------------------------------
                if let Some(y) = cur.row(20.0, 4.0) {
                    ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Tags");
                    let out = text_field(
                        ui,
                        &mut ed.tags_edit,
                        &mut self.focus,
                        FOCUS_TAGS,
                        Rect::new(cx, y, cw, 20.0),
                        "tag1, tag2",
                        &field_style,
                        true,
                    );
                    if out.changed {
                        ed.draft.tags = parse_tags(&ed.tags_edit.text);
                        ed.mark_dirty(now);
                    }
                }
                // --- Project selector -----------------------------------------
                if let Some(y) = cur.row(20.0, 4.0) {
                    ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Project");
                    let cur_idx = match ed.draft.project_id {
                        None => 0,
                        Some(pid) => projects
                            .iter()
                            .position(|(id, _)| *id == pid)
                            .map(|i| i + 1)
                            .unwrap_or(0),
                    };
                    let last = projects.len() + 1;
                    let text = if cur_idx == 0 {
                        "No project".to_string()
                    } else {
                        projects[cur_idx - 1].1.clone()
                    };
                    if let Some(d) = ui.cycle_selector(Rect::new(cx, y, cw, 20.0), &text, true) {
                        let n = (projects.len() + 2) as i32;
                        let ni = ((cur_idx as i32 + d) % n + n) % n;
                        if ni as usize == last {
                            action = Some(EditorAction::CreateProjectAndAssign);
                        } else if ni == 0 {
                            action = Some(EditorAction::AssignProject(None));
                        } else {
                            action = Some(EditorAction::AssignProject(Some(
                                projects[(ni - 1) as usize].0,
                            )));
                        }
                    }
                }
                // --- Constellation selector -----------------------------------
                if let Some(y) = cur.row(20.0, 4.0) {
                    ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Cluster");
                    let cur_idx = match ed.draft.constellation_id {
                        None => 0,
                        Some(cid) => constellations
                            .iter()
                            .position(|(id, _)| *id == cid)
                            .map(|i| i + 1)
                            .unwrap_or(0),
                    };
                    let new_idx = constellations.len() + 1;
                    let text = if cur_idx == 0 {
                        "None".to_string()
                    } else {
                        constellations[cur_idx - 1].1.clone()
                    };
                    if let Some(d) = ui.cycle_selector(Rect::new(cx, y, cw, 20.0), &text, true) {
                        let n = (constellations.len() + 2) as i32;
                        let ni = ((cur_idx as i32 + d) % n + n) % n;
                        if ni as usize == new_idx {
                            ed.new_const_open = !ed.new_const_open;
                            if ed.new_const_open {
                                self.focus = Some(FOCUS_NEW_CONST);
                                ed.new_const_edit.clear();
                                ed.new_const_edit.blink = 0.0;
                            }
                        } else if ni == 0 {
                            action = Some(EditorAction::AssignConstellation(None));
                        } else {
                            action = Some(EditorAction::AssignConstellation(Some(
                                constellations[(ni - 1) as usize].0,
                            )));
                        }
                    }
                }
                if ed.new_const_open {
                    if let Some(y) = cur.row(20.0, 4.0) {
                        let f = Rect::new(cx, y, cw - 58.0, 20.0);
                        let out = text_field(
                            ui,
                            &mut ed.new_const_edit,
                            &mut self.focus,
                            FOCUS_NEW_CONST,
                            f,
                            "New constellation name",
                            &field_style,
                            true,
                        );
                        let mut create = out.submitted;
                        if ui.button(
                            Rect::new(f.x + f.w + 4.0, y, 54.0, 20.0),
                            "Create",
                            None,
                            BtnStyle::Primary,
                            true,
                        ) {
                            create = true;
                        }
                        if create {
                            let name = ed.new_const_edit.text.trim().to_string();
                            if name.is_empty() {
                                ed.field_error = Some("Constellation name is empty".to_string());
                            } else {
                                action = Some(EditorAction::CreateConstellation(name));
                            }
                        }
                    }
                }

                // --- Type-specific panels -------------------------------------
                match ed.draft.doc_type {
                    DocType::Task => {
                        let task = ed.draft.task.clone().unwrap_or_default();
                        if let Some(y) = cur.row(20.0, 4.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Status");
                            if let Some(d) = ui.cycle_selector(
                                Rect::new(cx, y, cw, 20.0),
                                status_label(task.status),
                                true,
                            ) {
                                if let Some(t) = ed.draft.task.as_mut() {
                                    t.status = cycled(&STATUS_ORDER, task.status, d);
                                }
                                ed.mark_dirty(now);
                            }
                        }
                        if let Some(y) = cur.row(20.0, 4.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Priority");
                            if let Some(d) = ui.cycle_selector(
                                Rect::new(cx, y, cw, 20.0),
                                task.priority.label(),
                                true,
                            ) {
                                if let Some(t) = ed.draft.task.as_mut() {
                                    t.priority = cycled(&PRIORITY_ORDER, task.priority, d);
                                }
                                ed.mark_dirty(now);
                            }
                        }
                        if let Some(y) = cur.row(20.0, 4.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Due");
                            let out = text_field(
                                ui,
                                &mut ed.due_edit,
                                &mut self.focus,
                                FOCUS_TASK_DUE,
                                Rect::new(cx, y, cw, 20.0),
                                "YYYY-MM-DD HH:MM",
                                &field_style,
                                true,
                            );
                            if out.changed {
                                let txt = ed.due_edit.text.clone();
                                if txt.trim().is_empty() {
                                    if let Some(t) = ed.draft.task.as_mut() {
                                        t.due = None;
                                    }
                                    ed.field_error = None;
                                    ed.mark_dirty(now);
                                } else {
                                    match parse_local_datetime(&txt) {
                                        Ok(dt) => {
                                            if let Some(t) = ed.draft.task.as_mut() {
                                                t.due = Some(dt);
                                            }
                                            ed.field_error = None;
                                            ed.mark_dirty(now);
                                        }
                                        Err(e) => ed.field_error = Some(format!("Due: {e}")),
                                    }
                                }
                            }
                        }
                        if let Some(y) = cur.row(20.0, 4.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Scheduled");
                            let out = text_field(
                                ui,
                                &mut ed.scheduled_edit,
                                &mut self.focus,
                                FOCUS_TASK_SCHED,
                                Rect::new(cx, y, cw, 20.0),
                                "YYYY-MM-DD",
                                &field_style,
                                true,
                            );
                            if out.changed {
                                let txt = ed.scheduled_edit.text.clone();
                                if txt.trim().is_empty() {
                                    if let Some(t) = ed.draft.task.as_mut() {
                                        t.scheduled_date = None;
                                    }
                                    ed.field_error = None;
                                    ed.mark_dirty(now);
                                } else {
                                    match parse_local_date(&txt) {
                                        Ok(d) => {
                                            if let Some(t) = ed.draft.task.as_mut() {
                                                t.scheduled_date = Some(d);
                                            }
                                            ed.field_error = None;
                                            ed.mark_dirty(now);
                                        }
                                        Err(e) => ed.field_error = Some(format!("Scheduled: {e}")),
                                    }
                                }
                            }
                        }
                        if let Some(y) = cur.row(18.0, 4.0) {
                            let rec_on = task.recurrence.is_some();
                            if ui.checkbox(Rect::new(cx, y, 120.0, 18.0), rec_on, "Repeat") {
                                if rec_on {
                                    if let Some(t) = ed.draft.task.as_mut() {
                                        t.recurrence = None;
                                    }
                                    ed.task_until_edit.clear();
                                } else {
                                    if let Some(t) = ed.draft.task.as_mut() {
                                        t.recurrence =
                                            Some(Recurrence::new(RecurrenceFreq::Weekly, 1, None));
                                    }
                                }
                                ed.field_error = None;
                                ed.mark_dirty(now);
                            }
                        }
                        if let Some(rec) = task.recurrence.clone() {
                            if let Some(y) = cur.row(20.0, 4.0) {
                                ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Frequency");
                                if let Some(d) = ui.cycle_selector(
                                    Rect::new(cx, y, cw, 20.0),
                                    rec.freq.as_str(),
                                    true,
                                ) {
                                    if let Some(r) =
                                        ed.draft.task.as_mut().and_then(|t| t.recurrence.as_mut())
                                    {
                                        r.freq = cycled(&FREQ_ORDER, rec.freq, d);
                                    }
                                    ed.mark_dirty(now);
                                }
                            }
                            if let Some(y) = cur.row(20.0, 4.0) {
                                ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Interval");
                                let label = format!("every {}", rec.interval);
                                if let Some(d) =
                                    ui.cycle_selector(Rect::new(cx, y, cw, 20.0), &label, true)
                                {
                                    if let Some(r) =
                                        ed.draft.task.as_mut().and_then(|t| t.recurrence.as_mut())
                                    {
                                        r.interval = cycled_u32(&INTERVALS, rec.interval, d);
                                    }
                                    ed.mark_dirty(now);
                                }
                            }
                            if let Some(y) = cur.row(20.0, 4.0) {
                                ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Until");
                                let out = text_field(
                                    ui,
                                    &mut ed.task_until_edit,
                                    &mut self.focus,
                                    FOCUS_TASK_UNTIL,
                                    Rect::new(cx, y, cw, 20.0),
                                    "YYYY-MM-DD (optional)",
                                    &field_style,
                                    true,
                                );
                                if out.changed {
                                    let txt = ed.task_until_edit.text.clone();
                                    if txt.trim().is_empty() {
                                        if let Some(r) = ed
                                            .draft
                                            .task
                                            .as_mut()
                                            .and_then(|t| t.recurrence.as_mut())
                                        {
                                            r.until = None;
                                        }
                                        ed.field_error = None;
                                        ed.mark_dirty(now);
                                    } else {
                                        match parse_local_date(&txt) {
                                            Ok(d) => {
                                                if let Some(r) = ed
                                                    .draft
                                                    .task
                                                    .as_mut()
                                                    .and_then(|t| t.recurrence.as_mut())
                                                {
                                                    r.until = Some(d);
                                                }
                                                ed.field_error = None;
                                                ed.mark_dirty(now);
                                            }
                                            Err(e) => ed.field_error = Some(format!("Until: {e}")),
                                        }
                                    }
                                }
                            }
                        }
                        // Checklist progress.
                        let (done, total) = checklist_progress(&ed.draft.body);
                        if let Some(y) = cur.row(16.0, 4.0) {
                            ui.text(FontKind::Label, 10, C_CYAN, lx, y + 3.0, "Checklist");
                            // Mini progress bar + counts.
                            let bar = Rect::new(cx, y + 4.0, cw - 32.0, 8.0);
                            ui.inset(bar);
                            let frac = if total > 0 {
                                done as f32 / total as f32
                            } else {
                                0.0
                            };
                            let fw = ((bar.w - 2.0) * frac).round();
                            if fw > 0.0 {
                                draw_rectangle(bar.x + 1.0, bar.y + 1.0, fw, bar.h - 2.0, C_CYAN);
                            }
                            ui.text_right(
                                FontKind::Label,
                                9,
                                C_TEXT,
                                cx + cw,
                                y + 2.0,
                                &format!("{done}/{total}"),
                            );
                        }
                        // Reminders.
                        if let Some(y) = cur.row(14.0, 2.0) {
                            ui.text(FontKind::Label, 9, C_MUTED, lx, y + 2.0, "Reminders");
                        }
                        let reminders = task.reminders.clone();
                        let mut remove_idx: Option<usize> = None;
                        for (i, r) in reminders.iter().enumerate() {
                            if let Some(y) = cur.row(18.0, 2.0) {
                                let txt = format!(
                                    "{}  {}",
                                    fmt_datetime_utc(r.at),
                                    r.message.clone().unwrap_or_default()
                                );
                                let shown = ui.truncate(FontKind::Label, 9, txt.trim(), cw - 24.0);
                                let col = if r.fired { C_DIM } else { C_TEXT };
                                ui.icon("clock", cx, y + 2.0, 13.0, C_GOLD);
                                ui.text(FontKind::Label, 9, col, cx + 16.0, y + 4.0, &shown);
                                if ui.icon_button(
                                    Rect::new(cx + cw - 19.0, y, 18.0, 18.0),
                                    "trash",
                                    BtnStyle::Ghost,
                                    true,
                                ) {
                                    remove_idx = Some(i);
                                }
                            }
                        }
                        if let Some(i) = remove_idx {
                            if let Some(t) = ed.draft.task.as_mut() {
                                if i < t.reminders.len() {
                                    t.reminders.remove(i);
                                }
                            }
                            ed.mark_dirty(now);
                        }
                        let mut add_reminder = false;
                        if let Some(y) = cur.row(20.0, 6.0) {
                            let f = Rect::new(cx, y, cw - 44.0, 20.0);
                            let out = text_field(
                                ui,
                                &mut ed.task_reminder_edit,
                                &mut self.focus,
                                FOCUS_TASK_REMINDER,
                                f,
                                "Remind at YYYY-MM-DD HH:MM",
                                &field_style,
                                true,
                            );
                            if ui.button(
                                Rect::new(f.x + f.w + 4.0, y, 40.0, 20.0),
                                "Add",
                                None,
                                BtnStyle::Normal,
                                true,
                            ) {
                                add_reminder = true;
                            }
                            if out.submitted {
                                add_reminder = true;
                            }
                        }
                        if add_reminder {
                            match parse_local_datetime(&ed.task_reminder_edit.text) {
                                Ok(at) => {
                                    if let Some(t) = ed.draft.task.as_mut() {
                                        if t.reminders.len() < 10 {
                                            t.reminders.push(Reminder {
                                                at,
                                                message: None,
                                                fired: false,
                                            });
                                        }
                                    }
                                    ed.task_reminder_edit.clear();
                                    ed.field_error = None;
                                    ed.mark_dirty(now);
                                }
                                Err(e) => ed.field_error = Some(format!("Reminder: {e}")),
                            }
                        }
                        // Complete button.
                        if let Some(y) = cur.row(24.0, 6.0) {
                            let open = task.status.is_open();
                            let label = if open {
                                "Complete task"
                            } else {
                                "Reopen in Status above"
                            };
                            if ui.button(
                                Rect::new(cx, y, cw, 24.0),
                                label,
                                Some("check"),
                                BtnStyle::Gold,
                                open,
                            ) {
                                action = Some(EditorAction::CompleteTask);
                            }
                        }
                    }
                    DocType::Event => {
                        let ev = ed.draft.event.clone().unwrap_or_default();
                        let all_day = ev.all_day;
                        let mut refresh_after_all_day = false;
                        if let Some(y) = cur.row(20.0, 4.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Start");
                            let ph = if all_day {
                                "YYYY-MM-DD"
                            } else {
                                "YYYY-MM-DD HH:MM"
                            };
                            let out = text_field(
                                ui,
                                &mut ed.ev_start_edit,
                                &mut self.focus,
                                FOCUS_EV_START,
                                Rect::new(cx, y, cw, 20.0),
                                ph,
                                &field_style,
                                true,
                            );
                            if out.changed {
                                apply_event_fields(&mut ed, now);
                            }
                        }
                        if let Some(y) = cur.row(20.0, 4.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "End");
                            let ph = if all_day {
                                "YYYY-MM-DD"
                            } else {
                                "YYYY-MM-DD HH:MM"
                            };
                            let out = text_field(
                                ui,
                                &mut ed.ev_end_edit,
                                &mut self.focus,
                                FOCUS_EV_END,
                                Rect::new(cx, y, cw, 20.0),
                                ph,
                                &field_style,
                                true,
                            );
                            if out.changed {
                                apply_event_fields(&mut ed, now);
                            }
                        }
                        if let Some(y) = cur.row(18.0, 4.0) {
                            if ui.checkbox(
                                Rect::new(cx, y, 200.0, 18.0),
                                all_day,
                                "All day (end date inclusive)",
                            ) {
                                // Convert the draft range using the shared helpers.
                                let (ns, ne) = if all_day {
                                    convert_all_day_to_timed(ev.start, ev.end)
                                } else {
                                    convert_timed_to_all_day(ev.start, ev.end)
                                };
                                if let Some(e) = ed.draft.event.as_mut() {
                                    e.all_day = !all_day;
                                    e.start = ns;
                                    e.end = ne;
                                }
                                ed.field_error = None;
                                ed.mark_dirty(now);
                                refresh_after_all_day = true;
                            }
                        }
                        if refresh_after_all_day {
                            // Only refresh the time fields (keep other buffers).
                            let (s, e, loc, until) = {
                                let d = &ed.draft;
                                let ev2 = d.event.clone().unwrap_or_default();
                                (
                                    event_time_text(ev2.start, ev2.all_day),
                                    event_time_text(ev2.end, ev2.all_day),
                                    ev2.location.clone().unwrap_or_default(),
                                    ev2.recurrence
                                        .as_ref()
                                        .and_then(|r| r.until)
                                        .map(date_to_input)
                                        .unwrap_or_default(),
                                )
                            };
                            ed.ev_start_edit.set_text(&s);
                            ed.ev_end_edit.set_text(&e);
                            ed.ev_loc_edit.set_text(&loc);
                            ed.ev_until_edit.set_text(&until);
                        }
                        if let Some(y) = cur.row(20.0, 4.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Location");
                            let out = text_field(
                                ui,
                                &mut ed.ev_loc_edit,
                                &mut self.focus,
                                FOCUS_EV_LOC,
                                Rect::new(cx, y, cw, 20.0),
                                "Optional",
                                &field_style,
                                true,
                            );
                            if out.changed {
                                let loc = ed.ev_loc_edit.text.trim().to_string();
                                if let Some(e) = ed.draft.event.as_mut() {
                                    e.location = if loc.is_empty() { None } else { Some(loc) };
                                }
                                ed.mark_dirty(now);
                            }
                        }
                        // Recurrence.
                        let rec = ev.recurrence.clone();
                        if let Some(y) = cur.row(18.0, 4.0) {
                            if ui.checkbox(Rect::new(cx, y, 120.0, 18.0), rec.is_some(), "Repeat") {
                                if rec.is_some() {
                                    if let Some(e) = ed.draft.event.as_mut() {
                                        e.recurrence = None;
                                    }
                                    ed.ev_until_edit.clear();
                                } else if let Some(e) = ed.draft.event.as_mut() {
                                    e.recurrence =
                                        Some(Recurrence::new(RecurrenceFreq::Weekly, 1, None));
                                }
                                ed.field_error = None;
                                ed.mark_dirty(now);
                            }
                        }
                        if let Some(rec) = rec {
                            if let Some(y) = cur.row(20.0, 4.0) {
                                ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Frequency");
                                if let Some(d) = ui.cycle_selector(
                                    Rect::new(cx, y, cw, 20.0),
                                    rec.freq.as_str(),
                                    true,
                                ) {
                                    if let Some(r) =
                                        ed.draft.event.as_mut().and_then(|e| e.recurrence.as_mut())
                                    {
                                        r.freq = cycled(&FREQ_ORDER, rec.freq, d);
                                    }
                                    ed.mark_dirty(now);
                                }
                            }
                            if let Some(y) = cur.row(20.0, 4.0) {
                                ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Interval");
                                let label = format!("every {}", rec.interval);
                                if let Some(d) =
                                    ui.cycle_selector(Rect::new(cx, y, cw, 20.0), &label, true)
                                {
                                    if let Some(r) =
                                        ed.draft.event.as_mut().and_then(|e| e.recurrence.as_mut())
                                    {
                                        r.interval = cycled_u32(&INTERVALS, rec.interval, d);
                                    }
                                    ed.mark_dirty(now);
                                }
                            }
                            if let Some(y) = cur.row(20.0, 4.0) {
                                ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Until");
                                let out = text_field(
                                    ui,
                                    &mut ed.ev_until_edit,
                                    &mut self.focus,
                                    FOCUS_EV_UNTIL,
                                    Rect::new(cx, y, cw, 20.0),
                                    "YYYY-MM-DD (optional)",
                                    &field_style,
                                    true,
                                );
                                if out.changed {
                                    let txt = ed.ev_until_edit.text.clone();
                                    if txt.trim().is_empty() {
                                        if let Some(r) = ed
                                            .draft
                                            .event
                                            .as_mut()
                                            .and_then(|e| e.recurrence.as_mut())
                                        {
                                            r.until = None;
                                        }
                                        ed.field_error = None;
                                        ed.mark_dirty(now);
                                    } else {
                                        match parse_local_date(&txt) {
                                            Ok(d) => {
                                                if let Some(r) = ed
                                                    .draft
                                                    .event
                                                    .as_mut()
                                                    .and_then(|e| e.recurrence.as_mut())
                                                {
                                                    r.until = Some(d);
                                                }
                                                ed.field_error = None;
                                                ed.mark_dirty(now);
                                            }
                                            Err(e) => ed.field_error = Some(format!("Until: {e}")),
                                        }
                                    }
                                }
                            }
                        }
                        // Reminders.
                        if let Some(y) = cur.row(14.0, 2.0) {
                            ui.text(FontKind::Label, 9, C_MUTED, lx, y + 2.0, "Reminders");
                        }
                        let reminders = ev.reminders.clone();
                        let mut remove_idx: Option<usize> = None;
                        for (i, r) in reminders.iter().enumerate() {
                            if let Some(y) = cur.row(18.0, 2.0) {
                                let shown = ui.truncate(
                                    FontKind::Label,
                                    9,
                                    &fmt_datetime_utc(r.at),
                                    cw - 24.0,
                                );
                                ui.icon("clock", cx, y + 2.0, 13.0, C_GOLD);
                                ui.text(
                                    FontKind::Label,
                                    9,
                                    if r.fired { C_DIM } else { C_TEXT },
                                    cx + 16.0,
                                    y + 4.0,
                                    &shown,
                                );
                                if ui.icon_button(
                                    Rect::new(cx + cw - 19.0, y, 18.0, 18.0),
                                    "trash",
                                    BtnStyle::Ghost,
                                    true,
                                ) {
                                    remove_idx = Some(i);
                                }
                            }
                        }
                        if let Some(i) = remove_idx {
                            if let Some(e) = ed.draft.event.as_mut() {
                                if i < e.reminders.len() {
                                    e.reminders.remove(i);
                                }
                            }
                            ed.mark_dirty(now);
                        }
                        let mut add_reminder = false;
                        if let Some(y) = cur.row(20.0, 6.0) {
                            let f = Rect::new(cx, y, cw - 44.0, 20.0);
                            let out = text_field(
                                ui,
                                &mut ed.ev_reminder_edit,
                                &mut self.focus,
                                FOCUS_EV_REMINDER,
                                f,
                                "Remind at YYYY-MM-DD HH:MM",
                                &field_style,
                                true,
                            );
                            if ui.button(
                                Rect::new(f.x + f.w + 4.0, y, 40.0, 20.0),
                                "Add",
                                None,
                                BtnStyle::Normal,
                                true,
                            ) {
                                add_reminder = true;
                            }
                            if out.submitted {
                                add_reminder = true;
                            }
                        }
                        if add_reminder {
                            match parse_local_datetime(&ed.ev_reminder_edit.text) {
                                Ok(at) => {
                                    if let Some(e) = ed.draft.event.as_mut() {
                                        if e.reminders.len() < 10 {
                                            e.reminders.push(Reminder {
                                                at,
                                                message: None,
                                                fired: false,
                                            });
                                        }
                                    }
                                    ed.ev_reminder_edit.clear();
                                    ed.field_error = None;
                                    ed.mark_dirty(now);
                                }
                                Err(err) => ed.field_error = Some(format!("Reminder: {err}")),
                            }
                        }
                    }
                    DocType::Project => {
                        let proj = ed.draft.project.clone().unwrap_or_default();
                        let (done, total) = project_progress;
                        if let Some(y) = cur.row(20.0, 4.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Status");
                            let st = match proj.status {
                                ProjectStatus::Active => "Active",
                                ProjectStatus::Completed => "Completed",
                            };
                            ui.text(
                                FontKind::LabelBold,
                                10,
                                if proj.status == ProjectStatus::Completed {
                                    C_GREEN
                                } else {
                                    C_GOLD_BRIGHT
                                },
                                cx,
                                y + 5.0,
                                st,
                            );
                        }
                        if let Some(y) = cur.row(24.0, 6.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Progress");
                            let bar = Rect::new(cx, y + 5.0, cw - 44.0, 10.0);
                            ui.inset(bar);
                            let frac = if total > 0 {
                                done as f32 / total as f32
                            } else {
                                0.0
                            };
                            let fw = ((bar.w - 2.0) * frac).round();
                            if fw > 0.0 {
                                draw_rectangle(bar.x + 1.0, bar.y + 1.0, fw, bar.h - 2.0, C_GOLD);
                                draw_rectangle(bar.x + 1.0, bar.y + 1.0, fw, 1.0, C_GOLD_BRIGHT);
                            }
                            ui.text(
                                FontKind::Label,
                                9,
                                C_TEXT,
                                cx + cw - 38.0,
                                y + 6.0,
                                &format!("{done}/{total}"),
                            );
                        }
                        if let Some(y) = cur.row(24.0, 6.0) {
                            let active = proj.status == ProjectStatus::Active;
                            if ui.button(
                                Rect::new(cx, y, cw, 24.0),
                                "Mark complete",
                                Some("check"),
                                BtnStyle::Gold,
                                active,
                            ) {
                                action = Some(EditorAction::CompleteProject);
                            }
                        }
                    }
                    DocType::Mission => {
                        let mission = ed.draft.mission.clone().unwrap_or_default();
                        let (done, total) = mission.progress_counts();
                        if let Some(y) = cur.row(24.0, 6.0) {
                            ui.text(FontKind::Label, 10, C_LAVENDER, lx, y + 5.0, "Progress");
                            let bar = Rect::new(cx, y + 5.0, cw - 48.0, 10.0);
                            ui.inset(bar);
                            let frac = mission.progress();
                            let fw = ((bar.w - 2.0) * frac).round();
                            if fw > 0.0 {
                                draw_rectangle(bar.x + 1.0, bar.y + 1.0, fw, bar.h - 2.0, C_VIOLET);
                                draw_rectangle(bar.x + 1.0, bar.y + 1.0, fw, 1.0, C_PINK);
                            }
                            ui.text(
                                FontKind::Label,
                                9,
                                C_TEXT,
                                cx + cw - 42.0,
                                y + 6.0,
                                &format!("{done}/{total}"),
                            );
                        }
                        let mut toggled: Option<usize> = None;
                        let mut removed: Option<usize> = None;
                        let mut start_edit: Option<usize> = None;
                        for (i, stage) in mission.stages.iter().enumerate() {
                            let editing = ed.stage_edit.as_ref().is_some_and(|(idx, _)| *idx == i);
                            if let Some(y) = cur.row(20.0, 3.0) {
                                let cb = Rect::new(x0, y, 16.0, 20.0);
                                if ui.checkbox(cb, stage.done, "") {
                                    toggled = Some(i);
                                }
                                let title_rect =
                                    Rect::new(x0 + 18.0, y, view_w - 18.0 - 22.0, 20.0);
                                if editing {
                                    let (_, edit) = ed.stage_edit.as_mut().unwrap();
                                    let s2 = FieldStyle {
                                        font: FontKind::Label,
                                        size: 10,
                                        text: C_TEXT,
                                        placeholder: C_DIM,
                                        line_h: 14.0,
                                        pad: 4.0,
                                    };
                                    let out = text_field(
                                        ui,
                                        edit,
                                        &mut self.focus,
                                        FOCUS_STAGE,
                                        title_rect,
                                        "Stage title",
                                        &s2,
                                        true,
                                    );
                                    if out.changed {
                                        let t = edit.text.clone();
                                        if let Some(m) = ed.draft.mission.as_mut() {
                                            if let Some(st) = m.stages.get_mut(i) {
                                                st.title = t;
                                            }
                                        }
                                        ed.mark_dirty(now);
                                    }
                                    if out.submitted
                                        || (self.focus != Some(FOCUS_STAGE)
                                            && !ui.input.left_pressed)
                                    {
                                        // Keep editing while focused; Enter commits.
                                        if out.submitted {
                                            ed.stage_edit = None;
                                        }
                                    }
                                } else {
                                    let title = if stage.title.trim().is_empty() {
                                        "(untitled stage)".to_string()
                                    } else {
                                        stage.title.clone()
                                    };
                                    let shown =
                                        ui.truncate(FontKind::Body, 13, &title, title_rect.w - 8.0);
                                    let hit = title_rect;
                                    let hovered = hit.contains(ui.input.mouse);
                                    if hovered {
                                        draw_rectangle(
                                            hit.x,
                                            hit.y + 2.0,
                                            hit.w,
                                            hit.h - 4.0,
                                            with_alpha(C_PANEL_3, 0.7),
                                        );
                                        ui.hover_hand = true;
                                    }
                                    ui.text(
                                        FontKind::Body,
                                        13,
                                        if stage.done { C_MUTED } else { C_TEXT },
                                        hit.x + 5.0,
                                        hit.y + 2.0,
                                        &shown,
                                    );
                                    if hovered && ui.input.left_pressed && !ui.click_consumed {
                                        ui.click_consumed = true;
                                        ui.click_this_frame = true;
                                        start_edit = Some(i);
                                    }
                                }
                                if ui.icon_button(
                                    Rect::new(x0 + view_w - 19.0, y + 1.0, 18.0, 18.0),
                                    "trash",
                                    BtnStyle::Ghost,
                                    true,
                                ) {
                                    removed = Some(i);
                                }
                            }
                        }
                        if let Some(i) = toggled {
                            if let Some(m) = ed.draft.mission.as_mut() {
                                if let Some(st) = m.stages.get_mut(i) {
                                    st.done = !st.done;
                                }
                            }
                            ed.mark_dirty(now);
                            self.play(Sfx::Select);
                        }
                        if let Some(i) = removed {
                            if let Some(m) = ed.draft.mission.as_mut() {
                                if i < m.stages.len() {
                                    m.stages.remove(i);
                                }
                            }
                            if let Some((idx, _)) = &ed.stage_edit {
                                if *idx == i {
                                    ed.stage_edit = None;
                                    self.focus = None;
                                }
                            }
                            ed.mark_dirty(now);
                        }
                        if let Some(i) = start_edit {
                            let title = ed
                                .draft
                                .mission
                                .as_ref()
                                .and_then(|m| m.stages.get(i))
                                .map(|s| s.title.clone())
                                .unwrap_or_default();
                            ed.stage_edit = Some((i, TextEdit::single().with_text(&title)));
                            self.focus = Some(FOCUS_STAGE);
                            ed.stage_edit.as_mut().unwrap().1.blink = 0.0;
                        }
                        if let Some(y) = cur.row(22.0, 6.0) {
                            if ui.button(
                                Rect::new(x0, y, 108.0, 22.0),
                                "Add stage",
                                Some("plus"),
                                BtnStyle::Normal,
                                true,
                            ) {
                                let idx = {
                                    if let Some(m) = ed.draft.mission.as_mut() {
                                        m.stages.push(MissionStage {
                                            title: "New stage".to_string(),
                                            done: false,
                                        });
                                        m.stages.len() - 1
                                    } else {
                                        0
                                    }
                                };
                                ed.stage_edit =
                                    Some((idx, TextEdit::single().with_text("New stage")));
                                self.focus = Some(FOCUS_STAGE);
                                ed.mark_dirty(now);
                            }
                        }
                    }
                    _ => {}
                }

                if let Some(err) = &ed.field_error {
                    if let Some(y) = cur.row(14.0, 4.0) {
                        let shown = ui.truncate(FontKind::Label, 9, err, view_w);
                        ui.text(FontKind::Label, 9, C_RED, lx, y + 2.0, &shown);
                    }
                }

                // --- Attachments ---------------------------------------------
                if let Some(y) = cur.row(3.0, 6.0) {
                    ui.divider(lx, y, view_w);
                }
                if let Some(y) = cur.row(14.0, 2.0) {
                    ui.text(FontKind::Label, 9, C_MUTED, lx, y + 2.0, "Attachments");
                }
                let atts = ed.draft.attachments.clone();
                let mut rm_att: Option<String> = None;
                for att in &atts {
                    if let Some(y) = cur.row(18.0, 2.0) {
                        ui.icon("attachment", lx, y + 2.0, 13.0, C_CYAN);
                        let label = format!("{} ({})", att.filename, fmt_bytes(att.size));
                        let shown = ui.truncate(FontKind::Label, 9, &label, view_w - 40.0);
                        ui.text(FontKind::Label, 9, C_TEXT, lx + 16.0, y + 4.0, &shown);
                        if ui.icon_button(
                            Rect::new(x0 + view_w - 19.0, y, 18.0, 18.0),
                            "trash",
                            BtnStyle::Ghost,
                            true,
                        ) {
                            rm_att = Some(att.stored_name.clone());
                        }
                    }
                }
                if let Some(stored) = rm_att {
                    action = Some(EditorAction::RemoveAttachment(stored));
                }
                let mut attach_now = false;
                if let Some(y) = cur.row(20.0, 6.0) {
                    let f = Rect::new(lx, y, view_w - 60.0, 20.0);
                    let out = text_field(
                        ui,
                        &mut ed.attach_edit,
                        &mut self.focus,
                        FOCUS_ATTACH,
                        f,
                        "/path/to/file.png",
                        &field_style,
                        true,
                    );
                    if ui.button(
                        Rect::new(f.x + f.w + 4.0, y, 56.0, 20.0),
                        "Attach",
                        None,
                        BtnStyle::Normal,
                        true,
                    ) {
                        attach_now = true;
                    }
                    if out.submitted {
                        attach_now = true;
                    }
                }
                if attach_now {
                    let path = ed.attach_edit.text.trim().to_string();
                    if path.is_empty() {
                        ed.field_error = Some("Attachment path is empty".to_string());
                    } else {
                        action = Some(EditorAction::AddAttachment(path));
                    }
                }

                // --- Backlinks ------------------------------------------------
                if let Some(y) = cur.row(3.0, 6.0) {
                    ui.divider(lx, y, view_w);
                }
                if let Some(y) = cur.row(14.0, 2.0) {
                    ui.text(FontKind::Label, 9, C_MUTED, lx, y + 2.0, "Backlinks");
                }
                if backlinks.is_empty() {
                    if let Some(y) = cur.row(16.0, 4.0) {
                        ui.text(FontKind::Body, 13, C_DIM, lx, y + 1.0, "No backlinks yet");
                    }
                } else {
                    let mut open_bl: Option<Uuid> = None;
                    for (bid, title) in &backlinks {
                        if let Some(y) = cur.row(20.0, 2.0) {
                            if ui.button(
                                Rect::new(lx, y, view_w, 20.0),
                                title,
                                Some("link"),
                                BtnStyle::Ghost,
                                true,
                            ) {
                                open_bl = Some(*bid);
                            }
                        }
                    }
                    if let Some(bid) = open_bl {
                        action = Some(EditorAction::OpenDoc(bid));
                    }
                }

                // --- Delete ---------------------------------------------------
                cur.y += 6.0;
                if let Some(y) = cur.row(24.0, 8.0) {
                    if ui.button(
                        Rect::new(lx, y, view_w, 24.0),
                        "Move to trash",
                        Some("trash"),
                        BtnStyle::Danger,
                        true,
                    ) {
                        action = Some(EditorAction::Delete);
                    }
                }

                ed.details_height = cur.y - content.y + 12.0;
                let new_max = (ed.details_height - content.h).max(0.0);
                if ed.scroll_details > new_max {
                    ed.scroll_details = new_max;
                }
                ui.scrollbar(
                    Rect::new(content.x + content.w - 4.0, content.y, 4.0, content.h),
                    ed.details_height,
                    content.h,
                    ed.scroll_details,
                );
            }
        }

        // Status / error line at the bottom of the editor.
        let status_y = rect.y + 377.0;
        let status_rect = Rect::new(inner_x, status_y, inner_w, 17.0);
        if let Some(err) = &ed.error {
            draw_rectangle(
                status_rect.x,
                status_rect.y,
                status_rect.w,
                status_rect.h,
                with_alpha(C_RED_DARK_BG, 0.85),
            );
            let shown = ui.truncate(FontKind::Label, 9, err, inner_w - 6.0);
            ui.text(
                FontKind::Label,
                9,
                C_RED,
                status_rect.x + 3.0,
                status_rect.y + 4.0,
                &shown,
            );
        } else if let Some(err) = &ed.field_error {
            let shown = ui.truncate(FontKind::Label, 9, err, inner_w - 6.0);
            ui.text(
                FontKind::Label,
                9,
                C_RED,
                status_rect.x + 3.0,
                status_rect.y + 4.0,
                &shown,
            );
        } else {
            let (label, color) = if ed.dirty {
                ("Unsaved...", C_PEACH)
            } else {
                (ed.saved_label.as_str(), C_MUTED)
            };
            ui.text(
                FontKind::Label,
                9,
                color,
                status_rect.x + 3.0,
                status_rect.y + 4.0,
                label,
            );
            let id_short = ed.id.to_string()[..8].to_string();
            ui.text_right(
                FontKind::Label,
                8,
                C_DIM,
                status_rect.x + status_rect.w - 3.0,
                status_rect.y + 4.0,
                &id_short,
            );
        }
        // Word count on the right when clean.
        if ed.error.is_none() && ed.field_error.is_none() {
            let words = ed.draft.body.split_whitespace().count();
            ui.text_right(
                FontKind::Label,
                8,
                C_DIM,
                status_rect.x + status_rect.w - 62.0,
                status_rect.y + 4.0,
                &format!("{words}w"),
            );
        }

        self.editor = Some(ed);
        if let Some(act) = action {
            self.create_editor_action(act, ui);
        }
    }
}

const C_RED_DARK_BG: Color = Color::from_hex(0x3a1220);

/// Re-parse both event time fields and apply them to the draft when valid.
fn apply_event_fields(ed: &mut EditorState, now: f32) {
    let Some(ev) = ed.draft.event.as_ref() else {
        return;
    };
    let all_day = ev.all_day;
    let s_txt = ed.ev_start_edit.text.clone();
    let e_txt = ed.ev_end_edit.text.clone();
    let parsed = match (
        parse_event_time(&s_txt, all_day),
        parse_event_time(&e_txt, all_day),
    ) {
        (Ok(s), Ok(e)) => Ok((s, e)),
        (Err(e), _) | (_, Err(e)) => Err(e),
    };
    match parsed {
        Ok((s, e)) => match validate_event_range(s, e, all_day) {
            Ok(()) => {
                if let Some(ev) = ed.draft.event.as_mut() {
                    ev.start = s;
                    ev.end = e;
                }
                ed.field_error = None;
                ed.mark_dirty(now);
            }
            Err(msg) => ed.field_error = Some(msg),
        },
        Err(msg) => ed.field_error = Some(msg),
    }
}

/// Create an event document for `date` from 09:00 to 10:00 local time.
pub fn new_event_draft(date: NaiveDate, title: &str) -> Document {
    let mut doc = Document::new(DocType::Event, title);
    doc.event = Some(EventData {
        start: local_datetime_to_utc(date, 9, 0),
        end: local_datetime_to_utc(date, 10, 0),
        all_day: false,
        location: None,
        reminders: Vec::new(),
        recurrence: None,
    });
    doc
}

/// Ensure the unused-import lints stay quiet for items only used in tests or
/// feature branches.
#[allow(clippy::type_complexity)]
pub fn _type_anchors() -> (fn() -> chrono::DateTime<Utc>, fn() -> Uuid) {
    (Utc::now, Uuid::nil)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_app;
    use crate::format::date_to_utc_midnight;
    use quazar_core::Universe;

    fn sample_doc() -> Document {
        let mut d = Document::new(DocType::Note, "Sample note");
        d.body = "# Title\n\n- [ ] one\n".to_string();
        d.tags = vec!["a".into(), "b".into()];
        d
    }

    #[test]
    fn editor_state_initializes_buffers() {
        let d = sample_doc();
        let ed = EditorState::new(d.clone(), 0.0);
        assert_eq!(ed.id, d.id);
        assert_eq!(ed.title_edit.text, "Sample note");
        assert_eq!(ed.body_edit.text, d.body);
        assert_eq!(ed.tags_edit.text, "a, b");
        assert!(!ed.dirty);
        assert_eq!(ed.tab, EditorTab::Write);
        assert!(!ed.preview);
    }

    #[test]
    fn type_conversion_clears_stale_fields_and_inits_defaults() {
        let mut d = sample_doc();
        d.daily_date = Some(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap());
        convert_draft_type(&mut d, DocType::Task);
        assert_eq!(d.doc_type, DocType::Task);
        assert!(d.task.is_some());
        assert!(d.event.is_none() && d.project.is_none() && d.mission.is_none());
        assert!(d.daily_date.is_none());
        assert_eq!(d.title, "Sample note", "existing title is kept");

        convert_draft_type(&mut d, DocType::Event);
        assert!(d.task.is_none());
        assert!(d.event.is_some());

        convert_draft_type(&mut d, DocType::Project);
        assert!(d.project.is_some());
        assert!(d.event.is_none());
        convert_draft_type(&mut d, DocType::Mission);
        assert!(d.mission.is_some());
        assert!(d.project.is_none());
        convert_draft_type(&mut d, DocType::Journal);
        assert!(d.mission.is_none());
        assert_eq!(d.doc_type, DocType::Journal);

        // Empty title gets the new type default.
        let mut empty = Document::new(DocType::Note, "x");
        empty.title.clear();
        convert_draft_type(&mut empty, DocType::List);
        assert_eq!(empty.title, DocType::List.default_title());
    }

    #[test]
    fn tags_and_cycles() {
        assert_eq!(
            parse_tags(" one, two ,#three,, "),
            vec!["one", "two", "three"]
        );
        assert!(parse_tags(" , ").is_empty());
        assert_eq!(
            cycled(&STATUS_ORDER, TaskStatus::Todo, 1),
            TaskStatus::InProgress
        );
        assert_eq!(
            cycled(&STATUS_ORDER, TaskStatus::Todo, -1),
            TaskStatus::Cancelled
        );
        assert_eq!(cycled(&PRIORITY_ORDER, Priority::Urgent, 1), Priority::None);
        assert_eq!(
            cycled(&FREQ_ORDER, RecurrenceFreq::Weekly, 2),
            RecurrenceFreq::Yearly
        );
        assert_eq!(cycled_u32(&INTERVALS, 1, -1), 52);
        assert_eq!(cycled_u32(&INTERVALS, 52, 1), 1);
    }

    #[test]
    fn event_field_parsing_and_all_day_roundtrip() {
        let mut doc = new_event_draft(NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(), "Party");
        let mut ed = EditorState::new(doc.clone(), 0.0);
        assert_eq!(ed.ev_start_edit.text, "2026-12-26 09:00");
        assert_eq!(ed.ev_end_edit.text, "2026-12-26 10:00");

        // Make invalid: end before start -> error, draft unchanged.
        ed.ev_end_edit.set_text("2026-12-26 08:00");
        apply_event_fields(&mut ed, 1.0);
        assert!(ed.field_error.is_some());
        assert!(!ed.dirty);
        assert_eq!(
            ed.draft.event.as_ref().unwrap().start,
            doc.event.as_ref().unwrap().start
        );

        // Fix it.
        ed.ev_end_edit.set_text("2026-12-26 11:30");
        apply_event_fields(&mut ed, 1.0);
        assert!(ed.field_error.is_none());
        assert!(ed.dirty);
        let ev = ed.draft.event.as_ref().unwrap();
        assert_eq!(
            ev.start,
            local_datetime_to_utc(NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(), 9, 0)
        );
        assert_eq!(
            ev.end,
            local_datetime_to_utc(NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(), 11, 30)
        );

        // All-day conversion uses UTC midnight and inclusive end dates.
        doc.event.as_mut().unwrap().all_day = true;
        doc.event.as_mut().unwrap().start =
            date_to_utc_midnight(NaiveDate::from_ymd_opt(2026, 12, 26).unwrap());
        doc.event.as_mut().unwrap().end =
            date_to_utc_midnight(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap());
        let ed2 = EditorState::new(doc, 0.0);
        assert_eq!(ed2.ev_start_edit.text, "2026-12-26");
        assert_eq!(ed2.ev_end_edit.text, "2026-12-27");
    }

    #[test]
    fn doc_icons_exist_for_every_type() {
        let mut names = std::collections::HashSet::new();
        for t in DocType::ALL {
            assert!(names.insert(doc_icon(t)));
        }
        assert_eq!(DocType::ALL.len(), 11);
    }

    #[test]
    fn empty_title_autosave_keeps_the_title_field_empty_while_editing() {
        let doc = Document::new(DocType::Project, "Untitled project");
        let mut ed = EditorState::new(doc, 0.0);
        // User clears the title and autosave fires while the field is active.
        ed.title_edit.clear();
        ed.draft.title.clear();
        ed.mark_dirty(1.0);
        let saved_title = DocType::Project.default_title();
        ed.apply_save_sync(saved_title, Utc::now(), true);
        assert_eq!(ed.title_edit.text, "", "empty field must stay empty");
        assert_eq!(ed.draft.title, "", "draft keeps the in-progress title");
        assert!(!ed.dirty, "autosave completed; no loop");
        assert_eq!(ed.snapshot.title, "");
        assert_eq!(ed.snapshot, ed.draft);

        // Typing a custom title later persists it normally.
        assert!(ed.title_edit.insert_str("Mars Base"));
        ed.draft.title = ed.title_edit.text.clone();
        ed.mark_dirty(2.0);
        ed.apply_save_sync("Mars Base", Utc::now(), true);
        assert_eq!(ed.title_edit.text, "Mars Base");
        assert_eq!(ed.draft.title, "Mars Base");
        assert_eq!(ed.snapshot.title, "Mars Base");
        assert!(!ed.dirty);
    }

    #[test]
    fn blur_and_close_normalize_an_empty_title_to_the_default() {
        let mut ed = EditorState::new(Document::new(DocType::Project, "x"), 0.0);
        ed.title_edit.clear();
        ed.draft.title.clear();
        // Blur (not active): normalization fills the default + marks changed.
        assert!(ed.normalize_title_buffer());
        assert_eq!(ed.title_edit.text, "Untitled project");
        assert_eq!(ed.draft.title, "Untitled project");
        assert!(!ed.normalize_title_buffer(), "second call is a no-op");

        // Whitespace-only title also normalizes; surrounding spaces trim.
        ed.title_edit.set_text("   ");
        ed.draft.title = "   ".to_string();
        assert!(ed.normalize_title_buffer());
        assert_eq!(ed.title_edit.text, "Untitled project");
        assert_eq!(ed.draft.title, "Untitled project");

        ed.title_edit.set_text("  My Planet  ");
        ed.draft.title = "  My Planet  ".to_string();
        assert!(ed.normalize_title_buffer());
        assert_eq!(ed.title_edit.text, "My Planet");
        assert_eq!(ed.draft.title, "My Planet");

        // Post-save when NOT active mirrors the normalized default into the
        // UI even if the draft was still empty (close/exit path).
        let mut ed = EditorState::new(Document::new(DocType::Task, "Untitled task"), 0.0);
        ed.title_edit.clear();
        ed.draft.title.clear();
        ed.apply_save_sync("Untitled task", Utc::now(), false);
        assert_eq!(ed.title_edit.text, "Untitled task");
        assert_eq!(ed.draft.title, "Untitled task");
        assert_eq!(ed.snapshot.title, "Untitled task");
        assert!(!ed.dirty);
    }

    #[test]
    fn new_document_focus_flag_selects_all_title_once() {
        let doc = Document::new(DocType::Project, "Untitled project");
        let mut ed = EditorState::new_focused(doc.clone(), 0.0);
        assert!(ed.focus_title_on_open);
        assert!(ed.take_pending_title_focus(), "flag triggers focus");
        assert!(!ed.focus_title_on_open, "flag is consumed");
        assert_eq!(
            ed.title_edit.selection(),
            Some((0, "Untitled project".len())),
            "whole default title is selected"
        );
        // First typed character replaces the default.
        assert!(ed.title_edit.insert_char('M'));
        assert_eq!(ed.title_edit.text, "M");

        // Second call does nothing and existing docs never steal focus.
        assert!(!ed.take_pending_title_focus());
        let mut existing = EditorState::new(doc, 0.0);
        assert!(!existing.take_pending_title_focus());
        assert_eq!(existing.title_edit.selection(), None);
    }

    #[test]
    fn apply_save_sync_trims_when_not_active_and_keeps_active_draft() {
        let mut ed = EditorState::new(Document::new(DocType::Note, "Note"), 0.0);
        ed.title_edit.set_text("Note ");
        ed.draft.title = "Note ".to_string();
        ed.mark_dirty(1.0);
        // Active: keep user's in-progress buffer untouched.
        ed.apply_save_sync("Note", Utc::now(), true);
        assert_eq!(ed.title_edit.text, "Note ");
        assert_eq!(ed.draft.title, "Note ");
        assert_eq!(ed.snapshot.title, "Note ");
        assert!(!ed.dirty);
        // Inactive: mirror the core's trimmed title.
        ed.apply_save_sync("Note", Utc::now(), false);
        assert_eq!(ed.title_edit.text, "Note");
        assert_eq!(ed.draft.title, "Note");
    }

    #[test]
    fn wikilink_open_mode_prefers_same_then_existing_then_new() {
        assert_eq!(wikilink_open_mode(true, true), WikilinkOpenMode::SameDoc);
        assert_eq!(wikilink_open_mode(false, true), WikilinkOpenMode::SameDoc);
        assert_eq!(wikilink_open_mode(true, false), WikilinkOpenMode::Existing);
        assert_eq!(wikilink_open_mode(false, false), WikilinkOpenMode::NewGhost);

        // Real Universe resolution: existing titles resolve before
        // create_ghost_doc creates anything; unknown titles do not.
        let tmp = tempfile::tempdir().unwrap();
        let mut universe = Universe::create(&tmp.path().join("u"), "Test", "gargantua").unwrap();
        let existing = universe.create_doc(DocType::Note, "Existing note").unwrap();
        let existed = universe.resolve_by_title("Existing note").is_some();
        assert!(existed);
        let target = universe.create_ghost_doc("Existing note").unwrap();
        assert_eq!(target, existing, "existing title is reused, no duplicate");
        assert_eq!(
            wikilink_open_mode(existed, false),
            WikilinkOpenMode::Existing
        );
        assert_eq!(universe.docs.len(), 1);

        let existed = universe.resolve_by_title("Brand new").is_some();
        assert!(!existed);
        let target = universe.create_ghost_doc("Brand new").unwrap();
        assert_ne!(target, existing);
        assert_eq!(
            wikilink_open_mode(existed, false),
            WikilinkOpenMode::NewGhost
        );
        assert_eq!(universe.docs.len(), 2);
    }

    #[test]
    fn following_wikilink_to_existing_doc_does_not_autofocus_title() {
        let (mut app, _tmp) = test_app();
        let source = app.universe.create_doc(DocType::Note, "Source").unwrap();
        let existing = app
            .universe
            .create_doc(DocType::Note, "Existing note")
            .unwrap();
        let doc = app.universe.get(source).cloned().unwrap();
        app.editor = Some(EditorState::new(doc, 0.0));

        app.follow_wikilink("Existing note");

        let ed = app.editor.as_ref().unwrap();
        assert_eq!(ed.id, existing);
        assert!(
            !ed.focus_title_on_open,
            "existing target must not autofocus its title"
        );
        assert_eq!(ed.title_edit.selection(), None);
        assert_eq!(app.universe.docs.len(), 2, "no ghost document created");

        // A wikilink that creates a new ghost opens with title focus/select
        // on the first draw.
        app.follow_wikilink("Brand new");
        let ed = app.editor.as_mut().unwrap();
        assert_ne!(ed.id, source);
        assert_ne!(ed.id, existing);
        assert!(ed.focus_title_on_open);
        assert_eq!(ed.title_edit.text, "Brand new");
        assert_eq!(ed.title_edit.selection(), None, "not selected until drawn");
        assert!(ed.take_pending_title_focus());
        assert_eq!(ed.title_edit.selection(), Some((0, "Brand new".len())));
        assert_eq!(app.universe.docs.len(), 3);

        // Linking back to the currently open doc switches to source view.
        app.editor.as_mut().unwrap().preview = true;
        app.follow_wikilink("Brand new");
        assert!(!app.editor.as_ref().unwrap().preview);
        assert_eq!(app.universe.docs.len(), 3);
    }
}
