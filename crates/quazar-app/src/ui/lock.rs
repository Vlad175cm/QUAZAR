//! Lock screen: full-screen dark overlay with slow parallax drift and a
//! centered ornate pixel card. Esc never bypasses it; only the password,
//! Unlock and Quit work here.

use chrono::Local;
use macroquad::prelude::*;
use quazar_core::AppConfig;

use crate::app::{QuazarApp, ToastKind};
use crate::audio::ambient_for_palette;
use crate::gfx::{
    fill, text_field, with_alpha, BtnStyle, FieldStyle, FontKind, Ui, C_GOLD_BRIGHT, C_LAVENDER,
    C_PINK, C_RED, C_TEXT, H, W,
};
use crate::input::{InputFrame, TextEdit};
use crate::world::{wrap_layer, BG_TILE_H, BG_TILE_W};

/// Focus slot on the lock card: 0 = password, 1 = Unlock, 2 = Quit.
pub const LOCK_FOCUS_PASSWORD: u64 = 9001;

/// Lock screen state.
#[derive(Clone, Debug)]
pub struct LockState {
    pub locked: bool,
    pub password: TextEdit,
    pub focus_tab: u8,
    pub error: Option<String>,
    /// Seconds since the last failed attempt (drives shake + red flash).
    pub deny_t: f32,
    pub shake_seed: u32,
    pub pre_lock_pose: Option<crate::camera::CameraPose>,
    /// Free-running time for the drifting background.
    pub drift: f32,
    /// Seconds since a successful unlock (drives the warm edge flash).
    pub unlock_flash: f32,
}

impl LockState {
    pub fn new(locked: bool) -> Self {
        LockState {
            locked,
            password: TextEdit::masked(),
            focus_tab: 0,
            error: None,
            deny_t: 9.0,
            shake_seed: 0,
            pre_lock_pose: None,
            drift: 0.0,
            unlock_flash: 0.0,
        }
    }
}

/// Pure helper: what should happen when the lock card is submitted?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockSubmit {
    Deny,
    Unlock,
    Quit,
}

pub fn submit_decision(config: &AppConfig, focus_tab: u8, password: &str) -> LockSubmit {
    if focus_tab == 2 {
        return LockSubmit::Quit;
    }
    if password.is_empty() {
        return LockSubmit::Deny;
    }
    if config.verify_password(password) {
        LockSubmit::Unlock
    } else {
        LockSubmit::Deny
    }
}

impl QuazarApp {
    /// Try to lock the interface. Flushes the editor and Day buffers first;
    /// if saving fails the lock is aborted (toast) and the idle timer snoozed.
    pub fn request_lock(&mut self, reason: &str, ui: &mut Ui) -> bool {
        if self.lock.locked || !self.config.has_password() {
            return false;
        }
        if self.editor.is_some() && !self.flush_editor(false) {
            self.toast("Save failed — not locking", ToastKind::Error);
            self.idle_secs = 0.0;
            self.play(crate::audio::Sfx::Error);
            return false;
        }
        if self.day.is_some() && !self.flush_day(false) {
            self.toast("Save failed — not locking", ToastKind::Error);
            self.idle_secs = 0.0;
            self.play(crate::audio::Sfx::Error);
            return false;
        }
        // Close transient overlays / radial menu.
        self.radial.close();
        self.overlay = None;
        self.scene_press = None;
        self.search.sel_doc = None;
        self.focus = None;
        // Save the camera pose before locking.
        self.lock.pre_lock_pose = Some(self.camera.target);
        self.save_ui_state();
        self.lock.locked = true;
        self.lock.password.clear();
        self.lock.error = None;
        self.lock.focus_tab = 0;
        self.lock.deny_t = 9.0;
        self.audio.stop_ambient();
        log::info!("interface locked: {reason}");
        let _ = ui;
        true
    }

    fn lock_submit(&mut self, ui: &mut Ui) {
        let decision = submit_decision(&self.config, self.lock.focus_tab, &self.lock.password.text);
        match decision {
            LockSubmit::Quit => self.request_exit(),
            LockSubmit::Deny => {
                log::info!("lock screen: access denied");
                self.lock.error = Some("Access denied".to_string());
                self.lock.deny_t = 0.0;
                self.lock.shake_seed = self.lock.shake_seed.wrapping_add(1);
                self.lock.password.clear();
                self.lock.focus_tab = 0;
                self.focus = None;
                self.play(crate::audio::Sfx::Deny);
                let _ = ui;
            }
            LockSubmit::Unlock => {
                log::info!("lock screen: unlocked with password");
                self.lock.locked = false;
                self.lock.password.clear();
                self.lock.error = None;
                self.lock.focus_tab = 0;
                self.lock.unlock_flash = 0.55;
                self.focus = None;
                self.play(crate::audio::Sfx::Unlock);
                let track = ambient_for_palette(&self.universe.meta.palette);
                self.audio.set_ambient(track);
                if let Some(pose) = self.lock.pre_lock_pose.take() {
                    self.camera.fly_to(pose, 0.8, self.config.reduce_motion);
                }
                self.toast("Unlocked", ToastKind::Success);
                self.save_ui_state();
            }
        }
    }

    /// One frame while locked: drifting space background + lock card.
    pub(crate) fn update_locked(&mut self, ui: &mut Ui) {
        let input = ui.input.clone();
        self.lock.drift += ui.dt;
        if self.lock.locked {
            self.lock.deny_t += ui.dt;
        } else if self.lock.unlock_flash > 0.0 {
            self.lock.unlock_flash = (self.lock.unlock_flash - ui.dt).max(0.0);
        }
        // Handle keyboard for the card.
        if input.key_pressed(KeyCode::Tab) {
            self.lock.focus_tab = (self.lock.focus_tab + 1) % 3;
            self.play(crate::audio::Sfx::Hover);
        }
        // When the password field is focused it handles Enter itself (through
        // `text_field` → `out.submitted`); only handle Enter here for the
        // Unlock / Quit button focus slots, otherwise a single key press would
        // be submitted twice.
        if (input.key_pressed(KeyCode::Enter) || input.key_pressed(KeyCode::KpEnter))
            && self.lock.focus_tab != 0
        {
            self.lock_submit(ui);
            if self.pending_exit || !self.lock.locked {
                if !self.lock.locked {
                    self.draw_lock_screen(ui);
                }
                return;
            }
        }
        self.draw_lock_screen(ui);
    }

    fn draw_lock_background(&self, ui: &Ui) {
        let pal = crate::scene::space_palette(&self.universe.meta.palette);
        const BANDS: usize = 12;
        for i in 0..BANDS {
            let t = i as f32 / (BANDS - 1) as f32;
            let col = Color::new(
                pal[0].r + (pal[1].r - pal[0].r) * t,
                pal[0].g + (pal[1].g - pal[0].g) * t,
                pal[0].b + (pal[1].b - pal[0].b) * t,
                1.0,
            );
            draw_rectangle(
                0.0,
                (i as f32 * H / BANDS as f32).floor(),
                W,
                (H / BANDS as f32).ceil(),
                col,
            );
        }
        // Slow parallax drift: a virtual camera sliding over the star tile.
        let mut cam = self.camera.clone();
        let drift_x = self.lock.drift * 9.0;
        let drift_y = self.lock.drift * 3.5;
        cam.set_pose(
            crate::camera::CameraPose::new(Vec2::new(drift_x, drift_y), 1.0),
            true,
        );
        let tile = Vec2::new(BG_TILE_W, BG_TILE_H);
        let view = Vec2::new(W, H);
        for (i, s) in self.bg_stars.iter().enumerate() {
            if let Some(sp) = wrap_layer(Vec2::new(s.x, s.y), &cam, s.parallax, tile, view) {
                let tw = 0.6 + 0.4 * (self.lock.drift * s.speed + s.phase).sin();
                let col = if s.warm {
                    crate::gfx::C_PEACH
                } else if i % 5 == 0 {
                    crate::gfx::C_CYAN
                } else {
                    C_LAVENDER
                };
                draw_rectangle(
                    sp.x.round(),
                    sp.y.round(),
                    s.size,
                    s.size,
                    with_alpha(col, 0.7 * s.base * tw),
                );
            }
        }
        // A dimmed black hole far behind the card.
        let bob = (self.lock.drift * 0.4).sin() * 4.0;
        ui.sprite_center(
            "blackhole",
            W * 0.5,
            H * 0.5 + 10.0 + bob,
            Some(Vec2::new(216.0, 144.0)),
            Color::new(1.0, 1.0, 1.0, 0.35),
        );
        // Dark veil.
        draw_rectangle(0.0, 0.0, W, H, Color::new(0.03, 0.02, 0.08, 0.62));
    }

    fn draw_lock_screen(&mut self, ui: &mut Ui) {
        self.draw_lock_background(ui);
        if !self.lock.locked {
            // Brief warm edge flash right after unlocking.
            let a = (self.lock.unlock_flash / 0.55).clamp(0.0, 1.0) * 0.35;
            if a > 0.01 {
                fill(Rect::new(0.0, 0.0, W, 6.0), with_alpha(C_GOLD_BRIGHT, a));
                fill(
                    Rect::new(0.0, H - 6.0, W, 6.0),
                    with_alpha(C_GOLD_BRIGHT, a),
                );
            }
            return;
        }

        // Shake + red edge flash on denied attempts.
        let deny_k = if self.lock.deny_t < 0.4 {
            1.0 - self.lock.deny_t / 0.4
        } else {
            0.0
        };
        let shake = if deny_k > 0.0 {
            ((self.lock.deny_t * 55.0).sin() * 6.0 * deny_k).round()
        } else {
            0.0
        };
        let bob = (self.lock.drift * 0.9).sin() * 3.0;
        let w = 304.0;
        let h = 250.0;
        let card = Rect::new(
            ((W - w) * 0.5 + shake).round(),
            ((H - h) * 0.5 + bob).round(),
            w,
            h,
        );
        ui.panel(card);

        // Logo + titles.
        ui.sprite_center(
            "logo",
            card.x + w * 0.5,
            card.y + 40.0,
            Some(Vec2::new(40.0, 40.0)),
            Color::new(1.0, 1.0, 1.0, 1.0),
        );
        ui.text_center(
            FontKind::Heading,
            14,
            C_GOLD_BRIGHT,
            card.x + w * 0.5,
            card.y + 66.0,
            "QUAZAR",
        );
        ui.text_center(
            FontKind::Label,
            10,
            C_LAVENDER,
            card.x + w * 0.5,
            card.y + 88.0,
            "Event horizon access",
        );

        // Password field.
        let field = Rect::new(card.x + 40.0, card.y + 110.0, w - 80.0, 28.0);
        let mut field_focus = if self.lock.focus_tab == 0 {
            Some(LOCK_FOCUS_PASSWORD)
        } else {
            None
        };
        let style = FieldStyle {
            font: FontKind::Label,
            size: 11,
            text: C_TEXT,
            placeholder: crate::gfx::C_DIM,
            line_h: 15.0,
            pad: 6.0,
        };
        let before_click =
            ui.input.left_pressed && field.contains(ui.input.mouse) && !ui.click_consumed;
        let out = text_field(
            ui,
            &mut self.lock.password,
            &mut field_focus,
            LOCK_FOCUS_PASSWORD,
            field,
            "Password",
            &style,
            true,
        );
        if before_click || field_focus == Some(LOCK_FOCUS_PASSWORD) {
            self.lock.focus_tab = 0;
        } else if self.lock.focus_tab == 0 && ui.input.left_pressed && !ui.click_consumed {
            // Clicking outside the field moves focus to the Unlock button.
            self.lock.focus_tab = 1;
        }
        if out.submitted {
            self.lock_submit(ui);
            if !self.lock.locked {
                // Successful unlock: draw the outgoing frame without the card.
                let a = (self.lock.unlock_flash / 0.55).clamp(0.0, 1.0) * 0.35;
                if a > 0.01 {
                    fill(Rect::new(0.0, 0.0, W, 6.0), with_alpha(C_GOLD_BRIGHT, a));
                    fill(
                        Rect::new(0.0, H - 6.0, W, 6.0),
                        with_alpha(C_GOLD_BRIGHT, a),
                    );
                }
                return;
            }
        }

        // Unlock / Quit buttons.
        let unlock = Rect::new(card.x + 40.0, card.y + 152.0, 106.0, 28.0);
        let quit = Rect::new(card.x + w - 146.0, card.y + 152.0, 106.0, 28.0);
        if self.lock.focus_tab == 1 {
            crate::gfx::frame(
                Rect::new(
                    unlock.x - 2.0,
                    unlock.y - 2.0,
                    unlock.w + 4.0,
                    unlock.h + 4.0,
                ),
                C_PINK,
                1.0,
            );
        }
        if self.lock.focus_tab == 2 {
            crate::gfx::frame(
                Rect::new(quit.x - 2.0, quit.y - 2.0, quit.w + 4.0, quit.h + 4.0),
                C_PINK,
                1.0,
            );
        }
        if ui.button(unlock, "Unlock", Some("lock"), BtnStyle::Gold, true) {
            self.lock.focus_tab = 1;
            self.lock_submit(ui);
            return;
        }
        if ui.button(quit, "Quit", Some("close"), BtnStyle::Danger, true) {
            self.lock.focus_tab = 2;
            self.request_exit();
            return;
        }
        // Clicking a button must not also move the focus to Unlock via the
        // "clicked outside the field" rule above — button handlers ran later,
        // so the rule only fires when no button consumed the press.

        // Error / hint line.
        if let Some(err) = &self.lock.error {
            ui.text_center(
                FontKind::LabelBold,
                10,
                C_RED,
                card.x + w * 0.5,
                card.y + 192.0,
                err,
            );
        } else {
            ui.text_center(
                FontKind::Label,
                9,
                crate::gfx::C_MUTED,
                card.x + w * 0.5,
                card.y + 192.0,
                "Enter to unlock · Tab to move focus",
            );
        }
        ui.text_center(
            FontKind::Label,
            8,
            with_alpha(C_LAVENDER, 0.55),
            card.x + w * 0.5,
            card.y + 214.0,
            "Password locks this interface only —",
        );
        ui.text_center(
            FontKind::Label,
            8,
            with_alpha(C_LAVENDER, 0.55),
            card.x + w * 0.5,
            card.y + 226.0,
            "vault files stay plain Markdown",
        );

        // Red edge flash on denial.
        if deny_k > 0.0 {
            let red = with_alpha(C_RED, deny_k * 0.38);
            fill(Rect::new(0.0, 0.0, W, 8.0), red);
            fill(Rect::new(0.0, H - 8.0, W, 8.0), red);
            fill(Rect::new(0.0, 0.0, 8.0, H), red);
            fill(Rect::new(W - 8.0, 0.0, 8.0, H), red);
        }
        let _ = (InputFrame::default(), Local::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quazar_core::Paths;

    fn test_config_with_password(pw: &str) -> AppConfig {
        let root = std::env::temp_dir().join(format!("quazar-px-lockcfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::from_root(&root);
        let mut cfg = AppConfig::default_for(&paths);
        cfg.set_password(pw).unwrap();
        cfg
    }

    #[test]
    fn lock_submit_decision_handles_wrong_right_empty_and_quit() {
        let cfg = test_config_with_password("hunter2");
        assert_eq!(submit_decision(&cfg, 0, "hunter2"), LockSubmit::Unlock);
        assert_eq!(submit_decision(&cfg, 1, "hunter2"), LockSubmit::Unlock);
        assert_eq!(submit_decision(&cfg, 0, "wrong"), LockSubmit::Deny);
        assert_eq!(submit_decision(&cfg, 0, ""), LockSubmit::Deny);
        assert_eq!(submit_decision(&cfg, 2, "hunter2"), LockSubmit::Quit);
        assert_eq!(submit_decision(&cfg, 2, ""), LockSubmit::Quit);
        // No password configured: nothing unlocks.
        let root = std::env::temp_dir().join(format!("quazar-px-lockcfg2-{}", std::process::id()));
        let paths = Paths::from_root(&root);
        let empty = AppConfig::default_for(&paths);
        assert!(!empty.has_password());
        assert_eq!(submit_decision(&empty, 0, "anything"), LockSubmit::Deny);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lock_state_starts_clean() {
        let s = LockState::new(true);
        assert!(s.locked);
        assert!(s.password.text.is_empty());
        assert!(s.password.mask);
        assert_eq!(s.focus_tab, 0);
        assert!(s.error.is_none());
        let s2 = LockState::new(false);
        assert!(!s2.locked);
    }
}
