//! HUD: logo + QUAZAR title, local clock and date, key hints and the little
//! planet emblem. The HUD never intercepts clicks.

use chrono::{DateTime, Local, Timelike};
use macroquad::prelude::*;

use crate::format::{fmt_date, fmt_time_local};
use crate::gfx::{
    with_alpha, FontKind, Ui, C_BORDER_DARK, C_GOLD, C_GOLD_BRIGHT, C_LAVENDER, C_PINK, C_PURPLE,
    C_PURPLE_DIM, H, W,
};

/// Draw the HUD. `show_hints` controls the bottom-left key hints and the
/// bottom-right planet emblem (hidden while a window or the radial menu is
/// open).
pub fn draw_hud(ui: &mut Ui, now_local: DateTime<Local>, show_hints: bool) {
    // --- Top-left: logo, title, subtitle --------------------------------
    ui.sprite_center(
        "logo",
        26.0,
        26.0,
        Some(Vec2::new(32.0, 32.0)),
        Color::new(1.0, 1.0, 1.0, 1.0),
    );
    let tw = ui.text(FontKind::Heading, 12, C_GOLD_BRIGHT, 48.0, 12.0, "QUAZAR");
    // Small sparkle after the title.
    ui.sprite_center(
        "sparkle",
        48.0 + tw + 8.0,
        18.0,
        Some(Vec2::new(8.0, 8.0)),
        with_alpha(C_PINK, 0.85),
    );
    ui.text(
        FontKind::Body,
        13,
        with_alpha(C_LAVENDER, 0.92),
        49.0,
        29.0,
        "Your personal universe",
    );

    // --- Top-right: clock + date -----------------------------------------
    let time = fmt_time_local(now_local);
    let date = fmt_date(now_local.date_naive());
    ui.text_right(FontKind::Heading, 14, C_GOLD_BRIGHT, W - 12.0, 10.0, &time);
    ui.text_right(FontKind::Label, 10, C_LAVENDER, W - 12.0, 30.0, &date);
    // Decorative line with a sparkle under the clock.
    let line_y = 46.0;
    draw_rectangle(W - 108.0, line_y, 80.0, 1.0, with_alpha(C_PURPLE, 0.55));
    ui.sprite_center(
        "sparkle",
        W - 18.0,
        line_y + 0.5,
        Some(Vec2::new(9.0, 9.0)),
        with_alpha(C_PINK, 0.8),
    );

    if !show_hints {
        return;
    }

    // --- Bottom-left: pixel key-cap hints ---------------------------------
    let hints: [(&str, &str); 4] = [
        ("WASD", "Move"),
        ("Drag", "Pan"),
        ("Wheel", "Zoom"),
        ("Esc", "Back"),
    ];
    let mut x = 12.0;
    let y = H - 24.0;
    for (key, action) in hints {
        let kw = ui.text_width(FontKind::Label, 8, key) + 10.0;
        let cap = Rect::new(x, y, kw, 15.0);
        draw_rectangle(cap.x, cap.y, cap.w, cap.h, with_alpha(C_BORDER_DARK, 0.85));
        draw_rectangle(
            cap.x + 1.0,
            cap.y + 1.0,
            cap.w - 2.0,
            cap.h - 2.0,
            with_alpha(C_PURPLE_DIM, 0.55),
        );
        draw_rectangle(cap.x, cap.y, cap.w, 1.0, with_alpha(C_PURPLE, 0.9));
        draw_rectangle(
            cap.x,
            cap.y + cap.h - 1.0,
            cap.w,
            1.0,
            with_alpha(C_PURPLE, 0.6),
        );
        ui.text(
            FontKind::Label,
            8,
            C_GOLD_BRIGHT,
            cap.x + 5.0,
            cap.y + 3.0,
            key,
        );
        x += cap.w + 4.0;
        x += ui.text(
            FontKind::Label,
            9,
            with_alpha(C_LAVENDER, 0.85),
            x,
            cap.y + 2.0,
            action,
        );
        x += 10.0;
    }

    // --- Bottom-right: little planet emblem with an orbiting sparkle ------
    let cx = W - 28.0;
    let cy = H - 26.0;
    let bob = (ui.now * 0.8).sin() * 1.5;
    ui.sprite_center(
        "planet_ice",
        cx,
        cy + bob,
        Some(Vec2::new(26.0, 26.0)),
        Color::new(1.0, 1.0, 1.0, 0.95),
    );
    let a = ui.now * 1.1;
    let sx = cx + a.cos() * 19.0;
    let sy = cy + bob + a.sin() * 8.0;
    ui.sprite_center(
        "sparkle",
        sx,
        sy,
        Some(Vec2::new(8.0, 8.0)),
        with_alpha(C_GOLD_BRIGHT, 0.85),
    );
    draw_rectangle(W - 56.0, H - 12.0, 44.0, 1.0, with_alpha(C_PURPLE, 0.35));
    let _ = (C_GOLD, now_local.hour());
    let _ = C_PINK;
}
