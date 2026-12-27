//! Application core: state, frame loop, input routing, camera gestures,
//! startup/backup/reminder logic and exit handling.
//!
//! UI modules in `src/ui/` extend `QuazarApp` with inherent `impl` blocks for
//! drawing and window flows.

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{Datelike, Duration, Local, NaiveDate, Utc};
use macroquad::input::{is_key_down, is_quit_requested, KeyCode};
use macroquad::prelude::Vec2;
use quazar_core::{seed_demo_universe, AppConfig, DocType, Document, Paths, Universe};
use uuid::Uuid;

use crate::audio::{ambient_for_palette, AudioState, Sfx};
use crate::backup_rotation::run_auto_backup;
use crate::camera::{Camera, CameraPose};
use crate::cli::{Cli, Scenario};
use crate::effects::{draw_screen_effects, prune, Effect, EffectKind};
use crate::gfx::{FontKind, Ui, C_GOLD, C_GOLD_BRIGHT, C_LAVENDER, C_RED, C_TEXT, H, W};
use crate::input::InputFrame;
use crate::scene::{draw_hover_tooltip, draw_scene, SceneParams};
use crate::ui::editor::EditorState;
use crate::ui::hud::draw_hud;
use crate::ui::lock::LockState;
use crate::ui::overlays::{HelpState, MissionsState, ProjectsState, TasksState, UniversesState};
use crate::ui::radial::{
    draw_radial, new_menu_rect, radial_anchor, radial_hit, RadialAction, RadialState,
};
use crate::ui::search::SearchState;
use crate::ui::settings::SettingsState;
use crate::ui_state::{initial_locked, is_new_year, should_idle_lock, UiState};
use crate::world::{
    bg_asteroids, bg_stars, compute_layout, hit_test, BgAsteroid, BgStar, SceneHit, WorldLayout,
    TEMPORAL_FUTURE_DAYS, TEMPORAL_PAST_DAYS,
};

/// Fixed rectangle of the right-side editor window.
pub const EDITOR_RECT: macroquad::prelude::Rect = macroquad::prelude::Rect {
    x: 352.0,
    y: 26.0,
    w: 356.0,
    h: 400.0,
};

/// Active overlay (at most one at a time; the editor is hidden underneath).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    Search,
    Calendar,
    Day,
    Tasks,
    Missions,
    Projects,
    Universes,
    Settings,
    Help,
}

/// Toast severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

/// A transient message shown at the bottom of the screen.
#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub start: f32,
}

/// Pending background press (click vs. drag detection).
#[derive(Clone, Debug)]
pub struct ScenePress {
    pub start_mouse: Vec2,
    pub last_mouse: Vec2,
    pub hit: Option<SceneHit>,
    pub dragged: bool,
}

/// Whole application state.
pub struct QuazarApp {
    pub(crate) paths: Paths,
    pub(crate) config: AppConfig,
    pub(crate) universe: Universe,
    pub(crate) ui_state: UiState,
    pub(crate) cli: Cli,
    pub(crate) camera: Camera,
    pub(crate) return_pose: Option<CameraPose>,
    /// Star highlighted by search (Enter opens it).
    pub(crate) selection: Option<Uuid>,
    /// Focused text field id (shared by all text fields).
    pub(crate) focus: Option<u64>,
    pub(crate) overlay: Option<OverlayKind>,
    pub(crate) editor: Option<EditorState>,
    pub(crate) radial: RadialState,
    pub(crate) search: SearchState,
    pub(crate) calendar: crate::ui::calendar::CalendarState,
    pub(crate) day: Option<crate::ui::calendar::DayState>,
    pub(crate) tasks_win: TasksState,
    pub(crate) missions_win: MissionsState,
    pub(crate) projects_win: ProjectsState,
    pub(crate) universes_win: UniversesState,
    pub(crate) settings_win: SettingsState,
    pub(crate) settings_const_scroll: f32,
    pub(crate) help_win: HelpState,
    pub(crate) lock: LockState,
    pub(crate) audio: AudioState,
    pub(crate) effects: Vec<Effect>,
    pub(crate) pulse_until: HashMap<Uuid, f32>,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) bg_stars: Vec<BgStar>,
    pub(crate) bg_asteroids: Vec<BgAsteroid>,
    pub(crate) layout: WorldLayout,
    pub(crate) layout_dirty: bool,
    pub(crate) edges: Vec<(Uuid, Uuid)>,
    pub(crate) temporal_anchor: NaiveDate,
    pub(crate) scene_press: Option<ScenePress>,
    pub(crate) idle_secs: f32,
    pub(crate) now: f32,
    pub(crate) time: f32,
    pub(crate) frame_count: u32,
    pub(crate) fps_smooth: f32,
    pub(crate) ui_save_timer: f32,
    pub(crate) last_saved_ui: UiState,
    pub(crate) reminder_timer: f32,
    pub(crate) show_diag: bool,
    /// HUD visibility toggled at runtime with Alt+H (not persisted).
    pub(crate) hud_visible: bool,
    pub(crate) prev_hover_hand: bool,
    pub(crate) scenario_pending: Option<Scenario>,
    pub(crate) screenshot: Option<PathBuf>,
    pub(crate) screenshot_at: f32,
    pub(crate) elapsed: f32,
    pub(crate) fullscreen: bool,
    pub(crate) pending_exit: bool,
}

impl QuazarApp {
    /// Open the vault, apply config, seed demo data if requested, run the
    /// recurring rollover and startup backup.
    pub fn new(cli: Cli) -> Result<QuazarApp, String> {
        let paths = Paths::discover();
        if let Err(e) = paths.ensure_dirs() {
            log::warn!("could not create XDG directories: {e}");
        }
        let mut config = AppConfig::load(&paths);
        if config.vault_root.as_os_str().is_empty() {
            config.vault_root = paths.vault_root_default();
        }
        if let Err(e) = std::fs::create_dir_all(&config.vault_root) {
            return Err(format!(
                "cannot create vault root {}: {e}",
                config.vault_root.display()
            ));
        }

        // Pick the universe: configured → first existing → create "Main Universe".
        let mut summaries = Universe::list(&config.vault_root).unwrap_or_default();
        let chosen_dir = summaries
            .iter()
            .find(|s| Some(s.id) == config.current_universe)
            .or_else(|| summaries.first())
            .map(|s| s.dir.clone());
        let mut universe = match chosen_dir {
            Some(dir) => match Universe::open(&dir) {
                Ok(u) => u,
                Err(e) => {
                    log::warn!("could not open {}: {e}", dir.display());
                    // Try any other listed universe, otherwise create a fresh one.
                    summaries.retain(|s| s.dir != dir);
                    let mut opened = None;
                    for s in &summaries {
                        if let Ok(u) = Universe::open(&s.dir) {
                            opened = Some(u);
                            break;
                        }
                    }
                    match opened {
                        Some(u) => u,
                        None => create_universe(&config.vault_root, "Main Universe", "gargantua")?,
                    }
                }
            },
            None => create_universe(&config.vault_root, "Main Universe", "gargantua")?,
        };

        // Startup recurring rollover.
        match universe.roll_over_recurring(Utc::now()) {
            Ok(n) if n > 0 => log::info!("rolled over {n} recurring task(s)"),
            Ok(_) => {}
            Err(e) => log::warn!("roll_over_recurring failed: {e}"),
        }

        // Demo seeding with --demo.
        if cli.demo && universe.docs.is_empty() {
            match seed_demo_universe(&mut universe) {
                Ok(n) => log::info!("seeded demo universe with {n} documents"),
                Err(e) => log::warn!("demo seeding failed: {e}"),
            }
        }

        // Startup automatic backup (7 daily + 4 weekly rotation).
        if config.backup_enabled {
            run_auto_backup(&universe);
        }

        let mut ui_state = UiState::load(&paths);
        let today = Local::now().date_naive();
        let mut camera = Camera::new();
        if let Some(pose) = ui_state.camera_pose() {
            camera.set_pose(pose, true);
        }
        let cur_year = Local::now().year();
        let mut start_effects = Vec::new();
        let mut new_year_toast = None;
        if is_new_year(ui_state.year_last_seen, cur_year) {
            start_effects.push(Effect::new(
                EffectKind::NewYear,
                0.0,
                Vec2::ZERO,
                C_GOLD_BRIGHT,
                7,
            ));
            new_year_toast = Some(format!("Happy New Year {cur_year}!"));
        }
        ui_state.year_last_seen = Some(cur_year);

        let locked = initial_locked(config.has_password(), config.lock_on_startup);
        let show_diag = config.show_fps;
        let audio_cfg = (
            config.master_volume,
            config.music_volume,
            config.sfx_volume,
            config.muted,
        );

        let mut app = QuazarApp {
            paths,
            config,
            universe,
            ui_state,
            cli: cli.clone(),
            camera,
            return_pose: None,
            selection: None,
            focus: None,
            overlay: None,
            editor: None,
            radial: RadialState::default(),
            search: SearchState::default(),
            calendar: crate::ui::calendar::CalendarState::new(today),
            day: None,
            tasks_win: TasksState::default(),
            missions_win: MissionsState::default(),
            projects_win: ProjectsState::default(),
            universes_win: UniversesState::default(),
            settings_win: SettingsState::default(),
            settings_const_scroll: 0.0,
            help_win: HelpState::default(),
            lock: LockState::new(locked),
            audio: AudioState::disabled(audio_cfg.0, audio_cfg.1, audio_cfg.2, audio_cfg.3),
            effects: start_effects,
            pulse_until: HashMap::new(),
            toasts: Vec::new(),
            bg_stars: bg_stars(),
            bg_asteroids: bg_asteroids(),
            layout: WorldLayout::default(),
            layout_dirty: true,
            edges: Vec::new(),
            temporal_anchor: today,
            scene_press: None,
            idle_secs: 0.0,
            now: 0.0,
            time: 0.0,
            frame_count: 0,
            fps_smooth: 60.0,
            ui_save_timer: 0.0,
            last_saved_ui: UiState::default(),
            reminder_timer: 0.0,
            show_diag,
            hud_visible: true,
            prev_hover_hand: false,
            scenario_pending: cli.scenario,
            screenshot: cli.screenshot.clone(),
            screenshot_at: cli.screenshot_delay,
            elapsed: 0.0,
            fullscreen: cli.fullscreen,
            pending_exit: false,
        };
        app.ensure_layout();
        app.last_saved_ui = app.current_ui_state();
        if let Some(msg) = new_year_toast {
            app.toast(msg, ToastKind::Info);
            app.play(Sfx::Portal);
        }
        app.save_ui_state();
        Ok(app)
    }

    /// Attach the loaded audio backend after async loading.
    pub fn set_audio(&mut self, mut audio: AudioState) {
        if self.lock.locked {
            audio.stop_ambient();
        } else {
            let track = ambient_for_palette(&self.universe.meta.palette);
            audio.set_ambient(track);
        }
        self.audio = audio;
    }

    // -- helpers -------------------------------------------------------------

    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toasts.push(Toast {
            text: text.into(),
            kind,
            start: self.now,
        });
        if self.toasts.len() > 5 {
            let drop = self.toasts.len() - 5;
            self.toasts.drain(0..drop);
        }
    }

    pub fn play(&mut self, sfx: Sfx) {
        self.audio.play(sfx, self.now);
    }

    pub(crate) fn today(&self) -> NaiveDate {
        Local::now().date_naive()
    }

    pub(crate) fn doc(&self, id: Uuid) -> Option<&Document> {
        self.universe.get(id)
    }

    pub(crate) fn bh_screen(&self) -> Vec2 {
        self.camera.world_to_screen(Vec2::ZERO)
    }

    pub(crate) fn current_ui_state(&self) -> UiState {
        let mut s = self.ui_state.clone();
        s.set_camera_pose(&self.camera.target);
        s
    }

    pub fn save_ui_state(&mut self) {
        let state = self.current_ui_state();
        if state == self.last_saved_ui {
            return;
        }
        match state.save(&self.paths) {
            Ok(()) => self.last_saved_ui = state.clone(),
            Err(e) => log::warn!("could not save ui_state.json: {e}"),
        }
        self.ui_state = state;
    }

    /// Mark the layout dirty (call after any change to docs/meta/anchor).
    pub(crate) fn touch_layout(&mut self) {
        self.layout_dirty = true;
    }

    pub(crate) fn ensure_layout(&mut self) {
        if !self.layout_dirty {
            return;
        }
        let today = self.today();
        let anchor = self.temporal_anchor;
        let occurrences = if self.universe.meta.temporal_visible {
            self.universe.events_between(
                anchor - Duration::days(TEMPORAL_PAST_DAYS),
                anchor + Duration::days(TEMPORAL_FUTURE_DAYS),
            )
        } else {
            Vec::new()
        };
        self.layout = compute_layout(
            &self.universe.docs,
            &self.universe.meta,
            today,
            anchor,
            &occurrences,
        );
        self.edges = self.universe.link_edges();
        self.layout_dirty = false;
    }

    pub(crate) fn active_highlight_docs(&self) -> Vec<Uuid> {
        let mut v = Vec::new();
        if let Some(ed) = &self.editor {
            v.push(ed.id);
        }
        if let Some(s) = self.selection {
            v.push(s);
        }
        v
    }

    /// Save configuration; reports a toast on failure.
    pub(crate) fn persist_config(&mut self) -> bool {
        match self.config.save(&self.paths) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("could not save config: {e}");
                self.toast(format!("Could not save settings: {e}"), ToastKind::Error);
                self.play(Sfx::Error);
                false
            }
        }
    }

    // -- frame ---------------------------------------------------------------

    /// Run one frame.
    pub fn frame(&mut self, ui: &mut Ui) {
        let input = ui.input.clone();
        self.now = ui.now;
        self.time += ui.dt;
        self.elapsed += ui.dt;
        self.frame_count = self.frame_count.wrapping_add(1);
        let fps = 1.0 / ui.dt.max(0.0001);
        self.fps_smooth += (fps - self.fps_smooth) * 0.08;

        // Window close request → clean exit.
        if is_quit_requested() {
            log::debug!("window close requested");
            self.request_exit();
            return;
        }

        // Apply a CLI scenario once the first frame is up.
        if let Some(sc) = self.scenario_pending.take() {
            self.apply_scenario(sc, ui);
        }

        // Idle tracking.
        if input.any_activity() {
            self.idle_secs = 0.0;
        } else {
            self.idle_secs += ui.dt;
        }

        // Locked: draw the lock screen and ignore everything else.
        if self.lock.locked {
            self.update_locked(ui);
            return;
        }

        // Idle auto-lock.
        if should_idle_lock(
            self.config.idle_lock_minutes,
            self.config.has_password(),
            false,
            self.idle_secs,
        ) {
            self.request_lock("Idle lock", ui);
            if self.lock.locked {
                self.update_locked(ui);
                return;
            }
        }

        // Global function keys.
        if input.key_pressed(KeyCode::F11) {
            self.fullscreen = !self.fullscreen;
            macroquad::window::set_fullscreen(self.fullscreen);
            self.save_ui_state();
        }
        if input.key_pressed(KeyCode::F3) {
            self.show_diag = !self.show_diag;
        }
        // F1 and Ctrl+H are aliases for the Hotkeys/Help overlay; Alt+H
        // toggles the HUD. Text fields ignore chars while Ctrl/Alt is held,
        // so these chords never type 'h'.
        if input.wants_help_toggle() {
            self.toggle_help(ui);
        }
        if input.wants_hud_toggle() {
            self.hud_visible = !self.hud_visible;
        }

        // Esc / Ctrl+S / Ctrl+E / Ctrl+F / Ctrl+L / Enter-on-selection.
        self.handle_global_keys(ui);
        if self.lock.locked {
            self.update_locked(ui);
            return;
        }

        self.ensure_layout();

        // Hover computation for the scene (only when no modal UI owns the pointer).
        let mouse = input.mouse;
        let pointer_over_editor = self.editor.is_some() && EDITOR_RECT.contains(mouse);
        let pointer_over_radial = self.radial.open
            && if self.radial.new_menu {
                let anchor = radial_anchor(self.bh_screen());
                new_menu_rect(anchor).contains(mouse) || radial_hit(anchor, mouse).is_some()
            } else {
                radial_hit(radial_anchor(self.bh_screen()), mouse).is_some()
            };
        let scene_interactive = self.overlay.is_none() && !self.radial.open && !pointer_over_editor;
        let bh_screen = self.bh_screen();
        let hover_hit = if scene_interactive
            && mouse.x >= 0.0
            && mouse.y >= 0.0
            && mouse.x <= W
            && mouse.y <= H
        {
            hit_test(&self.layout, &self.camera, mouse, bh_screen)
        } else {
            None
        };
        let hovered_date = match hover_hit {
            Some(SceneHit::Date(d)) => Some(d),
            _ => None,
        };
        let hovered_doc = match hover_hit {
            Some(SceneHit::Doc(id)) => Some(id),
            _ => None,
        };
        let mut active = self.active_highlight_docs();
        if let Some(h) = hovered_doc {
            active.push(h);
        }

        // --- Draw the scene -------------------------------------------------
        let decor = self.ui_state.hint_seen || !self.universe.docs.is_empty();
        let hint_visible = !self.ui_state.hint_seen && self.universe.docs.is_empty();
        let labels = self.overlay.is_none() && !self.radial.open && self.editor.is_none();
        let density = 1.0 - (-(self.universe.docs.len() as f32) / 40.0).exp();
        let radial_anchor_opt = if self.radial.open {
            Some(radial_anchor(bh_screen))
        } else {
            None
        };
        let utc_now = Utc::now();
        let hover_info = {
            let params = SceneParams {
                layout: &self.layout,
                camera: &self.camera,
                docs: &self.universe.docs,
                edges: &self.edges,
                meta: &self.universe.meta,
                config: &self.config,
                now: self.now,
                time: self.time,
                utc_now,
                density: if decor { density } else { 0.0 },
                decor,
                labels,
                hint_visible,
                hover: hover_hit,
                active_docs: &active,
                selected: self.selection,
                hovered_date,
                pulse_until: &self.pulse_until,
                effects: &self.effects,
                radial_anchor: radial_anchor_opt,
                stars: &self.bg_stars,
                asteroids: &self.bg_asteroids,
            };
            draw_scene(ui, &params)
        };
        if (hover_hit.is_some() || pointer_over_radial) && self.overlay.is_none() {
            ui.hover_hand = true;
        }

        // --- HUD ------------------------------------------------------------
        let now_local = Local::now();
        let show_hints = self.overlay.is_none() && self.editor.is_none() && !self.radial.open;
        if decor && self.hud_visible {
            draw_hud(ui, now_local, show_hints);
        }

        // Full-screen effect flashes over scene + HUD, under windows.
        draw_screen_effects(&self.effects, self.now, self.config.reduce_motion);

        // --- Windows / overlays ----------------------------------------------
        if self.overlay.is_some() {
            self.draw_overlay(ui);
        } else {
            if self.editor.is_some() {
                self.draw_editor(ui);
            }
            if self.radial.open {
                let action = draw_radial(ui, &mut self.radial, bh_screen);
                if let Some(act) = action {
                    self.handle_radial_action(act, ui);
                }
            }
        }

        // --- Tooltip (scene hover) -------------------------------------------
        if self.overlay.is_none() && !self.radial.open && !pointer_over_editor && !ui.click_consumed
        {
            if let (Some(info), Some(hit)) = (&hover_info, &hover_hit) {
                let want_tip = match hit {
                    SceneHit::Doc(_) => true,
                    SceneHit::BlackHole | SceneHit::Date(_) => self.editor.is_none(),
                };
                if want_tip {
                    draw_hover_tooltip(ui, info, mouse);
                }
            }
        }

        // --- Toasts -----------------------------------------------------------
        self.draw_toasts(ui);

        // --- Scene input (after UI so consumed clicks never reach the scene) --
        self.process_scene_input(ui, &hover_hit, pointer_over_editor);

        // --- Camera gestures --------------------------------------------------
        self.camera_keys(ui, &input);
        if input.wheel != 0.0
            && !ui.wheel_consumed
            && self.overlay.is_none()
            && !self.radial.open
            && !pointer_over_editor
        {
            let dir = if input.wheel > 0.0 { 1 } else { -1 };
            if self.camera.zoom_step(dir, mouse) {
                self.save_ui_state();
            }
        }

        // Smooth camera; save state when a flight finishes.
        if self.camera.update(ui.dt) {
            self.save_ui_state();
        }
        prune(&mut self.effects, self.now, self.config.reduce_motion);
        self.pulse_until.retain(|_, until| *until > self.now);

        // --- Housekeeping -----------------------------------------------------
        // Title blur handling: once the title field is not focused (blur to
        // another field/button/tab, overlay opened, ...), an empty or
        // whitespace title becomes the doc type's default and is trimmed.
        self.normalize_unfocused_title();
        self.autosave(ui);
        self.poll_reminders(ui.dt);
        self.ui_save_timer += ui.dt;
        if self.ui_save_timer >= 5.0 {
            self.ui_save_timer = 0.0;
            self.save_ui_state();
        }
        // Prune toasts.
        self.toasts.retain(|t| self.now - t.start < 3.4);

        // Click feedback sounds.
        if ui.click_this_frame {
            self.play(Sfx::Click);
        }
        if ui.hover_hand && !self.prev_hover_hand {
            self.play(Sfx::Hover);
        }
        self.prev_hover_hand = ui.hover_hand;

        // Diagnostics overlay.
        if self.show_diag || self.config.show_fps {
            self.draw_diag(ui);
        }
    }

    /// Autosave dirty editor and day buffers.
    fn autosave(&mut self, ui: &mut Ui) {
        // Editor: 0.5 s after the last change.
        let editor_due = self
            .editor
            .as_ref()
            .is_some_and(|e| e.dirty && self.now - e.dirty_since >= 0.5);
        if editor_due {
            self.flush_editor(false);
        }
        // Day window buffers: 0.6 s debounce.
        let day_due = self
            .day
            .as_ref()
            .is_some_and(|d| (d.journal_dirty || d.plan_dirty) && self.now - d.dirty_since >= 0.6);
        if day_due {
            self.flush_day(false);
        }
        let _ = ui;
    }

    fn camera_keys(&mut self, ui: &Ui, input: &InputFrame) {
        let _ = ui;
        if self.overlay.is_some() || self.radial.open || self.focus.is_some() {
            return;
        }
        let mut dir = Vec2::ZERO;
        if is_key_down(KeyCode::A) || is_key_down(KeyCode::Left) {
            dir.x -= 1.0;
        }
        if is_key_down(KeyCode::D) || is_key_down(KeyCode::Right) {
            dir.x += 1.0;
        }
        if is_key_down(KeyCode::W) || is_key_down(KeyCode::Up) {
            dir.y -= 1.0;
        }
        if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) {
            dir.y += 1.0;
        }
        if dir != Vec2::ZERO {
            let speed = 330.0 * self.config.camera_speed * if input.shift { 2.2 } else { 1.0 };
            let delta = dir.normalize() * speed * ui.dt / self.camera.target.zoom.max(0.5);
            self.camera.pan(delta);
            if input.key_pressed(KeyCode::Home) {
                self.camera.pan(Vec2::ZERO);
            }
        }
        if input.key_pressed(KeyCode::Home) {
            self.camera
                .fly_to(CameraPose::home(), 0.8, self.config.reduce_motion);
            self.play(Sfx::Whoosh);
        }
    }

    fn process_scene_input(
        &mut self,
        ui: &mut Ui,
        hover_hit: &Option<SceneHit>,
        pointer_over_editor: bool,
    ) {
        let input = ui.input.clone();
        if self.overlay.is_some() || self.radial.open {
            self.scene_press = None;
            return;
        }
        let mouse = input.mouse;
        let in_canvas = mouse.x >= 0.0 && mouse.y >= 0.0 && mouse.x <= W && mouse.y <= H;

        if input.left_pressed || input.left_released {
            log::debug!(
                "mouse {} at logical ({:.1},{:.1}) consumed={} over_editor={} in_canvas={} overlay={:?} radial={} editor={}",
                if input.left_pressed { "press" } else { "release" },
                mouse.x, mouse.y, ui.click_consumed, pointer_over_editor, in_canvas, self.overlay, self.radial.open, self.editor.is_some()
            );
        }
        // Left press on the scene (not consumed by a window).
        if input.left_pressed && !ui.click_consumed && !pointer_over_editor && in_canvas {
            self.scene_press = Some(ScenePress {
                start_mouse: mouse,
                last_mouse: mouse,
                hit: *hover_hit,
                dragged: false,
            });
        }
        if let Some(sp) = &mut self.scene_press {
            if input.left_down {
                if mouse.distance(sp.start_mouse) > 4.0 {
                    sp.dragged = true;
                }
                if sp.dragged {
                    let delta = (sp.last_mouse - mouse) / self.camera.target.zoom.max(0.5);
                    if delta != Vec2::ZERO {
                        self.camera.pan(delta);
                    }
                    sp.last_mouse = mouse;
                }
            }
            if input.left_released {
                let sp = self.scene_press.take().unwrap_or(ScenePress {
                    start_mouse: mouse,
                    last_mouse: mouse,
                    hit: None,
                    dragged: true,
                });
                if !sp.dragged
                    && mouse.distance(sp.start_mouse) <= 4.0
                    && !pointer_over_editor
                    && in_canvas
                {
                    let bh = self.bh_screen();
                    let now_hit = hit_test(&self.layout, &self.camera, mouse, bh);
                    if let (Some(a), Some(b)) = (sp.hit, now_hit) {
                        if a == b {
                            self.activate_hit(a, ui);
                        }
                    }
                }
            }
        } else if !input.left_down && input.left_released {
            // nothing pending
        }
    }

    /// Activate a scene target (BH, document, date star).
    pub(crate) fn activate_hit(&mut self, hit: SceneHit, ui: &mut Ui) {
        log::debug!("activate scene hit {:?}", hit);
        match hit {
            SceneHit::BlackHole => {
                if self.editor.is_some() || self.overlay.is_some() {
                    return;
                }
                if !self.ui_state.hint_seen {
                    self.ui_state.hint_seen = true;
                    self.save_ui_state();
                }
                self.radial.open();
                self.play(Sfx::Open);
            }
            SceneHit::Doc(id) => {
                self.open_doc_flow(id, ui);
            }
            SceneHit::Date(date) => {
                self.open_day_flow(date, ui);
            }
        }
    }

    fn handle_radial_action(&mut self, action: RadialAction, ui: &mut Ui) {
        match action {
            RadialAction::ToggleNewMenu => {
                self.radial.new_menu = !self.radial.new_menu;
            }
            RadialAction::Create(doc_type) => {
                self.radial.close();
                self.create_new_doc(doc_type, ui);
            }
            RadialAction::Calendar => {
                self.radial.close();
                self.open_calendar_flow();
            }
            RadialAction::Tasks => {
                self.radial.close();
                self.open_overlay(OverlayKind::Tasks, ui);
            }
            RadialAction::Search => {
                self.radial.close();
                self.open_search(ui);
            }
            RadialAction::Universes => {
                self.radial.close();
                self.open_overlay(OverlayKind::Universes, ui);
            }
            RadialAction::Missions => {
                self.radial.close();
                self.open_overlay(OverlayKind::Missions, ui);
            }
            RadialAction::Projects => {
                self.radial.close();
                self.open_overlay(OverlayKind::Projects, ui);
            }
            RadialAction::Settings => {
                self.radial.close();
                self.open_overlay(OverlayKind::Settings, ui);
            }
        }
    }

    /// Handle Esc / Ctrl+S / Ctrl+E / Ctrl+F / Ctrl+L and Enter on a selected
    /// star. Called once per frame before drawing.
    pub fn handle_global_keys(&mut self, ui: &mut Ui) {
        let input = ui.input.clone();
        if self.lock.locked {
            return;
        }
        if !input.keys_pressed.is_empty() || !input.chars.is_empty() {
            log::debug!(
                "keys {:?} chars {:?} ctrl={} shift={} alt={}",
                input.keys_pressed,
                input.chars,
                input.ctrl,
                input.shift,
                input.alt
            );
        }
        if input.ctrl && input.key_pressed(KeyCode::L) {
            self.request_lock("Locked", ui);
            return;
        }
        if input.ctrl && input.key_pressed(KeyCode::S) {
            if self.editor.is_some() && self.flush_editor(true) {
                self.toast("Saved", ToastKind::Success);
            }
            return;
        }
        if input.ctrl && input.key_pressed(KeyCode::E) {
            if let Some(ed) = &mut self.editor {
                if ed.tab == crate::ui::editor::EditorTab::Write {
                    ed.preview = !ed.preview;
                    self.play(Sfx::Click);
                }
            }
            return;
        }
        if input.ctrl && input.key_pressed(KeyCode::F) {
            if self.overlay.is_none() {
                self.open_search(ui);
            }
            return;
        }
        if input.key_pressed(KeyCode::Slash)
            && self.focus.is_none()
            && self.overlay.is_none()
            && self.editor.is_none()
            && !self.radial.open
        {
            self.open_search(ui);
            return;
        }
        if input.key_pressed(KeyCode::Escape) {
            self.handle_escape(ui);
            return;
        }
        // Enter on a highlighted star opens the editor.
        if (input.key_pressed(KeyCode::Enter) || input.key_pressed(KeyCode::KpEnter))
            && self.overlay.is_none()
            && self.editor.is_none()
            && !self.radial.open
            && self.focus.is_none()
        {
            if let Some(id) = self.selection {
                if self.doc(id).is_some() {
                    self.open_doc_flow(id, ui);
                }
            }
        }
    }

    fn handle_escape(&mut self, ui: &mut Ui) {
        log::debug!(
            "escape: overlay={:?} radial={} new_menu={} editor={} selection={}",
            self.overlay,
            self.radial.open,
            self.radial.new_menu,
            self.editor.is_some(),
            self.selection.is_some()
        );
        if self.overlay.is_some() {
            self.close_overlay_flow(ui);
            return;
        }
        if self.radial.open {
            if self.radial.new_menu {
                self.radial.new_menu = false;
            } else {
                self.radial.close();
            }
            return;
        }
        if self.editor.is_some() {
            self.close_editor_flow(ui);
            return;
        }
        if self.selection.is_some() || self.return_pose.is_some() {
            self.clear_selection_and_return();
            self.play(Sfx::Whoosh);
        }
    }

    pub(crate) fn clear_selection_and_return(&mut self) {
        self.selection = None;
        if let Some(pose) = self.return_pose.take() {
            self.camera.fly_to(pose, 0.6, self.config.reduce_motion);
        }
    }

    /// Exit cleanly: flush best-effort, save state, stop audio and leave the
    /// process (no leftover threads or lock file).
    pub fn request_exit(&mut self) {
        if self.pending_exit {
            return;
        }
        self.pending_exit = true;
        if self.editor.is_some() {
            self.normalize_editor_title();
            self.flush_editor(false);
        }
        if self.day.is_some() {
            self.flush_day(false);
        }
        self.save_ui_state();
        self.audio.shutdown();
        log::info!("QUAZAR exiting cleanly");
        crate::release_instance_lock();
        std::process::exit(0);
    }

    // -- toasts / diagnostics --------------------------------------------------

    fn draw_toasts(&mut self, ui: &mut Ui) {
        let mut y = H - 60.0;
        let toasts: Vec<Toast> = self.toasts.clone();
        for t in toasts.iter().rev() {
            let age = self.now - t.start;
            if age < 0.0 || age > 3.4 {
                continue;
            }
            let alpha = if age > 2.9 {
                ((3.4 - age) / 0.5).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let (accent, icon) = match t.kind {
                ToastKind::Info => (C_GOLD, "info"),
                ToastKind::Success => (crate::gfx::C_GREEN, "check"),
                ToastKind::Error => (C_RED, "close"),
            };
            let max_w = 420.0;
            let body = ui.truncate(FontKind::Label, 10, &t.text, max_w - 36.0);
            let tw = ui.text_width(FontKind::Label, 10, &body) + 36.0;
            let x = ((W - tw) * 0.5).round();
            let rect = macroquad::prelude::Rect::new(x, y - 22.0, tw, 22.0);
            draw_rect_alpha(rect, 0.92, crate::gfx::C_BORDER_DARK);
            draw_rect_alpha(
                macroquad::prelude::Rect::new(
                    rect.x + 2.0,
                    rect.y + 2.0,
                    rect.w - 4.0,
                    rect.h - 4.0,
                ),
                0.95 * alpha,
                crate::gfx::C_PANEL_2,
            );
            crate::gfx::frame(rect, crate::gfx::with_alpha(accent, alpha), 1.0);
            ui.icon(
                icon,
                rect.x + 6.0,
                rect.y + 4.0,
                14.0,
                crate::gfx::with_alpha(accent, alpha),
            );
            ui.text(
                FontKind::Label,
                10,
                crate::gfx::with_alpha(C_TEXT, alpha),
                rect.x + 25.0,
                rect.y + 5.0,
                &body,
            );
            y -= 26.0;
        }
    }

    fn draw_diag(&self, ui: &Ui) {
        let lines = [
            format!(
                "FPS {:.0}  frame {:.1} ms",
                self.fps_smooth,
                1000.0 / self.fps_smooth.max(1.0)
            ),
            format!(
                "scale {:.2}  window {:.0}x{:.0}",
                crate::input::ViewportMap::from_window(
                    macroquad::window::screen_width(),
                    macroquad::window::screen_height()
                )
                .scale,
                macroquad::window::screen_width(),
                macroquad::window::screen_height()
            ),
            format!(
                "docs {}  stars {}  edges {}",
                self.universe.docs.len(),
                self.bg_stars.len(),
                self.edges.len()
            ),
            format!(
                "camera ({:.0}, {:.0}) zoom {:.2}{}",
                self.camera.current.center.x,
                self.camera.current.center.y,
                self.camera.current.zoom,
                if self.camera.is_flying() { " fly" } else { "" }
            ),
            format!(
                "audio {}  sfx {}",
                if self.audio.enabled { "on" } else { "off" },
                self.audio.sounds_len()
            ),
        ];
        let w = 232.0;
        let h = 14.0 + lines.len() as f32 * 11.0;
        let rect = macroquad::prelude::Rect::new(8.0, 56.0, w, h);
        draw_rect_alpha(rect, 0.72, crate::gfx::C_BORDER_DARK);
        crate::gfx::frame(rect, crate::gfx::with_alpha(crate::gfx::C_PURPLE, 0.8), 1.0);
        for (i, l) in lines.iter().enumerate() {
            ui.text(
                FontKind::Label,
                9,
                C_LAVENDER,
                rect.x + 7.0,
                rect.y + 6.0 + i as f32 * 11.0,
                l,
            );
        }
    }

    // -- reminders / polling ---------------------------------------------------

    fn poll_reminders(&mut self, dt: f32) {
        self.reminder_timer += dt;
        if self.reminder_timer < 1.0 {
            return;
        }
        self.reminder_timer = 0.0;
        let now_utc = Utc::now();
        let due = self.universe.due_reminders(now_utc);
        if due.is_empty() {
            return;
        }
        for (doc_id, idx, message) in due {
            if let Err(e) = self.universe.mark_reminder_fired(doc_id, idx) {
                log::warn!("could not mark reminder fired: {e}");
                continue;
            }
            self.toast(format!("Reminder: {message}"), ToastKind::Info);
            self.pulse_until.insert(doc_id, self.now + 6.0);
            self.play(Sfx::Pulse);
            self.touch_layout();
        }
    }

    // -- scenarios -------------------------------------------------------------

    fn apply_scenario(&mut self, sc: Scenario, ui: &mut Ui) {
        // Scenarios configure UI state only; the lock screen still wins.
        self.ui_state.hint_seen = true;
        let today = self.today();
        match sc {
            Scenario::Radial => {
                self.radial.open();
            }
            Scenario::NewMenu => {
                self.radial.open();
                self.radial.new_menu = true;
            }
            Scenario::Search => {
                self.open_search(ui);
                self.search.query.set_text("rust");
                self.run_search();
            }
            Scenario::Calendar => {
                self.open_calendar_flow();
            }
            Scenario::Day => {
                self.open_day_flow(today, ui);
            }
            Scenario::Tasks => self.open_overlay(OverlayKind::Tasks, ui),
            Scenario::Missions => self.open_overlay(OverlayKind::Missions, ui),
            Scenario::Projects => self.open_overlay(OverlayKind::Projects, ui),
            Scenario::Universes => self.open_overlay(OverlayKind::Universes, ui),
            Scenario::Settings => {
                self.settings_win.tab = crate::ui::settings::SettingsTab::General;
                self.open_overlay(OverlayKind::Settings, ui);
            }
            Scenario::SettingsSecurity => {
                self.settings_win.tab = crate::ui::settings::SettingsTab::Security;
                self.open_overlay(OverlayKind::Settings, ui);
            }
            Scenario::SettingsAbout => {
                self.settings_win.tab = crate::ui::settings::SettingsTab::About;
                self.open_overlay(OverlayKind::Settings, ui);
            }
            Scenario::Help => self.open_overlay(OverlayKind::Help, ui),
            Scenario::Editor | Scenario::EditorPreview | Scenario::EditorTask => {
                let target = match sc {
                    Scenario::EditorTask => self
                        .universe
                        .docs
                        .iter()
                        .filter(|d| d.doc_type == DocType::Task)
                        .find(|d| {
                            d.task.as_ref().is_some_and(|t| {
                                t.status.is_open() && (d.project_id.is_some() || t.due.is_some())
                            })
                        })
                        .or_else(|| {
                            self.universe
                                .docs
                                .iter()
                                .find(|d| d.doc_type == DocType::Task)
                        })
                        .map(|d| d.id),
                    _ => self
                        .universe
                        .docs
                        .iter()
                        .filter(|d| d.doc_type != DocType::Project)
                        .find(|d| {
                            matches!(
                                d.doc_type,
                                DocType::Note
                                    | DocType::Knowledge
                                    | DocType::Journal
                                    | DocType::Plan
                            ) && !d.body.trim().is_empty()
                        })
                        .or_else(|| {
                            self.universe
                                .docs
                                .iter()
                                .find(|d| d.doc_type != DocType::Project)
                        })
                        .or_else(|| self.universe.docs.first())
                        .map(|d| d.id),
                };
                if let Some(id) = target {
                    self.open_doc_flow(id, ui);
                    if let Some(ed) = &mut self.editor {
                        match sc {
                            Scenario::EditorPreview => {
                                ed.preview = true;
                            }
                            Scenario::EditorTask => {
                                ed.tab = crate::ui::editor::EditorTab::Details;
                            }
                            _ => {}
                        }
                    }
                    // Jump straight to the final camera pose for crisp screenshots.
                    self.camera.update(2.0);
                }
            }
        }
        self.save_ui_state();
    }
}

/// Headless test application backed by an isolated temporary vault.
/// No window, GPU or audio device is touched.
#[cfg(test)]
pub(crate) fn test_app() -> (QuazarApp, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let paths = Paths::from_root(dir.path());
    let _ = paths.ensure_dirs();
    let config = AppConfig::default_for(&paths);
    let universe = create_universe(&config.vault_root, "Test Universe", "gargantua")
        .expect("create test universe");
    let today = Local::now().date_naive();
    let app = QuazarApp {
        paths,
        config,
        universe,
        ui_state: UiState::default(),
        cli: Cli::default(),
        camera: Camera::new(),
        return_pose: None,
        selection: None,
        focus: None,
        overlay: None,
        editor: None,
        radial: RadialState::default(),
        search: SearchState::default(),
        calendar: crate::ui::calendar::CalendarState::new(today),
        day: None,
        tasks_win: TasksState::default(),
        missions_win: MissionsState::default(),
        projects_win: ProjectsState::default(),
        universes_win: UniversesState::default(),
        settings_win: SettingsState::default(),
        settings_const_scroll: 0.0,
        help_win: HelpState::default(),
        lock: LockState::new(false),
        audio: AudioState::disabled(1.0, 1.0, 1.0, true),
        effects: Vec::new(),
        pulse_until: HashMap::new(),
        toasts: Vec::new(),
        bg_stars: bg_stars(),
        bg_asteroids: bg_asteroids(),
        layout: WorldLayout::default(),
        layout_dirty: true,
        edges: Vec::new(),
        temporal_anchor: today,
        scene_press: None,
        idle_secs: 0.0,
        now: 0.0,
        time: 0.0,
        frame_count: 0,
        fps_smooth: 60.0,
        ui_save_timer: 0.0,
        last_saved_ui: UiState::default(),
        reminder_timer: 0.0,
        show_diag: false,
        hud_visible: true,
        prev_hover_hand: false,
        scenario_pending: None,
        screenshot: None,
        screenshot_at: 0.0,
        elapsed: 0.0,
        fullscreen: false,
        pending_exit: false,
    };
    (app, dir)
}

/// Create a universe directory and return the opened universe.
pub(crate) fn create_universe(
    vault_root: &std::path::Path,
    name: &str,
    palette: &str,
) -> Result<Universe, String> {
    std::fs::create_dir_all(vault_root)
        .map_err(|e| format!("cannot create {}: {e}", vault_root.display()))?;
    let dir = vault_root.join(Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    Universe::create(&dir, name, palette).map_err(|e| format!("cannot create universe: {e}"))
}

fn draw_rect_alpha(rect: macroquad::prelude::Rect, alpha: f32, color: macroquad::prelude::Color) {
    macroquad::shapes::draw_rectangle(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        crate::gfx::with_alpha(color, alpha),
    );
}
