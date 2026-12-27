//! Pixel effects: star birth bursts, project supernovae, universe portal
//! flashes and new-year fireworks. Honours `reduce_motion`.

use macroquad::prelude::*;

use crate::camera::Camera;
use crate::gfx::{
    with_alpha, Ui, C_BORDER_DARK, C_CYAN, C_GOLD, C_GOLD_BRIGHT, C_LAVENDER, C_ORANGE, C_PEACH,
    C_PINK, C_PURPLE, C_TEXT, C_VIOLET, H, W,
};
use crate::world::hash01;

/// Kind of visual effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectKind {
    Birth,
    Supernova,
    Portal,
    NewYear,
}

/// A running effect anchored at a world position (Portal/NewYear at the BH).
#[derive(Clone, Debug)]
pub struct Effect {
    pub kind: EffectKind,
    pub start: f32,
    pub pos: Vec2,
    pub color: Color,
    pub seed: u32,
}

impl Effect {
    pub fn new(kind: EffectKind, now: f32, pos: Vec2, color: Color, seed: u32) -> Self {
        Effect {
            kind,
            start: now,
            pos,
            color,
            seed,
        }
    }

    pub fn duration(&self, reduce_motion: bool) -> f32 {
        if reduce_motion {
            return 0.22;
        }
        match self.kind {
            EffectKind::Birth => 0.9,
            EffectKind::Supernova => 2.2,
            EffectKind::Portal => 1.25,
            EffectKind::NewYear => 1.5,
        }
    }

    /// Normalized progress `0..1`, or `None` when finished.
    pub fn progress(&self, now: f32, reduce_motion: bool) -> Option<f32> {
        let dur = self.duration(reduce_motion).max(0.01);
        let t = (now - self.start) / dur;
        (0.0..1.0).contains(&t).then_some(t)
    }
}

/// Remove finished effects.
pub fn prune(effects: &mut Vec<Effect>, now: f32, reduce_motion: bool) {
    effects.retain(|e| e.progress(now, reduce_motion).is_some());
}

/// Ring of pixel dots around `(cx, cy)`.
pub fn ring_dots(cx: f32, cy: f32, radius: f32, count: usize, color: Color, size: f32) {
    if radius <= 0.0 || count == 0 {
        return;
    }
    for i in 0..count {
        let a = i as f32 / count as f32 * std::f32::consts::TAU;
        let x = cx + a.cos() * radius;
        let y = cy + a.sin() * radius;
        draw_rectangle(x.round(), y.round(), size, size, color);
    }
}

/// Draw world-space particles/rings in logical screen space (already projected
/// through the camera).
pub fn draw_world_effects(
    ui: &Ui,
    cam: &Camera,
    effects: &[Effect],
    now: f32,
    reduce_motion: bool,
) {
    let _ = ui;
    for (ei, e) in effects.iter().enumerate() {
        let Some(t) = e.progress(now, reduce_motion) else {
            continue;
        };
        let c = cam.world_to_screen(e.pos);
        let fade = 1.0 - t;
        match e.kind {
            EffectKind::Birth => {
                let r = 6.0 + 30.0 * t;
                ring_dots(c.x, c.y, r, 20, with_alpha(e.color, fade), 2.0);
                ring_dots(
                    c.x,
                    c.y,
                    r * 0.6,
                    12,
                    with_alpha(C_GOLD_BRIGHT, fade * 0.9),
                    1.0,
                );
                for i in 0..8 {
                    let a = e.seed as f32 * 0.7 + i as f32 * std::f32::consts::TAU / 8.0;
                    let d = 5.0 + 34.0 * t;
                    let col = if i % 2 == 0 { C_GOLD_BRIGHT } else { C_PINK };
                    draw_rectangle(
                        (c.x + a.cos() * d).round(),
                        (c.y + a.sin() * d).round(),
                        2.0,
                        2.0,
                        with_alpha(col, fade),
                    );
                }
                if t < 0.6 {
                    let s = 11.0 + 14.0 * t;
                    let _ = ui.sprite_center(
                        "sparkle",
                        c.x,
                        c.y,
                        Some(Vec2::new(s, s)),
                        with_alpha(C_GOLD_BRIGHT, (1.0 - t / 0.6) * 0.9),
                    );
                }
            }
            EffectKind::Supernova => {
                // Three staggered expanding rings.
                for k in 0..3 {
                    let local = ((t - k as f32 * 0.12) / 0.72).clamp(0.0, 1.0);
                    if t < k as f32 * 0.12 {
                        continue;
                    }
                    let r = 10.0 + (120.0 + k as f32 * 34.0) * local;
                    let col = match k {
                        0 => C_TEXT,
                        1 => C_GOLD_BRIGHT,
                        _ => C_PINK,
                    };
                    ring_dots(
                        c.x,
                        c.y,
                        r,
                        28 + k * 8,
                        with_alpha(col, (1.0 - local) * fade.max(0.35)),
                        2.0,
                    );
                }
                // Radial particles with deterministic angles/speeds.
                for i in 0..30u32 {
                    let a = hash01(e.seed.wrapping_add(i * 17 + 3)) * std::f32::consts::TAU;
                    let speed = 40.0 + 150.0 * hash01(e.seed.wrapping_add(i * 29 + 11));
                    let d = 6.0 + speed * t;
                    let px = c.x + a.cos() * d;
                    let py = c.y + a.sin() * d + 14.0 * t * t; // slight pixel gravity
                    let col = match i % 4 {
                        0 => C_GOLD_BRIGHT,
                        1 => C_PINK,
                        2 => C_PEACH,
                        _ => C_VIOLET,
                    };
                    let sz = if i % 5 == 0 { 3.0 } else { 2.0 };
                    draw_rectangle(px.round(), py.round(), sz, sz, with_alpha(col, fade));
                }
                // Hot core flash.
                if t < 0.25 {
                    let s = 22.0 + 26.0 * (t / 0.25);
                    let a = (1.0 - t / 0.25).clamp(0.0, 1.0) * 0.75;
                    draw_rectangle(
                        c.x - s,
                        c.y - s,
                        s * 2.0,
                        s * 2.0,
                        with_alpha(C_GOLD_BRIGHT, a * 0.35),
                    );
                    draw_rectangle(
                        c.x - s * 0.5,
                        c.y - s * 0.5,
                        s,
                        s,
                        with_alpha(C_TEXT, a * 0.6),
                    );
                }
            }
            EffectKind::Portal | EffectKind::NewYear => {
                let (rings, max_r, palette): (usize, f32, [Color; 4]) =
                    if e.kind == EffectKind::Portal {
                        (3, 95.0, [C_VIOLET, C_PINK, C_GOLD_BRIGHT, C_CYAN])
                    } else {
                        (4, 140.0, [C_GOLD_BRIGHT, C_GOLD, C_PINK, C_VIOLET])
                    };
                for k in 0..rings {
                    let stagger = k as f32 * 0.1;
                    if t < stagger {
                        continue;
                    }
                    let local = ((t - stagger) / (1.0 - stagger)).clamp(0.0, 1.0);
                    let r = 18.0 + max_r * local;
                    ring_dots(
                        c.x,
                        c.y,
                        r,
                        26 + k * 6,
                        with_alpha(palette[(k + ei) % 4], (1.0 - local) * fade.max(0.3)),
                        2.0,
                    );
                }
                for i in 0..16u32 {
                    let a = hash01(e.seed.wrapping_add(i * 23 + 5)) * std::f32::consts::TAU;
                    let d = 12.0 + (70.0 + 60.0 * hash01(e.seed.wrapping_add(i * 7))) * t;
                    draw_rectangle(
                        (c.x + a.cos() * d).round(),
                        (c.y + a.sin() * d * 0.7).round(),
                        2.0,
                        2.0,
                        with_alpha(palette[(i as usize) % 4], fade),
                    );
                }
                if t < 0.3 {
                    let a = (1.0 - t / 0.3) * 0.35;
                    draw_rectangle(c.x - 80.0, c.y - 50.0, 160.0, 100.0, with_alpha(e.color, a));
                }
            }
        }
    }
}

/// Draw full-screen overlay flashes (portal warm flash, new-year glow).
pub fn draw_screen_effects(effects: &[Effect], now: f32, reduce_motion: bool) {
    let mut flash = 0.0f32;
    let mut color = C_GOLD_BRIGHT;
    for e in effects {
        let Some(t) = e.progress(now, reduce_motion) else {
            continue;
        };
        match e.kind {
            EffectKind::Portal => {
                let a = (1.0 - t) * (1.0 - t) * (if reduce_motion { 0.12 } else { 0.5 });
                if a > flash {
                    flash = a;
                    color = C_PEACH;
                }
            }
            EffectKind::NewYear => {
                let a = (1.0 - t).powi(2) * (if reduce_motion { 0.1 } else { 0.32 });
                if a > flash {
                    flash = a;
                    color = C_GOLD_BRIGHT;
                }
            }
            EffectKind::Supernova => {
                let a = (1.0 - t).powi(3) * (if reduce_motion { 0.05 } else { 0.14 });
                if a > flash {
                    flash = a;
                    color = C_ORANGE;
                }
            }
            EffectKind::Birth => {}
        }
    }
    if flash > 0.004 {
        draw_rectangle(0.0, 0.0, W, H, with_alpha(color, flash));
        // Vignette edges keep the warm flash readable in pixel style.
        draw_rectangle(0.0, 0.0, W, 6.0, with_alpha(C_BORDER_DARK, flash * 0.5));
        draw_rectangle(0.0, H - 6.0, W, 6.0, with_alpha(C_BORDER_DARK, flash * 0.5));
        let _ = C_PURPLE;
        let _ = C_LAVENDER;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_expire_and_prune_with_respect_to_reduce_motion() {
        let mut fx = vec![
            Effect::new(EffectKind::Birth, 10.0, Vec2::ZERO, C_GOLD, 1),
            Effect::new(EffectKind::Supernova, 10.0, Vec2::ZERO, C_ORANGE, 2),
            Effect::new(EffectKind::Portal, 10.0, Vec2::ZERO, C_PEACH, 3),
        ];
        assert_eq!(fx[0].progress(10.0, false), Some(0.0));
        assert!(fx[0].progress(10.5, false).is_some());
        assert!(fx[0].progress(11.0, false).is_none());
        assert!(fx[1].progress(12.0, false).is_some());
        assert!(fx[1].progress(12.3, false).is_none());
        // Reduce motion shortens everything to a brief flash.
        assert!(fx[1].progress(10.1, true).is_some());
        assert!(fx[1].progress(10.3, true).is_none());
        prune(&mut fx, 10.25, true);
        assert!(fx.is_empty());
        prune(&mut fx, 20.0, false);
        assert!(fx.is_empty());
    }
}
