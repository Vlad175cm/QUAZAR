//! Cinematic full-screen lock UI drawn over the 3D scene while locked.
//!
//! The camera slowly orbits the black hole; the card holds the only
//! interactive widget (masked password field, Unlock, Quit). A wrong password
//! plays a soft red edge pulse, shakes the card and clears the input.

use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Pos2, RichText, Shadow, Stroke,
    StrokeKind, Vec2,
};

use crate::app::QuazarApp;
use crate::audio::Sfx;
use crate::theme::{self, DANGER, GOLD, MUTED, TEXT};

impl QuazarApp {
    pub(crate) fn draw_lock_ui(&mut self, ctx: &egui::Context, now: Instant) {
        let screen = ctx.screen_rect();

        // ---- Full-screen dim + red edge pulse on denied attempt -----------
        let denied_elapsed = self
            .lock_denied_at
            .map(|t| now.saturating_duration_since(t).as_secs_f32());
        egui::Area::new(egui::Id::new("quazar-lock-dim"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::ZERO)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                let painter = ui.painter();
                painter.rect_filled(screen, 0, Color32::from_rgba_unmultiplied(2, 3, 7, 148));
                if let Some(e) = denied_elapsed {
                    if e < 0.7 {
                        let k = (1.0 - e / 0.7).clamp(0.0, 1.0);
                        let pulse = k * k;
                        painter.rect_filled(
                            screen,
                            0,
                            Color32::from_rgba_unmultiplied(255, 60, 60, (pulse * 26.0) as u8),
                        );
                        for (width, alpha) in [(34.0_f32, 0.28_f32), (16.0, 0.55), (5.0, 1.0)] {
                            painter.rect_stroke(
                                screen,
                                CornerRadius::ZERO,
                                Stroke::new(
                                    width,
                                    Color32::from_rgba_unmultiplied(
                                        255,
                                        84,
                                        84,
                                        (pulse * alpha * 255.0) as u8,
                                    ),
                                ),
                                StrokeKind::Inside,
                            );
                        }
                    }
                }
            });

        // ---- Shake offset --------------------------------------------------
        let shake_x = denied_elapsed
            .map(|e| {
                if e < 0.45 {
                    (e * 48.0).sin() * 11.0 * (1.0 - e / 0.45)
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0);

        let mut submitted = false;
        let mut quit = false;

        egui::Area::new(egui::Id::new("quazar-lock-card"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, [shake_x, 0.0])
            .show(ctx, |ui| {
                let frame = egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(10, 12, 22, 244))
                    .stroke(Stroke::new(1.2_f32, theme::gold_alpha(0.55)))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::same(34))
                    .shadow(Shadow {
                        offset: [0, 10],
                        blur: 44,
                        spread: 0,
                        color: Color32::from_rgba_unmultiplied(0, 0, 0, 150),
                    });
                frame.show(ui, |ui| {
                    ui.set_width(380.0);
                    ui.vertical_centered(|ui| {
                        // Wordmark with wide letter spacing.
                        let (word_rect, _) =
                            ui.allocate_exact_size(Vec2::new(380.0, 44.0), egui::Sense::hover());
                        theme::paint_tracked_text(
                            ui.painter(),
                            word_rect.center() + Vec2::new(0.0, 1.5),
                            Align2::CENTER_CENTER,
                            "QUAZAR",
                            FontId::proportional(34.0),
                            Color32::from_rgba_unmultiplied(0, 0, 0, 160),
                            11.0,
                        );
                        theme::paint_tracked_text(
                            ui.painter(),
                            word_rect.center(),
                            Align2::CENTER_CENTER,
                            "QUAZAR",
                            FontId::proportional(34.0),
                            GOLD,
                            11.0,
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("Event horizon access")
                                .color(MUTED)
                                .size(13.0),
                        );
                        ui.add_space(14.0);
                        // Thin gold divider.
                        let (div_rect, _) =
                            ui.allocate_exact_size(Vec2::new(380.0, 8.0), egui::Sense::hover());
                        ui.painter().hline(
                            (div_rect.left() + 46.0)..=(div_rect.right() - 46.0),
                            div_rect.center().y,
                            Stroke::new(1.0_f32, theme::gold_alpha(0.45)),
                        );
                        ui.add_space(14.0);

                        // Masked password field (auto-focused).
                        let edit = egui::TextEdit::singleline(&mut self.lock_input)
                            .password(true)
                            .hint_text("Password")
                            .font(FontId::proportional(16.0))
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(14, 11));
                        let resp = ui.add(edit);
                        if self.lock_focus_requested {
                            resp.request_focus();
                            self.lock_focus_requested = false;
                        }
                        let enter_in_field =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.add_space(10.0);

                        // Unlock button.
                        let btn = ui.add_sized([380.0, 40.0], theme::primary_button("Unlock"));
                        if btn.clicked() || enter_in_field {
                            submitted = true;
                        }
                        ui.add_space(6.0);

                        // Status / error line (reserved height avoids jumps).
                        let (status_rect, _) =
                            ui.allocate_exact_size(Vec2::new(380.0, 24.0), egui::Sense::hover());
                        let (status, color, size) = if let Some(err) = &self.lock_error {
                            (err.as_str(), DANGER, 13.5)
                        } else {
                            ("Interface lock · The universe waits", MUTED, 11.5)
                        };
                        ui.painter().text(
                            status_rect.center(),
                            Align2::CENTER_CENTER,
                            status,
                            FontId::proportional(size),
                            color,
                        );
                        ui.add_space(4.0);
                        if ui.add(theme::ghost_button("Quit")).clicked() {
                            quit = true;
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Vault files stay plain Markdown on disk.")
                                .color(theme::with_alpha(MUTED, 0.75))
                                .size(10.5),
                        );
                        let _ = (TEXT, DANGER);
                    });
                });
            });

        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if submitted {
            self.attempt_unlock(ctx);
        }
    }

    /// Verify the typed password. Success unlocks, plays Unlock and flies the
    /// camera back to the saved pose; failure shakes + beeps and clears input.
    pub(crate) fn attempt_unlock(&mut self, ctx: &egui::Context) {
        if self.config.verify_password(&self.lock_input) {
            self.locked = false;
            self.lock_input.clear();
            self.lock_error = None;
            self.lock_denied_at = None;
            self.audio.sfx(Sfx::Unlock);
            let mut pose = self
                .pre_lock_pose
                .or_else(|| self.ui_state.camera_pose(self.config.camera_fov))
                .unwrap_or_else(|| self.home_pose());
            pose.fov_y = self.config.camera_fov.clamp(40.0, 75.0);
            self.camera.fly_to(pose, 1.1);
            self.last_activity = Instant::now();
            self.pre_lock_pose = None;
            self.was_flying = true;
            log::info!("interface unlocked");
        } else {
            self.lock_error = Some("Access denied".to_string());
            self.lock_denied_at = Some(Instant::now());
            self.lock_input.clear();
            self.lock_focus_requested = true;
            self.audio.sfx(Sfx::Deny);
            let _ = ctx;
            log::info!("unlock attempt denied");
        }
    }
}
