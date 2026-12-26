//! QUAZAR application shell: core state, scene snapshot builder, input and
//! orchestration of the on-demand egui UI.
//!
//! The 3D frame is rendered by the Phase A renderer through
//! `egui_wgpu::Callback`; every frame the app converts the current
//! `quazar-core` universe state into a [`SceneSnapshot`] (deterministic layout
//! from [`crate::layout`], effects, selection/link highlighting) and draws the
//! UI layers on top.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, Utc};
use eframe::egui::{self, Color32, Pos2};
use glam::{Mat4, Vec2 as GVec2, Vec3};
use quazar_core::{AppConfig, DocType, Document, Paths, QualityPreset, Universe, UniverseSummary};
use uuid::Uuid;

use crate::audio::{AudioEngine, MusicTrack, Sfx};
use crate::camera::{CameraFrame, CameraInput, CameraPose, OrbitCamera};
use crate::format;
use crate::layout::{self, PlanetKind, SceneLayout};
use crate::markdown_view::CachedImage;
use crate::render::{SceneCallback, SceneRenderer, MAX_RENDER_SCALE, MIN_RENDER_SCALE};
use crate::scene3d::{
    push_line, LineVertex, MeshInstance, ModelKind, Palette, SceneSnapshot, StarInstance,
};
use crate::theme;
use crate::ui::calendar::DayState;
use crate::ui::editor::EditorState;
use crate::ui::settings::SettingsState;
use crate::ui::{
    editor_rect, CalendarState, HitTarget, HoverInfo, Overlay, RadialState, SearchState,
    SettingsTab, Toast, ToastKind, UniversesState,
};
use crate::ui_state::{self, UiState};

/// Target frame rate for dynamic resolution scaling.
const TARGET_FPS: f32 = 60.0;
const FPS_DOWN_BELOW: f32 = 57.0;
const FPS_UP_ABOVE: f32 = 59.2;
const SCALE_STEP_DOWN: f32 = 0.04;
const SCALE_STEP_UP: f32 = 0.02;
/// Toast lifetime in seconds.
const TOAST_LIFETIME: f32 = 4.0;
/// Camera distance used when flying to a Temporal Space date star.
const DATE_VIEW_DISTANCE: f32 = 10.8;

#[derive(Clone, Debug, Default)]
pub struct AppOptions {
    pub no_audio: bool,
    pub start_fullscreen: bool,
    pub demo: bool,
    pub scenario: Option<String>,
    pub screenshot: Option<PathBuf>,
    pub screenshot_delay: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FrameStats {
    pub stars: usize,
    pub lines: usize,
    pub meshes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragKind {
    Orbit,
    Pan,
}

#[derive(Clone, Copy, Debug)]
struct DragState {
    kind: DragKind,
    button: egui::PointerButton,
}

/// Maximum dynamic-resolution scale allowed by a quality preset.
pub fn quality_max_scale(q: QualityPreset) -> f32 {
    match q {
        QualityPreset::Auto | QualityPreset::High => MAX_RENDER_SCALE,
        QualityPreset::Medium => 0.9,
        QualityPreset::Low => 0.75,
    }
}

/// Render size for a given viewport (physical px, fractional) and scale.
fn render_size_for(viewport_px: [f32; 2], scale: f32) -> [u32; 2] {
    let screen = [
        (viewport_px[0].round() as u32).max(1),
        (viewport_px[1].round() as u32).max(1),
    ];
    crate::render::scaled_render_size(screen, scale)
}

/// The QUAZAR eframe application.
pub struct QuazarApp {
    // --- Core / persistence ------------------------------------------------
    pub(crate) paths: Paths,
    pub(crate) config: AppConfig,
    pub(crate) universe: Universe,
    pub(crate) ui_state: UiState,

    // --- Engines -----------------------------------------------------------
    pub(crate) camera: OrbitCamera,
    pub(crate) audio: AudioEngine,
    pub(crate) start: Instant,
    pub(crate) last_frame: Instant,

    // --- Diagnostics / dynamic resolution ----------------------------------
    frame_count: u32,
    fps_window_start: Instant,
    pub(crate) fps_avg_1s: f32,
    pub(crate) fps_smoothed: f32,
    pub(crate) frame_ms_ema: f32,
    pub(crate) show_diagnostics: bool,
    pub(crate) fullscreen: bool,
    pub(crate) adapter_name: String,
    pub(crate) backend: String,
    pub(crate) driver: String,
    pub(crate) audio_enabled: bool,
    pub(crate) render_scale: f32,
    up_timer: f32,
    pub(crate) last_render_size: [u32; 2],
    pub(crate) last_stats: FrameStats,
    pub(crate) last_density: f32,

    // --- Input / viewport --------------------------------------------------
    drag: Option<DragState>,
    pub(crate) viewport_px: [f32; 2],

    // --- Scene state -------------------------------------------------------
    pub(crate) layout: SceneLayout,
    pub(crate) today: NaiveDate,
    pub(crate) temporal_anchor: NaiveDate,
    pub(crate) layout_dirty: bool,

    // --- Interaction / UI state -------------------------------------------
    pub(crate) hover: Option<HoverInfo>,
    pub(crate) selected_doc: Option<Uuid>,
    pub(crate) open_doc: Option<Uuid>,
    pub(crate) return_pose: Option<CameraPose>,
    pub(crate) radial: Option<RadialState>,
    pub(crate) overlay: Option<Overlay>,
    pub(crate) editor: Option<EditorState>,
    pub(crate) search: SearchState,
    pub(crate) calendar: CalendarState,
    pub(crate) day: DayState,
    pub(crate) universes: UniversesState,
    pub(crate) settings: SettingsState,
    pub(crate) ui_opened_at: Instant,
    pub(crate) editor_opened_at: Instant,
    pub(crate) preview_textures: HashMap<String, Option<CachedImage>>,

    // --- Effects -----------------------------------------------------------
    pub(crate) births: HashMap<Uuid, Instant>,
    pub(crate) supernovae: Vec<(Vec3, Instant)>,
    pub(crate) portal_flash: Option<Instant>,
    pub(crate) reminder_pulses: HashMap<Uuid, Instant>,
    last_reminder_poll: Instant,
    pub(crate) was_flying: bool,

    // --- Toasts ------------------------------------------------------------
    pub(crate) toast: Option<Toast>,
    pub(crate) toast_queue: VecDeque<Toast>,

    // --- Lock screen -------------------------------------------------------
    pub(crate) locked: bool,
    pub(crate) pre_lock_pose: Option<CameraPose>,
    pub(crate) lock_input: String,
    pub(crate) lock_error: Option<String>,
    pub(crate) lock_denied_at: Option<Instant>,
    pub(crate) lock_focus_requested: bool,
    lock_t: f32,
    lock_from_pose: CameraPose,
    lock_start_yaw: f32,
    pub(crate) last_activity: Instant,
    last_camera_save: Instant,

    // --- CLI / screenshot --------------------------------------------------
    pub(crate) screenshot_path: Option<PathBuf>,
    screenshot_delay: f32,
    screenshot_requested: bool,
    screenshot_saved: bool,
}

impl QuazarApp {
    /// Create the app inside eframe's creation callback. Returns an error
    /// (reported by eframe, never a panic) when GPU or vault setup fails.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut options: AppOptions,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if options.screenshot_delay <= 0.0 {
            options.screenshot_delay = 3.5;
        }
        let rs = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("QUAZAR requires the wgpu renderer (eframe::Renderer::Wgpu)")?;
        let renderer = SceneRenderer::new(&rs.device, &rs.queue, rs.target_format);
        rs.renderer.write().callback_resources.insert(renderer);

        let info = rs.adapter.get_info();
        let adapter_name = info.name.clone();
        let backend = format!("{:?}", info.backend);
        let driver = format!("{} {}", info.driver, info.driver_info)
            .trim()
            .to_string();
        log::info!(
            "GPU adapter: {} | backend: {} | driver: {} | type: {:?}",
            adapter_name,
            backend,
            driver,
            info.device_type
        );

        // --- Paths / config / UI state ------------------------------------
        let paths = Paths::discover();
        if let Err(e) = paths.ensure_dirs() {
            log::warn!("could not create XDG directories: {e}");
        }
        let mut config = AppConfig::load(&paths);
        if config.vault_root.as_os_str().is_empty() {
            config.vault_root = paths.vault_root_default();
        }
        std::fs::create_dir_all(&config.vault_root)
            .map_err(|e| format!("could not create vault directory: {e}"))?;
        let mut ui_state = UiState::load(&paths);

        // --- Resolve the current universe ---------------------------------
        let summaries = match Universe::list(&config.vault_root) {
            Ok(list) => list,
            Err(e) => {
                log::warn!("could not list universes: {e}");
                Vec::new()
            }
        };
        let mut config_changed = false;
        let mut fresh_universe = false;
        let mut chosen: Option<UniverseSummary> = config
            .current_universe
            .and_then(|cur| summaries.iter().find(|s| s.id == cur).cloned());
        if chosen.is_none() {
            chosen = summaries.first().cloned();
        }
        let mut universe = match chosen {
            Some(summary) => {
                if config.current_universe != Some(summary.id) {
                    config.current_universe = Some(summary.id);
                    config_changed = true;
                }
                Universe::open(&summary.dir).map_err(|e| {
                    format!("could not open universe at {}: {e}", summary.dir.display())
                })?
            }
            None => {
                let dir = config.vault_root.join(Uuid::new_v4().to_string());
                let u = Universe::create(&dir, "Main Universe", "gargantua")
                    .map_err(|e| format!("could not create the first universe: {e}"))?;
                config.current_universe = Some(u.meta.id);
                config_changed = true;
                fresh_universe = true;
                log::info!("created first universe (gargantua)");
                u
            }
        };
        if config_changed {
            if let Err(e) = config.save(&paths) {
                log::warn!("could not save config: {e}");
            }
        }

        // --- Demo seeding (CLI --demo, empty universe only) ---------------
        let mut demo_seeded = false;
        if options.demo && universe.docs.is_empty() {
            match quazar_core::seed_demo_universe(&mut universe) {
                Ok(n) => {
                    demo_seeded = n > 0;
                    log::info!("seeded demo universe with {n} documents");
                }
                Err(e) => log::warn!("demo seeding failed: {e}"),
            }
        }
        if (demo_seeded || !universe.docs.is_empty()) && !ui_state.hint_seen {
            ui_state.hint_seen = true;
            if let Err(e) = ui_state.save(&paths) {
                log::warn!("could not save ui state: {e}");
            }
        }

        // --- Catch up recurring tasks -------------------------------------
        let rolled = match universe.roll_over_recurring(Utc::now()) {
            Ok(n) => n,
            Err(e) => {
                log::warn!("roll_over_recurring failed: {e}");
                0
            }
        };

        // --- Automatic backups (daily on startup + 7 daily / 4 weekly) -----
        if config.backup_enabled {
            crate::backup_rotation::run_auto_backup(&universe);
        }

        // --- Style / zoom --------------------------------------------------
        theme::configure_style(&cc.egui_ctx);
        cc.egui_ctx
            .set_zoom_factor(theme::zoom_factor(config.ui_scale));

        // --- Audio ---------------------------------------------------------
        let mut audio = if options.no_audio {
            AudioEngine::disabled()
        } else {
            AudioEngine::new(
                config.master_volume,
                config.music_volume,
                config.sfx_volume,
                config.muted,
            )
        };
        let audio_enabled = audio.is_enabled();
        if !options.no_audio {
            audio.play_music(MusicTrack::Gargantua);
        }

        // --- Camera --------------------------------------------------------
        let fov = config.camera_fov.clamp(40.0, 75.0);
        let home = CameraPose {
            fov_y: fov,
            ..CameraPose::home()
        };
        let initial_pose = if fresh_universe {
            home
        } else {
            ui_state.camera_pose(fov).unwrap_or(home)
        };
        let camera = OrbitCamera::at_pose(initial_pose);

        let now = Instant::now();
        let today = Local::now().date_naive();
        let locked = ui_state::initial_locked(config.has_password(), config.lock_on_startup);
        let render_scale =
            quality_max_scale(config.quality).clamp(MIN_RENDER_SCALE, MAX_RENDER_SCALE);
        let show_diagnostics = config.show_fps;

        let mut app = Self {
            paths,
            config,
            universe,
            ui_state,
            camera,
            audio,
            start: now,
            last_frame: now,
            frame_count: 0,
            fps_window_start: now,
            fps_avg_1s: TARGET_FPS,
            fps_smoothed: TARGET_FPS,
            frame_ms_ema: 1000.0 / TARGET_FPS,
            show_diagnostics,
            fullscreen: options.start_fullscreen,
            adapter_name,
            backend,
            driver,
            audio_enabled,
            render_scale,
            up_timer: 0.0,
            last_render_size: [1440, 900],
            last_stats: FrameStats::default(),
            last_density: 0.0,
            drag: None,
            viewport_px: [1440.0, 900.0],
            layout: SceneLayout::default(),
            today,
            temporal_anchor: today,
            layout_dirty: true,
            hover: None,
            selected_doc: None,
            open_doc: None,
            return_pose: None,
            radial: None,
            overlay: None,
            editor: None,
            search: SearchState {
                dirty: true,
                ..Default::default()
            },
            calendar: CalendarState::from_date(today),
            day: DayState::new(today),
            universes: UniversesState::default(),
            settings: SettingsState::default(),
            ui_opened_at: now,
            editor_opened_at: now,
            preview_textures: HashMap::new(),
            births: HashMap::new(),
            supernovae: Vec::new(),
            portal_flash: None,
            reminder_pulses: HashMap::new(),
            last_reminder_poll: now,
            was_flying: false,
            toast: None,
            toast_queue: VecDeque::new(),
            locked,
            pre_lock_pose: None,
            lock_input: String::new(),
            lock_error: None,
            lock_denied_at: None,
            lock_focus_requested: true,
            lock_t: 0.0,
            lock_from_pose: initial_pose,
            lock_start_yaw: initial_pose.yaw,
            last_activity: now,
            last_camera_save: now,
            screenshot_path: options.screenshot.clone(),
            screenshot_delay: options.screenshot_delay,
            screenshot_requested: false,
            screenshot_saved: false,
        };
        app.rebuild_layout();
        if rolled > 0 {
            app.push_toast(
                format!(
                    "Rolled over {rolled} recurring task{}",
                    if rolled == 1 { "" } else { "s" }
                ),
                ToastKind::Info,
            );
        }
        app.check_year(now);
        if locked {
            app.pre_lock_pose = Some(initial_pose);
            app.lock_from_pose = initial_pose;
            app.lock_start_yaw = initial_pose.yaw;
            app.lock_t = 0.0;
            app.lock_focus_requested = true;
            log::info!("starting locked (password configured, lock_on_startup=true)");
        } else if let Some(scenario) = options.scenario.clone() {
            app.apply_scenario(&cc.egui_ctx, scenario.trim());
        }
        log::info!(
            "QUAZAR ready: docs={} locked={} temporal_visible={} fps_overlay={}",
            app.universe.docs.len(),
            app.locked,
            app.universe.meta.temporal_visible,
            app.show_diagnostics
        );
        Ok(app)
    }

    // -----------------------------------------------------------------------
    // Layout
    // -----------------------------------------------------------------------

    pub(crate) fn mark_layout_dirty(&mut self) {
        self.layout_dirty = true;
    }

    pub(crate) fn rebuild_layout_if_dirty(&mut self) {
        if self.layout_dirty {
            self.rebuild_layout();
        }
    }

    pub(crate) fn rebuild_layout(&mut self) {
        let temporal = self.universe.meta.temporal_visible;
        let events = if temporal {
            self.universe.events_between(
                self.temporal_anchor - ChronoDuration::days(30),
                self.temporal_anchor + ChronoDuration::days(90),
            )
        } else {
            Vec::new()
        };
        self.layout = SceneLayout::build(
            &self.universe.docs,
            &self.universe.meta.constellations,
            self.universe.link_edges(),
            temporal,
            self.temporal_anchor,
            self.today,
            &events,
        );
        self.layout_dirty = false;
    }

    // -----------------------------------------------------------------------
    // Toasts
    // -----------------------------------------------------------------------

    pub(crate) fn push_toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        let text = text.into();
        // Never log toast contents: reminders may include document titles.
        log::debug!("toast queued: kind={kind:?} chars={}", text.chars().count());
        let toast = Toast {
            text,
            kind,
            created: Instant::now(),
        };
        if self.toast.is_none() {
            self.toast = Some(toast);
        } else {
            if self.toast_queue.len() >= 8 {
                self.toast_queue.pop_front();
            }
            self.toast_queue.push_back(toast);
        }
    }

    fn update_toasts(&mut self, now: Instant) {
        if let Some(t) = &self.toast {
            if now.saturating_duration_since(t.created).as_secs_f32() >= TOAST_LIFETIME {
                self.toast = self.toast_queue.pop_front();
            }
        } else {
            self.toast = self.toast_queue.pop_front();
        }
    }

    // -----------------------------------------------------------------------
    // UI state persistence
    // -----------------------------------------------------------------------

    pub(crate) fn save_ui_state(&mut self) {
        if let Err(e) = self.ui_state.save(&self.paths) {
            log::warn!("could not save ui_state.json: {e}");
        }
    }

    fn store_camera_in_ui_state(&mut self) {
        if self.locked {
            return;
        }
        let pose = self.camera.pose();
        self.ui_state.set_camera_pose(&pose);
    }

    /// Clear plaintext password fields from Settings whenever Settings is
    /// replaced/closed or the interface locks.
    pub(crate) fn clear_sensitive_fields(&mut self) {
        self.settings.current_pw.clear();
        self.settings.new_pw.clear();
        self.settings.confirm_pw.clear();
        self.settings.pw_error = None;
        self.settings.pw_info = None;
    }

    pub(crate) fn set_hint_seen(&mut self) {
        if !self.ui_state.hint_seen {
            self.ui_state.hint_seen = true;
            self.save_ui_state();
        }
    }

    fn check_year(&mut self, now: Instant) {
        let year = Local::now().year();
        if self.ui_state.year_last_seen != Some(year) {
            if ui_state::is_new_year(self.ui_state.year_last_seen, year) {
                self.portal_flash = Some(now);
                self.push_toast(format!("A new year begins — {year}"), ToastKind::Success);
                self.audio.sfx(Sfx::Portal);
                log::info!("new year event triggered");
            }
            self.ui_state.year_last_seen = Some(year);
            self.save_ui_state();
        }
    }

    // -----------------------------------------------------------------------
    // Camera helpers
    // -----------------------------------------------------------------------

    pub(crate) fn home_pose(&self) -> CameraPose {
        CameraPose {
            fov_y: self.config.camera_fov.clamp(40.0, 75.0),
            ..CameraPose::home()
        }
    }

    /// Viewing pose for a star/planet: keeps yaw/pitch, sets distance and FOV;
    /// with `offset_left` the target is shifted right so the object sits ~10 %
    /// left of centre (leaving room for the editor window on the right).
    pub(crate) fn viewing_pose(&self, world: Vec3, distance: f32, offset_left: bool) -> CameraPose {
        let cur = self.camera.pose();
        let fov = self.config.camera_fov.clamp(40.0, 75.0);
        let aspect = self.viewport_px[0] / self.viewport_px[1].max(1.0);
        let half_w = distance * (fov.to_radians() * 0.5).tan() * aspect;
        let offset = if offset_left {
            cur.right() * (0.20 * half_w)
        } else {
            Vec3::ZERO
        };
        CameraPose {
            target: world + offset,
            yaw: cur.yaw,
            pitch: cur.pitch,
            distance,
            fov_y: fov,
        }
        .clamped()
    }

    pub(crate) fn fly_to_date(&mut self, date: NaiveDate) {
        self.rebuild_layout_if_dirty();
        if let Some(star) = self.layout.date_star(date) {
            let pose = self.viewing_pose(star.pos, DATE_VIEW_DISTANCE, true);
            self.camera.fly_to(pose, 0.85);
        }
    }

    /// Screen position (points) and hit radius (points) of the black hole.
    pub(crate) fn bh_screen(&self, ppp: f32) -> Option<(Pos2, f32)> {
        let screen = GVec2::new(self.viewport_px[0], self.viewport_px[1]);
        let aspect = screen.x / screen.y.max(1.0);
        let sp = self.camera.world_to_screen(Vec3::ZERO, aspect, screen)?;
        if !sp.in_front {
            return None;
        }
        let pose = self.camera.pose();
        let tan_half = (pose.fov_y.to_radians() * 0.5).tan().max(1e-4);
        let cam_dist = pose.position().length().max(0.01);
        let radius_phys = (2.7 / cam_dist) / tan_half * (screen.y * 0.5);
        let ppp = ppp.max(0.1);
        Some((Pos2::new(sp.pos.x / ppp, sp.pos.y / ppp), radius_phys / ppp))
    }

    // -----------------------------------------------------------------------
    // Picking
    // -----------------------------------------------------------------------

    fn doc_preview(&self, doc: &Document) -> String {
        let excerpt = quazar_core::excerpt(&doc.body, 120);
        if !excerpt.trim().is_empty() {
            return excerpt;
        }
        match doc.doc_type {
            DocType::Task => {
                if let Some(task) = &doc.task {
                    let mut parts: Vec<String> = Vec::new();
                    parts.push(task.status.as_str().replace('_', " "));
                    if task.priority != quazar_core::Priority::None {
                        parts.push(format!("{} priority", task.priority.label()));
                    }
                    if let Some(due) = task.due {
                        parts.push(format!("due {}", format::fmt_datetime_utc(due)));
                    }
                    parts.join(" · ")
                } else {
                    "Task".to_string()
                }
            }
            DocType::Event => {
                if let Some(ev) = &doc.event {
                    if ev.all_day {
                        format!("{} · All day", format::fmt_date(ev.start.date_naive()))
                    } else {
                        format!(
                            "{} · {}–{}",
                            format::fmt_date(format::local_date_of(ev.start)),
                            format::fmt_time_utc(ev.start),
                            format::fmt_time_utc(ev.end)
                        )
                    }
                } else {
                    "Event".to_string()
                }
            }
            DocType::Project => {
                let (done, total) = self.universe.project_progress(doc.id);
                format!("{done} / {total} tasks done")
            }
            DocType::Mission => {
                if let Some(m) = &doc.mission {
                    let (done, total) = m.progress_counts();
                    format!("{done} / {total} stages complete")
                } else {
                    "Mission".to_string()
                }
            }
            _ => "No content yet".to_string(),
        }
    }

    /// Hit-test the 3D scene at a pointer position in egui points.
    pub(crate) fn pick(&self, pointer: Pos2, ppp: f32) -> Option<HoverInfo> {
        let ppp = ppp.max(0.1);
        let screen = GVec2::new(self.viewport_px[0], self.viewport_px[1]);
        let aspect = screen.x / screen.y.max(1.0);
        let pointer_px = GVec2::new(pointer.x * ppp, pointer.y * ppp);
        let cam_pos = self.camera.pose().position();
        let tan_half = (self.camera.pose().fov_y.to_radians() * 0.5)
            .tan()
            .max(1e-4);
        let half_h = screen.y * 0.5;
        let mut best: Option<(f32, HoverInfo)> = None;

        let mut consider = |target: HitTarget,
                            world_pos: Vec3,
                            world_radius: f32,
                            min_pts: f32,
                            title: String,
                            badge: String,
                            preview: String,
                            badge_color: Color32| {
            let Some(sp) = self.camera.world_to_screen(world_pos, aspect, screen) else {
                return;
            };
            if !sp.in_front {
                return;
            }
            let dist = (world_pos - cam_pos).length().max(0.05);
            let proj = world_radius / (dist * tan_half) * half_h * 1.5;
            let radius = proj.max(min_pts * ppp);
            let d = (sp.pos - pointer_px).length();
            if d <= radius {
                let score = d / radius;
                if best.as_ref().is_none_or(|(bs, _)| score < *bs) {
                    best = Some((
                        score,
                        HoverInfo {
                            target,
                            pos: Pos2::new(sp.pos.x / ppp, sp.pos.y / ppp),
                            title,
                            badge,
                            preview,
                            badge_color,
                        },
                    ));
                }
            }
        };

        // Document stars (project documents are drawn as planets below).
        for doc in &self.universe.docs {
            if doc.doc_type == DocType::Project {
                continue;
            }
            let Some(&pos) = self.layout.doc_pos.get(&doc.id) else {
                continue;
            };
            consider(
                HitTarget::Doc(doc.id),
                pos,
                0.50,
                15.0,
                doc.title.clone(),
                doc.doc_type.label().to_string(),
                self.doc_preview(doc),
                format::linear_to_color32(layout::doc_color(doc.doc_type)),
            );
        }
        // Project planets.
        for p in &self.layout.projects {
            let Some(doc) = self.universe.get(p.id) else {
                continue;
            };
            consider(
                HitTarget::Doc(p.id),
                p.pos,
                p.visual_radius(),
                22.0,
                doc.title.clone(),
                "Project".to_string(),
                self.doc_preview(doc),
                format::linear_to_color32(layout::doc_color(DocType::Project)),
            );
        }
        // Event comets.
        for c in &self.layout.comets {
            let preview = if c.all_day {
                format!("{} · All day", format::fmt_date(c.date))
            } else {
                format!(
                    "{} · {}–{}",
                    format::fmt_date(c.date),
                    format::fmt_time_utc(c.start),
                    format::fmt_time_utc(c.end)
                )
            };
            consider(
                HitTarget::Comet {
                    doc_id: c.doc_id,
                    date: c.date,
                },
                c.pos,
                0.55,
                16.0,
                c.title.clone(),
                "Event".to_string(),
                preview,
                format::linear_to_color32(layout::doc_color(DocType::Event)),
            );
        }
        // Date stars.
        for d in &self.layout.dates {
            let events = self
                .layout
                .comets
                .iter()
                .filter(|c| c.date == d.date)
                .count();
            let preview = if events > 0 {
                format!(
                    "{events} event{} on this day",
                    if events == 1 { "" } else { "s" }
                )
            } else if d.has_content {
                "Has entries — click to open the day".to_string()
            } else {
                "Click to open the day".to_string()
            };
            consider(
                HitTarget::Date(d.date),
                d.pos,
                0.42,
                12.0,
                format::fmt_date_weekday(d.date),
                if d.is_today {
                    "Today".to_string()
                } else {
                    "Date".to_string()
                },
                preview,
                format::linear_to_color32(layout::date_star_color(d.offset_from_today)),
            );
        }

        if let Some((_, info)) = best {
            return Some(info);
        }
        // Black hole.
        if let Some((bh_pos, radius)) = self.bh_screen(ppp) {
            if (pointer - bh_pos).length() <= radius {
                return Some(HoverInfo {
                    target: HitTarget::BlackHole,
                    pos: bh_pos,
                    title: String::new(),
                    badge: "Singularity".to_string(),
                    preview: String::new(),
                    badge_color: theme::GOLD,
                });
            }
        }
        None
    }

    // -----------------------------------------------------------------------
    // Document flows
    // -----------------------------------------------------------------------

    /// Push a consistent copy of the saved universe doc into the editor.
    pub(crate) fn reload_editor_from_universe(&mut self, sync_buffers: bool) {
        let Some(ed) = self.editor.as_mut() else {
            return;
        };
        if let Some(stored) = self.universe.get(ed.doc_id).cloned() {
            ed.draft = stored.clone();
            ed.saved = stored;
            ed.dirty_since = None;
            ed.save_error = None;
            ed.failed_snapshot = None;
            if sync_buffers {
                ed.sync_buffers();
            }
        }
    }

    /// Save the open editor immediately. On failure keeps the draft, records
    /// a persistent error and returns the error message.
    pub(crate) fn save_editor_now(&mut self) -> Result<(), String> {
        let Some(ed) = self.editor.as_mut() else {
            return Ok(());
        };
        let doc_id = ed.doc_id;
        let draft = ed.draft.clone();
        match self.universe.upsert_doc(draft.clone()) {
            Ok(()) => {
                if let Some(stored) = self.universe.get(doc_id).cloned() {
                    ed.draft = stored.clone();
                    ed.saved = stored;
                } else {
                    ed.saved = ed.draft.clone();
                }
                ed.dirty_since = None;
                ed.save_error = None;
                ed.failed_snapshot = None;
                self.layout_dirty = true;
                Ok(())
            }
            Err(e) => {
                let msg = format!("Could not save: {e}");
                ed.save_error = Some(msg.clone());
                ed.failed_snapshot = Some(draft);
                ed.dirty_since = None;
                Err(msg)
            }
        }
    }

    /// Flush pending edits (if any). Returns `false` when the save failed and
    /// the editor must stay open.
    pub(crate) fn flush_editor(&mut self) -> bool {
        let needs_save = match self.editor.as_ref() {
            Some(ed) => ed.draft != ed.saved,
            None => false,
        };
        if !needs_save {
            if let Some(ed) = self.editor.as_mut() {
                if ed.draft == ed.saved {
                    ed.dirty_since = None;
                }
            }
            return true;
        }
        self.save_editor_now().is_ok()
    }

    /// Open a document: flush the previous editor, touch it, fly to it and
    /// show the floating editor.
    pub(crate) fn open_doc_by_id(&mut self, ctx: &egui::Context, id: Uuid) {
        let Some(doc) = self.universe.get(id).cloned() else {
            self.push_toast("Document not found", ToastKind::Error);
            return;
        };
        if let Some(ed) = &self.editor {
            if ed.doc_id == id {
                // Same document already open: flush pending edits first. Only
                // refresh the editor when the saved universe copy actually
                // differs from what the editor last saved (e.g. Day notes or
                // a reminder changed it elsewhere). A clean editor may still
                // hold in-progress unparsed field text / reminder input, and
                // that must survive a same-document re-open.
                let dirty = ed.draft != ed.saved;
                if dirty && !self.flush_editor() {
                    self.push_toast("Could not save the open document", ToastKind::Error);
                    return;
                }
                let needs_reload = self
                    .editor
                    .as_ref()
                    .is_some_and(|e| editor_needs_reload(self.universe.get(id), &e.saved));
                if needs_reload {
                    self.reload_editor_from_universe(true);
                }
                return;
            }
            if !self.flush_editor() {
                self.push_toast("Could not save the open document", ToastKind::Error);
                return;
            }
            self.editor = None;
            self.open_doc = None;
        }
        if self.return_pose.is_none() {
            self.return_pose = Some(self.camera.pose());
        }
        if let Err(e) = self.universe.touch_opened(id) {
            log::warn!("touch_opened failed: {e}");
        }
        self.mark_layout_dirty();
        self.rebuild_layout_if_dirty();
        let marker = self.layout.doc_position(id).unwrap_or(Vec3::ZERO);
        let focus_pos = self.layout.planet(id).map(|p| p.pos).unwrap_or(marker);
        let distance = if doc.doc_type == DocType::Project {
            12.5
        } else {
            10.5
        };
        let pose = self.viewing_pose(focus_pos, distance, true);
        self.camera.fly_to(pose, 0.85);
        let refreshed = self.universe.get(id).cloned().unwrap_or(doc);
        self.editor = Some(EditorState::new(&refreshed));
        self.editor_opened_at = Instant::now();
        self.selected_doc = Some(id);
        self.open_doc = Some(id);
        self.radial = None;
        self.audio.sfx(Sfx::Open);
        self.set_hint_seen();
        self.preview_textures.clear();
        let _ = ctx;
        log::info!("opened document type={}", refreshed.doc_type.as_str());
    }

    /// Close the editor: flush pending edits (abort on error), clear state
    /// and fly back to the pose stored when the document was opened.
    pub(crate) fn close_editor(&mut self, ctx: &egui::Context) {
        if self.editor.is_none() {
            return;
        }
        if !self.flush_editor() {
            self.push_toast("Could not save the document", ToastKind::Error);
            return;
        }
        self.editor = None;
        self.open_doc = None;
        self.selected_doc = None;
        self.preview_textures.clear();
        let pose = self.return_pose.take().unwrap_or_else(|| self.home_pose());
        self.camera.fly_to(pose, 0.85);
        self.audio.sfx(Sfx::Whoosh);
        let _ = ctx;
    }

    pub(crate) fn delete_open_doc(&mut self, ctx: &egui::Context) {
        if self.editor.is_none() {
            return;
        }
        // Save pending edits first so the copy moved to the trash has the
        // latest content; abort deletion if saving fails.
        if !self.flush_editor() {
            self.push_toast(
                "Could not save the document; it was not deleted",
                ToastKind::Error,
            );
            return;
        }
        let Some(ed) = self.editor.take() else {
            return;
        };
        let id = ed.doc_id;
        match self.universe.delete_doc(id) {
            Ok(()) => {
                self.open_doc = None;
                self.selected_doc = None;
                self.births.remove(&id);
                self.reminder_pulses.remove(&id);
                self.preview_textures.clear();
                self.mark_layout_dirty();
                self.rebuild_layout_if_dirty();
                let pose = self.return_pose.take().unwrap_or_else(|| self.home_pose());
                self.camera.fly_to(pose, 0.85);
                self.push_toast("Moved to trash", ToastKind::Info);
                self.audio.sfx(Sfx::Click);
                log::info!("document moved to trash");
            }
            Err(e) => {
                self.editor = Some(ed);
                self.push_toast(format!("Could not delete document: {e}"), ToastKind::Error);
            }
        }
        let _ = ctx;
    }

    pub(crate) fn clear_selection_and_return(&mut self) {
        if self.selected_doc.is_none() && self.return_pose.is_none() {
            return;
        }
        self.selected_doc = None;
        let pose = self.return_pose.take().unwrap_or_else(|| self.home_pose());
        self.camera.fly_to(pose, 0.85);
        self.audio.sfx(Sfx::Whoosh);
    }

    /// Create a document with a body template (and optional tweak), play the
    /// birth effect and open it in the editor.
    pub(crate) fn create_doc_open(
        &mut self,
        ctx: &egui::Context,
        doc_type: DocType,
        title: &str,
        body: &str,
        tweak: impl FnOnce(&mut Document),
    ) -> Option<Uuid> {
        let id = match self.universe.create_doc(doc_type, title) {
            Ok(id) => id,
            Err(e) => {
                self.push_toast(format!("Could not create document: {e}"), ToastKind::Error);
                return None;
            }
        };
        if let Some(mut doc) = self.universe.get(id).cloned() {
            doc.body = body.to_string();
            tweak(&mut doc);
            if let Err(e) = self.universe.upsert_doc(doc) {
                self.push_toast(format!("Could not save document: {e}"), ToastKind::Error);
            }
        }
        self.births.insert(id, Instant::now());
        self.audio.sfx(Sfx::Create);
        self.mark_layout_dirty();
        self.rebuild_layout_if_dirty();
        self.radial = None;
        self.overlay = None;
        self.open_doc_by_id(ctx, id);
        Some(id)
    }

    /// Select a search result: close the editor/search palette (after
    /// flushing), fly to the star and highlight its links without opening it.
    pub(crate) fn search_select(&mut self, id: Uuid) {
        if self.editor.is_some() {
            if !self.flush_editor() {
                self.push_toast("Could not save the open document", ToastKind::Error);
                return;
            }
            self.editor = None;
            self.open_doc = None;
        }
        if self.return_pose.is_none() {
            self.return_pose = Some(self.camera.pose());
        }
        self.overlay = None;
        self.rebuild_layout_if_dirty();
        let focus = self
            .layout
            .planet(id)
            .map(|p| p.pos)
            .or_else(|| self.layout.doc_position(id));
        let Some(pos) = focus else {
            self.push_toast("Document is not placed in the scene", ToastKind::Error);
            return;
        };
        let distance = if self
            .universe
            .get(id)
            .is_some_and(|d| d.doc_type == DocType::Project)
        {
            12.5
        } else {
            10.5
        };
        let pose = self.viewing_pose(pos, distance, false);
        self.camera.fly_to(pose, 0.85);
        self.selected_doc = Some(id);
        self.audio.sfx(Sfx::Select);
        self.set_hint_seen();
    }

    // -----------------------------------------------------------------------
    // Overlay flows
    // -----------------------------------------------------------------------

    pub(crate) fn open_search(&mut self, prefill: Option<&str>) {
        if self.overlay == Some(Overlay::Search) {
            self.search.focus_requested = true;
            if let Some(q) = prefill {
                self.search.query = q.to_string();
                self.search.dirty = true;
            }
            return;
        }
        if matches!(self.overlay, Some(Overlay::Day(_))) {
            if !self.flush_day_buffers(true) {
                self.push_toast("Could not save the day notes", ToastKind::Error);
                return;
            }
            self.day = DayState::new(self.today);
        }
        self.clear_sensitive_fields();
        self.radial = None;
        self.overlay = Some(Overlay::Search);
        self.ui_opened_at = Instant::now();
        let filter = self.search.filter;
        self.search = SearchState {
            query: prefill.unwrap_or("").to_string(),
            filter,
            results: Vec::new(),
            selected: 0,
            dirty: true,
            focus_requested: true,
        };
    }

    pub(crate) fn open_overlay(&mut self, overlay: Overlay) {
        let leaving_day =
            matches!(self.overlay, Some(Overlay::Day(_))) && !matches!(&overlay, Overlay::Day(_));
        if leaving_day {
            if !self.flush_day_buffers(true) {
                self.push_toast("Could not save the day notes", ToastKind::Error);
                return;
            }
            // Buffers are clean; reset Day state only after the flush succeeded.
            self.day = DayState::new(self.today);
        }
        self.clear_sensitive_fields();
        self.radial = None;
        self.hover = None;
        self.ui_opened_at = Instant::now();
        match &overlay {
            Overlay::Calendar => {
                self.calendar = CalendarState::from_date(self.today);
                self.ensure_temporal_visible();
                self.overlay = Some(overlay);
            }
            Overlay::Day(date) => {
                let date = *date;
                let _ = self.open_day(date);
            }
            Overlay::Search => {
                self.search = SearchState {
                    dirty: true,
                    focus_requested: true,
                    ..Default::default()
                };
                self.overlay = Some(overlay);
            }
            Overlay::Missions | Overlay::Projects | Overlay::Help => {
                self.overlay = Some(overlay);
            }
            Overlay::Universes => {
                self.refresh_universes_list();
                self.overlay = Some(overlay);
            }
            Overlay::Settings(tab) => {
                let tab = *tab;
                self.settings.tab = tab;
                if tab == SettingsTab::Data {
                    self.settings.data_loaded = false;
                }
                self.overlay = Some(overlay);
            }
        }
    }

    pub(crate) fn refresh_universes_list(&mut self) {
        self.universes.list = Universe::list(&self.config.vault_root).unwrap_or_else(|e| {
            log::warn!("could not list universes: {e}");
            Vec::new()
        });
    }

    pub(crate) fn ensure_temporal_visible(&mut self) {
        if !self.universe.meta.temporal_visible {
            self.universe.meta.temporal_visible = true;
            if let Err(e) = self.universe.save_meta() {
                log::warn!("could not save universe meta: {e}");
            }
            self.layout_dirty = true;
            self.rebuild_layout_if_dirty();
        }
    }

    pub(crate) fn close_overlay(&mut self) {
        let Some(overlay) = self.overlay.clone() else {
            return;
        };
        if matches!(overlay, Overlay::Day(_)) {
            // Keep the Day window and its dirty buffers open if saving fails.
            if !self.flush_day_buffers(true) {
                self.push_toast("Could not save the day notes", ToastKind::Error);
                return;
            }
            self.day = DayState::new(self.today);
        }
        // Closing any overlay drops transient plaintext password fields.
        self.clear_sensitive_fields();
        self.overlay = None;
        self.audio.sfx(Sfx::Click);
    }

    /// Open the Day window for `date`, making Temporal Space visible and
    /// flying the camera to that date's star. Returns `false` (keeping the
    /// current UI untouched) when pending editor or Day edits could not be saved.
    ///
    /// Entering Day always flushes and closes the editor (if one is open)
    /// before Day loads its journal/plan buffers from the universe, so the two
    /// surfaces can never hold diverging copies of the same daily document.
    /// `return_pose` and the current selection are cleared: the camera flies
    /// to the date star and closing Day does not fly back to an old document.
    pub(crate) fn open_day(&mut self, date: NaiveDate) -> bool {
        if self.editor.is_some() {
            if !self.flush_editor() {
                self.push_toast("Could not save the open document", ToastKind::Error);
                return false;
            }
            self.editor = None;
            self.open_doc = None;
            self.preview_textures.clear();
        }
        self.clear_sensitive_fields();
        if !self.flush_day_buffers(true) {
            self.push_toast("Could not save the day notes", ToastKind::Error);
            return false;
        }
        self.selected_doc = None;
        self.return_pose = None;
        let was_visible = self.universe.meta.temporal_visible;
        self.ensure_temporal_visible();
        let in_window = date >= self.today - ChronoDuration::days(30)
            && date <= self.today + ChronoDuration::days(90);
        let new_anchor = if in_window { self.today } else { date };
        if !was_visible || new_anchor != self.temporal_anchor {
            self.temporal_anchor = new_anchor;
            self.layout_dirty = true;
        }
        self.radial = None;
        self.hover = None;
        self.overlay = Some(Overlay::Day(date));
        self.ui_opened_at = Instant::now();
        self.day = DayState::new(date);
        self.rebuild_layout_if_dirty();
        self.fly_to_date(date);
        self.audio.sfx(Sfx::Open);
        true
    }

    // -----------------------------------------------------------------------
    // Core mutation flows used by the UI
    // -----------------------------------------------------------------------
    pub(crate) fn complete_task_flow(&mut self, id: Uuid) {
        if !self.flush_editor() {
            self.push_toast("Could not save the open document", ToastKind::Error);
            return;
        }
        match self.universe.complete_task(id) {
            Ok(quazar_core::TaskCompletion::Done) => {
                self.push_toast("Task completed", ToastKind::Success);
            }
            Ok(quazar_core::TaskCompletion::Recurred {
                next_due,
                next_scheduled,
            }) => {
                let when = if let Some(d) = next_due {
                    format::fmt_datetime_utc(d)
                } else if let Some(d) = next_scheduled {
                    format::fmt_date(d)
                } else {
                    "scheduled".to_string()
                };
                self.push_toast(format!("Next: {when}"), ToastKind::Info);
            }
            Err(e) => {
                self.push_toast(format!("Could not complete task: {e}"), ToastKind::Error);
                return;
            }
        }
        self.reload_editor_from_universe(true);
        self.mark_layout_dirty();
        self.audio.sfx(Sfx::Click);
    }

    pub(crate) fn complete_project_flow(&mut self, id: Uuid) {
        if !self.flush_editor() {
            self.push_toast("Could not save the open document", ToastKind::Error);
            return;
        }
        match self.universe.complete_project(id) {
            Ok(()) => {
                self.reload_editor_from_universe(true);
                let pos = self
                    .layout
                    .planet(id)
                    .map(|p| p.pos)
                    .or_else(|| self.layout.doc_position(id))
                    .unwrap_or(Vec3::ZERO);
                self.supernovae.push((pos, Instant::now()));
                self.audio.sfx(Sfx::Supernova);
                self.push_toast("Project complete — supernova!", ToastKind::Success);
                self.mark_layout_dirty();
            }
            Err(e) => {
                self.push_toast(format!("Could not complete project: {e}"), ToastKind::Error);
            }
        }
    }

    pub(crate) fn open_wiki_flow(&mut self, ctx: &egui::Context, title: &str) {
        if !self.flush_editor() {
            self.push_toast("Could not save the open document", ToastKind::Error);
            return;
        }
        let existed = self.universe.resolve_by_title(title).is_some();
        match self.universe.create_ghost_doc(title) {
            Ok(id) => {
                if !existed {
                    self.births.insert(id, Instant::now());
                    self.audio.sfx(Sfx::Create);
                }
                self.mark_layout_dirty();
                self.rebuild_layout_if_dirty();
                self.open_doc_by_id(ctx, id);
            }
            Err(e) => self.push_toast(format!("Could not open link: {e}"), ToastKind::Error),
        }
    }

    pub(crate) fn assign_constellation_flow(&mut self, doc_id: Uuid, target: Option<Uuid>) {
        if !self.flush_editor() {
            self.push_toast("Could not save the open document", ToastKind::Error);
            return;
        }
        match self.universe.assign_constellation(doc_id, target) {
            Ok(()) => {
                self.reload_editor_from_universe(false);
                self.mark_layout_dirty();
                self.rebuild_layout_if_dirty();
            }
            Err(e) => self.push_toast(
                format!("Could not assign constellation: {e}"),
                ToastKind::Error,
            ),
        }
    }

    /// Create a constellation and optionally assign a document to it.
    pub(crate) fn create_constellation_flow(
        &mut self,
        name: &str,
        color: &str,
        assign_doc: Option<Uuid>,
    ) -> Option<Uuid> {
        let name = name.trim();
        if name.is_empty() {
            self.push_toast("Enter a constellation name", ToastKind::Error);
            return None;
        }
        if assign_doc.is_some() && !self.flush_editor() {
            self.push_toast("Could not save the open document", ToastKind::Error);
            return None;
        }
        match self.universe.create_constellation(name, color) {
            Ok(id) => {
                if let Some(doc_id) = assign_doc {
                    if let Err(e) = self.universe.assign_constellation(doc_id, Some(id)) {
                        self.push_toast(
                            format!("Could not assign constellation: {e}"),
                            ToastKind::Error,
                        );
                    }
                }
                self.reload_editor_from_universe(false);
                self.mark_layout_dirty();
                self.rebuild_layout_if_dirty();
                Some(id)
            }
            Err(e) => {
                self.push_toast(
                    format!("Could not create constellation: {e}"),
                    ToastKind::Error,
                );
                None
            }
        }
    }

    pub(crate) fn add_attachment_flow(&mut self, doc_id: Uuid, path: &std::path::Path) {
        if !self.flush_editor() {
            self.push_toast("Could not save the open document", ToastKind::Error);
            return;
        }
        match self.universe.add_attachment(doc_id, path) {
            Ok(att) => {
                self.reload_editor_from_universe(false);
                self.push_toast(format!("Attached {}", att.filename), ToastKind::Success);
            }
            Err(e) => self.push_toast(format!("Could not attach file: {e}"), ToastKind::Error),
        }
    }

    pub(crate) fn remove_attachment_flow(&mut self, doc_id: Uuid, stored_name: &str) {
        if !self.flush_editor() {
            self.push_toast("Could not save the open document", ToastKind::Error);
            return;
        }
        match self.universe.remove_attachment(doc_id, stored_name) {
            Ok(()) => {
                self.reload_editor_from_universe(false);
                self.preview_textures.clear();
            }
            Err(e) => self.push_toast(
                format!("Could not remove attachment: {e}"),
                ToastKind::Error,
            ),
        }
    }

    // -----------------------------------------------------------------------
    // Universes
    // -----------------------------------------------------------------------

    /// Switch to another universe: flush, open, reset all UI state, play the
    /// portal effect, reset the camera home and persist the choice.
    pub(crate) fn switch_universe(&mut self, ctx: &egui::Context, summary: &UniverseSummary) {
        let _ = ctx;
        if self.universe.meta.id == summary.id {
            self.overlay = None;
            return;
        }
        if self.editor.is_some() && !self.flush_editor() {
            self.push_toast("Could not save the open document", ToastKind::Error);
            return;
        }
        if !self.flush_day_buffers(true) {
            self.push_toast("Could not save the day notes", ToastKind::Error);
            return;
        }
        self.clear_sensitive_fields();
        let mut target = match Universe::open(&summary.dir) {
            Ok(u) => u,
            Err(e) => {
                self.push_toast(format!("Could not open universe: {e}"), ToastKind::Error);
                return;
            }
        };
        if let Err(e) = target.roll_over_recurring(Utc::now()) {
            log::warn!("roll_over_recurring failed: {e}");
        }
        self.universe = target;
        self.config.current_universe = Some(self.universe.meta.id);
        if let Err(e) = self.config.save(&self.paths) {
            log::warn!("could not save config: {e}");
        }
        // Reset transient UI state.
        self.editor = None;
        self.open_doc = None;
        self.selected_doc = None;
        self.return_pose = None;
        self.radial = None;
        self.overlay = None;
        self.hover = None;
        self.drag = None;
        self.births.clear();
        self.supernovae.clear();
        self.reminder_pulses.clear();
        self.preview_textures.clear();
        self.day = DayState::new(self.today);
        self.today = Local::now().date_naive();
        self.temporal_anchor = self.today;
        self.calendar = CalendarState::from_date(self.today);
        self.day = DayState::new(self.today);
        self.day.date = self.today;
        self.mark_layout_dirty();
        self.rebuild_layout_if_dirty();
        let home = self.home_pose();
        self.camera.set_pose(home);
        self.ui_opened_at = Instant::now();
        self.portal_flash = Some(Instant::now());
        self.audio.sfx(Sfx::Portal);
        let name = self.universe.meta.name.clone();
        self.push_toast(format!("Entered {name}"), ToastKind::Success);
        self.store_camera_in_ui_state();
        self.save_ui_state();
        log::info!("switched universe: docs={}", self.universe.docs.len());
    }

    /// Create a new universe in `<vault_root>/<uuid>/` and enter it.
    pub(crate) fn create_universe_flow(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        palette: &str,
        demo: bool,
    ) -> bool {
        let name = if name.trim().is_empty() {
            "New Universe"
        } else {
            name.trim()
        };
        let palette = if palette.trim().is_empty() {
            "gargantua"
        } else {
            palette.trim()
        };
        if self.editor.is_some() && !self.flush_editor() {
            self.push_toast("Could not save the open document", ToastKind::Error);
            return false;
        }
        let dir = self.config.vault_root.join(Uuid::new_v4().to_string());
        let mut fresh = match Universe::create(&dir, name, palette) {
            Ok(u) => u,
            Err(e) => {
                self.push_toast(format!("Could not create universe: {e}"), ToastKind::Error);
                return false;
            }
        };
        if demo {
            match quazar_core::seed_demo_universe(&mut fresh) {
                Ok(n) => log::info!("seeded demo universe with {n} documents"),
                Err(e) => {
                    log::warn!("demo seeding failed: {e}");
                    self.push_toast(format!("Demo seeding failed: {e}"), ToastKind::Error);
                }
            }
        }
        let summary = UniverseSummary {
            id: fresh.meta.id,
            name: fresh.meta.name.clone(),
            dir: dir.clone(),
            doc_count: fresh.docs.len(),
            palette: fresh.meta.palette.clone(),
        };
        drop(fresh);
        self.switch_universe(ctx, &summary);
        true
    }

    // -----------------------------------------------------------------------
    // Scenarios (CLI --scenario)
    // -----------------------------------------------------------------------

    fn apply_scenario(&mut self, ctx: &egui::Context, name: &str) {
        let now = Instant::now();
        match name {
            "radial" => {
                self.radial = Some(RadialState {
                    opened_at: now - Duration::from_secs(2),
                });
            }
            "search" => self.open_search(Some("rust")),
            "calendar" => self.open_overlay(Overlay::Calendar),
            "day" => {
                let _ = self.open_day(self.today);
            }
            "missions" => self.open_overlay(Overlay::Missions),
            "projects" => self.open_overlay(Overlay::Projects),
            "universes" => self.open_overlay(Overlay::Universes),
            "settings" => self.open_overlay(Overlay::Settings(SettingsTab::General)),
            "editor" => {
                let first = self
                    .universe
                    .docs
                    .iter()
                    .find(|d| d.doc_type == DocType::Note)
                    .or_else(|| self.universe.docs.first())
                    .map(|d| d.id);
                if let Some(id) = first {
                    self.open_doc_by_id(ctx, id);
                    if let Some(ed) = self.editor.as_mut() {
                        ed.opened_at = now - Duration::from_secs(2);
                    }
                } else {
                    log::warn!("scenario 'editor': no document available");
                }
            }
            "editor_preview" => {
                // Richest Markdown demo document (table + checklist + code + links).
                let best = self
                    .universe
                    .docs
                    .iter()
                    .map(|d| {
                        let b = &d.body;
                        let score = b.contains("| ---") as u8
                            + b.contains("- [") as u8
                            + b.contains("```") as u8
                            + b.contains("![[") as u8;
                        (score, d.id)
                    })
                    .filter(|(score, _)| *score > 0)
                    .max_by_key(|(score, id)| (*score, *id))
                    .map(|(_, id)| id);
                match best {
                    Some(id) => {
                        self.open_doc_by_id(ctx, id);
                        if let Some(ed) = self.editor.as_mut() {
                            ed.preview = true;
                            ed.details_open = true;
                            ed.opened_at = now - Duration::from_secs(2);
                        }
                    }
                    None => log::warn!("scenario 'editor_preview': no rich document available"),
                }
            }
            "editor_task" => {
                // Open task with the most metadata (recurrence, reminders, dates).
                let best = self
                    .universe
                    .docs
                    .iter()
                    .filter(|d| d.doc_type == DocType::Task)
                    .map(|d| {
                        let mut score: u32 = 0;
                        if let Some(t) = &d.task {
                            if t.status.is_open() {
                                score += 100;
                            }
                            if t.recurrence.is_some() {
                                score += 10;
                            }
                            score += t.reminders.len() as u32 * 4;
                            if t.due.is_some() {
                                score += 2;
                            }
                            if t.scheduled_date.is_some() {
                                score += 1;
                            }
                        }
                        (score, d.id)
                    })
                    .max_by_key(|(score, id)| (*score, *id))
                    .map(|(_, id)| id);
                match best {
                    Some(id) => {
                        self.open_doc_by_id(ctx, id);
                        if let Some(ed) = self.editor.as_mut() {
                            ed.preview = false;
                            ed.details_open = true;
                            ed.opened_at = now - Duration::from_secs(2);
                        }
                    }
                    None => log::warn!("scenario 'editor_task': no task available"),
                }
            }
            "settings_security" => self.open_overlay(Overlay::Settings(SettingsTab::Security)),
            "help" => self.open_overlay(Overlay::Help),
            other => log::warn!("unknown scenario '{other}' ignored"),
        }
    }

    // -----------------------------------------------------------------------
    // Reminders / year
    // -----------------------------------------------------------------------

    fn poll_reminders(&mut self, now: Instant) {
        if now
            .saturating_duration_since(self.last_reminder_poll)
            .as_secs_f32()
            < 1.0
        {
            return;
        }
        self.last_reminder_poll = now;
        self.check_year(now);
        let due = self.universe.due_reminders(Utc::now());
        for (doc_id, idx, message) in due {
            if self.editor.as_ref().is_some_and(|e| e.doc_id == doc_id) && !self.flush_editor() {
                log::warn!("could not flush editor before marking reminder fired");
            }
            if let Err(e) = self.universe.mark_reminder_fired(doc_id, idx) {
                log::warn!("mark_reminder_fired failed: {e}");
                continue;
            }
            if self.editor.as_ref().is_some_and(|e| e.doc_id == doc_id) {
                self.reload_editor_from_universe(true);
            }
            self.push_toast(format!("Reminder: {message}"), ToastKind::Info);
            self.reminder_pulses.insert(doc_id, now);
            self.audio.sfx(Sfx::Pulse);
        }
    }

    fn prune_effects(&mut self, now: Instant) {
        self.births
            .retain(|_, t| now.saturating_duration_since(*t).as_secs_f32() < 1.1);
        self.supernovae
            .retain(|(_, t)| now.saturating_duration_since(*t).as_secs_f32() < 2.8);
        self.reminder_pulses
            .retain(|_, t| now.saturating_duration_since(*t).as_secs_f32() < 2.5);
        if let Some(t) = self.portal_flash {
            if now.saturating_duration_since(t).as_secs_f32() > 0.8 && self.year_flash_active(now) {
                self.portal_flash = None;
            }
        }
    }

    fn year_flash_active(&self, _now: Instant) -> bool {
        true
    }

    // -----------------------------------------------------------------------
    // Lock screen
    // -----------------------------------------------------------------------

    pub(crate) fn try_lock_shortcut(&mut self, ctx: &egui::Context, now: Instant) {
        if self.config.has_password() {
            self.lock(ctx, now);
        } else {
            self.push_toast("Set a password first", ToastKind::Info);
            self.open_overlay(Overlay::Settings(SettingsTab::Security));
        }
    }

    pub(crate) fn lock(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        if self.locked {
            return true;
        }
        // Never discard unsaved data: abort locking when the editor or the
        // Day buffers cannot be written.
        if self.editor.is_some() && !self.flush_editor() {
            self.push_toast(
                "Could not lock: unsaved changes were not saved",
                ToastKind::Error,
            );
            log::warn!("lock aborted: editor flush failed");
            return false;
        }
        if !self.flush_day_buffers(true) {
            self.push_toast(
                "Could not lock: unsaved changes were not saved",
                ToastKind::Error,
            );
            log::warn!("lock aborted: day buffer flush failed");
            return false;
        }
        self.clear_sensitive_fields();
        self.editor = None;
        self.open_doc = None;
        self.selected_doc = None;
        self.return_pose = None;
        self.overlay = None;
        self.radial = None;
        self.hover = None;
        self.drag = None;
        let pose = self.camera.pose();
        self.pre_lock_pose = Some(pose);
        self.ui_state.set_camera_pose(&pose);
        self.save_ui_state();
        self.lock_from_pose = pose;
        self.lock_start_yaw = pose.yaw;
        self.lock_t = 0.0;
        self.lock_input.clear();
        self.lock_error = None;
        self.lock_denied_at = None;
        self.lock_focus_requested = true;
        self.locked = true;
        self.audio.sfx(Sfx::Click);
        let _ = (ctx, now);
        log::info!("interface locked");
        true
    }

    fn update_locked_camera(&mut self, dt: f32) {
        self.lock_t += dt;
        let orbit = if self.config.reduce_motion { 0.0 } else { 0.06 };
        let yaw = self.lock_start_yaw + orbit * self.lock_t;
        let goal = CameraPose {
            target: Vec3::new(0.0, 0.3, 0.0),
            yaw,
            pitch: 0.12,
            distance: 16.2,
            fov_y: 46.0,
        };
        let k = smootherstep((self.lock_t / 1.4).clamp(0.0, 1.0));
        let pose = blend_pose(self.lock_from_pose, goal, k);
        self.camera.set_pose(pose);
    }

    // -----------------------------------------------------------------------
    // Input helpers
    // -----------------------------------------------------------------------

    fn gather_pointer(
        &mut self,
        ctx: &egui::Context,
        pointer_on_bg: bool,
        shift: bool,
        enabled: bool,
    ) -> (GVec2, GVec2, f32) {
        if !enabled {
            self.drag = None;
            return (GVec2::ZERO, GVec2::ZERO, 0.0);
        }
        let (pointer_delta, primary_down, middle_down, primary_pressed, middle_pressed, scroll) =
            ctx.input(|i| {
                (
                    i.pointer.delta(),
                    i.pointer.button_down(egui::PointerButton::Primary),
                    i.pointer.button_down(egui::PointerButton::Middle),
                    i.pointer.button_pressed(egui::PointerButton::Primary),
                    i.pointer.button_pressed(egui::PointerButton::Middle),
                    i.smooth_scroll_delta.y,
                )
            });
        if self.drag.is_none() {
            if pointer_on_bg && primary_pressed {
                let kind = if shift {
                    DragKind::Pan
                } else {
                    DragKind::Orbit
                };
                self.drag = Some(DragState {
                    kind,
                    button: egui::PointerButton::Primary,
                });
            } else if pointer_on_bg && middle_pressed {
                self.drag = Some(DragState {
                    kind: DragKind::Pan,
                    button: egui::PointerButton::Middle,
                });
            }
        }
        let mut orbit_delta = GVec2::ZERO;
        let mut pan_delta = GVec2::ZERO;
        if let Some(drag) = self.drag {
            let down = match drag.button {
                egui::PointerButton::Primary => primary_down,
                egui::PointerButton::Middle => middle_down,
                _ => false,
            };
            if !down {
                self.drag = None;
            } else if pointer_delta != egui::Vec2::ZERO {
                let d = GVec2::new(pointer_delta.x, pointer_delta.y);
                match drag.kind {
                    DragKind::Orbit => orbit_delta = d,
                    DragKind::Pan => pan_delta = d,
                }
            }
        }
        let zoom = if pointer_on_bg && scroll != 0.0 {
            (scroll / 50.0).clamp(-6.0, 6.0)
        } else {
            0.0
        };
        (orbit_delta, pan_delta, zoom)
    }

    fn handle_escape(&mut self, ctx: &egui::Context) {
        if self.radial.is_some() {
            self.radial = None;
            self.audio.sfx(Sfx::Click);
            return;
        }
        if self.overlay.is_some() {
            self.close_overlay();
            return;
        }
        if self.editor.is_some() {
            self.close_editor(ctx);
            return;
        }
        if self.selected_doc.is_some() {
            self.clear_selection_and_return();
        }
    }

    fn handle_hotkeys(&mut self, ctx: &egui::Context, now: Instant) {
        let (f11, f3, f1, esc, enter, slash) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::F11),
                i.key_pressed(egui::Key::F3),
                i.key_pressed(egui::Key::F1),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Slash),
            )
        });
        let (cmd, ctrl, kf, ke, ks, kl) = ctx.input(|i| {
            (
                i.modifiers.command || i.modifiers.ctrl,
                i.modifiers.ctrl,
                i.key_pressed(egui::Key::F),
                i.key_pressed(egui::Key::E),
                i.key_pressed(egui::Key::S),
                i.key_pressed(egui::Key::L),
            )
        });
        let wants_kb = ctx.wants_keyboard_input();

        if f11 {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if f3 {
            self.show_diagnostics = !self.show_diagnostics;
            if self.config.show_fps != self.show_diagnostics {
                self.config.show_fps = self.show_diagnostics;
                self.save_config();
            }
        }
        if f1 {
            self.toggle_help(now);
        }
        if ctrl && kl {
            self.try_lock_shortcut(ctx, now);
        }
        if cmd && kf {
            self.open_search(None);
        }
        if slash && !wants_kb && !cmd && !ctrl && !matches!(self.overlay, Some(Overlay::Search)) {
            self.open_search(None);
        }
        if cmd && ke {
            if let Some(ed) = self.editor.as_mut() {
                ed.preview = !ed.preview;
            }
        }
        if ctrl && ks && self.editor.is_some() && !self.flush_editor() {
            self.push_toast("Could not save the document", ToastKind::Error);
        }
        if esc {
            self.handle_escape(ctx);
        }
        if enter
            && !wants_kb
            && self.overlay.is_none()
            && self.radial.is_none()
            && self.editor.is_none()
        {
            if let Some(id) = self.selected_doc {
                self.open_doc_by_id(ctx, id);
            }
        }
    }

    pub(crate) fn toggle_help(&mut self, now: Instant) {
        if self.overlay == Some(Overlay::Help) {
            self.clear_sensitive_fields();
            self.overlay = None;
            self.audio.sfx(Sfx::Click);
            return;
        }
        if matches!(self.overlay, Some(Overlay::Day(_))) {
            if !self.flush_day_buffers(true) {
                self.push_toast("Could not save the day notes", ToastKind::Error);
                return;
            }
            self.day = DayState::new(self.today);
        }
        self.clear_sensitive_fields();
        self.radial = None;
        self.overlay = Some(Overlay::Help);
        self.ui_opened_at = now;
    }

    fn handle_background_click(&mut self, ctx: &egui::Context, pointer: Pos2, ppp: f32) {
        if let Some(hit) = self.pick(pointer, ppp) {
            match hit.target {
                HitTarget::Doc(id) => self.open_doc_by_id(ctx, id),
                HitTarget::Comet { doc_id, .. } => self.open_doc_by_id(ctx, doc_id),
                HitTarget::Date(date) => {
                    // Clicking a date star in the scene opens its day window.
                    if self.selected_doc.is_some() {
                        self.selected_doc = None;
                    }
                    self.open_day(date);
                }
                HitTarget::BlackHole => self.on_black_hole_click(Instant::now()),
            }
        } else if self.selected_doc.is_some() && self.editor.is_none() {
            self.clear_selection_and_return();
        }
    }

    pub(crate) fn on_black_hole_click(&mut self, now: Instant) {
        if self.universe.docs.is_empty() && !self.ui_state.hint_seen {
            self.set_hint_seen();
        }
        self.audio.sfx(Sfx::Click);
        if self.radial.is_some() {
            self.radial = None;
        } else {
            self.radial = Some(RadialState { opened_at: now });
            self.hover = None;
        }
    }

    // -----------------------------------------------------------------------
    // Screenshot support
    // -----------------------------------------------------------------------

    fn poll_screenshot(&mut self, ctx: &egui::Context) {
        if self.screenshot_saved || self.screenshot_path.is_none() {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            if let egui::Event::Screenshot { image, .. } = ev {
                let Some(path) = self.screenshot_path.clone() else {
                    continue;
                };
                let size = image.size;
                let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
                for px in &image.pixels {
                    let [r, g, b, a] = px.to_array();
                    rgba.extend_from_slice(&[r, g, b, a]);
                }
                if let Some(parent) = path.parent() {
                    if !parent.as_os_str().is_empty() {
                        if let Err(e) = std::fs::create_dir_all(parent) {
                            log::warn!("could not create screenshot directory: {e}");
                        }
                    }
                }
                match image::save_buffer(
                    &path,
                    &rgba,
                    size[0] as u32,
                    size[1] as u32,
                    image::ColorType::Rgba8,
                ) {
                    Ok(()) => {
                        log::info!("screenshot saved to {}", path.display());
                        println!("screenshot saved to {}", path.display());
                    }
                    Err(e) => log::error!("could not save screenshot: {e}"),
                }
                self.screenshot_saved = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }
    }

    fn request_screenshot_if_due(&mut self, ctx: &egui::Context) {
        if self.screenshot_requested || self.screenshot_path.is_none() {
            return;
        }
        if self.start.elapsed().as_secs_f32() >= self.screenshot_delay {
            self.screenshot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            log::info!("screenshot requested");
        }
    }

    // -----------------------------------------------------------------------
    // Snapshot builder
    // -----------------------------------------------------------------------

    pub(crate) fn build_snapshot(
        &self,
        time: f32,
        camera: CameraFrame,
        render_scale: f32,
        now: Instant,
    ) -> SceneSnapshot {
        let palette = Palette::from_name(&self.universe.meta.palette);
        let docs = &self.universe.docs;
        let doc_count = docs.len();
        let mut density = if doc_count == 0 {
            0.0
        } else {
            (1.0 - (-(doc_count as f32) / 40.0).exp()).min(0.85)
        };
        if self.locked {
            density = density.max(0.58);
        }
        let lock_glow = if self.locked { 0.75 } else { 0.0 };
        let temporal_glow = if self.layout.temporal_visible {
            0.12 + 0.06 * time.sin()
        } else {
            0.0
        };
        let active: Option<Uuid> = self
            .hover
            .as_ref()
            .and_then(|h| h.doc_id())
            .or(self.selected_doc)
            .or(self.open_doc);
        let connected: HashSet<Uuid> = active
            .map(|id| self.universe.linked_docs(id).into_iter().collect())
            .unwrap_or_default();
        let now_utc = Utc::now();
        let reduce_motion = self.config.reduce_motion;
        let dimming = self.config.star_dimming_enabled;
        let dim_days = self.config.star_dimming_days.max(1) as i64;
        let ring_col = palette.ring;
        let gold_white = [1.0, 0.88, 0.68];

        let mut stars: Vec<StarInstance> = Vec::new();
        let mut lines: Vec<LineVertex> = Vec::new();
        let mut meshes: Vec<MeshInstance> = Vec::new();

        let hover_doc = match self.hover.as_ref().map(|h| &h.target) {
            Some(HitTarget::Doc(id)) => Some(*id),
            Some(HitTarget::Comet { doc_id, .. }) => Some(*doc_id),
            _ => None,
        };

        // ---- Document stars ----------------------------------------------
        for doc in docs {
            if doc.doc_type == DocType::Project {
                continue;
            }
            let Some(&pos) = self.layout.doc_pos.get(&doc.id) else {
                continue;
            };
            let size = 0.30 + 0.12 * layout::uuid_hash(doc.id, 0x41);
            let base_int = 1.05 + 0.20 * layout::uuid_hash(doc.id, 0x42);
            let phase = layout::uuid_hash(doc.id, 0x43);
            let is_hover = hover_doc == Some(doc.id);
            let is_selected = self.selected_doc == Some(doc.id) || self.open_doc == Some(doc.id);
            let is_connected = active.is_some() && connected.contains(&doc.id);
            let mut intensity = if is_selected {
                1.8
            } else if is_hover {
                1.5
            } else if is_connected {
                1.35
            } else {
                base_int
            };
            let last = doc.last_opened_at.unwrap_or(doc.created_at);
            let dimmed = dimming && (now_utc - last) > ChronoDuration::days(dim_days);
            if dimmed {
                intensity *= 0.35;
            }
            // Deadline pulse for open tasks due within 48 hours.
            if !reduce_motion {
                if let Some(task) = &doc.task {
                    if task.status.is_open() {
                        if let Some(due) = task.due {
                            if due <= now_utc + ChronoDuration::hours(48) {
                                intensity +=
                                    0.28 * (time * 4.0 + phase * std::f32::consts::TAU).sin();
                            }
                        }
                    }
                }
            }
            // Reminder pulse.
            if let Some(t0) = self.reminder_pulses.get(&doc.id) {
                let e = now.saturating_duration_since(*t0).as_secs_f32();
                if e < 2.5 {
                    let k = (1.0 - e / 2.5).clamp(0.0, 1.0);
                    intensity += 0.6 * k;
                    stars.push(
                        StarInstance::ring_marker(
                            pos,
                            size * (1.6 + 0.9 * (1.0 - k)),
                            ring_col,
                            0.4 + 0.8 * k,
                        )
                        .with_phase(phase),
                    );
                }
            }
            let color = layout::doc_color(doc.doc_type);
            stars.push(
                StarInstance::document(pos, size, color, intensity.max(0.0)).with_phase(phase),
            );
            // Only the active (hovered / selected / open) document gets a single
            // modest ring marker; connected documents get an intensity boost only.
            if !dimmed {
                if is_selected {
                    stars.push(
                        StarInstance::ring_marker(pos, size * 1.25, ring_col, 0.85)
                            .with_phase(phase),
                    );
                } else if is_hover {
                    stars.push(
                        StarInstance::ring_marker(pos, size * 1.25, ring_col, 0.7)
                            .with_phase(phase),
                    );
                }
            }
            // Birth burst.
            if let Some(t0) = self.births.get(&doc.id) {
                let e = now.saturating_duration_since(*t0).as_secs_f32();
                if e < 1.1 {
                    let age = (e / 1.1).clamp(0.0, 1.0);
                    let (rsize, rint) = if reduce_motion {
                        (size * 2.1, 0.9)
                    } else {
                        (size * (1.2 + 1.7 * age), 1.3 * (1.0 - age) + 0.15)
                    };
                    stars.push(
                        StarInstance::ring_marker(pos, rsize, ring_col, rint).with_phase(phase),
                    );
                    let extra = if reduce_motion {
                        0.45
                    } else {
                        0.55 * (1.0 - age)
                    };
                    stars.push(
                        StarInstance::document(pos, size * 1.12, color, intensity + extra)
                            .with_phase(phase),
                    );
                }
            }
        }

        // ---- Project planets ---------------------------------------------
        for p in &self.layout.projects {
            let is_hover = hover_doc == Some(p.id);
            let is_selected = self.selected_doc == Some(p.id) || self.open_doc == Some(p.id);
            let (model, spin_rate, tilt) = match p.kind {
                PlanetKind::Terran => (ModelKind::PlanetTerran, 0.08_f32, 0.22_f32),
                PlanetKind::Ringed => (ModelKind::PlanetRinged, 0.035_f32, -0.18_f32),
            };
            let spin = if reduce_motion {
                0.6 + p.index as f32 * 0.4
            } else {
                time * spin_rate + p.index as f32 * 0.7
            };
            let transform = Mat4::from_translation(p.pos)
                * Mat4::from_rotation_z(tilt)
                * Mat4::from_rotation_y(spin)
                * Mat4::from_scale(Vec3::splat(p.scale));
            let mut mesh = MeshInstance::from_transform(model, transform);
            if is_hover || is_selected {
                mesh = mesh.with_emissive(ring_col, 0.18);
            }
            meshes.push(mesh);
            let radius = p.visual_radius();
            let phase = (p.index as f32 * 0.21).fract();
            // Ring shader draws at 0.64 x marker size; 1.95 x radius puts the
            // ring just outside the planet (~1.25 x visual radius).
            if is_selected {
                stars.push(
                    StarInstance::ring_marker(p.pos, radius * 1.95, ring_col, 0.85)
                        .with_phase(phase),
                );
            } else if is_hover {
                stars.push(
                    StarInstance::ring_marker(p.pos, radius * 1.95, ring_col, 0.7)
                        .with_phase(phase),
                );
            }
        }

        // ---- Event comets -------------------------------------------------
        for c in &self.layout.comets {
            let is_hover = matches!(
                (&self.hover.as_ref().map(|h| &h.target), hover_doc),
                (Some(HitTarget::Comet { doc_id, date }), _) if *doc_id == c.doc_id && *date == c.date
            );
            let em = if is_hover { 0.65 } else { 0.26 };
            let yaw =
                -0.45 + 0.35 * layout::uuid_hash(c.doc_id, 0x62 ^ c.date.num_days_from_ce() as u64);
            let transform = Mat4::from_translation(c.pos)
                * Mat4::from_rotation_y(yaw)
                * Mat4::from_rotation_z(0.35)
                * Mat4::from_scale(Vec3::splat(c.scale));
            meshes.push(
                MeshInstance::from_transform(ModelKind::Comet, transform)
                    .with_emissive([0.35, 0.75, 1.0], em),
            );
            if is_hover {
                stars.push(StarInstance::ring_marker(c.pos, 0.55, ring_col, 0.9).with_phase(0.2));
            }
        }

        // ---- Temporal Space ----------------------------------------------
        if self.layout.temporal_visible {
            for w in self.layout.dates.windows(2) {
                push_line(&mut lines, w[0].pos, w[1].pos, [0.50, 0.65, 1.0], 0.12);
            }
            for d in &self.layout.dates {
                let is_hover = matches!(
                    self.hover.as_ref().map(|h| &h.target),
                    Some(HitTarget::Date(date)) if *date == d.date
                );
                let h = layout::hash_unit(d.date.num_days_from_ce() as u64 ^ 0x77);
                let mut size = if d.is_today {
                    0.34
                } else {
                    0.19 + 0.05 * h + if d.has_content { 0.035 } else { 0.0 }
                };
                let mut intensity = if d.is_today {
                    1.5
                } else {
                    0.65 + 0.25 * h + if d.has_content { 0.12 } else { 0.0 }
                };
                if is_hover {
                    intensity += 0.45;
                    size *= 1.08;
                }
                let color = layout::date_star_color(d.offset_from_today);
                stars.push(
                    StarInstance::date(d.pos, size, color, intensity, d.is_today).with_phase(h),
                );
                if is_hover {
                    stars.push(StarInstance::ring_marker(d.pos, 0.5, ring_col, 0.9).with_phase(h));
                }
            }
        }

        // ---- Supernovae and portal / new-year burst ----------------------
        for (pos, t0) in &self.supernovae {
            let e = now.saturating_duration_since(*t0).as_secs_f32();
            if e < 2.8 {
                let age = (e / 2.8).clamp(0.0, 1.0);
                let (size, intensity) = if reduce_motion {
                    (4.6, 1.3)
                } else {
                    (2.5 + 7.5 * age, 1.8 * (1.0 - age))
                };
                stars.push(
                    StarInstance::supernova(*pos, size, gold_white, intensity, age)
                        .with_phase(0.31),
                );
            }
        }
        if let Some(t0) = self.portal_flash {
            let e = now.saturating_duration_since(t0).as_secs_f32();
            if e < 0.8 {
                let age = (e / 0.8).clamp(0.0, 1.0);
                let size = if reduce_motion { 3.0 } else { 2.2 + 4.2 * age };
                stars.push(
                    StarInstance::supernova(
                        Vec3::new(0.0, 0.4, 0.0),
                        size,
                        [1.0, 0.85, 0.6],
                        1.2 * (1.0 - age) + 0.2,
                        age,
                    )
                    .with_phase(0.5),
                );
            }
        }

        // ---- Constellations ----------------------------------------------
        for c in &self.layout.constellations {
            let active_member = active.is_some_and(|a| c.members.contains(&a));
            let intensity = if active_member { 0.9 } else { 0.22 };
            let pts: Vec<Vec3> = c
                .members
                .iter()
                .filter_map(|id| self.layout.doc_pos.get(id).copied())
                .collect();
            for w in pts.windows(2) {
                push_line(&mut lines, w[0], w[1], c.color, intensity);
            }
            for p in &pts {
                push_line(&mut lines, c.center, *p, c.color, intensity * 0.55);
            }
            let beacon_pos = c.center + Vec3::new(0.0, 2.0, 0.0);
            let tint = [
                0.55 + 0.45 * c.color[0],
                0.55 + 0.45 * c.color[1],
                0.55 + 0.45 * c.color[2],
            ];
            let spin = if reduce_motion { 0.0 } else { time * 0.3 };
            meshes.push(
                MeshInstance::from_trs(ModelKind::Beacon, beacon_pos, spin, 0.85)
                    .with_tint(tint, 1.0)
                    .with_emissive(c.color, if active_member { 1.5 } else { 1.2 }),
            );
        }

        // ---- Decorative portal station -----------------------------------
        if doc_count > 0 || self.locked {
            let pos = Vec3::new(-25.0, -6.0, -7.0);
            let spin = if reduce_motion { 0.4 } else { time * 0.18 };
            let transform = Mat4::from_translation(pos)
                * Mat4::from_rotation_x(1.25)
                * Mat4::from_rotation_y(spin)
                * Mat4::from_scale(Vec3::splat(0.8));
            meshes.push(
                MeshInstance::from_transform(ModelKind::PortalStation, transform)
                    .with_emissive([0.50, 0.74, 1.0], 0.3),
            );
        }

        // ---- Wikilink edges ----------------------------------------------
        for (a, b) in &self.layout.edges {
            if a == b {
                continue;
            }
            let (Some(pa), Some(pb)) = (self.layout.doc_pos.get(a), self.layout.doc_pos.get(b))
            else {
                continue;
            };
            let hot = active.is_some_and(|act| act == *a || act == *b);
            if hot {
                push_line(&mut lines, *pa, *pb, [1.0, 0.76, 0.38], 1.45);
            } else {
                push_line(&mut lines, *pa, *pb, [0.45, 0.58, 1.0], 0.08);
            }
        }

        SceneSnapshot {
            time,
            camera,
            palette,
            star_density: density.clamp(0.0, 1.0),
            render_scale,
            temporal_glow,
            lock_glow,
            stars,
            lines,
            meshes,
        }
    }

    // -----------------------------------------------------------------------
    // Frame loop
    // -----------------------------------------------------------------------

    fn tick_fps_window(&mut self) -> Option<f32> {
        let win = self.fps_window_start.elapsed().as_secs_f32();
        if win < 1.0 {
            return None;
        }
        let fps = self.frame_count as f32 / win;
        self.frame_count = 0;
        self.fps_window_start = Instant::now();
        self.fps_avg_1s = fps;
        let cap = quality_max_scale(self.config.quality).clamp(MIN_RENDER_SCALE, MAX_RENDER_SCALE);
        if self.render_scale > cap {
            self.render_scale = cap;
        }
        if fps < FPS_DOWN_BELOW {
            self.up_timer = 0.0;
            if self.render_scale > MIN_RENDER_SCALE {
                self.render_scale = (self.render_scale - SCALE_STEP_DOWN).max(MIN_RENDER_SCALE);
            }
        } else if fps > FPS_UP_ABOVE {
            self.up_timer += win;
            if self.up_timer >= 1.0 && self.render_scale < cap {
                self.render_scale = (self.render_scale + SCALE_STEP_UP).min(cap);
                self.up_timer = 0.0;
            }
        } else {
            self.up_timer = 0.0;
        }
        log::info!(
            "fps={:.1} avg(1s) | smoothed={:.1} | frame={:.2}ms | scale={:.2} | render={}x{} | screen={}x{} | stars={} lines={} meshes={}",
            fps,
            self.fps_smoothed,
            self.frame_ms_ema,
            self.render_scale,
            self.last_render_size[0],
            self.last_render_size[1],
            self.viewport_px[0].round() as u32,
            self.viewport_px[1].round() as u32,
            self.last_stats.stars,
            self.last_stats.lines,
            self.last_stats.meshes
        );
        Some(fps)
    }

    fn draw_scene_panel(
        &mut self,
        ctx: &egui::Context,
        now: Instant,
        dt: f32,
        aspect: f32,
        mode: SceneMode,
    ) {
        let ppp = ctx.pixels_per_point();
        let screen_rect = ctx.screen_rect();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let response = ui.interact(
                    rect,
                    ui.id().with("quazar-scene"),
                    egui::Sense::click_and_drag(),
                );
                let pointer_pts = ctx.input(|i| i.pointer.hover_pos());
                let shift = ctx.input(|i| i.modifiers.shift);

                match mode {
                    SceneMode::Locked => {
                        self.camera
                            .set_viewport(GVec2::new(self.viewport_px[0], self.viewport_px[1]));
                        self.camera.update(dt, &CameraInput::default(), false);
                    }
                    SceneMode::Unlocked => {
                        let modal = self.overlay.is_some() || self.radial.is_some();
                        let ed_rect = self.editor.as_ref().map(|_| editor_rect(screen_rect));
                        let pointer_on_bg = pointer_pts.is_some_and(|p| {
                            screen_rect.contains(p) && !ed_rect.is_some_and(|r| r.contains(p))
                        });
                        let camera_enabled = !modal;
                        let (orbit_delta, pan_delta, zoom) =
                            self.gather_pointer(ctx, pointer_on_bg, shift, camera_enabled);
                        let mut input = CameraInput {
                            orbit_delta,
                            pan_delta,
                            zoom,
                            ..Default::default()
                        };
                        if camera_enabled && !ctx.wants_keyboard_input() {
                            let (w, a, s, d, q, e, space, home) = ctx.input(|i| {
                                (
                                    i.key_down(egui::Key::W),
                                    i.key_down(egui::Key::A),
                                    i.key_down(egui::Key::S),
                                    i.key_down(egui::Key::D),
                                    i.key_down(egui::Key::Q),
                                    i.key_down(egui::Key::E),
                                    i.key_down(egui::Key::Space),
                                    i.key_pressed(egui::Key::Home),
                                )
                            });
                            let speed = self.config.camera_speed.clamp(0.5, 2.5);
                            input.move_right = (d as i32 - a as i32) as f32 * speed;
                            input.move_up = (e as i32 - q as i32) as f32 * speed;
                            input.move_forward = (w as i32 - s as i32) as f32 * speed;
                            input.boost = shift;
                            input.brake = space;
                            input.home = home;
                        }
                        self.camera
                            .set_viewport(GVec2::new(self.viewport_px[0], self.viewport_px[1]));
                        self.camera.update(dt, &input, camera_enabled);

                        // Hover + click picking on the unobstructed scene.
                        if !modal {
                            self.hover = if pointer_on_bg {
                                pointer_pts.and_then(|p| self.pick(p, ppp))
                            } else {
                                None
                            };
                            if self.hover.is_some() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if response.clicked() {
                                if let Some(p) = response.interact_pointer_pos() {
                                    if !ed_rect.is_some_and(|r| r.contains(p)) {
                                        self.handle_background_click(ctx, p, ppp);
                                    }
                                }
                            }
                        } else {
                            self.hover = None;
                        }
                    }
                }

                let cam_frame = self.camera.frame(aspect, self.viewport_px);
                let time = self.start.elapsed().as_secs_f32();
                let snapshot =
                    Arc::new(self.build_snapshot(time, cam_frame, self.render_scale, now));
                self.last_stats = FrameStats {
                    stars: snapshot.stars.len(),
                    lines: snapshot.lines.len(),
                    meshes: snapshot.meshes.len(),
                };
                self.last_density = snapshot.star_density;
                ui.painter().add(egui_wgpu::Callback::new_paint_callback(
                    rect,
                    SceneCallback { snapshot },
                ));

                // Scene-anchored labels are painted after the 3D callback but in
                // the background layer, so every floating window draws above them.
                if mode == SceneMode::Unlocked
                    && self.radial.is_none()
                    && self.overlay.is_none()
                    && self.editor.is_none()
                {
                    self.draw_scene_labels(ui, rect, ppp);
                }
            });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SceneMode {
    Unlocked,
    Locked,
}

impl eframe::App for QuazarApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let raw_dt = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;
        let dt = raw_dt.clamp(0.0, 0.1);

        if raw_dt > 0.0 && raw_dt < 0.5 {
            let inst_fps = 1.0 / raw_dt;
            self.fps_smoothed += (inst_fps - self.fps_smoothed) * 0.08;
            self.frame_ms_ema += (raw_dt * 1000.0 - self.frame_ms_ema) * 0.08;
        }
        self.frame_count += 1;
        self.tick_fps_window();
        self.poll_screenshot(ctx);

        let ppp = ctx.pixels_per_point();
        let screen_rect = ctx.screen_rect();
        self.viewport_px = [
            (screen_rect.width() * ppp).max(1.0),
            (screen_rect.height() * ppp).max(1.0),
        ];
        let aspect = self.viewport_px[0] / self.viewport_px[1].max(1.0);
        self.last_render_size = render_size_for(self.viewport_px, self.render_scale);

        // Local day rollover.
        let today_now = Local::now().date_naive();
        if today_now != self.today {
            let anchor_followed = self.temporal_anchor == self.today;
            self.today = today_now;
            if anchor_followed {
                self.temporal_anchor = today_now;
            }
            self.layout_dirty = true;
        }
        self.rebuild_layout_if_dirty();
        self.poll_reminders(now);
        self.update_toasts(now);
        self.prune_effects(now);

        if !self.locked {
            let had_input = ctx.input(|i| i.events.iter().any(is_activity_event));
            if had_input {
                self.last_activity = now;
            }
            if ui_state::should_idle_lock(
                self.config.idle_lock_minutes,
                self.config.has_password(),
                self.locked,
                self.last_activity.elapsed().as_secs_f32(),
            ) && !self.lock(ctx, now)
            {
                // Unsaved changes blocked the idle lock: snooze a full idle
                // interval instead of retrying on every frame.
                self.last_activity = now;
            }
        }

        if self.locked {
            self.update_locked_camera(dt);
            self.draw_scene_panel(ctx, now, dt, aspect, SceneMode::Locked);
            self.draw_lock_ui(ctx, now);
            self.request_screenshot_if_due(ctx);
            ctx.request_repaint();
            return;
        }

        self.handle_hotkeys(ctx, now);
        // Hotkeys may have opened the lock screen (Ctrl+L).
        if self.locked {
            self.update_locked_camera(0.0);
            self.draw_scene_panel(ctx, now, dt, aspect, SceneMode::Locked);
            self.draw_lock_ui(ctx, now);
            self.request_screenshot_if_due(ctx);
            ctx.request_repaint();
            return;
        }

        self.draw_scene_panel(ctx, now, dt, aspect, SceneMode::Unlocked);
        self.draw_ui_layers(ctx, now);

        // Camera persistence: on flight end and every ~5 s while idle.
        let flying = self.camera.is_flying();
        if self.was_flying && !flying {
            self.store_camera_in_ui_state();
            self.save_ui_state();
            self.last_camera_save = now;
        }
        self.was_flying = flying;
        if !flying
            && now
                .saturating_duration_since(self.last_camera_save)
                .as_secs_f32()
                > 5.0
        {
            self.last_camera_save = now;
            let pose = self.camera.pose();
            let changed = self
                .ui_state
                .camera_pose(self.config.camera_fov)
                .is_none_or(|old| {
                    (old.target - pose.target).length() > 0.05
                        || (old.yaw - pose.yaw).abs() > 0.01
                        || (old.pitch - pose.pitch).abs() > 0.01
                        || (old.distance - pose.distance).abs() > 0.05
                });
            if changed {
                self.store_camera_in_ui_state();
                self.save_ui_state();
            }
        }

        self.request_screenshot_if_due(ctx);
        ctx.request_repaint();
    }

    fn on_exit(&mut self) {
        if self.editor.is_some() && !self.flush_editor() {
            log::warn!("could not save the open document on exit");
        }
        if !self.flush_day_buffers(true) {
            log::warn!("could not save the day notes on exit");
        }
        if !self.locked {
            self.store_camera_in_ui_state();
        }
        self.save_ui_state();
        log::info!("QUAZAR exiting");
    }
}

/// Same-document re-open refreshes the editor only when the persisted
/// universe copy differs from the editor's last-saved snapshot; otherwise the
/// editor keeps its (possibly in-progress, unparsed) field buffers intact.
fn editor_needs_reload(stored: Option<&Document>, editor_saved: &Document) -> bool {
    stored.is_some_and(|s| s != editor_saved)
}

fn is_activity_event(e: &egui::Event) -> bool {
    matches!(
        e,
        egui::Event::PointerMoved(_)
            | egui::Event::PointerButton { .. }
            | egui::Event::MouseWheel { .. }
            | egui::Event::Key { .. }
            | egui::Event::Text(_)
            | egui::Event::Zoom(_)
    )
}

fn smootherstep(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * k * (k * (k * 6.0 - 15.0) + 10.0)
}

fn blend_pose(a: CameraPose, b: CameraPose, t: f32) -> CameraPose {
    let mut dyaw = b.yaw - a.yaw;
    while dyaw > std::f32::consts::PI {
        dyaw -= std::f32::consts::TAU;
    }
    while dyaw < -std::f32::consts::PI {
        dyaw += std::f32::consts::TAU;
    }
    CameraPose {
        target: a.target.lerp(b.target, t),
        yaw: a.yaw + dyaw * t,
        pitch: a.pitch + (b.pitch - a.pitch) * t,
        distance: (a.distance.ln() + (b.distance.ln() - a.distance.ln()) * t).exp(),
        fov_y: a.fov_y + (b.fov_y - a.fov_y) * t,
    }
}

/// Apply the UI scale / FOV helpers used by the settings window.
impl QuazarApp {
    pub(crate) fn apply_ui_scale(&mut self, ctx: &egui::Context) {
        ctx.set_zoom_factor(theme::zoom_factor(self.config.ui_scale));
    }

    pub(crate) fn apply_camera_fov(&mut self) {
        let fov = self.config.camera_fov.clamp(40.0, 75.0);
        self.camera.set_fov(fov);
    }

    pub(crate) fn save_config(&mut self) {
        if let Err(e) = self.config.save(&self.paths) {
            log::warn!("could not save config: {e}");
            self.push_toast(format!("Could not save settings: {e}"), ToastKind::Error);
        }
    }

    pub(crate) fn apply_audio_config(&mut self) {
        self.audio.set_volumes(
            self.config.master_volume,
            self.config.music_volume,
            self.config.sfx_volume,
        );
        self.audio.set_muted(self.config.muted);
    }

    pub(crate) fn apply_quality_change(&mut self) {
        let cap = quality_max_scale(self.config.quality).clamp(MIN_RENDER_SCALE, MAX_RENDER_SCALE);
        if self.render_scale > cap {
            self.render_scale = cap;
        }
        self.up_timer = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene3d::star_style;

    #[test]
    fn render_size_scales_and_clamps() {
        assert_eq!(render_size_for([1440.0, 900.0], 1.0), [1440, 900]);
        assert_eq!(render_size_for([1440.0, 900.0], 0.67), [965, 603]);
        assert_eq!(render_size_for([1440.0, 900.0], 0.2), [965, 603]);
        assert_eq!(render_size_for([1440.0, 900.0], 3.0), [1440, 900]);
        let tiny = render_size_for([1.0, 1.0], 0.67);
        assert!(tiny[0] >= 2 && tiny[1] >= 2);
    }

    #[test]
    fn quality_preset_caps() {
        assert_eq!(quality_max_scale(QualityPreset::Auto), 1.0);
        assert_eq!(quality_max_scale(QualityPreset::High), 1.0);
        assert_eq!(quality_max_scale(QualityPreset::Medium), 0.9);
        assert_eq!(quality_max_scale(QualityPreset::Low), 0.75);
        for q in [
            QualityPreset::Auto,
            QualityPreset::High,
            QualityPreset::Medium,
            QualityPreset::Low,
        ] {
            assert!(quality_max_scale(q) >= MIN_RENDER_SCALE);
        }
    }

    #[test]
    fn same_id_reload_only_when_universe_copy_differs() {
        let doc = Document::new(DocType::Note, "Note");
        let mut changed = doc.clone();
        changed.body = "changed elsewhere".into();
        assert!(!editor_needs_reload(None, &doc));
        assert!(!editor_needs_reload(Some(&doc), &doc));
        assert!(editor_needs_reload(Some(&changed), &doc));
        // A timestamp-only change from an external save still triggers reload.
        let mut touched = doc.clone();
        touched.updated_at = doc.updated_at + ChronoDuration::seconds(5);
        assert!(editor_needs_reload(Some(&touched), &doc));
    }

    #[test]
    fn star_density_formula() {
        let d = |n: usize| -> f32 {
            if n == 0 {
                0.0
            } else {
                (1.0 - (-(n as f32) / 40.0).exp()).min(0.85)
            }
        };
        assert_eq!(d(0), 0.0);
        assert!((d(36) - 0.593).abs() < 0.01, "demo density = {}", d(36));
        assert!(d(100) > d(36));
        assert_eq!(d(100), 0.85);
        assert!(d(100) <= 0.85);
        assert_eq!(star_style::DOCUMENT, 0.0);
    }
}
