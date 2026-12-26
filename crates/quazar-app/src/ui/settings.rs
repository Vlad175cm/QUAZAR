//! Settings window: General, Audio, Security & Lock, Data, Constellations, About.
//! Every change applies immediately and is saved to `config.toml`.

use std::time::Instant;

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Pos2, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use quazar_core::{AppConfig, BackupInfo, Paths, TrashItem};

use crate::app::QuazarApp;
use crate::audio::Sfx;
use crate::format;
use crate::theme::{self, GOLD, MUTED, SUCCESS, TEXT};
use crate::ui::{centered_x, glass_window, Overlay, SettingsTab, ToastKind};

#[derive(Clone, Debug)]
pub struct SettingsState {
    pub tab: SettingsTab,
    pub current_pw: String,
    pub new_pw: String,
    pub confirm_pw: String,
    pub pw_error: Option<String>,
    pub pw_info: Option<String>,
    pub import_path: String,
    pub export_path: String,
    pub data_msg: Option<(String, bool)>,
    pub backups: Vec<BackupInfo>,
    pub trash: Vec<TrashItem>,
    pub data_loaded: bool,
    pub new_constellation_name: String,
    pub new_constellation_color: String,
    pub constellation_error: Option<String>,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            tab: SettingsTab::General,
            current_pw: String::new(),
            new_pw: String::new(),
            confirm_pw: String::new(),
            pw_error: None,
            pw_info: None,
            import_path: String::new(),
            export_path: String::new(),
            data_msg: None,
            backups: Vec::new(),
            trash: Vec::new(),
            data_loaded: false,
            new_constellation_name: String::new(),
            new_constellation_color: "#9ecbff".to_string(),
            constellation_error: None,
        }
    }
}

/// True when the idle-lock ComboBox changed the stored timeout compared to
/// the value read before the ComboBox was drawn. The Settings UI uses this to
/// mark the config dirty and persist it on the same code path as the test.
pub(crate) fn idle_lock_choice_changed(before: u32, after: u32) -> bool {
    before != after
}

/// Password change requested from Settings → Security & Lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PasswordAction {
    SetOrChange {
        current: String,
        new: String,
        confirm: String,
    },
    Remove {
        current: String,
    },
}

/// Validate and persist a password change atomically: hash/clear on a clone,
/// save it to disk, and only commit to `config` when the write succeeded. On
/// any error (validation or `config.save`) the original `config` — including
/// the active Argon2 hash — is left untouched.
pub(crate) fn apply_password_action(
    config: &mut AppConfig,
    paths: &Paths,
    action: PasswordAction,
) -> Result<String, String> {
    let had_password = config.has_password();
    let mut next = config.clone();
    let info = match action {
        PasswordAction::SetOrChange {
            current,
            new,
            confirm,
        } => {
            if had_password && !config.verify_password(&current) {
                return Err("Current password is incorrect".to_string());
            }
            if new.is_empty() || new.trim().is_empty() {
                return Err("Password must not be empty".to_string());
            }
            if new != confirm {
                return Err("Passwords do not match".to_string());
            }
            next.set_password(&new).map_err(|e| e.to_string())?;
            if had_password {
                "Password changed.".to_string()
            } else {
                "Password set. The current session stays unlocked.".to_string()
            }
        }
        PasswordAction::Remove { current } => {
            if !had_password {
                return Err("No password is set.".to_string());
            }
            if !config.verify_password(&current) {
                return Err("Current password is incorrect".to_string());
            }
            next.clear_password();
            "Password removed. Lock screen disabled.".to_string()
        }
    };
    next.save(paths)
        .map_err(|e| format!("Could not save config: {e}"))?;
    *config = next;
    Ok(info)
}

impl QuazarApp {
    pub(crate) fn draw_settings(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(Overlay::Settings(_)) = self.overlay else {
            return;
        };
        let screen = ctx.screen_rect();
        let outer_w = 760.0;
        let alpha = theme::anim_alpha(now, self.ui_opened_at, self.config.reduce_motion);
        let pos = Pos2::new(centered_x(screen, outer_w), 44.0);
        let mut settings = std::mem::take(&mut self.settings);
        if settings.tab == SettingsTab::Data && !settings.data_loaded {
            settings.backups = self.universe.list_backups();
            settings.trash = self.universe.list_trash().unwrap_or_else(|e| {
                log::warn!("could not list trash: {e}");
                Vec::new()
            });
            settings.data_loaded = true;
        }
        let reduce = self.config.reduce_motion;
        let mut close = false;
        let max_scroll = (screen.height() - 230.0).max(220.0);
        let _ = glass_window(ctx, "settings", pos, outer_w, alpha, reduce, |ui| {
            // Header.
            ui.horizontal(|ui| {
                ui.label(RichText::new("Settings").size(20.0).strong().color(TEXT));
                ui.label(
                    RichText::new("Stored in config.toml · changes apply immediately")
                        .size(12.0)
                        .color(MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(ui, theme::Icon::Close, 26.0)
                        .on_hover_text("Close (Esc)")
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
            ui.add_space(4.0);
            // Tabs.
            ui.horizontal_wrapped(|ui| {
                for tab in SettingsTab::ALL {
                    let selected = settings.tab == tab;
                    let btn = if selected {
                        theme::primary_button(tab.label())
                    } else {
                        theme::ghost_button(tab.label())
                    };
                    if ui.add(btn).clicked() && !selected {
                        settings.tab = tab;
                        self.overlay = Some(Overlay::Settings(tab));
                        if tab == SettingsTab::Data {
                            settings.data_loaded = false;
                        }
                    }
                }
            });
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            egui::ScrollArea::vertical()
                .id_salt("settings-scroll")
                .max_height(max_scroll)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.draw_settings_tab(ui, &mut settings);
                    ui.add_space(8.0);
                });
        });
        self.settings = settings;
        // "Lock now" runs while `self.settings` is temporarily taken; after
        // restoring it, drop any plaintext password fields so nothing
        // sensitive lingers (or could be drawn) while locked.
        if self.locked {
            self.clear_sensitive_fields();
        }
        if close {
            self.close_overlay();
        }
    }

    fn draw_settings_tab(&mut self, ui: &mut egui::Ui, settings: &mut SettingsState) {
        match settings.tab {
            SettingsTab::General => self.settings_general(ui),
            SettingsTab::Audio => self.settings_audio(ui),
            SettingsTab::Security => self.settings_security(ui, settings),
            SettingsTab::Data => self.settings_data(ui, settings),
            SettingsTab::Constellations => self.settings_constellations(ui, settings),
            SettingsTab::About => self.settings_about(ui),
        }
    }

    // -----------------------------------------------------------------------
    // General
    // -----------------------------------------------------------------------
    fn settings_general(&mut self, ui: &mut egui::Ui) {
        theme::section_heading(ui, "Display & performance");
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Quality preset").color(MUTED).size(12.5));
            let before = self.config.quality;
            egui::ComboBox::from_id_salt("set-quality")
                .selected_text(match self.config.quality {
                    quazar_core::QualityPreset::Auto => "Auto",
                    quazar_core::QualityPreset::Low => "Low",
                    quazar_core::QualityPreset::Medium => "Medium",
                    quazar_core::QualityPreset::High => "High",
                })
                .width(120.0)
                .show_ui(ui, |ui| {
                    use quazar_core::QualityPreset::*;
                    for (q, label) in [
                        (Auto, "Auto"),
                        (Low, "Low"),
                        (Medium, "Medium"),
                        (High, "High"),
                    ] {
                        ui.selectable_value(&mut self.config.quality, q, label);
                    }
                });
            if self.config.quality != before {
                self.apply_quality_change();
                changed = true;
            }
        });
        theme::hint_text(
            ui,
            "Auto / High: full resolution with dynamic scaling down to 0.67 to hold 60 FPS. Medium caps render scale at 0.90, Low at 0.75.",
        );
        ui.add_space(4.0);
        if ui
            .checkbox(&mut self.config.show_fps, "Diagnostics overlay (F3)")
            .changed()
        {
            self.show_diagnostics = self.config.show_fps;
            changed = true;
        }
        if ui
            .checkbox(&mut self.config.reduce_motion, "Reduce motion")
            .on_hover_text("Disables pulses, supernova growth and birth bursts")
            .changed()
        {
            changed = true;
        }
        if ui
            .checkbox(
                &mut self.config.star_dimming_enabled,
                "Dim stars not opened recently",
            )
            .changed()
        {
            changed = true;
        }
        ui.horizontal(|ui| {
            ui.add_enabled(
                self.config.star_dimming_enabled,
                egui::DragValue::new(&mut self.config.star_dimming_days)
                    .range(1..=365)
                    .suffix(" days"),
            );
            ui.label(RichText::new("until a star dims").color(MUTED).size(12.0));
        });
        ui.add_space(6.0);
        theme::section_heading(ui, "Camera & interface");
        if ui
            .add(
                egui::Slider::new(&mut self.config.camera_speed, 0.5..=2.5)
                    .text("Camera speed")
                    .fixed_decimals(2),
            )
            .changed()
        {
            changed = true;
        }
        if ui
            .add(
                egui::Slider::new(&mut self.config.camera_fov, 40.0..=75.0)
                    .text("Field of view (degrees)")
                    .fixed_decimals(0),
            )
            .changed()
        {
            self.apply_camera_fov();
            changed = true;
        }
        if ui
            .add(
                egui::Slider::new(&mut self.config.ui_scale, 0.8..=1.5)
                    .text("UI scale")
                    .fixed_decimals(2),
            )
            .changed()
        {
            self.apply_ui_scale(ui.ctx());
            changed = true;
        }
        if changed {
            self.config.camera_speed = self.config.camera_speed.clamp(0.5, 2.5);
            self.config.camera_fov = self.config.camera_fov.clamp(40.0, 75.0);
            self.config.ui_scale = self.config.ui_scale.clamp(0.8, 1.5);
            self.config.star_dimming_days = self.config.star_dimming_days.clamp(1, 365);
            self.save_config();
        }
        ui.add_space(6.0);
        theme::hint_text(
            ui,
            "Press F1 for the shortcut card, F3 for diagnostics, F11 for fullscreen.",
        );
    }

    // -----------------------------------------------------------------------
    // Audio
    // -----------------------------------------------------------------------
    fn settings_audio(&mut self, ui: &mut egui::Ui) {
        theme::section_heading(ui, "Sound");
        let mut changed = false;
        if ui
            .checkbox(&mut self.config.muted, "Mute all sound")
            .changed()
        {
            changed = true;
        }
        changed |= ui
            .add(
                egui::Slider::new(&mut self.config.master_volume, 0.0..=1.0)
                    .text("Master volume")
                    .fixed_decimals(2),
            )
            .changed();
        changed |= ui
            .add(
                egui::Slider::new(&mut self.config.music_volume, 0.0..=1.0)
                    .text("Music volume")
                    .fixed_decimals(2),
            )
            .changed();
        changed |= ui
            .add(
                egui::Slider::new(&mut self.config.sfx_volume, 0.0..=1.0)
                    .text("SFX volume")
                    .fixed_decimals(2),
            )
            .changed();
        if changed {
            self.config.master_volume = self.config.master_volume.clamp(0.0, 1.0);
            self.config.music_volume = self.config.music_volume.clamp(0.0, 1.0);
            self.config.sfx_volume = self.config.sfx_volume.clamp(0.0, 1.0);
            self.apply_audio_config();
            self.save_config();
        }
        ui.add_space(6.0);
        if self.audio_enabled {
            ui.label(
                RichText::new(format!(
                    "Audio output active · ambient loop: {}",
                    self.audio
                        .current_track()
                        .map(|t| t.label())
                        .unwrap_or("silent")
                ))
                .color(SUCCESS)
                .size(12.5),
            );
        } else {
            ui.label(
                RichText::new(
                    "Audio output unavailable or disabled (--no-audio). Settings are still saved.",
                )
                .color(MUTED)
                .size(12.5),
            );
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(theme::ghost_button("Test click")).clicked() {
                self.audio.sfx(Sfx::Click);
            }
            if ui.add(theme::ghost_button("Test select")).clicked() {
                self.audio.sfx(Sfx::Select);
            }
            if ui.add(theme::ghost_button("Test supernova")).clicked() {
                self.audio.sfx(Sfx::Supernova);
            }
        });
        ui.add_space(6.0);
        theme::hint_text(
            ui,
            "Original generated ambient loops and effects — no third-party audio. Music starts at 35% master volume on launch.",
        );
    }

    // -----------------------------------------------------------------------
    // Security & Lock
    // -----------------------------------------------------------------------
    fn settings_security(&mut self, ui: &mut egui::Ui, settings: &mut SettingsState) {
        theme::section_heading(ui, "Password");
        ui.label(
            RichText::new(
                "Password locks this interface. Vault files remain plain Markdown on disk.",
            )
            .color(MUTED)
            .size(12.0),
        );
        ui.add_space(4.0);
        let has_pw = self.config.has_password();
        if has_pw {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Current password").color(MUTED).size(12.0));
                ui.add(
                    egui::TextEdit::singleline(&mut settings.current_pw)
                        .password(true)
                        .desired_width(220.0),
                );
            });
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("New password").color(MUTED).size(12.0));
            ui.add(
                egui::TextEdit::singleline(&mut settings.new_pw)
                    .password(true)
                    .desired_width(220.0),
            );
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Confirm").color(MUTED).size(12.0));
            ui.add(
                egui::TextEdit::singleline(&mut settings.confirm_pw)
                    .password(true)
                    .desired_width(220.0),
            );
        });
        ui.add_space(4.0);
        let mut requested: Option<PasswordAction> = None;
        ui.horizontal(|ui| {
            let primary_label = if has_pw {
                "Change password"
            } else {
                "Set password"
            };
            if ui.add(theme::primary_button(primary_label)).clicked() {
                requested = Some(PasswordAction::SetOrChange {
                    current: settings.current_pw.clone(),
                    new: settings.new_pw.clone(),
                    confirm: settings.confirm_pw.clone(),
                });
            }
            if has_pw && ui.add(theme::ghost_button("Remove password")).clicked() {
                requested = Some(PasswordAction::Remove {
                    current: settings.current_pw.clone(),
                });
            }
        });
        if let Some(action) = requested {
            settings.pw_info = None;
            match apply_password_action(&mut self.config, &self.paths, action) {
                Ok(info) => {
                    settings.pw_error = None;
                    settings.pw_info = Some(info);
                    settings.current_pw.clear();
                    settings.new_pw.clear();
                    settings.confirm_pw.clear();
                }
                Err(err) => {
                    // In-memory config/hash stays unchanged on failure; keep
                    // the fields so the user can correct and retry.
                    settings.pw_error = Some(err);
                }
            }
        }
        if let Some(err) = &settings.pw_error {
            ui.label(RichText::new(err).color(theme::DANGER).size(12.5));
        }
        if let Some(info) = &settings.pw_info {
            ui.label(RichText::new(info).color(SUCCESS).size(12.5));
        }
        ui.add_space(8.0);
        theme::section_heading(ui, "Locking");
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Auto-lock after idle")
                    .color(MUTED)
                    .size(12.0),
            );
            let current = self.config.idle_lock_minutes;
            let label = match current {
                0 => "Off".to_string(),
                m => format!("{m} minutes"),
            };
            let before_idle = self.config.idle_lock_minutes;
            egui::ComboBox::from_id_salt("set-idle-lock")
                .selected_text(label)
                .width(130.0)
                .show_ui(ui, |ui| {
                    let mut options = vec![0u32, 5, 15, 30, 60];
                    if !options.contains(&current) {
                        options.push(current);
                    }
                    options.sort_unstable();
                    for m in options {
                        let text = if m == 0 {
                            "Off".to_string()
                        } else {
                            format!("{m} minutes")
                        };
                        ui.selectable_value(&mut self.config.idle_lock_minutes, m, text);
                    }
                });
            if idle_lock_choice_changed(before_idle, self.config.idle_lock_minutes) {
                changed = true;
            }
        });
        if ui
            .checkbox(
                &mut self.config.lock_on_startup,
                "Lock on startup when a password is set",
            )
            .changed()
        {
            changed = true;
        }
        if changed {
            self.save_config();
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let can_lock = self.config.has_password();
            if ui
                .add_enabled(can_lock, theme::primary_button("Lock now"))
                .clicked()
            {
                self.lock(ui.ctx(), Instant::now());
            }
            if !can_lock {
                theme::hint_text(ui, "Set a password first to enable locking.");
            } else {
                theme::hint_text(ui, "Ctrl+L locks the interface at any time.");
            }
        });
    }

    // -----------------------------------------------------------------------
    // Data
    // -----------------------------------------------------------------------
    fn settings_data(&mut self, ui: &mut egui::Ui, settings: &mut SettingsState) {
        theme::section_heading(ui, "Backup");
        ui.horizontal(|ui| {
            if ui.add(theme::primary_button("Backup now")).clicked() {
                match self.universe.backup_now() {
                    Ok(path) => {
                        let name = path
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        self.push_toast(format!("Backup created: {name}"), ToastKind::Success);
                        settings.data_msg = Some((format!("Backup created: {name}"), false));
                        settings.backups = self.universe.list_backups();
                    }
                    Err(e) => {
                        settings.data_msg = Some((format!("Backup failed: {e}"), true));
                        self.push_toast(format!("Backup failed: {e}"), ToastKind::Error);
                    }
                }
            }
            theme::hint_text(
                ui,
                "Zips universe.toml, docs/ and attachments/ into backups/.",
            );
        });
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut self.config.backup_enabled, "Daily automatic backups")
                .changed()
            {
                self.save_config();
            }
            theme::hint_text(ui, "Keeps 7 daily + 4 weekly snapshots.");
        });
        if settings.backups.is_empty() {
            theme::hint_text(ui, "No backups yet.");
        } else {
            for b in &settings.backups {
                ui.horizontal(|ui| {
                    let name = b
                        .path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    ui.label(RichText::new(name).color(TEXT).size(12.5));
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            format::fmt_datetime_utc(b.created_at),
                            format::fmt_bytes(b.size)
                        ))
                        .color(MUTED)
                        .size(11.5),
                    );
                });
            }
        }

        ui.add_space(8.0);
        theme::section_heading(ui, "Import & export Markdown");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut settings.import_path)
                    .hint_text("Folder to import .md files from")
                    .desired_width(360.0),
            );
            if ui.add(theme::ghost_button("Import")).clicked() {
                let path = std::path::PathBuf::from(settings.import_path.trim());
                if path.as_os_str().is_empty() {
                    settings.data_msg = Some(("Enter a folder path to import.".to_string(), true));
                } else {
                    match self.universe.import_markdown_dir(&path) {
                        Ok(report) => {
                            for w in report.warnings.iter().take(5) {
                                log::warn!("import warning: {w}");
                            }
                            let msg = format!(
                                "Imported {} file(s), skipped {}.",
                                report.imported, report.skipped
                            );
                            settings.data_msg = Some((msg.clone(), false));
                            self.push_toast(msg, ToastKind::Success);
                            self.mark_layout_dirty();
                            self.rebuild_layout_if_dirty();
                            settings.data_loaded = false;
                        }
                        Err(e) => {
                            settings.data_msg = Some((format!("Import failed: {e}"), true));
                        }
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut settings.export_path)
                    .hint_text("Folder to export Markdown to")
                    .desired_width(360.0),
            );
            if ui.add(theme::ghost_button("Export")).clicked() {
                let path = std::path::PathBuf::from(settings.export_path.trim());
                if path.as_os_str().is_empty() {
                    settings.data_msg =
                        Some(("Enter a folder path to export to.".to_string(), true));
                } else {
                    match self.universe.export_markdown_dir(&path) {
                        Ok(()) => {
                            let msg = format!("Exported Markdown to {}", path.display());
                            settings.data_msg = Some((msg.clone(), false));
                            self.push_toast("Markdown exported", ToastKind::Success);
                        }
                        Err(e) => {
                            settings.data_msg = Some((format!("Export failed: {e}"), true));
                        }
                    }
                }
            }
        });

        ui.add_space(8.0);
        theme::section_heading(ui, "Index");
        ui.horizontal(|ui| {
            if ui.add(theme::ghost_button("Rebuild index")).clicked() {
                match self.universe.rebuild_index() {
                    Ok(()) => {
                        settings.data_msg = Some((
                            "Search index rebuilt from Markdown files.".to_string(),
                            false,
                        ));
                        self.push_toast("Index rebuilt", ToastKind::Success);
                    }
                    Err(e) => {
                        settings.data_msg = Some((format!("Rebuild failed: {e}"), true));
                    }
                }
            }
            theme::hint_text(
                ui,
                "The SQLite index is only a cache — Markdown files are the source of truth.",
            );
        });

        if let Some((msg, is_err)) = &settings.data_msg {
            ui.add_space(4.0);
            ui.label(
                RichText::new(msg)
                    .color(if *is_err { theme::DANGER } else { SUCCESS })
                    .size(12.5),
            );
        }

        ui.add_space(8.0);
        theme::section_heading(ui, "Trash");
        if settings.trash.is_empty() {
            theme::hint_text(ui, "Trash is empty.");
        } else {
            let mut restore: Option<String> = None;
            for item in &settings.trash {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&item.title).color(TEXT).size(12.5));
                    ui.label(
                        RichText::new(format!(
                            "{} · deleted {}",
                            item.doc_type.label(),
                            format::fmt_datetime_utc(item.deleted_at)
                        ))
                        .color(MUTED)
                        .size(11.5),
                    );
                    if ui.add(theme::ghost_button("Restore")).clicked() {
                        restore = Some(item.trash_id.clone());
                    }
                });
            }
            if let Some(trash_id) = restore {
                match self.universe.restore_trash(&trash_id) {
                    Ok(_) => {
                        self.push_toast("Document restored", ToastKind::Success);
                        self.mark_layout_dirty();
                        self.rebuild_layout_if_dirty();
                        settings.trash = self.universe.list_trash().unwrap_or_default();
                    }
                    Err(e) => {
                        settings.data_msg = Some((format!("Restore failed: {e}"), true));
                    }
                }
            }
            if ui.add(theme::ghost_button("Empty trash")).clicked() {
                match self.universe.empty_trash() {
                    Ok(n) => {
                        settings.trash.clear();
                        self.push_toast(format!("Trash emptied ({n} item(s))"), ToastKind::Success);
                    }
                    Err(e) => {
                        settings.data_msg = Some((format!("Empty trash failed: {e}"), true));
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Constellations
    // -----------------------------------------------------------------------
    fn settings_constellations(&mut self, ui: &mut egui::Ui, settings: &mut SettingsState) {
        theme::section_heading(ui, "Create constellation");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut settings.new_constellation_name)
                    .hint_text("Name")
                    .desired_width(200.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut settings.new_constellation_color)
                    .hint_text("#9ecbff")
                    .desired_width(96.0),
            );
            if ui.add(theme::primary_button("Create")).clicked() {
                let name = settings.new_constellation_name.trim().to_string();
                let color = settings.new_constellation_color.trim().to_string();
                if name.is_empty() {
                    settings.constellation_error = Some("Enter a constellation name.".to_string());
                } else if !color.is_empty() && format::parse_hex_color(&color).is_none() {
                    settings.constellation_error =
                        Some("Color must be a hex value like #9ecbff.".to_string());
                } else {
                    settings.constellation_error = None;
                    let color_arg = if color.is_empty() {
                        "#9ecbff".to_string()
                    } else {
                        color
                    };
                    if self
                        .create_constellation_flow(&name, &color_arg, None)
                        .is_some()
                    {
                        settings.new_constellation_name.clear();
                        self.push_toast("Constellation created", ToastKind::Success);
                    }
                }
            }
        });
        if let Some(err) = &settings.constellation_error {
            ui.label(RichText::new(err).color(theme::DANGER).size(12.0));
        }
        theme::hint_text(
            ui,
            "Assign documents to constellations from the document editor's Details section.",
        );
        ui.add_space(6.0);
        theme::section_heading(ui, "Constellations");
        let constellations = self.universe.meta.constellations.clone();
        if constellations.is_empty() {
            theme::hint_text(ui, "No constellations yet.");
        }
        let mut delete_id: Option<uuid::Uuid> = None;
        for c in &constellations {
            let count = self.universe.docs_in_constellation(c.id).len();
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot.center(), 4.5, format::hex_to_color32(&c.color));
                ui.label(RichText::new(&c.name).color(TEXT).size(13.5));
                ui.label(
                    RichText::new(format!("{} · {} document(s)", c.color, count))
                        .color(MUTED)
                        .size(11.5),
                );
                if ui.add(theme::ghost_button("Delete")).clicked() {
                    delete_id = Some(c.id);
                }
            });
        }
        if let Some(id) = delete_id {
            // Flush pending editor edits first: deleting a constellation
            // rewrites documents, and reloading without flushing would drop
            // the unsaved draft. Abort on failure.
            if self.editor.is_some() && !self.flush_editor() {
                settings.constellation_error = Some(
                    "Could not save the open document; constellation was not deleted.".to_string(),
                );
                self.push_toast("Could not save the open document", ToastKind::Error);
            } else {
                match self.universe.delete_constellation(id) {
                    Ok(()) => {
                        self.push_toast("Constellation deleted", ToastKind::Success);
                        self.mark_layout_dirty();
                        self.rebuild_layout_if_dirty();
                        // Clean editor (if any) now reflects the unassignment.
                        self.reload_editor_from_universe(false);
                    }
                    Err(e) => {
                        settings.constellation_error = Some(format!("Delete failed: {e}"));
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // About
    // -----------------------------------------------------------------------
    fn settings_about(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        theme::paint_tracked_text(
            ui.painter(),
            ui.cursor().min,
            egui::Align2::LEFT_TOP,
            "QUAZAR",
            FontId::proportional(26.0),
            GOLD,
            5.0,
        );
        ui.add_space(36.0);
        ui.label(
            RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                .color(TEXT)
                .size(13.0),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "A local-first 3D universe for your notes, tasks, calendar, projects and knowledge. \
                 Documents are stars, projects are planets, events are comets and constellations are \
                 beacons around a black hole. Everything works offline — no accounts, no network, \
                 no telemetry.",
            )
            .color(TEXT)
            .size(13.0),
        );
        ui.add_space(8.0);
        theme::section_heading(ui, "Shortcuts");
        ui.label(
            RichText::new(
                "F1 shortcuts · F3 diagnostics · F11 fullscreen · Ctrl+F / search · Ctrl+E preview · \
                 Ctrl+S save · Ctrl+L lock (with password) · Esc close topmost · WASD/QE move · \
                 drag orbit · wheel zoom · Home fly home.",
            )
            .color(MUTED)
            .size(12.5),
        );
        ui.add_space(8.0);
        theme::section_heading(ui, "Files & logs");
        ui.label(
            RichText::new(format!("Config: {}", self.paths.config_file().display()))
                .color(MUTED)
                .size(12.0),
        );
        ui.label(
            RichText::new(format!("Vault root: {}", self.config.vault_root.display()))
                .color(MUTED)
                .size(12.0),
        );
        ui.label(
            RichText::new(format!("State: {}", self.paths.state_dir.display()))
                .color(MUTED)
                .size(12.0),
        );
        ui.label(
            RichText::new(
                "Logs: stderr (set RUST_LOG=debug for verbose output; one FPS line per second at info).",
            )
            .color(MUTED)
            .size(12.0),
        );
        ui.add_space(8.0);
        theme::section_heading(ui, "Credits");
        ui.label(
            RichText::new(
                "3D models generated with Sculta — Sculta 0.4.7; original ambient audio and icon.",
            )
            .color(MUTED)
            .size(12.0),
        );
        ui.add_space(8.0);
        let card = egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 6))
            .stroke(Stroke::new(1.0_f32, theme::hairline()))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(10));
        card.show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Privacy: the optional password locks this interface only; vault files remain \
                     plain Markdown on disk. Markdown preview never executes raw HTML and never \
                     fetches remote images.",
                )
                .color(MUTED)
                .size(12.0),
            );
        });
        let _ = (settings_unused(), StrokeKind::Inside);
    }
}

#[allow(dead_code)]
fn settings_unused() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("quazar-settings-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn idle_lock_minutes_persist_roundtrip() {
        let root = temp_root("idle");
        let paths = Paths::from_root(&root);
        let mut cfg = AppConfig::default_for(&paths);
        assert_eq!(cfg.idle_lock_minutes, 15);
        cfg.idle_lock_minutes = 30;
        cfg.save(&paths).unwrap();
        let text = std::fs::read_to_string(paths.config_file()).unwrap();
        assert!(
            text.contains("idle_lock_minutes = 30"),
            "config.toml must contain the idle timeout: {text}"
        );
        let loaded = AppConfig::load(&paths);
        assert_eq!(loaded.idle_lock_minutes, 30);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn idle_lock_choice_change_is_detected_and_persisted() {
        // Mirrors the Settings → Security "Locking" code path: snapshot the
        // value before the ComboBox, let it write the new value, ask the
        // shared helper whether config changed, then save and reload.
        let root = temp_root("idle-ui");
        let paths = Paths::from_root(&root);
        let mut cfg = AppConfig::default_for(&paths);
        cfg.save(&paths).unwrap();
        assert_eq!(cfg.idle_lock_minutes, 15);

        // Selecting the same value must not mark the config changed.
        let before = cfg.idle_lock_minutes;
        let mut changed = false;
        if idle_lock_choice_changed(before, cfg.idle_lock_minutes) {
            changed = true;
        }
        assert!(!changed);
        assert!(!idle_lock_choice_changed(15, 15));

        // Selecting "30 minutes" (what selectable_value writes) marks changed.
        let before = cfg.idle_lock_minutes;
        cfg.idle_lock_minutes = 30;
        if idle_lock_choice_changed(before, cfg.idle_lock_minutes) {
            changed = true;
        }
        assert!(
            changed,
            "changed-detection helper must flag a new selection"
        );
        if changed {
            cfg.save(&paths).unwrap();
        }
        assert_eq!(AppConfig::load(&paths).idle_lock_minutes, 30);

        // Selecting "Off" (0) is also detected and persisted.
        let before = cfg.idle_lock_minutes;
        cfg.idle_lock_minutes = 0;
        if idle_lock_choice_changed(before, cfg.idle_lock_minutes) {
            cfg.save(&paths).unwrap();
        }
        assert_eq!(AppConfig::load(&paths).idle_lock_minutes, 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn password_action_set_change_remove_success() {
        let root = temp_root("pw-ok");
        let paths = Paths::from_root(&root);
        let mut cfg = AppConfig::default_for(&paths);
        cfg.save(&paths).unwrap();

        let info = apply_password_action(
            &mut cfg,
            &paths,
            PasswordAction::SetOrChange {
                current: String::new(),
                new: "first-secret".into(),
                confirm: "first-secret".into(),
            },
        )
        .unwrap();
        assert!(info.contains("Password set"));
        assert!(cfg.has_password());
        assert!(AppConfig::load(&paths).verify_password("first-secret"));

        // Wrong current password is rejected and changes nothing.
        assert!(apply_password_action(
            &mut cfg,
            &paths,
            PasswordAction::SetOrChange {
                current: "wrong".into(),
                new: "second-secret".into(),
                confirm: "second-secret".into(),
            },
        )
        .is_err());
        assert!(cfg.verify_password("first-secret"));

        // Change with the right current password persists.
        let info = apply_password_action(
            &mut cfg,
            &paths,
            PasswordAction::SetOrChange {
                current: "first-secret".into(),
                new: "second-secret".into(),
                confirm: "second-secret".into(),
            },
        )
        .unwrap();
        assert_eq!(info, "Password changed.");
        assert!(AppConfig::load(&paths).verify_password("second-secret"));
        assert!(!cfg.verify_password("first-secret"));

        // Remove requires the current password.
        assert!(apply_password_action(
            &mut cfg,
            &paths,
            PasswordAction::Remove {
                current: "first-secret".into(),
            },
        )
        .is_err());
        assert!(cfg.has_password());
        let info = apply_password_action(
            &mut cfg,
            &paths,
            PasswordAction::Remove {
                current: "second-secret".into(),
            },
        )
        .unwrap();
        assert!(info.contains("Password removed"));
        assert!(!cfg.has_password());
        assert!(!AppConfig::load(&paths).has_password());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn password_action_keeps_hash_when_config_save_fails() {
        let root = temp_root("pw-ro");
        let paths = Paths::from_root(&root);
        let mut cfg = AppConfig::default_for(&paths);
        cfg.set_password("old-secret").unwrap();
        cfg.save(&paths).unwrap();

        // Make the config directory read-only so `config.save` fails.
        std::fs::set_permissions(&paths.config_dir, std::fs::Permissions::from_mode(0o555))
            .unwrap();
        let err = apply_password_action(
            &mut cfg,
            &paths,
            PasswordAction::Remove {
                current: "old-secret".into(),
            },
        )
        .unwrap_err();
        // Also try changing the password while the save is impossible.
        let err_change = apply_password_action(
            &mut cfg,
            &paths,
            PasswordAction::SetOrChange {
                current: "old-secret".into(),
                new: "new-secret".into(),
                confirm: "new-secret".into(),
            },
        )
        .unwrap_err();
        std::fs::set_permissions(&paths.config_dir, std::fs::Permissions::from_mode(0o755))
            .unwrap();

        assert!(
            err.starts_with("Could not save config"),
            "unexpected: {err}"
        );
        assert!(
            err_change.starts_with("Could not save config"),
            "unexpected: {err_change}"
        );
        // In-memory hash must remain active (lock still works) and match disk.
        assert!(
            cfg.has_password(),
            "password must not be cleared on save failure"
        );
        assert!(cfg.verify_password("old-secret"));
        assert!(!cfg.verify_password("new-secret"));
        let on_disk = AppConfig::load(&paths);
        assert!(on_disk.verify_password("old-secret"));
        assert!(!on_disk.verify_password("new-secret"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn password_set_does_not_activate_when_config_save_fails() {
        let root = temp_root("pw-ro-set");
        let paths = Paths::from_root(&root);
        let mut cfg = AppConfig::default_for(&paths);
        cfg.save(&paths).unwrap();
        std::fs::set_permissions(&paths.config_dir, std::fs::Permissions::from_mode(0o555))
            .unwrap();
        let err = apply_password_action(
            &mut cfg,
            &paths,
            PasswordAction::SetOrChange {
                current: String::new(),
                new: "secret".into(),
                confirm: "secret".into(),
            },
        )
        .unwrap_err();
        std::fs::set_permissions(&paths.config_dir, std::fs::Permissions::from_mode(0o755))
            .unwrap();
        assert!(
            err.starts_with("Could not save config"),
            "unexpected: {err}"
        );
        assert!(
            !cfg.has_password(),
            "failed save must not activate a password"
        );
        assert!(!AppConfig::load(&paths).has_password());
        let _ = std::fs::remove_dir_all(&root);
    }
}
