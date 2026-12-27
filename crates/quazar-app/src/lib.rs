//! QUAZAR Pixel Edition — a 2D pixel universe client built on `quazar-core`
//! and rendered with macroquad 0.4.16.
//!
//! Entry point: [`run_app`] (called from `main.rs` inside a macroquad window).

pub mod app;
pub mod assets;
pub mod audio;
pub mod backup_rotation;
pub mod camera;
pub mod cli;
pub mod effects;
pub mod format;
pub mod gfx;
pub mod input;
pub mod markdown_view;
pub mod scene;
pub mod ui;
pub mod ui_state;
pub mod world;

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use macroquad::input::prevent_quit;
use macroquad::miniquad::window::set_mouse_cursor;
use macroquad::miniquad::CursorIcon;
use macroquad::prelude::*;

use crate::app::QuazarApp;
use crate::assets::Assets;
use crate::audio::AudioState;
use crate::cli::Cli;
use crate::gfx::Fonts;
use crate::input::{InputFrame, ViewportMap};

static INSTANCE_LOCK: Mutex<Option<File>> = Mutex::new(None);

/// Path of the single-instance lock file: `$XDG_RUNTIME_DIR/quazar.lock` with
/// a `/tmp` fallback.
pub fn instance_lock_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("quazar.lock");
        }
    }
    let uid = unsafe { libc::getuid() };
    std::env::temp_dir().join(format!("quazar-{uid}.lock"))
}

/// Acquire an exclusive advisory lock (`flock`) so only one QUAZAR instance
/// runs at a time. Stale lock files from crashed processes never block because
/// the kernel releases the lock with the process.
pub fn acquire_instance_lock() -> Result<(), String> {
    let path = instance_lock_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut file = match OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
    {
        Ok(f) => f,
        Err(e) => return Err(format!("cannot open instance lock {}: {e}", path.display())),
    };
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let mut pid = String::new();
        let _ = file.read_to_string(&mut pid);
        let pid = pid.trim();
        if pid.is_empty() {
            return Err("QUAZAR is already running".to_string());
        }
        return Err(format!("QUAZAR is already running (pid {pid})"));
    }
    // We own the lock: record our PID (truncate first).
    let _ = file.set_len(0);
    let _ = file.seek(SeekFrom::Start(0));
    let _ = write!(file, "{}", std::process::id());
    let _ = file.flush();
    if let Ok(mut guard) = INSTANCE_LOCK.lock() {
        *guard = Some(file);
    }
    Ok(())
}

/// Release the single-instance lock and remove the lock file.
pub fn release_instance_lock() {
    if let Ok(mut guard) = INSTANCE_LOCK.lock() {
        if let Some(file) = guard.take() {
            let path = instance_lock_path();
            // Remove the path first, then close (releasing the flock).
            let _ = std::fs::remove_file(&path);
            drop(file);
        }
    }
}

/// Main application coroutine: load resources, render the logical 720×450
/// canvas into a render target, blit it with nearest-neighbour integer
/// scaling and run the app loop until exit.
pub async fn run_app(cli: Cli) {
    let mut app = match QuazarApp::new(cli.clone()) {
        Ok(a) => a,
        Err(e) => {
            log::error!("startup failed: {e}");
            eprintln!("quazar: {e}");
            release_instance_lock();
            std::process::exit(1);
        }
    };
    let fonts = Fonts::load();
    let assets = Assets::load();
    let (master, music, sfx, muted) = (
        app.config.master_volume,
        app.config.music_volume,
        app.config.sfx_volume,
        app.config.muted,
    );
    let mut audio = if cli.no_audio {
        log::info!("audio disabled by --no-audio");
        AudioState::disabled(master, music, sfx, muted)
    } else {
        AudioState::load(master, music, sfx, muted).await
    };
    // Apply live config values (config may have been normalized at startup).
    let (m, mu, s, x) = (
        app.config.master_volume,
        app.config.music_volume,
        app.config.sfx_volume,
        app.config.muted,
    );
    audio.update_levels(m, mu, s, x);
    app.set_audio(audio);

    // Logical canvas render target + camera.
    let target = render_target(gfx::W as u32, gfx::H as u32);
    target.texture.set_filter(FilterMode::Nearest);
    let mut logical_cam = Camera2D::from_display_rect(Rect::new(0.0, 0.0, gfx::W, gfx::H));
    logical_cam.render_target = Some(target.clone());

    // Intercept the window-manager close request for a clean shutdown.
    prevent_quit();
    let start = get_time();
    let mut last = start;
    let mut last_cursor = CursorIcon::Default;
    let mut frames: u32 = 0;

    loop {
        let t = get_time();
        let dt = ((t - last) as f32).clamp(0.0001, 0.1);
        last = t;
        let elapsed = (t - start) as f32;

        // Input snapshot in logical coordinates.
        let win_w = screen_width();
        let win_h = screen_height();
        let map = ViewportMap::from_window(win_w, win_h);
        let input = InputFrame::capture(&map);

        // --- Draw into the logical 720×450 render target --------------------
        set_camera(&logical_cam);
        clear_background(gfx::C_VOID);
        {
            let mut ui = gfx::Ui::new(&input, &fonts, &assets, elapsed, dt);
            app.frame(&mut ui);
            // Cursor icon: hand over clickable things, default otherwise.
            let want = if ui.hover_hand {
                CursorIcon::Pointer
            } else {
                CursorIcon::Default
            };
            if want != last_cursor {
                set_mouse_cursor(want);
                last_cursor = want;
            }
        }

        // --- Blit the logical canvas to the window (integer scale, letterbox) -
        let (dx, dy, dw, dh) = map.dest_rect();
        set_default_camera();
        clear_background(Color::new(0.012, 0.008, 0.03, 1.0));
        draw_texture_ex(
            &target.texture,
            dx,
            dy,
            WHITE,
            DrawTextureParams {
                dest_size: Some(Vec2::new(dw, dh)),
                flip_y: true,
                ..Default::default()
            },
        );

        // --- Screenshot capture + clean exit ---------------------------------
        frames = frames.wrapping_add(1);
        if app.elapsed >= app.screenshot_at && frames >= 2 {
            if let Some(path) = app.screenshot.clone() {
                capture_screenshot(&path);
                log::info!("screenshot saved to {}", path.display());
                app.save_ui_state();
                app.audio.shutdown();
                release_instance_lock();
                std::process::exit(0);
            }
        }

        next_frame().await;
    }
}

fn capture_screenshot(path: &Path) {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let image = get_screen_data();
    let path_str = path.to_string_lossy().to_string();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        image.export_png(&path_str);
    }));
    if res.is_err() {
        log::error!("could not write screenshot to {path_str}");
    }
}
