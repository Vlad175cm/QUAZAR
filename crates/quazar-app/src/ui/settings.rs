//! Settings window: General | Audio | Security | Data | Constellations | About.
//! Every change is persisted to `config.toml` immediately; audio volumes apply
//! live. Password operations clone-modify-save-then-commit so a failed save
//! never leaves a half-applied change.

use std::path::Path;

use chrono::Utc;
use macroquad::prelude::*;
use quazar_core::{AppConfig, BackupInfo, QualityPreset, TrashItem};

use crate::app::{OverlayKind, QuazarApp, ToastKind};
use crate::audio::Sfx;
use crate::format::{fmt_bytes, fmt_datetime_utc, fmt_time_local};
use crate::gfx::{
    text_field, BtnStyle, FieldStyle, FontKind, Ui, C_BORDER_DARK, C_DIM, C_GOLD, C_GOLD_BRIGHT,
    C_GREEN, C_LAVENDER, C_MUTED, C_RED, C_TEXT,
};
use crate::input::TextEdit;

pub const FOCUS_SEC_CUR: u64 = 80;
pub const FOCUS_SEC_NEW: u64 = 81;
pub const FOCUS_SEC_CONFIRM: u64 = 82;
pub const FOCUS_DATA_IMPORT: u64 = 83;
pub const FOCUS_DATA_EXPORT: u64 = 84;
pub const FOCUS_CONST_NAME: u64 = 85;

/// Settings window rectangle.
pub const SETTINGS_RECT: Rect = Rect {
    x: 120.0,
    y: 22.0,
    w: 480.0,
    h: 406.0,
};

/// Settings tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    General,
    Audio,
    Security,
    Data,
    Constellations,
    About,
}

pub const SETTINGS_TABS: [(SettingsTab, &str, f32); 6] = [
    (SettingsTab::General, "General", 72.0),
    (SettingsTab::Audio, "Audio", 58.0),
    (SettingsTab::Security, "Security", 74.0),
    (SettingsTab::Data, "Data", 56.0),
    (SettingsTab::Constellations, "Clusters", 78.0),
    (SettingsTab::About, "About", 62.0),
];

const QUALITY_ORDER: [QualityPreset; 4] = [
    QualityPreset::Auto,
    QualityPreset::Low,
    QualityPreset::Medium,
    QualityPreset::High,
];
const QUALITY_LABELS: [&str; 4] = ["Auto", "Low", "Medium", "High"];
const SPEED_ORDER: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
const DIM_DAYS: [u32; 9] = [1, 3, 7, 14, 30, 60, 90, 180, 365];
const IDLE_MINUTES: [u32; 5] = [0, 5, 15, 30, 60];
const IDLE_LABELS: [&str; 5] = ["Off", "5 min", "15 min", "30 min", "60 min"];
pub const CONST_COLORS: [&str; 6] = [
    "#9ecbff", "#ffc861", "#ff7ac6", "#7fe39a", "#b78cff", "#ffab6e",
];

/// Settings window state (including transient sensitive fields).
#[derive(Clone, Debug)]
pub struct SettingsState {
    pub tab: SettingsTab,
    pub cur_pw: TextEdit,
    pub new_pw: TextEdit,
    pub confirm_pw: TextEdit,
    pub sec_error: Option<String>,
    pub sec_msg: Option<String>,
    pub import_path: TextEdit,
    pub export_path: TextEdit,
    pub backups_scroll: f32,
    pub trash_scroll: f32,
    pub data_msg: Option<(String, bool)>,
    pub trash: Vec<TrashItem>,
    pub const_name: TextEdit,
    pub const_color_idx: usize,
}

impl Default for SettingsState {
    fn default() -> Self {
        SettingsState {
            tab: SettingsTab::General,
            cur_pw: TextEdit::masked(),
            new_pw: TextEdit::masked(),
            confirm_pw: TextEdit::masked(),
            sec_error: None,
            sec_msg: None,
            import_path: TextEdit::single(),
            export_path: TextEdit::single(),
            backups_scroll: 0.0,
            trash_scroll: 0.0,
            data_msg: None,
            trash: Vec::new(),
            const_name: TextEdit::single(),
            const_color_idx: 0,
        }
    }
}

fn field_style() -> FieldStyle {
    FieldStyle {
        font: FontKind::Label,
        size: 10,
        text: C_TEXT,
        placeholder: C_DIM,
        line_h: 14.0,
        pad: 5.0,
    }
}

fn cycle_pos<T: PartialEq + Copy>(order: &[T], cur: T) -> usize {
    order.iter().position(|x| *x == cur).unwrap_or(0)
}

impl QuazarApp {
    /// Called when the Settings overlay opens: clear sensitive fields and
    /// reload the trash list.
    pub(crate) fn on_settings_open(&mut self) {
        self.settings_win.cur_pw.clear();
        self.settings_win.new_pw.clear();
        self.settings_win.confirm_pw.clear();
        self.settings_win.sec_error = None;
        self.settings_win.sec_msg = None;
        self.settings_win.data_msg = None;
        self.settings_win.backups_scroll = 0.0;
        self.settings_win.trash_scroll = 0.0;
        self.settings_const_scroll = 0.0;
        self.settings_win.trash = self.universe.list_trash().unwrap_or_default();
    }

    /// Called when Settings closes: wipe sensitive input buffers.
    pub(crate) fn on_settings_close(&mut self) {
        self.settings_win.cur_pw.clear();
        self.settings_win.new_pw.clear();
        self.settings_win.confirm_pw.clear();
        self.settings_win.sec_error = None;
        self.settings_win.sec_msg = None;
    }

    /// Clone-modify-save-then-commit password operation. Returns true when
    /// the new config was saved and committed; on failure the live config is
    /// untouched (rollback) and `err` explains why.
    pub(crate) fn commit_config_change<F>(
        &mut self,
        change: F,
        err_label: &str,
    ) -> Result<(), String>
    where
        F: FnOnce(&mut AppConfig) -> Result<(), String>,
    {
        let mut cloned = self.config.clone();
        change(&mut cloned)?;
        match cloned.save(&self.paths) {
            Ok(()) => {
                self.config = cloned;
                self.audio.update_levels(
                    self.config.master_volume,
                    self.config.music_volume,
                    self.config.sfx_volume,
                    self.config.muted,
                );
                self.audio.sync_ambient();
                Ok(())
            }
            Err(e) => Err(format!("{err_label}: {e}")),
        }
    }

    fn set_or_change_password(&mut self) -> bool {
        let has = self.config.has_password();
        let cur = self.settings_win.cur_pw.text.clone();
        let new = self.settings_win.new_pw.text.clone();
        let confirm = self.settings_win.confirm_pw.text.clone();
        if has && !self.config.verify_password(&cur) {
            self.settings_win.sec_error = Some("Current password is incorrect".to_string());
            self.settings_win.sec_msg = None;
            self.play(Sfx::Deny);
            return false;
        }
        if new.trim().is_empty() {
            self.settings_win.sec_error = Some("New password cannot be empty".to_string());
            self.settings_win.sec_msg = None;
            return false;
        }
        if new != confirm {
            self.settings_win.sec_error =
                Some("New password and confirmation do not match".to_string());
            self.settings_win.sec_msg = None;
            return false;
        }
        let res = self.commit_config_change(
            |cfg| {
                cfg.set_password(&new)
                    .map_err(|e| format!("Could not hash password: {e}"))
            },
            "Could not save config",
        );
        match res {
            Ok(()) => {
                self.settings_win.cur_pw.clear();
                self.settings_win.new_pw.clear();
                self.settings_win.confirm_pw.clear();
                self.settings_win.sec_error = None;
                self.settings_win.sec_msg = Some("Password saved".to_string());
                self.focus = None;
                self.play(Sfx::Save);
                self.toast("Password saved", ToastKind::Success);
                true
            }
            Err(e) => {
                // Rollback: self.config was not modified.
                self.settings_win.sec_error = Some(e.clone());
                self.settings_win.sec_msg = None;
                self.play(Sfx::Error);
                self.toast(e, ToastKind::Error);
                false
            }
        }
    }

    fn remove_password(&mut self) {
        if !self.config.has_password() {
            return;
        }
        let cur = self.settings_win.cur_pw.text.clone();
        if !self.config.verify_password(&cur) {
            self.settings_win.sec_error = Some("Current password is incorrect".to_string());
            self.settings_win.sec_msg = None;
            self.play(Sfx::Deny);
            return;
        }
        let res = self.commit_config_change(
            |cfg| {
                cfg.clear_password();
                Ok(())
            },
            "Could not save config",
        );
        match res {
            Ok(()) => {
                self.settings_win.cur_pw.clear();
                self.settings_win.new_pw.clear();
                self.settings_win.confirm_pw.clear();
                self.settings_win.sec_error = None;
                self.settings_win.sec_msg = Some("Password removed".to_string());
                self.focus = None;
                self.play(Sfx::Save);
                self.toast("Password removed", ToastKind::Success);
            }
            Err(e) => {
                self.settings_win.sec_error = Some(e.clone());
                self.settings_win.sec_msg = None;
                self.play(Sfx::Error);
                self.toast(e, ToastKind::Error);
            }
        }
    }

    pub(crate) fn draw_settings(&mut self, ui: &mut Ui) {
        if self.overlay != Some(OverlayKind::Settings) {
            return;
        }
        let mut st = std::mem::take(&mut self.settings_win);
        let rect = SETTINGS_RECT;
        let mut close = false;
        if ui.window_frame(rect, "settings", "Settings") {
            close = true;
        }
        let inner_x = rect.x + 12.0;
        let inner_w = rect.w - 24.0;

        // Tab row.
        let ty = rect.y + 37.0;
        let mut tx = inner_x;
        let prev_tab = st.tab;
        for (tab, label, w) in SETTINGS_TABS {
            let style = if st.tab == tab {
                BtnStyle::TabActive
            } else {
                BtnStyle::Tab
            };
            if ui.button(Rect::new(tx, ty, w, 20.0), label, None, style, true) {
                st.tab = tab;
            }
            tx += w + 3.0;
        }
        if st.tab != prev_tab {
            // Leaving the Security tab wipes sensitive buffers.
            st.cur_pw.clear();
            st.new_pw.clear();
            st.confirm_pw.clear();
            st.sec_error = None;
            st.sec_msg = None;
            self.focus = None;
            if st.tab == SettingsTab::Data {
                st.trash = self.universe.list_trash().unwrap_or_default();
            }
        }

        let cx = inner_x;
        let cw = inner_w;
        let top = rect.y + 64.0;
        let label_w = 128.0;
        let ctl_x = cx + label_w;
        let ctl_w = cw - label_w;

        match st.tab {
            SettingsTab::General => {
                let mut y = top;
                let row_h = 24.0;
                let gap = 7.0;
                // Quality preset.
                ui.text(
                    FontKind::Label,
                    10,
                    C_LAVENDER,
                    cx,
                    y + 6.0,
                    "Quality preset",
                );
                let qi = cycle_pos(&QUALITY_ORDER, self.config.quality);
                if let Some(d) =
                    ui.cycle_selector(Rect::new(ctl_x, y, ctl_w, row_h), QUALITY_LABELS[qi], true)
                {
                    let n = QUALITY_ORDER.len() as i32;
                    self.config.quality = QUALITY_ORDER[(((qi as i32 + d) % n + n) % n) as usize];
                    self.persist_config();
                }
                y += row_h + gap;
                // Toggles.
                let toggles: [(&str, bool, bool); 3] = [
                    ("Diagnostics overlay (F3)", self.config.show_fps, false),
                    ("Reduce motion", self.config.reduce_motion, false),
                    ("Dim idle stars", self.config.star_dimming_enabled, false),
                ];
                for (i, (label, val, _)) in toggles.iter().enumerate() {
                    if ui.checkbox(Rect::new(cx, y, cw, 20.0), *val, label) {
                        let new_val = !*val;
                        match i {
                            0 => {
                                self.config.show_fps = new_val;
                                self.show_diag = new_val;
                            }
                            1 => self.config.reduce_motion = new_val,
                            _ => self.config.star_dimming_enabled = new_val,
                        }
                        self.persist_config();
                    }
                    y += 22.0;
                }
                y += 4.0;
                // Star dimming days.
                ui.text(FontKind::Label, 10, C_LAVENDER, cx, y + 6.0, "Dim after");
                let di = cycle_pos(&DIM_DAYS, self.config.star_dimming_days);
                let dlabel = format!("{} days", DIM_DAYS[di]);
                if let Some(d) = ui.cycle_selector(
                    Rect::new(ctl_x, y, ctl_w, row_h),
                    &dlabel,
                    self.config.star_dimming_enabled,
                ) {
                    let n = DIM_DAYS.len() as i32;
                    self.config.star_dimming_days =
                        DIM_DAYS[(((di as i32 + d) % n + n) % n) as usize];
                    self.persist_config();
                }
                y += row_h + gap;
                // Camera speed.
                ui.text(FontKind::Label, 10, C_LAVENDER, cx, y + 6.0, "Camera speed");
                let si = SPEED_ORDER
                    .iter()
                    .position(|s| (*s - self.config.camera_speed).abs() < 0.01)
                    .unwrap_or(2);
                let slabel = format!("{:.2}x", SPEED_ORDER[si]);
                if let Some(d) = ui.cycle_selector(Rect::new(ctl_x, y, ctl_w, row_h), &slabel, true)
                {
                    let n = SPEED_ORDER.len() as i32;
                    self.config.camera_speed =
                        SPEED_ORDER[(((si as i32 + d) % n + n) % n) as usize];
                    self.persist_config();
                }
                y += row_h + gap + 6.0;
                ui.text(
                    FontKind::Label,
                    9,
                    C_MUTED,
                    cx,
                    y,
                    "Camera: WASD / arrows / drag · wheel zoom · Home resets",
                );
                y += 14.0;
                ui.text(
                    FontKind::Label,
                    9,
                    C_MUTED,
                    cx,
                    y,
                    "Reduce motion shortens flights and effects to brief flashes.",
                );
                y += 14.0;
                let u = format!(
                    "Universe: {} ({})",
                    self.universe.meta.name, self.universe.meta.palette
                );
                let shown = ui.truncate(FontKind::Label, 9, &u, cw);
                ui.text(FontKind::Label, 9, C_GOLD, cx, y, &shown);
            }
            SettingsTab::Audio => {
                let mut y = top;
                let mut changed = false;
                if ui.checkbox(
                    Rect::new(cx, y, cw, 20.0),
                    self.config.muted,
                    "Mute all audio",
                ) {
                    self.config.muted = !self.config.muted;
                    changed = true;
                }
                y += 28.0;
                for (idx, (label, mut value)) in [
                    ("Master", self.config.master_volume),
                    ("Music", self.config.music_volume),
                    ("SFX", self.config.sfx_volume),
                ]
                .into_iter()
                .enumerate()
                {
                    ui.text(FontKind::Label, 10, C_LAVENDER, cx, y + 5.0, label);
                    let slider_rect = Rect::new(ctl_x, y, ctl_w - 44.0, 18.0);
                    let before = value;
                    if ui.slider(slider_rect, &mut value) {
                        value = ((value * 100.0).round() / 100.0).clamp(0.0, 1.0);
                        if (value - before).abs() > 1e-4 {
                            match idx {
                                0 => self.config.master_volume = value,
                                1 => self.config.music_volume = value,
                                _ => self.config.sfx_volume = value,
                            }
                            changed = true;
                        }
                    }
                    ui.text_right(
                        FontKind::Label,
                        9,
                        C_GOLD_BRIGHT,
                        cx + cw,
                        y + 5.0,
                        &format!("{:.0}%", value * 100.0),
                    );
                    y += 28.0;
                }
                if changed {
                    self.persist_config();
                    self.audio.update_levels(
                        self.config.master_volume,
                        self.config.music_volume,
                        self.config.sfx_volume,
                        self.config.muted,
                    );
                    self.audio.sync_ambient();
                }
                if ui.button(
                    Rect::new(cx, y, 96.0, 24.0),
                    "Test SFX",
                    Some("volume"),
                    BtnStyle::Primary,
                    true,
                ) {
                    self.play(Sfx::Select);
                }
                y += 34.0;
                let status = if self.audio.enabled {
                    format!(
                        "Audio active · ambient: {}",
                        self.audio.current_ambient.unwrap_or("none")
                    )
                } else if self.cli.no_audio {
                    "Audio disabled by --no-audio".to_string()
                } else {
                    "Audio unavailable — running silently".to_string()
                };
                ui.text(FontKind::Label, 9, C_MUTED, cx, y, &status);
                y += 16.0;
                ui.text(
                    FontKind::Label,
                    9,
                    C_MUTED,
                    cx,
                    y,
                    "No audio device? QUAZAR simply stays silent.",
                );
            }
            SettingsTab::Security => {
                let mut y = top;
                let has = self.config.has_password();
                ui.text(
                    FontKind::LabelBold,
                    10,
                    if has { C_GREEN } else { C_MUTED },
                    cx,
                    y,
                    if has {
                        "Password protection: ON"
                    } else {
                        "Password protection: OFF"
                    },
                );
                y += 20.0;
                let style = field_style();
                // Current password.
                ui.text(
                    FontKind::Label,
                    10,
                    C_LAVENDER,
                    cx,
                    y + 6.0,
                    "Current password",
                );
                let _ = text_field(
                    ui,
                    &mut st.cur_pw,
                    &mut self.focus,
                    FOCUS_SEC_CUR,
                    Rect::new(ctl_x, y, ctl_w, 22.0),
                    "Current",
                    &style,
                    has,
                );
                y += 27.0;
                ui.text(FontKind::Label, 10, C_LAVENDER, cx, y + 6.0, "New password");
                let _ = text_field(
                    ui,
                    &mut st.new_pw,
                    &mut self.focus,
                    FOCUS_SEC_NEW,
                    Rect::new(ctl_x, y, ctl_w, 22.0),
                    "New password",
                    &style,
                    true,
                );
                y += 27.0;
                ui.text(
                    FontKind::Label,
                    10,
                    C_LAVENDER,
                    cx,
                    y + 6.0,
                    "Confirm password",
                );
                let _ = text_field(
                    ui,
                    &mut st.confirm_pw,
                    &mut self.focus,
                    FOCUS_SEC_CONFIRM,
                    Rect::new(ctl_x, y, ctl_w, 22.0),
                    "Repeat new password",
                    &style,
                    true,
                );
                y += 30.0;
                let mut do_set = false;
                let mut do_remove = false;
                let set_label = if has {
                    "Change password"
                } else {
                    "Set password"
                };
                if ui.button(
                    Rect::new(cx, y, 140.0, 24.0),
                    set_label,
                    Some("lock"),
                    BtnStyle::Gold,
                    true,
                ) {
                    do_set = true;
                }
                if ui.button(
                    Rect::new(cx + 146.0, y, 156.0, 24.0),
                    "Remove password",
                    Some("trash"),
                    BtnStyle::Danger,
                    has,
                ) {
                    do_remove = true;
                }
                y += 30.0;
                // Idle lock.
                let ii = cycle_pos(&IDLE_MINUTES, self.config.idle_lock_minutes);
                ui.text(FontKind::Label, 10, C_LAVENDER, cx, y + 6.0, "Idle lock");
                if let Some(d) =
                    ui.cycle_selector(Rect::new(ctl_x, y, 130.0, 22.0), IDLE_LABELS[ii], true)
                {
                    let n = IDLE_MINUTES.len() as i32;
                    self.config.idle_lock_minutes =
                        IDLE_MINUTES[(((ii as i32 + d) % n + n) % n) as usize];
                    self.idle_secs = 0.0;
                    self.persist_config();
                }
                let mut lock_now = false;
                if ui.button(
                    Rect::new(ctl_x + 136.0, y, 92.0, 22.0),
                    "Lock now",
                    Some("lock"),
                    BtnStyle::Normal,
                    has,
                ) {
                    lock_now = true;
                }
                y += 32.0;
                // Messages.
                if let Some(err) = &st.sec_error {
                    let shown = ui.truncate(FontKind::LabelBold, 9, err, cw);
                    ui.text(FontKind::LabelBold, 9, C_RED, cx, y, &shown);
                    y += 14.0;
                } else if let Some(msg) = &st.sec_msg {
                    ui.text(FontKind::LabelBold, 9, C_GREEN, cx, y, msg);
                    y += 14.0;
                }
                ui.wrapped(
                    FontKind::Label,
                    9,
                    C_MUTED,
                    cx,
                    y + 4.0,
                    cw,
                    "Password locks this interface. Vault files remain plain Markdown on disk.",
                    13.0,
                    2,
                );

                // Apply security actions after drawing fields.
                self.settings_win = st;
                if do_set {
                    self.set_or_change_password();
                } else if do_remove {
                    self.remove_password();
                } else if lock_now {
                    self.request_lock("Locked from Settings", ui);
                }
                st = std::mem::take(&mut self.settings_win);
                // request_lock may have closed the overlay and cleared fields.
                if self.lock.locked || self.overlay != Some(OverlayKind::Settings) {
                    self.settings_win = st;
                    self.settings_win.cur_pw.clear();
                    self.settings_win.new_pw.clear();
                    self.settings_win.confirm_pw.clear();
                    self.focus = None;
                    return;
                }
            }
            SettingsTab::Data => {
                let mut y = top;
                // Backups toggle + backup now.
                if ui.checkbox(
                    Rect::new(cx, y, 250.0, 20.0),
                    self.config.backup_enabled,
                    "Daily automatic backups",
                ) {
                    self.config.backup_enabled = !self.config.backup_enabled;
                    self.persist_config();
                }
                let mut backup_now = false;
                if ui.button(
                    Rect::new(cx + cw - 104.0, y - 2.0, 104.0, 22.0),
                    "Backup now",
                    Some("backup"),
                    BtnStyle::Primary,
                    true,
                ) {
                    backup_now = true;
                }
                y += 26.0;
                // Backups list (newest first, scrollable).
                let backups: Vec<BackupInfo> = self.universe.list_backups();
                let blist = Rect::new(cx, y, cw, 58.0);
                ui.inset(blist);
                let bview = Rect::new(blist.x + 1.0, blist.y + 1.0, blist.w - 8.0, blist.h - 2.0);
                let bh = 17.0;
                let bcontent = (backups.len().max(1) as f32) * bh + 2.0;
                let boff = ui.scroll_region(blist, bcontent, bview.h, &mut st.backups_scroll);
                if backups.is_empty() {
                    ui.text(
                        FontKind::Label,
                        9,
                        C_DIM,
                        blist.x + 6.0,
                        blist.y + 8.0,
                        "No backups yet.",
                    );
                }
                for (i, b) in backups.iter().enumerate() {
                    let ry = bview.y + 1.0 + i as f32 * bh - boff;
                    if ry < bview.y - 0.01 || ry + bh > bview.y + bview.h + 0.01 {
                        continue;
                    }
                    let name = b
                        .path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let right =
                        format!("{} · {}", fmt_bytes(b.size), fmt_datetime_utc(b.created_at));
                    let rw = ui.text_width(FontKind::Label, 8, &right) + 6.0;
                    let shown = ui.truncate(FontKind::Label, 8, &name, bview.w - rw - 4.0);
                    ui.icon("backup", bview.x + 2.0, ry + 2.0, 11.0, C_GOLD);
                    ui.text(FontKind::Label, 8, C_TEXT, bview.x + 16.0, ry + 3.0, &shown);
                    ui.text_right(
                        FontKind::Label,
                        8,
                        C_MUTED,
                        bview.x + bview.w - 2.0,
                        ry + 3.0,
                        &right,
                    );
                }
                ui.scrollbar(
                    Rect::new(blist.x + blist.w - 4.0, blist.y + 1.0, 4.0, blist.h - 2.0),
                    bcontent,
                    bview.h,
                    boff,
                );
                y += 64.0;

                // Import / Export.
                let style = field_style();
                let field_w = cw - 78.0;
                let _ = text_field(
                    ui,
                    &mut st.import_path,
                    &mut self.focus,
                    FOCUS_DATA_IMPORT,
                    Rect::new(cx, y, field_w, 22.0),
                    "Import Markdown folder path",
                    &style,
                    true,
                );
                let mut do_import = false;
                if ui.button(
                    Rect::new(cx + field_w + 4.0, y, 72.0, 22.0),
                    "Import",
                    Some("import"),
                    BtnStyle::Normal,
                    true,
                ) {
                    do_import = true;
                }
                y += 26.0;
                let _ = text_field(
                    ui,
                    &mut st.export_path,
                    &mut self.focus,
                    FOCUS_DATA_EXPORT,
                    Rect::new(cx, y, field_w, 22.0),
                    "Export Markdown folder path",
                    &style,
                    true,
                );
                let mut do_export = false;
                if ui.button(
                    Rect::new(cx + field_w + 4.0, y, 72.0, 22.0),
                    "Export",
                    Some("export"),
                    BtnStyle::Normal,
                    true,
                ) {
                    do_export = true;
                }
                y += 27.0;
                let mut rebuild = false;
                if ui.button(
                    Rect::new(cx, y, 128.0, 22.0),
                    "Rebuild index",
                    Some("refresh"),
                    BtnStyle::Normal,
                    true,
                ) {
                    rebuild = true;
                }
                ui.text(
                    FontKind::Label,
                    8,
                    C_DIM,
                    cx + 136.0,
                    y + 7.0,
                    "Trash: restore items or empty",
                );
                y += 28.0;

                // Trash list.
                ui.text(
                    FontKind::LabelBold,
                    9,
                    C_LAVENDER,
                    cx,
                    y,
                    &format!("Trash ({})", st.trash.len()),
                );
                let mut do_empty = false;
                if ui.button(
                    Rect::new(cx + cw - 84.0, y - 3.0, 84.0, 18.0),
                    "Empty trash",
                    Some("trash"),
                    BtnStyle::Danger,
                    !st.trash.is_empty(),
                ) {
                    do_empty = true;
                }
                y += 14.0;
                let tlist = Rect::new(cx, y, cw, 66.0);
                ui.inset(tlist);
                let tview = Rect::new(tlist.x + 1.0, tlist.y + 1.0, tlist.w - 8.0, tlist.h - 2.0);
                let th = 20.0;
                let tcontent = (st.trash.len().max(1) as f32) * th + 2.0;
                let toff = ui.scroll_region(tlist, tcontent, tview.h, &mut st.trash_scroll);
                let mut restore_id: Option<String> = None;
                if st.trash.is_empty() {
                    ui.text(
                        FontKind::Label,
                        9,
                        C_DIM,
                        tlist.x + 6.0,
                        tlist.y + 8.0,
                        "Trash is empty.",
                    );
                }
                for (i, item) in st.trash.iter().enumerate() {
                    let ry = tview.y + 1.0 + i as f32 * th - toff;
                    if ry < tview.y - 0.01 || ry + th > tview.y + tview.h + 0.01 {
                        continue;
                    }
                    let row = Rect::new(tview.x + 1.0, ry, tview.w - 2.0, th - 1.0);
                    ui.icon("trash", row.x + 2.0, row.y + 3.0, 12.0, C_MUTED);
                    let meta = format!(
                        "{} · {}",
                        item.doc_type.label(),
                        item.deleted_at
                            .with_timezone(&chrono::Local)
                            .format("%d %b")
                    );
                    let mw = 92.0;
                    let title =
                        ui.truncate(FontKind::Label, 9, &item.title, row.w - 26.0 - mw - 56.0);
                    ui.text(
                        FontKind::Label,
                        9,
                        C_TEXT,
                        row.x + 18.0,
                        row.y + 4.0,
                        &title,
                    );
                    ui.text_right(
                        FontKind::Label,
                        8,
                        C_DIM,
                        row.x + row.w - 56.0,
                        row.y + 5.0,
                        &meta,
                    );
                    if ui.button(
                        Rect::new(row.x + row.w - 51.0, row.y + 1.0, 50.0, 17.0),
                        "Restore",
                        None,
                        BtnStyle::Normal,
                        true,
                    ) {
                        restore_id = Some(item.trash_id.clone());
                    }
                }
                ui.scrollbar(
                    Rect::new(tlist.x + tlist.w - 4.0, tlist.y + 1.0, 4.0, tlist.h - 2.0),
                    tcontent,
                    tview.h,
                    toff,
                );
                y += 70.0;

                // Message line (wrapped up to 2 lines).
                if let Some((msg, ok)) = &st.data_msg {
                    let col = if *ok { C_GREEN } else { C_RED };
                    ui.wrapped(FontKind::Label, 9, col, cx, y, cw, msg, 12.0, 2);
                }

                // Data actions.
                if backup_now {
                    match self.universe.backup_now() {
                        Ok(path) => {
                            let name = path
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            st.data_msg = Some((format!("Backup created: {name}"), true));
                            self.toast(format!("Backup created: {name}"), ToastKind::Success);
                            self.play(Sfx::Save);
                        }
                        Err(e) => {
                            st.data_msg = Some((format!("Backup failed: {e}"), false));
                            self.play(Sfx::Error);
                        }
                    }
                }
                if do_import {
                    let path = st.import_path.text.trim().to_string();
                    if path.is_empty() {
                        st.data_msg = Some(("Enter a folder path to import".to_string(), false));
                    } else {
                        match self.universe.import_markdown_dir(Path::new(&path)) {
                            Ok(report) => {
                                let mut msg = format!(
                                    "Imported {}, skipped {}",
                                    report.imported, report.skipped
                                );
                                if let Some(w) = report.warnings.first() {
                                    msg.push_str(&format!(" · {}", w));
                                }
                                st.data_msg = Some((msg.clone(), true));
                                self.toast(msg, ToastKind::Success);
                                self.play(Sfx::Save);
                                self.touch_layout();
                            }
                            Err(e) => {
                                st.data_msg = Some((format!("Import failed: {e}"), false));
                                self.play(Sfx::Error);
                            }
                        }
                    }
                }
                if do_export {
                    let path = st.export_path.text.trim().to_string();
                    if path.is_empty() {
                        st.data_msg = Some(("Enter a folder path to export".to_string(), false));
                    } else {
                        match self.universe.export_markdown_dir(Path::new(&path)) {
                            Ok(()) => {
                                let msg = format!("Exported Markdown to {path}");
                                st.data_msg = Some((msg.clone(), true));
                                self.toast(msg, ToastKind::Success);
                                self.play(Sfx::Save);
                            }
                            Err(e) => {
                                st.data_msg = Some((format!("Export failed: {e}"), false));
                                self.play(Sfx::Error);
                            }
                        }
                    }
                }
                if rebuild {
                    match self.universe.rebuild_index() {
                        Ok(()) => {
                            st.data_msg = Some(("Search index rebuilt".to_string(), true));
                            self.toast("Search index rebuilt", ToastKind::Success);
                            self.play(Sfx::Save);
                        }
                        Err(e) => {
                            st.data_msg = Some((format!("Rebuild failed: {e}"), false));
                            self.play(Sfx::Error);
                        }
                    }
                }
                if let Some(rid) = restore_id {
                    match self.universe.restore_trash(&rid) {
                        Ok(_) => {
                            let msg = "Document restored from trash".to_string();
                            st.data_msg = Some((msg.clone(), true));
                            self.toast(msg, ToastKind::Success);
                            self.play(Sfx::Create);
                            self.touch_layout();
                        }
                        Err(e) => {
                            st.data_msg = Some((format!("Restore failed: {e}"), false));
                            self.play(Sfx::Error);
                        }
                    }
                    st.trash = self.universe.list_trash().unwrap_or_default();
                }
                if do_empty {
                    match self.universe.empty_trash() {
                        Ok(n) => {
                            let msg = format!("Trash emptied ({n} removed)");
                            st.data_msg = Some((msg.clone(), true));
                            self.toast(msg, ToastKind::Success);
                            self.play(Sfx::Whoosh);
                        }
                        Err(e) => {
                            st.data_msg = Some((format!("Empty trash failed: {e}"), false));
                            self.play(Sfx::Error);
                        }
                    }
                    st.trash = self.universe.list_trash().unwrap_or_default();
                }
            }
            SettingsTab::Constellations => {
                let mut y = top;
                let consts = self.universe.meta.constellations.clone();
                ui.text(
                    FontKind::LabelBold,
                    10,
                    C_LAVENDER,
                    cx,
                    y,
                    &format!("Constellations ({})", consts.len()),
                );
                y += 16.0;
                // List inside an inset panel (scrollable, up to ~5 rows visible).
                let list = Rect::new(cx, y, cw, 170.0);
                ui.inset(list);
                let view = Rect::new(list.x + 1.0, list.y + 1.0, list.w - 6.0, list.h - 2.0);
                let row_h = 26.0;
                let content_h = (consts.len().max(1) as f32) * row_h + 4.0;
                if ui.input.wheel != 0.0 && list.contains(ui.input.mouse) {
                    ui.wheel_consumed = true;
                    self.settings_const_scroll -= ui.input.wheel * 24.0;
                }
                let max_off = (content_h - view.h).max(0.0);
                self.settings_const_scroll = self.settings_const_scroll.clamp(0.0, max_off);
                let offset = self.settings_const_scroll;
                let mut delete_id: Option<uuid::Uuid> = None;
                if consts.is_empty() {
                    ui.text(
                        FontKind::Label,
                        9,
                        C_DIM,
                        list.x + 8.0,
                        list.y + 10.0,
                        "No constellations yet. Create one below.",
                    );
                }
                for (i, c) in consts.iter().enumerate() {
                    let ry = view.y + 2.0 + i as f32 * row_h - offset;
                    if ry < view.y - 0.01 || ry + row_h > view.y + view.h + 0.01 {
                        continue;
                    }
                    let row = Rect::new(view.x + 2.0, ry, view.w - 4.0, row_h - 2.0);
                    let rgb = crate::format::hex_to_rgb(&c.color);
                    draw_rectangle(
                        row.x + 4.0,
                        row.y + 6.0,
                        10.0,
                        10.0,
                        Color::from_rgba(rgb[0], rgb[1], rgb[2], 255),
                    );
                    crate::gfx::frame(
                        Rect::new(row.x + 3.0, row.y + 5.0, 12.0, 12.0),
                        C_BORDER_DARK,
                        1.0,
                    );
                    let members = self.universe.docs_in_constellation(c.id).len();
                    let name = ui.truncate(FontKind::LabelBold, 10, &c.name, row.w - 150.0);
                    ui.text(
                        FontKind::LabelBold,
                        10,
                        C_TEXT,
                        row.x + 22.0,
                        row.y + 5.0,
                        &name,
                    );
                    let meta = format!("{members} docs · {}", c.color);
                    ui.text_right(
                        FontKind::Label,
                        8,
                        C_MUTED,
                        row.x + row.w - 58.0,
                        row.y + 6.0,
                        &meta,
                    );
                    if ui.button(
                        Rect::new(row.x + row.w - 52.0, row.y + 2.0, 50.0, 19.0),
                        "Delete",
                        Some("trash"),
                        BtnStyle::Danger,
                        true,
                    ) {
                        delete_id = Some(c.id);
                    }
                }
                ui.scrollbar(
                    Rect::new(list.x + list.w - 4.0, list.y + 1.0, 4.0, list.h - 2.0),
                    content_h,
                    view.h,
                    offset,
                );
                y += 182.0;

                // Create constellation.
                ui.text(
                    FontKind::LabelBold,
                    10,
                    C_GOLD_BRIGHT,
                    cx,
                    y,
                    "New constellation",
                );
                y += 16.0;
                let style = field_style();
                let color_w = 86.0;
                let create_w = 60.0;
                let name_rect = Rect::new(cx, y, cw - color_w - create_w - 8.0, 22.0);
                let _ = text_field(
                    ui,
                    &mut st.const_name,
                    &mut self.focus,
                    FOCUS_CONST_NAME,
                    name_rect,
                    "Name",
                    &style,
                    true,
                );
                let color_hex = CONST_COLORS[st.const_color_idx % CONST_COLORS.len()];
                let col_rect = Rect::new(name_rect.x + name_rect.w + 4.0, y, color_w, 22.0);
                let rgb = crate::format::hex_to_rgb(color_hex);
                draw_rectangle(
                    col_rect.x + 4.0,
                    col_rect.y + 5.0,
                    12.0,
                    12.0,
                    Color::from_rgba(rgb[0], rgb[1], rgb[2], 255),
                );
                if let Some(d) = ui.cycle_selector(col_rect, color_hex, true) {
                    let n = CONST_COLORS.len() as i32;
                    st.const_color_idx = (((st.const_color_idx as i32 + d) % n + n) % n) as usize;
                }
                let mut create_const = false;
                if ui.button(
                    Rect::new(col_rect.x + col_rect.w + 4.0, y, create_w, 22.0),
                    "Create",
                    Some("plus"),
                    BtnStyle::Gold,
                    true,
                ) {
                    create_const = true;
                }
                y += 32.0;
                ui.wrapped(FontKind::Label, 9, C_MUTED, cx, y, cw, "Deleting a constellation never deletes documents: members return to their type sectors.", 13.0, 2);

                if let Some(cid) = delete_id {
                    // Flush the editor first; abort when the flush fails.
                    if self.editor.is_some() && !self.flush_editor(false) {
                        self.toast("Save failed — constellation not deleted", ToastKind::Error);
                        self.play(Sfx::Error);
                    } else {
                        match self.universe.delete_constellation(cid) {
                            Ok(()) => {
                                if let Some(ed) = self.editor.as_mut() {
                                    if ed.draft.constellation_id == Some(cid) {
                                        ed.draft.constellation_id = None;
                                        ed.snapshot.constellation_id = None;
                                    }
                                }
                                self.touch_layout();
                                self.toast(
                                    "Constellation deleted (documents kept)",
                                    ToastKind::Info,
                                );
                                self.play(Sfx::Whoosh);
                            }
                            Err(e) => {
                                self.toast(format!("Delete failed: {e}"), ToastKind::Error);
                                self.play(Sfx::Error);
                            }
                        }
                    }
                }
                if create_const {
                    let name = st.const_name.text.trim().to_string();
                    if name.is_empty() {
                        self.toast("Enter a constellation name", ToastKind::Error);
                        self.play(Sfx::Error);
                    } else {
                        match self.universe.create_constellation(&name, color_hex) {
                            Ok(_) => {
                                st.const_name.clear();
                                st.const_color_idx = (st.const_color_idx + 1) % CONST_COLORS.len();
                                self.touch_layout();
                                self.toast(
                                    format!("Constellation '{name}' created"),
                                    ToastKind::Success,
                                );
                                self.play(Sfx::Create);
                            }
                            Err(e) => {
                                self.toast(format!("Create failed: {e}"), ToastKind::Error);
                                self.play(Sfx::Error);
                            }
                        }
                    }
                }
            }
            SettingsTab::About => {
                let mut y = top;
                ui.sprite_center(
                    "logo",
                    cx + 22.0,
                    y + 20.0,
                    Some(Vec2::new(40.0, 40.0)),
                    Color::new(1.0, 1.0, 1.0, 1.0),
                );
                ui.text(
                    FontKind::LabelBold,
                    12,
                    C_GOLD_BRIGHT,
                    cx + 50.0,
                    y + 4.0,
                    "QUAZAR Pixel Edition",
                );
                ui.text(
                    FontKind::Label,
                    9,
                    C_LAVENDER,
                    cx + 50.0,
                    y + 20.0,
                    &format!("Version {}", env!("CARGO_PKG_VERSION")),
                );
                ui.text(
                    FontKind::Label,
                    8,
                    C_MUTED,
                    cx + 50.0,
                    y + 32.0,
                    "2D pixel universe for your personal knowledge",
                );
                y += 52.0;
                let line = |ui: &Ui, y: &mut f32, text: &str, color: Color| {
                    let h = ui.wrapped(FontKind::Body, 12, color, cx, *y, cw, text, 14.0, 4);
                    *y += h + 6.0;
                };
                line(ui, &mut y, "Built on quazar-core (file-first Markdown vault, SQLite FTS5 search, tasks, calendar, links, Argon2 passwords) and macroquad 0.4.16 for 2D pixel rendering.", C_LAVENDER);
                line(ui, &mut y, "Fonts: Press Start 2P, Silkscreen and Pixelify Sans (SIL Open Font License 1.1, embedded).", C_LAVENDER);
                line(ui, &mut y, "Sprites, icons and chiptune audio were generated procedurally for QUAZAR and embedded into the binary.", C_LAVENDER);
                let logs = "Logs: stderr — run with RUST_LOG=info or RUST_LOG=debug.";
                ui.wrapped(FontKind::Label, 9, C_MUTED, cx, y, cw, logs, 13.0, 2);
                y += 20.0;
                let paths = format!(
                    "Vault: {}\nConfig: {}",
                    self.config.vault_root.display(),
                    self.paths.config_dir.display()
                );
                let h = ui.wrapped(FontKind::Label, 8, C_MUTED, cx, y, cw, &paths, 12.0, 4);
                y += h + 6.0;
                let keys = "Shortcuts: F1 Help · F3 Diagnostics · F11 Fullscreen · Ctrl+F Search · Ctrl+E Source/Preview · Ctrl+S Save · Ctrl+L Lock";
                ui.wrapped(FontKind::Label, 9, C_GOLD, cx, y, cw, keys, 13.0, 3);
                let _ = fmt_time_local(chrono::Local::now());
            }
        }

        self.settings_win = st;
        if close {
            self.on_settings_close();
            self.overlay = None;
            self.focus = None;
            self.play(Sfx::Whoosh);
        }
    }
}

/// Expose "now" formatting used by the Data tab's trash dates.
pub fn local_now_label() -> String {
    Utc::now()
        .with_timezone(&chrono::Local)
        .format("%d %b %Y")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use quazar_core::Paths;

    fn cfg_without_password() -> AppConfig {
        let root = std::env::temp_dir().join(format!("quazar-px-setcfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::from_root(&root);
        AppConfig::default_for(&paths)
    }

    #[test]
    fn password_change_validation_rules() {
        let mut cfg = cfg_without_password();
        assert!(!cfg.has_password());
        // Wrong current password only matters when a password exists.
        assert!(!cfg.verify_password("nope"));
        cfg.set_password("first-secret").unwrap();
        assert!(cfg.verify_password("first-secret"));
        assert!(!cfg.verify_password("nope"));
        // Clone-modify pattern: a failed save must leave the live config intact.
        let mut cloned = cfg.clone();
        cloned.set_password("second-secret").unwrap();
        assert!(cfg.verify_password("first-secret"), "original untouched");
        assert!(cloned.verify_password("second-secret"));
        // Empty new password is rejected by the core as well.
        assert!(cfg.set_password("   ").is_err());
        cfg.clear_password();
        assert!(!cfg.has_password());
        let _ = std::fs::remove_dir_all(
            std::env::temp_dir().join(format!("quazar-px-setcfg-{}", std::process::id())),
        );
    }

    #[test]
    fn tab_layout_fits_the_window_width() {
        let total: f32 = SETTINGS_TABS.iter().map(|(_, _, w)| w + 3.0).sum();
        assert!(total <= SETTINGS_RECT.w - 24.0 + 0.01, "tabs width {total}");
        let tabs: std::collections::HashSet<SettingsTab> =
            SETTINGS_TABS.iter().map(|(t, _, _)| *t).collect();
        assert_eq!(tabs.len(), 6);
    }

    #[test]
    fn cycle_helpers_handle_unknown_values() {
        assert_eq!(cycle_pos(&QUALITY_ORDER, QualityPreset::High), 3);
        assert_eq!(cycle_pos(&QUALITY_ORDER, QualityPreset::Medium), 2);
        assert_eq!(cycle_pos(&DIM_DAYS, 30), 4);
        assert_eq!(cycle_pos(&DIM_DAYS, 999), 0);
        assert_eq!(CONST_COLORS.len(), 6);
        assert!(!local_now_label().is_empty());
    }
}
