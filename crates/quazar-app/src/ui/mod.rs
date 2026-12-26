//! On-demand egui interface: radial menu, editor, search, calendar/day,
//! missions, projects, universes, settings, lock screen, HUD and help.
//!
//! Nothing here is permanent: every window is created from state on
//! `QuazarApp` and disappears when closed.

use std::time::Instant;

use chrono::NaiveDate;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use quazar_core::DocType;
use uuid::Uuid;

pub mod calendar;
pub mod editor;
pub mod hud;
pub mod lock;
pub mod overlays;
pub mod radial;
pub mod search;
pub mod settings;

use crate::app::QuazarApp;
use crate::theme;

/// Which single overlay window is open (if any).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Overlay {
    Search,
    Calendar,
    Day(NaiveDate),
    Missions,
    Projects,
    Universes,
    Settings(SettingsTab),
    Help,
}

/// Settings sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Audio,
    Security,
    Data,
    Constellations,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 6] = [
        SettingsTab::General,
        SettingsTab::Audio,
        SettingsTab::Security,
        SettingsTab::Data,
        SettingsTab::Constellations,
        SettingsTab::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Audio => "Audio",
            SettingsTab::Security => "Security & Lock",
            SettingsTab::Data => "Data",
            SettingsTab::Constellations => "Constellations",
            SettingsTab::About => "About",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub created: Instant,
}

/// What the pointer is hovering over in the 3D scene.
#[derive(Clone, Debug, PartialEq)]
pub enum HitTarget {
    Doc(Uuid),
    Date(NaiveDate),
    Comet { doc_id: Uuid, date: NaiveDate },
    BlackHole,
}

#[derive(Clone, Debug)]
pub struct HoverInfo {
    pub target: HitTarget,
    /// Screen position of the hit object in egui points.
    pub pos: Pos2,
    pub title: String,
    pub badge: String,
    pub preview: String,
    pub badge_color: Color32,
}

impl HoverInfo {
    /// Document id used for link highlighting (comets map to their event doc).
    pub fn doc_id(&self) -> Option<Uuid> {
        match self.target {
            HitTarget::Doc(id) => Some(id),
            HitTarget::Comet { doc_id, .. } => Some(doc_id),
            HitTarget::Date(_) | HitTarget::BlackHole => None,
        }
    }
}

/// Radial menu state (anchored on the projected black hole).
#[derive(Clone, Debug)]
pub struct RadialState {
    pub opened_at: Instant,
}

/// State of the search palette.
#[derive(Clone, Debug, Default)]
pub struct SearchState {
    pub query: String,
    pub filter: Option<DocType>,
    pub results: Vec<quazar_core::SearchHit>,
    pub selected: usize,
    pub dirty: bool,
    pub focus_requested: bool,
}

/// Calendar month cursor (independent from the temporal anchor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarState {
    pub year: i32,
    pub month: u32,
}

impl CalendarState {
    pub fn from_date(date: NaiveDate) -> Self {
        use chrono::Datelike;
        Self {
            year: date.year(),
            month: date.month(),
        }
    }
}

/// Universes overlay inputs.
#[derive(Clone, Debug)]
pub struct UniversesState {
    pub name: String,
    pub palette: String,
    pub list: Vec<quazar_core::UniverseSummary>,
}

impl Default for UniversesState {
    fn default() -> Self {
        Self {
            name: "New Universe".to_string(),
            palette: "gargantua".to_string(),
            list: Vec::new(),
        }
    }
}

/// Rect of the floating editor window for a given screen rect (points).
pub fn editor_rect(screen: Rect) -> Rect {
    let width = (screen.width() * 0.42).clamp(540.0, 680.0);
    let x = screen.right() - width - 24.0;
    let y = screen.top() + 36.0;
    let h = (screen.height() - 72.0).max(200.0);
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, h))
}

/// Inner content width for a glass window of outer `outer_width` (frame margin 16).
pub fn content_width(outer_width: f32) -> f32 {
    (outer_width - 32.0).max(120.0)
}

/// x position that centres a window of outer width `w` on screen.
pub fn centered_x(screen: Rect, w: f32) -> f32 {
    screen.center().x - w * 0.5
}

/// Open a fixed, undecorated glass window with shared animation (fade + slide).
/// The closure receives a `Ui` whose width is `outer - 32`.
pub fn glass_window<R>(
    ctx: &egui::Context,
    id: &str,
    pos: Pos2,
    outer_width: f32,
    alpha: f32,
    reduce_motion: bool,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let slide = if reduce_motion {
        0.0
    } else {
        (1.0 - alpha) * 8.0
    };
    let window_pos = Pos2::new(pos.x, pos.y + slide);
    let inner_w = content_width(outer_width);
    let mut result: Option<R> = None;
    egui::Window::new(id)
        .id(egui::Id::new(("quazar-window", id)))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .movable(false)
        .auto_sized()
        .fixed_pos(window_pos)
        .frame(theme::glass_frame())
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            ui.set_width(inner_w);
            result = Some(add_contents(ui));
        });
    result
}

/// Dispatch drawing of the single active overlay window.
impl QuazarApp {
    pub(crate) fn draw_overlay_layers(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(overlay) = self.overlay.clone() else {
            return;
        };
        match overlay {
            Overlay::Search => self.draw_search(ctx, now),
            Overlay::Calendar => self.draw_calendar(ctx, now),
            Overlay::Day(date) => self.draw_day(ctx, now, date),
            Overlay::Missions => self.draw_missions(ctx, now),
            Overlay::Projects => self.draw_projects(ctx, now),
            Overlay::Universes => self.draw_universes(ctx, now),
            Overlay::Settings(_) => self.draw_settings(ctx, now),
            Overlay::Help => self.draw_help(ctx, now),
        }
    }

    /// Draw all interactive layers for an unlocked frame.
    pub(crate) fn draw_ui_layers(&mut self, ctx: &egui::Context, now: Instant) {
        if self.editor.is_some() {
            self.draw_editor(ctx, now);
        }
        self.draw_overlay_layers(ctx, now);
        if self.radial.is_some() {
            self.draw_radial(ctx, now);
        }
        self.draw_hud(ctx, now);
    }
}
