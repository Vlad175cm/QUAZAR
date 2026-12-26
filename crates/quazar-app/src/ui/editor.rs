//! Floating glass document editor: title, type, Markdown source/preview with
//! autosave, structured metadata for every document type, attachments,
//! backlinks and quick actions.

use std::time::Instant;

use eframe::egui::{self, Color32, FontId, Margin, Pos2, RichText, Sense, Stroke, Vec2};
use quazar_core::{
    checklist_progress, DocType, Document, EventData, MissionData, MissionStage, Priority,
    ProjectStatus, Recurrence, RecurrenceFreq, Reminder, TaskData, TaskStatus,
};
use uuid::Uuid;

use crate::app::QuazarApp;
use crate::format;
use crate::layout;
use crate::markdown_view::{self, MdAction, PreviewShared};
use crate::theme::{self, Icon, DANGER, GOLD, MUTED, SUCCESS, TEXT};
use crate::ui::{editor_rect, ToastKind};

/// Working state of the open document editor.
pub struct EditorState {
    pub doc_id: Uuid,
    pub draft: Document,
    /// Copy of the last persisted document (dirty = `draft != saved`).
    pub saved: Document,
    pub dirty_since: Option<Instant>,
    pub save_error: Option<String>,
    /// Draft snapshot at the time the last save failed (blocks auto-retry
    /// until the user edits again).
    pub failed_snapshot: Option<Document>,
    pub preview: bool,
    pub opened_at: Instant,
    // Text buffers for structured fields.
    pub tags_text: String,
    pub due_text: String,
    pub due_error: Option<String>,
    pub scheduled_text: String,
    pub scheduled_error: Option<String>,
    pub event_start_text: String,
    pub event_end_text: String,
    pub event_error: Option<String>,
    pub location_text: String,
    pub until_text: String,
    pub until_error: Option<String>,
    pub new_reminder_at: String,
    pub new_reminder_msg: String,
    pub reminder_error: Option<String>,
    pub attachment_path: String,
    pub new_constellation: String,
    pub new_constellation_open: bool,
    pub title_focus_requested: bool,
    /// Force the Details & metadata section open on first render.
    pub details_open: bool,
}

impl EditorState {
    pub fn new(doc: &Document) -> Self {
        let mut ed = Self {
            doc_id: doc.id,
            draft: doc.clone(),
            saved: doc.clone(),
            dirty_since: None,
            save_error: None,
            failed_snapshot: None,
            preview: false,
            opened_at: Instant::now(),
            tags_text: String::new(),
            due_text: String::new(),
            due_error: None,
            scheduled_text: String::new(),
            scheduled_error: None,
            event_start_text: String::new(),
            event_end_text: String::new(),
            event_error: None,
            location_text: String::new(),
            until_text: String::new(),
            until_error: None,
            new_reminder_at: String::new(),
            new_reminder_msg: String::new(),
            reminder_error: None,
            attachment_path: String::new(),
            new_constellation: String::new(),
            new_constellation_open: false,
            title_focus_requested: false,
            details_open: false,
        };
        ed.sync_buffers();
        ed
    }

    /// Refresh all text buffers from the draft and clear their validation errors.
    pub fn sync_buffers(&mut self) {
        self.tags_text = self.draft.tags.join(", ");
        self.due_text = self
            .draft
            .task
            .as_ref()
            .and_then(|t| t.due)
            .map(format::utc_to_input_datetime)
            .unwrap_or_default();
        self.scheduled_text = self
            .draft
            .task
            .as_ref()
            .and_then(|t| t.scheduled_date)
            .map(format::date_to_input)
            .unwrap_or_default();
        self.due_error = None;
        self.scheduled_error = None;
        if let Some(ev) = &self.draft.event {
            if ev.all_day {
                self.event_start_text = format::date_to_input(ev.start.date_naive());
                self.event_end_text = format::date_to_input(ev.end.date_naive());
            } else {
                self.event_start_text = format::utc_to_input_datetime(ev.start);
                self.event_end_text = format::utc_to_input_datetime(ev.end);
            }
            self.location_text = ev.location.clone().unwrap_or_default();
        } else {
            self.event_start_text.clear();
            self.event_end_text.clear();
            self.location_text.clear();
        }
        self.event_error = None;
        self.until_text = self
            .draft
            .task
            .as_ref()
            .and_then(|t| t.recurrence.as_ref())
            .or_else(|| {
                self.draft
                    .event
                    .as_ref()
                    .and_then(|e| e.recurrence.as_ref())
            })
            .and_then(|r| r.until)
            .map(format::date_to_input)
            .unwrap_or_default();
        self.until_error = None;
        self.reminder_error = None;
        self.new_reminder_at.clear();
        self.new_reminder_msg.clear();
    }

    /// Convert between document types, initializing structured defaults.
    pub fn apply_type_change(&mut self, new_type: DocType) {
        if new_type == self.draft.doc_type {
            return;
        }
        let mut fresh = Document::new(new_type, "");
        self.draft.doc_type = new_type;
        // Core queries task/event/project/mission data by field, not by
        // doc_type. Clear every structured field the new type does not own so
        // old reminders, recurrences, comets, pulses and project progress stop
        // firing after a conversion (e.g. Task -> Note).
        self.draft.task = None;
        self.draft.event = None;
        self.draft.project = None;
        self.draft.mission = None;
        if !matches!(new_type, DocType::Journal | DocType::Plan) {
            self.draft.daily_date = None;
        }
        // Initialize the new type's structured defaults from `Document::new`.
        match new_type {
            DocType::Task => self.draft.task = fresh.task.take(),
            DocType::Event => self.draft.event = fresh.event.take(),
            DocType::Project => self.draft.project = fresh.project.take(),
            DocType::Mission => self.draft.mission = fresh.mission.take(),
            _ => {}
        }
        self.sync_buffers();
    }
}

#[derive(Clone, Debug)]
enum EditorCmd {
    Close,
    Delete,
    SaveNow,
    AssignConstellation(Option<Uuid>),
    CreateConstellation(String),
    AddAttachment(String),
    RemoveAttachment(String),
    CompleteTask,
    CompleteProject,
    OpenDoc(Uuid),
    OpenWiki(String),
}

impl QuazarApp {
    pub(crate) fn draw_editor(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(mut ed) = self.editor.take() else {
            return;
        };
        let doc_id = ed.doc_id;
        let reduce = self.config.reduce_motion;

        // --- Autosave: dirty tracking, 0.5 s idle debounce ----------------
        if ed.draft == ed.saved {
            ed.dirty_since = None;
            ed.save_error = None;
            ed.failed_snapshot = None;
        } else if ed.dirty_since.is_none() {
            ed.dirty_since = Some(now);
        }
        let blocked_by_failure = ed.failed_snapshot.as_ref() == Some(&ed.draft);
        let due = ed
            .dirty_since
            .is_some_and(|t| now.saturating_duration_since(t).as_secs_f32() >= 0.5);
        if due && !blocked_by_failure && ed.draft != ed.saved {
            self.editor = Some(ed);
            let _ = self.save_editor_now();
            if let Some(e) = self.editor.take() {
                ed = e;
            } else {
                return;
            }
        }

        let mut cmds: Vec<EditorCmd> = Vec::new();
        // Files dropped anywhere on the window become attachments.
        let dropped: Vec<String> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.as_ref().map(|p| p.to_string_lossy().into_owned()))
                .collect()
        });
        for path in dropped {
            cmds.push(EditorCmd::AddAttachment(path));
        }

        let screen = ctx.screen_rect();
        let outer = editor_rect(screen);
        let alpha = theme::anim_alpha(now, ed.opened_at, reduce);
        let slide = if reduce { 0.0 } else { (1.0 - alpha) * 8.0 };

        let window = egui::Window::new("editor")
            .id(egui::Id::new("quazar-editor"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .fixed_pos(Pos2::new(outer.min.x, outer.min.y + slide))
            .fixed_size(outer.size())
            .frame(theme::glass_frame())
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                self.draw_editor_contents(ui, ctx, &mut ed, &mut cmds, now);
            });
        let _ = window;

        // Restore the editor (unless a command closed it) and run commands.
        if self.editor.is_none() {
            self.editor = Some(ed);
        }
        for cmd in cmds {
            match cmd {
                EditorCmd::Close => {
                    self.close_editor(ctx);
                    break;
                }
                EditorCmd::Delete => {
                    self.delete_open_doc(ctx);
                    break;
                }
                EditorCmd::SaveNow => {
                    if self.flush_editor() {
                        self.push_toast("Saved", ToastKind::Success);
                    } else {
                        self.push_toast("Could not save the document", ToastKind::Error);
                    }
                }
                EditorCmd::AssignConstellation(target) => {
                    self.assign_constellation_flow(doc_id, target);
                }
                EditorCmd::CreateConstellation(name) => {
                    if self
                        .create_constellation_flow(&name, "#9ecbff", Some(doc_id))
                        .is_some()
                    {
                        self.push_toast("Constellation created", ToastKind::Success);
                    }
                }
                EditorCmd::AddAttachment(path) => {
                    self.add_attachment_flow(doc_id, std::path::Path::new(&path));
                }
                EditorCmd::RemoveAttachment(stored) => {
                    self.remove_attachment_flow(doc_id, &stored);
                }
                EditorCmd::CompleteTask => self.complete_task_flow(doc_id),
                EditorCmd::CompleteProject => self.complete_project_flow(doc_id),
                EditorCmd::OpenDoc(target) => {
                    self.overlay = None;
                    self.open_doc_by_id(ctx, target);
                    break;
                }
                EditorCmd::OpenWiki(title) => {
                    self.open_wiki_flow(ctx, &title);
                    break;
                }
            }
        }
    }

    fn draw_editor_contents(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        ed: &mut EditorState,
        cmds: &mut Vec<EditorCmd>,
        now: Instant,
    ) {
        let type_color = format::linear_to_color32(layout::doc_color(ed.draft.doc_type));
        let _ = now;

        // ---- Header row 1: type badge + title + close --------------------
        ui.horizontal(|ui| {
            let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
            ui.painter()
                .circle_filled(dot_rect.center(), 5.0, type_color);
            ui.label(
                RichText::new(ed.draft.doc_type.label())
                    .color(type_color)
                    .strong()
                    .size(12.0),
            );
            ui.add_space(4.0);
            let title_edit = egui::TextEdit::singleline(&mut ed.draft.title)
                .font(FontId::proportional(21.0))
                .hint_text(ed.draft.doc_type.default_title())
                .frame(false)
                .desired_width((ui.available_width() - 36.0).max(120.0))
                .margin(Margin::symmetric(2, 4));
            let resp = ui.add(title_edit);
            if ed.title_focus_requested {
                resp.request_focus();
                ed.title_focus_requested = false;
            }
            if theme::icon_button(ui, Icon::Close, 26.0)
                .on_hover_text("Close (Esc)")
                .clicked()
            {
                cmds.push(EditorCmd::Close);
            }
        });

        // ---- Header row 2: type selector + toolbar + save state ----------
        ui.horizontal(|ui| {
            let mut new_type = ed.draft.doc_type;
            egui::ComboBox::from_id_salt("ed-type")
                .selected_text(ed.draft.doc_type.label())
                .width(118.0)
                .show_ui(ui, |ui| {
                    for t in DocType::ALL {
                        ui.selectable_value(&mut new_type, t, t.label());
                    }
                });
            if new_type != ed.draft.doc_type {
                ed.apply_type_change(new_type);
            }
            let toggle_text = if ed.preview { "Source" } else { "Preview" };
            if ui
                .add(theme::ghost_button(toggle_text))
                .on_hover_text("Toggle source / preview (Ctrl+E)")
                .clicked()
            {
                ed.preview = !ed.preview;
            }
            if ui
                .add(theme::ghost_button("Save"))
                .on_hover_text("Save now (Ctrl+S)")
                .clicked()
            {
                cmds.push(EditorCmd::SaveNow);
            }
            if ed.draft.doc_type == DocType::Task
                && ui
                    .add(theme::ghost_button("Add subtask"))
                    .on_hover_text("Append a checklist item")
                    .clicked()
            {
                if !ed.draft.body.is_empty() && !ed.draft.body.ends_with('\n') {
                    ed.draft.body.push('\n');
                }
                ed.draft.body.push_str("- [ ] ");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (text, color) = if ed.save_error.is_some() {
                    ("Save failed", DANGER)
                } else if ed.draft != ed.saved {
                    ("Saving…", GOLD)
                } else {
                    ("Saved", MUTED)
                };
                ui.label(RichText::new(text).color(color).size(12.0));
            });
        });

        // ---- Save error bar ----------------------------------------------
        if let Some(err) = ed.save_error.clone() {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(255, 107, 107, 26))
                .stroke(Stroke::new(1.0_f32, theme::with_alpha(DANGER, 0.6)))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(err).color(DANGER).size(12.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(theme::ghost_button("Retry")).clicked() {
                                cmds.push(EditorCmd::SaveNow);
                            }
                        });
                    });
                });
        }

        ui.add_space(4.0);

        // ---- Scrollable details + body -----------------------------------
        let avail_h = ui.available_height().max(120.0);
        egui::ScrollArea::vertical()
            .id_salt("editor-scroll")
            .auto_shrink([false, false])
            .max_height(avail_h)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let default_open = ed.details_open
                    || matches!(
                        ed.draft.doc_type,
                        DocType::Task | DocType::Event | DocType::Project | DocType::Mission
                    );
                egui::CollapsingHeader::new(
                    RichText::new("Details & metadata")
                        .color(GOLD)
                        .size(12.5)
                        .strong(),
                )
                .id_salt("ed-details")
                .default_open(default_open)
                .show(ui, |ui| {
                    self.draw_editor_metadata(ui, ed, cmds);
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);

                if ed.preview {
                    let (actions, body_now) = {
                        let body = ed.draft.body.clone();
                        let mut shared = PreviewShared {
                            ctx,
                            universe: &self.universe,
                            doc_id: ed.doc_id,
                            textures: &mut self.preview_textures,
                        };
                        let actions = markdown_view::render_markdown(ui, &body, &mut shared);
                        (actions, body)
                    };
                    let mut body = body_now;
                    for action in actions {
                        match action {
                            MdAction::OpenWiki(title) => cmds.push(EditorCmd::OpenWiki(title)),
                            MdAction::ToggleChecklist(idx) => {
                                if let Some(new_body) = format::toggle_checklist_item(&body, idx) {
                                    body = new_body;
                                }
                            }
                        }
                    }
                    ed.draft.body = body;
                } else {
                    ui.scope(|ui| {
                        ui.visuals_mut().extreme_bg_color = theme::input_fill();
                        ui.add(
                            egui::TextEdit::multiline(&mut ed.draft.body)
                                .font(FontId::monospace(13.5))
                                .desired_width(f32::INFINITY)
                                .desired_rows(24)
                                .hint_text("Write Markdown here…")
                                .margin(Margin::same(10)),
                        );
                    });
                }
                ui.add_space(8.0);
            });

        // ---- Footer bar ---------------------------------------------------
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let del = egui::Button::new(RichText::new("Delete").color(DANGER).size(12.5))
                .fill(Color32::from_rgba_unmultiplied(255, 107, 107, 16))
                .stroke(Stroke::new(1.0_f32, theme::with_alpha(DANGER, 0.45)))
                .corner_radius(egui::CornerRadius::same(8));
            if ui
                .add(del)
                .on_hover_text("Move this document to the trash")
                .clicked()
            {
                cmds.push(EditorCmd::Delete);
            }
            ui.label(
                RichText::new("Autosaves · Ctrl+E preview · Ctrl+S save · Esc close")
                    .color(MUTED)
                    .size(11.0),
            );
        });
    }

    fn draw_editor_metadata(
        &mut self,
        ui: &mut egui::Ui,
        ed: &mut EditorState,
        cmds: &mut Vec<EditorCmd>,
    ) {
        // ---- Common: tags, project, constellation ------------------------
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tags").color(MUTED).size(12.0));
            let resp = ui.add(
                egui::TextEdit::singleline(&mut ed.tags_text)
                    .hint_text("comma, separated")
                    .desired_width((ui.available_width() - 4.0).max(80.0)),
            );
            if resp.changed() {
                ed.draft.tags = ed
                    .tags_text
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
            }
        });

        // Project picker: None + all Project documents.
        let mut project_docs: Vec<(Uuid, String)> = self
            .universe
            .docs
            .iter()
            .filter(|d| d.doc_type == DocType::Project)
            .map(|d| (d.id, d.title.clone()))
            .collect();
        project_docs.sort_by_key(|a| a.1.to_lowercase());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Project").color(MUTED).size(12.0));
            let selected_title = ed
                .draft
                .project_id
                .and_then(|id| {
                    project_docs
                        .iter()
                        .find(|(pid, _)| *pid == id)
                        .map(|(_, t)| t.clone())
                })
                .unwrap_or_else(|| "None".to_string());
            egui::ComboBox::from_id_salt("ed-project")
                .selected_text(selected_title)
                .width(220.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut ed.draft.project_id, None, "None");
                    for (id, title) in &project_docs {
                        ui.selectable_value(&mut ed.draft.project_id, Some(*id), title);
                    }
                });
        });

        // Constellation picker: goes through core assign_constellation.
        let constellations = self.universe.meta.constellations.clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Constellation").color(MUTED).size(12.0));
            let selected_name = ed
                .draft
                .constellation_id
                .and_then(|id| {
                    constellations
                        .iter()
                        .find(|c| c.id == id)
                        .map(|c| c.name.clone())
                })
                .unwrap_or_else(|| "None".to_string());
            let mut choice: Option<Option<Uuid>> = None;
            let mut create_new = false;
            egui::ComboBox::from_id_salt("ed-constellation")
                .selected_text(selected_name)
                .width(180.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(ed.draft.constellation_id.is_none(), "None")
                        .clicked()
                    {
                        choice = Some(None);
                    }
                    for c in &constellations {
                        let selected = ed.draft.constellation_id == Some(c.id);
                        let dot = format::hex_to_color32(&c.color);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 3.5, dot);
                            if ui.selectable_label(selected, &c.name).clicked() {
                                choice = Some(Some(c.id));
                            }
                        });
                    }
                    if ui.selectable_label(false, "New constellation…").clicked() {
                        create_new = true;
                        ui.close_menu();
                    }
                });
            if let Some(target) = choice {
                if target != ed.draft.constellation_id {
                    cmds.push(EditorCmd::AssignConstellation(target));
                }
            }
            if create_new {
                ed.new_constellation_open = true;
            }
            if ed.new_constellation_open {
                ui.add(
                    egui::TextEdit::singleline(&mut ed.new_constellation)
                        .hint_text("Constellation name")
                        .desired_width(140.0),
                );
                if ui.add(theme::ghost_button("Create")).clicked() {
                    let name = ed.new_constellation.trim().to_string();
                    if !name.is_empty() {
                        cmds.push(EditorCmd::CreateConstellation(name));
                    }
                    ed.new_constellation.clear();
                    ed.new_constellation_open = false;
                }
                if ui.add(theme::ghost_button("Cancel")).clicked() {
                    ed.new_constellation_open = false;
                }
            }
        });

        // ---- Attachments --------------------------------------------------
        theme::section_heading(ui, "Attachments");
        if ed.draft.attachments.is_empty() {
            theme::hint_text(ui, "No attachments yet.");
        }
        let mut remove_att: Option<String> = None;
        for att in &ed.draft.attachments {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&att.filename).color(TEXT).size(12.5));
                ui.label(
                    RichText::new(format::fmt_bytes(att.size))
                        .color(MUTED)
                        .size(11.5),
                );
                if ui.add(theme::ghost_button("Remove")).clicked() {
                    remove_att = Some(att.stored_name.clone());
                }
            });
        }
        if let Some(stored) = remove_att {
            cmds.push(EditorCmd::RemoveAttachment(stored));
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut ed.attachment_path)
                    .hint_text("Path to a file (or drop files here)")
                    .desired_width((ui.available_width() - 72.0).max(120.0)),
            );
            if ui.add(theme::ghost_button("Attach")).clicked() {
                let path = ed.attachment_path.trim().to_string();
                if !path.is_empty() {
                    cmds.push(EditorCmd::AddAttachment(path));
                    ed.attachment_path.clear();
                }
            }
        });
        theme::hint_text(
            ui,
            "Allowed: png, jpg, jpeg, webp, gif, pdf, txt, md, csv, json — up to 25 MB.",
        );

        // ---- Backlinks / unresolved links --------------------------------
        let backlinks = self.universe.backlinks(ed.doc_id);
        if !backlinks.is_empty() {
            theme::section_heading(ui, "Backlinks");
            for id in backlinks {
                if let Some(doc) = self.universe.get(id) {
                    let link = ui.add(
                        egui::Label::new(
                            RichText::new(&doc.title).color(GOLD).underline().size(13.0),
                        )
                        .sense(Sense::click()),
                    );
                    if link.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if link.clicked() {
                        cmds.push(EditorCmd::OpenDoc(id));
                    }
                }
            }
        }
        let unresolved = self.universe.unresolved_links(ed.doc_id);
        if !unresolved.is_empty() {
            theme::hint_text(
                ui,
                &format!(
                    "Unresolved links: {} — click one in the preview to create it.",
                    unresolved.join(", ")
                ),
            );
        }

        // ---- Type-specific metadata --------------------------------------
        match ed.draft.doc_type {
            DocType::Task => {
                if ed.draft.task.is_none() {
                    ed.draft.task = Some(TaskData::default());
                }
                ui.separator();
                theme::section_heading(ui, "Task");
                let EditorState {
                    draft,
                    due_text,
                    due_error,
                    scheduled_text,
                    scheduled_error,
                    until_text,
                    until_error,
                    new_reminder_at,
                    new_reminder_msg,
                    reminder_error,
                    ..
                } = ed;
                let body_for_progress = draft.body.clone();
                if let Some(task) = draft.task.as_mut() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Status").color(MUTED).size(12.0));
                        egui::ComboBox::from_id_salt("ed-task-status")
                            .selected_text(match task.status {
                                TaskStatus::Todo => "Todo",
                                TaskStatus::InProgress => "In Progress",
                                TaskStatus::Done => "Done",
                                TaskStatus::Cancelled => "Cancelled",
                            })
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut task.status, TaskStatus::Todo, "Todo");
                                ui.selectable_value(
                                    &mut task.status,
                                    TaskStatus::InProgress,
                                    "In Progress",
                                );
                                ui.selectable_value(&mut task.status, TaskStatus::Done, "Done");
                                ui.selectable_value(
                                    &mut task.status,
                                    TaskStatus::Cancelled,
                                    "Cancelled",
                                );
                            });
                        ui.label(RichText::new("Priority").color(MUTED).size(12.0));
                        egui::ComboBox::from_id_salt("ed-task-priority")
                            .selected_text(task.priority.label())
                            .width(100.0)
                            .show_ui(ui, |ui| {
                                for p in [
                                    Priority::None,
                                    Priority::Low,
                                    Priority::Medium,
                                    Priority::High,
                                    Priority::Urgent,
                                ] {
                                    ui.selectable_value(&mut task.priority, p, p.label());
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Due").color(MUTED).size(12.0));
                        let resp = ui.add(
                            egui::TextEdit::singleline(due_text)
                                .hint_text("YYYY-MM-DD HH:MM")
                                .desired_width(160.0),
                        );
                        if resp.changed() {
                            let t = due_text.trim();
                            if t.is_empty() {
                                task.due = None;
                                *due_error = None;
                            } else {
                                match format::parse_local_datetime(t) {
                                    Ok(dt) => {
                                        task.due = Some(dt);
                                        *due_error = None;
                                    }
                                    Err(e) => *due_error = Some(e),
                                }
                            }
                        }
                        ui.label(RichText::new("Scheduled").color(MUTED).size(12.0));
                        let resp = ui.add(
                            egui::TextEdit::singleline(scheduled_text)
                                .hint_text("YYYY-MM-DD")
                                .desired_width(120.0),
                        );
                        if resp.changed() {
                            let t = scheduled_text.trim();
                            if t.is_empty() {
                                task.scheduled_date = None;
                                *scheduled_error = None;
                            } else {
                                match format::parse_local_date(t) {
                                    Ok(d) => {
                                        task.scheduled_date = Some(d);
                                        *scheduled_error = None;
                                    }
                                    Err(e) => *scheduled_error = Some(e),
                                }
                            }
                        }
                    });
                    if let Some(e) = due_error.as_ref() {
                        ui.label(RichText::new(format!("Due: {e}")).color(DANGER).size(11.0));
                    }
                    if let Some(e) = scheduled_error.as_ref() {
                        ui.label(
                            RichText::new(format!("Scheduled: {e}"))
                                .color(DANGER)
                                .size(11.0),
                        );
                    }
                    recurrence_ui(ui, &mut task.recurrence, until_text, until_error);
                    reminders_ui(
                        ui,
                        &mut task.reminders,
                        new_reminder_at,
                        new_reminder_msg,
                        reminder_error,
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if task.status.is_open() {
                            if ui.add(theme::primary_button("Complete task")).clicked() {
                                cmds.push(EditorCmd::CompleteTask);
                            }
                        } else {
                            ui.label(
                                RichText::new(format!("Status: {}", task.status.as_str()))
                                    .color(SUCCESS)
                                    .size(12.5),
                            );
                        }
                        let (done, total) = checklist_progress(&body_for_progress);
                        if total > 0 {
                            ui.label(
                                RichText::new(format!("Checklist: {done} / {total}"))
                                    .color(MUTED)
                                    .size(12.0),
                            );
                        }
                    });
                }
            }
            DocType::Event => {
                if ed.draft.event.is_none() {
                    ed.draft.event = Some(EventData::default());
                }
                ui.separator();
                theme::section_heading(ui, "Event");
                let EditorState {
                    draft,
                    event_start_text,
                    event_end_text,
                    event_error,
                    location_text,
                    until_text,
                    until_error,
                    new_reminder_at,
                    new_reminder_msg,
                    reminder_error,
                    ..
                } = ed;
                if let Some(ev) = draft.event.as_mut() {
                    let mut all_day = ev.all_day;
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut all_day, "All day").changed() {
                            if all_day {
                                // Core treats the all-day end date as inclusive:
                                // a same-day timed event maps to start == end date
                                // (one day), a multi-day event keeps its last
                                // local calendar day.
                                let (s, e) = format::convert_timed_to_all_day(ev.start, ev.end);
                                ev.all_day = true;
                                ev.start = s;
                                ev.end = e;
                                *event_start_text = format::date_to_input(s.date_naive());
                                *event_end_text = format::date_to_input(e.date_naive());
                            } else {
                                // Single-day all-day -> 09:00-10:00 local on that
                                // day; multi-day -> 09:00 first day .. 17:00 last day.
                                let (s, e) = format::convert_all_day_to_timed(ev.start, ev.end);
                                ev.all_day = false;
                                ev.start = s;
                                ev.end = e;
                                *event_start_text = format::utc_to_input_datetime(s);
                                *event_end_text = format::utc_to_input_datetime(e);
                            }
                            *event_error = None;
                        }
                        ui.label(RichText::new("Location").color(MUTED).size(12.0));
                        let resp = ui.add(
                            egui::TextEdit::singleline(location_text)
                                .hint_text("Optional")
                                .desired_width((ui.available_width() - 4.0).max(80.0)),
                        );
                        if resp.changed() {
                            let t = location_text.trim();
                            ev.location = if t.is_empty() {
                                None
                            } else {
                                Some(t.to_string())
                            };
                        }
                    });
                    let all_day = ev.all_day;
                    let hint = if all_day {
                        "YYYY-MM-DD"
                    } else {
                        "YYYY-MM-DD HH:MM"
                    };
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Start").color(MUTED).size(12.0));
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(event_start_text)
                                    .hint_text(hint)
                                    .desired_width(150.0),
                            )
                            .changed();
                        ui.label(RichText::new("End").color(MUTED).size(12.0));
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(event_end_text)
                                    .hint_text(hint)
                                    .desired_width(150.0),
                            )
                            .changed();
                    });
                    if changed {
                        let parse = |s: &str| -> Result<chrono::DateTime<chrono::Utc>, String> {
                            if all_day {
                                format::parse_local_date(s).map(format::date_to_utc_midnight)
                            } else {
                                format::parse_local_datetime(s)
                            }
                        };
                        match (parse(event_start_text), parse(event_end_text)) {
                            (Ok(s), Ok(e)) => {
                                // Timed: end > start. All-day: end_date >= start_date
                                // (start == end is a valid single day).
                                match format::validate_event_range(s, e, all_day) {
                                    Ok(()) => {
                                        ev.start = s;
                                        ev.end = e;
                                        *event_error = None;
                                    }
                                    Err(msg) => *event_error = Some(msg),
                                }
                            }
                            (Err(e), _) | (_, Err(e)) => {
                                *event_error = Some(e);
                            }
                        }
                    }
                    if let Some(e) = event_error.as_ref() {
                        ui.label(RichText::new(e).color(DANGER).size(11.5));
                    }
                    if ev.all_day {
                        theme::hint_text(
                            ui,
                            "All-day end date is inclusive (same start and end = one day).",
                        );
                    }
                    recurrence_ui(ui, &mut ev.recurrence, until_text, until_error);
                    reminders_ui(
                        ui,
                        &mut ev.reminders,
                        new_reminder_at,
                        new_reminder_msg,
                        reminder_error,
                    );
                }
            }
            DocType::Project => {
                if ed.draft.project.is_none() {
                    ed.draft.project = Some(quazar_core::ProjectData::default());
                }
                ui.separator();
                theme::section_heading(ui, "Project");
                let status = ed
                    .draft
                    .project
                    .as_ref()
                    .map(|p| p.status)
                    .unwrap_or(ProjectStatus::Active);
                let (done, total) = self.universe.project_progress(ed.doc_id);
                let frac = if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                };
                ui.label(
                    RichText::new(format!(
                        "Status: {}",
                        match status {
                            ProjectStatus::Active => "Active",
                            ProjectStatus::Completed => "Completed",
                        }
                    ))
                    .color(if status == ProjectStatus::Completed {
                        SUCCESS
                    } else {
                        TEXT
                    })
                    .size(12.5),
                );
                ui.add(
                    egui::ProgressBar::new(frac)
                        .desired_width(280.0)
                        .text(format!("{done} / {total} tasks done")),
                );
                if status != ProjectStatus::Completed {
                    if ui
                        .add(theme::primary_button("Mark project complete"))
                        .clicked()
                    {
                        cmds.push(EditorCmd::CompleteProject);
                    }
                } else {
                    ui.label(
                        RichText::new("This project is complete.")
                            .color(SUCCESS)
                            .size(12.5),
                    );
                }
            }
            DocType::Mission => {
                if ed.draft.mission.is_none() {
                    ed.draft.mission = Some(MissionData::default());
                }
                ui.separator();
                theme::section_heading(ui, "Mission stages");
                if let Some(mission) = ed.draft.mission.as_mut() {
                    let mut remove_stage: Option<usize> = None;
                    let mut i = 0;
                    while i < mission.stages.len() {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut mission.stages[i].done, "");
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut mission.stages[i].title)
                                    .hint_text("Stage title")
                                    .desired_width((ui.available_width() - 34.0).max(80.0)),
                            );
                            let _ = resp;
                            if ui
                                .add(theme::ghost_button("x"))
                                .on_hover_text("Remove stage")
                                .clicked()
                            {
                                remove_stage = Some(i);
                            }
                        });
                        i += 1;
                    }
                    if let Some(idx) = remove_stage {
                        mission.stages.remove(idx);
                    }
                    if ui.add(theme::ghost_button("+ Add stage")).clicked() {
                        mission.stages.push(MissionStage {
                            title: String::new(),
                            done: false,
                        });
                    }
                    let (done, total) = mission.progress_counts();
                    ui.add(
                        egui::ProgressBar::new(mission.progress())
                            .desired_width(280.0)
                            .text(format!("{done} / {total} stages")),
                    );
                }
            }
            _ => {}
        }

        // ---- Delete ------------------------------------------------------
        ui.add_space(8.0);
        let del = egui::Button::new(RichText::new("Move to trash").color(DANGER).size(12.5))
            .fill(Color32::from_rgba_unmultiplied(255, 107, 107, 16))
            .stroke(Stroke::new(1.0_f32, theme::with_alpha(DANGER, 0.45)))
            .corner_radius(egui::CornerRadius::same(8));
        if ui.add(del).clicked() {
            cmds.push(EditorCmd::Delete);
        }
    }
}

/// Recurrence controls shared by tasks and events.
fn recurrence_ui(
    ui: &mut egui::Ui,
    recurrence: &mut Option<Recurrence>,
    until_text: &mut String,
    until_error: &mut Option<String>,
) {
    let mut enabled = recurrence.is_some();
    if ui.checkbox(&mut enabled, "Repeat").changed() {
        if enabled {
            *recurrence = Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
            until_text.clear();
            *until_error = None;
        } else {
            *recurrence = None;
            until_text.clear();
            *until_error = None;
        }
    }
    if let Some(rec) = recurrence.as_mut() {
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("recurrence-freq")
                .selected_text(match rec.freq {
                    RecurrenceFreq::Daily => "Daily",
                    RecurrenceFreq::Weekly => "Weekly",
                    RecurrenceFreq::Monthly => "Monthly",
                    RecurrenceFreq::Yearly => "Yearly",
                })
                .width(100.0)
                .show_ui(ui, |ui| {
                    for f in [
                        RecurrenceFreq::Daily,
                        RecurrenceFreq::Weekly,
                        RecurrenceFreq::Monthly,
                        RecurrenceFreq::Yearly,
                    ] {
                        let label = match f {
                            RecurrenceFreq::Daily => "Daily",
                            RecurrenceFreq::Weekly => "Weekly",
                            RecurrenceFreq::Monthly => "Monthly",
                            RecurrenceFreq::Yearly => "Yearly",
                        };
                        ui.selectable_value(&mut rec.freq, f, label);
                    }
                });
            ui.label(RichText::new("every").color(MUTED).size(12.0));
            ui.add(egui::DragValue::new(&mut rec.interval).range(1..=999));
            ui.label(RichText::new("until").color(MUTED).size(12.0));
            let resp = ui.add(
                egui::TextEdit::singleline(until_text)
                    .hint_text("optional YYYY-MM-DD")
                    .desired_width(130.0),
            );
            if resp.changed() {
                let t = until_text.trim();
                if t.is_empty() {
                    rec.until = None;
                    *until_error = None;
                } else {
                    match format::parse_local_date(t) {
                        Ok(d) => {
                            rec.until = Some(d);
                            *until_error = None;
                        }
                        Err(e) => *until_error = Some(e),
                    }
                }
            }
        });
        if let Some(e) = until_error.as_ref() {
            ui.label(
                RichText::new(format!("Repeat until: {e}"))
                    .color(DANGER)
                    .size(11.0),
            );
        }
    }
}

/// Reminders list + add row shared by tasks and events.
fn reminders_ui(
    ui: &mut egui::Ui,
    reminders: &mut Vec<Reminder>,
    at_buf: &mut String,
    msg_buf: &mut String,
    error: &mut Option<String>,
) {
    theme::section_heading(ui, "Reminders");
    if reminders.is_empty() {
        theme::hint_text(ui, "No reminders.");
    }
    let mut remove: Option<usize> = None;
    for (i, rem) in reminders.iter().enumerate() {
        ui.horizontal(|ui| {
            let icon = if rem.fired { "·" } else { "•" };
            ui.label(RichText::new(icon).color(GOLD).size(13.0));
            ui.label(
                RichText::new(format::fmt_datetime_utc(rem.at))
                    .color(if rem.fired { MUTED } else { TEXT })
                    .size(12.5),
            );
            if let Some(m) = &rem.message {
                ui.label(RichText::new(m).color(MUTED).size(12.0));
            }
            if rem.fired {
                ui.label(RichText::new("fired").color(MUTED).size(11.0));
            }
            if ui.add(theme::ghost_button("Remove")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        if i < reminders.len() {
            reminders.remove(i);
        }
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(at_buf)
                .hint_text("YYYY-MM-DD HH:MM")
                .desired_width(150.0),
        );
        ui.add(
            egui::TextEdit::singleline(msg_buf)
                .hint_text("Message (optional)")
                .desired_width(160.0),
        );
        if ui.add(theme::ghost_button("Add reminder")).clicked() {
            match format::parse_local_datetime(at_buf) {
                Ok(at) => {
                    let msg = msg_buf.trim();
                    reminders.push(Reminder {
                        at,
                        message: if msg.is_empty() {
                            None
                        } else {
                            Some(msg.to_string())
                        },
                        fired: false,
                    });
                    at_buf.clear();
                    msg_buf.clear();
                    *error = None;
                }
                Err(e) => *error = Some(e),
            }
        }
    });
    if let Some(e) = error.as_ref() {
        ui.label(
            RichText::new(format!("Reminder: {e}"))
                .color(DANGER)
                .size(11.0),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use quazar_core::{MissionStage, Reminder};

    fn task_doc() -> Document {
        let mut doc = Document::new(DocType::Task, "Task");
        if let Some(task) = doc.task.as_mut() {
            task.reminders.push(Reminder {
                at: Utc::now(),
                message: Some("ping".into()),
                fired: false,
            });
            task.recurrence = Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
        }
        doc
    }

    #[test]
    fn type_change_task_to_note_clears_task_data() {
        let mut ed = EditorState::new(&task_doc());
        assert!(ed.draft.task.is_some());
        ed.apply_type_change(DocType::Note);
        assert_eq!(ed.draft.doc_type, DocType::Note);
        assert!(
            ed.draft.task.is_none(),
            "task data must be cleared for Note"
        );
        assert!(ed.draft.event.is_none());
        assert!(ed.draft.project.is_none());
        assert!(ed.draft.mission.is_none());
    }

    #[test]
    fn type_change_event_to_note_clears_event_data() {
        let mut doc = Document::new(DocType::Event, "Event");
        doc.event.as_mut().unwrap().all_day = true;
        let mut ed = EditorState::new(&doc);
        assert!(ed.draft.event.is_some());
        ed.apply_type_change(DocType::Note);
        assert!(
            ed.draft.event.is_none(),
            "event data must be cleared for Note"
        );
        assert!(ed.draft.task.is_none());
    }

    #[test]
    fn type_change_note_to_event_initializes_event_defaults() {
        let doc = Document::new(DocType::Note, "Note");
        let mut ed = EditorState::new(&doc);
        ed.apply_type_change(DocType::Event);
        assert_eq!(ed.draft.doc_type, DocType::Event);
        assert!(ed.draft.event.is_some(), "Event must get default EventData");
        assert!(ed.draft.task.is_none());
        assert!(ed.draft.project.is_none());
        assert!(ed.draft.mission.is_none());
        assert!(!ed.event_start_text.is_empty());
        assert!(!ed.event_end_text.is_empty());
    }

    #[test]
    fn type_change_task_to_event_replaces_task_with_event() {
        let mut ed = EditorState::new(&task_doc());
        ed.apply_type_change(DocType::Event);
        assert!(ed.draft.task.is_none());
        assert!(ed.draft.event.is_some());
    }

    #[test]
    fn type_change_project_and_mission_to_note_clear_structured_data() {
        let mut project = Document::new(DocType::Project, "Project");
        project.project.as_mut().unwrap().status = quazar_core::ProjectStatus::Completed;
        let mut ed = EditorState::new(&project);
        assert!(ed.draft.project.is_some());
        ed.apply_type_change(DocType::Note);
        assert!(ed.draft.project.is_none());

        let mut mission = Document::new(DocType::Mission, "Mission");
        mission.mission.as_mut().unwrap().stages.push(MissionStage {
            title: "Stage".into(),
            done: false,
        });
        let mut ed = EditorState::new(&mission);
        assert!(ed.draft.mission.is_some());
        ed.apply_type_change(DocType::Note);
        assert!(ed.draft.mission.is_none());
    }

    #[test]
    fn type_change_clears_daily_date_except_for_journal_and_plan() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let mut journal = Document::new(DocType::Journal, "Journal");
        journal.daily_date = Some(date);
        let mut ed = EditorState::new(&journal);
        ed.apply_type_change(DocType::Plan);
        assert_eq!(
            ed.draft.daily_date,
            Some(date),
            "Journal -> Plan keeps daily_date"
        );
        ed.apply_type_change(DocType::Note);
        assert_eq!(
            ed.draft.daily_date, None,
            "Journal/Plan -> Note clears daily_date"
        );
    }
}
