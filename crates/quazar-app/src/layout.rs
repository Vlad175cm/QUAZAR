//! Deterministic 3D layout of the QUAZAR universe.
//!
//! Pure functions (no GPU, no UI) map `quazar-core` documents, projects,
//! constellations, temporal dates and event occurrences to world positions:
//!
//! - **Projects** become planets on a back arc around the black hole, with
//!   their linked documents in a local cluster around each planet.
//! - **Constellations** sit on an upper shell behind the black hole; member
//!   documents cluster around a beacon at the centre of each constellation.
//! - **Other documents** are grouped into per-type sectors on the back arc.
//! - **Temporal Space** (only when visible) is a curved band in front of and
//!   below the black hole: past to the left, future to the right, today at the
//!   origin of the band.
//! - **Events** become comets next to their date star, offset by the local
//!   time of day.
//!
//! Everything is derived from UUID hashes so the layout is stable across runs
//! and frames.

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Timelike, Utc};
use glam::Vec3;
use quazar_core::{Constellation, DocType, Document, EventOccurrence};
use uuid::Uuid;

use crate::format::{local_date_of, occurrence_date, parse_hex_color};

/// Deterministic hash constants (splitmix-style salts).
const SALT_PLANET: u64 = 0x01;
const SALT_MARKER: u64 = 0x02;
const SALT_CLUSTER_ANGLE: u64 = 0x11;
const SALT_CLUSTER_RADIUS: u64 = 0x12;
const SALT_CLUSTER_Y: u64 = 0x13;
const SALT_CONST_ANGLE: u64 = 0x21;
const SALT_CONST_RADIUS: u64 = 0x22;
const SALT_CONST_Y: u64 = 0x23;
const SALT_SECTOR_RADIUS: u64 = 0x31;
const SALT_SECTOR_JITTER: u64 = 0x32;
const SALT_SECTOR_Y: u64 = 0x33;
const SALT_COMET: u64 = 0x61;

/// Sector angles (radians) for the ten non-project document types.
pub const SECTOR_ANGLES: [(DocType, f32); 10] = [
    (DocType::Task, -0.93),
    (DocType::Note, -0.72),
    (DocType::Knowledge, -0.52),
    (DocType::Plan, -0.32),
    (DocType::Journal, -0.12),
    (DocType::Diary, 0.10),
    (DocType::Event, 0.31),
    (DocType::List, 0.52),
    (DocType::AttachmentDoc, 0.72),
    (DocType::Mission, 0.93),
];

/// Linear RGB color for each document type (stars, UI dots).
pub fn doc_color(doc_type: DocType) -> [f32; 3] {
    match doc_type {
        DocType::Note => [1.00, 0.80, 0.48],
        DocType::Journal => [1.00, 0.86, 0.58],
        DocType::Diary => [1.00, 0.58, 0.70],
        DocType::Event => [0.45, 0.82, 1.00],
        DocType::Task => [1.00, 0.48, 0.34],
        DocType::Plan => [0.62, 1.00, 0.58],
        DocType::Project => [0.78, 0.64, 1.00],
        DocType::Mission => [0.86, 0.58, 1.00],
        DocType::Knowledge => [0.50, 0.68, 1.00],
        DocType::List => [0.42, 0.95, 0.86],
        DocType::AttachmentDoc => [0.72, 0.78, 0.90],
    }
}

/// Sector angle for a document type.
pub fn sector_angle(doc_type: DocType) -> f32 {
    SECTOR_ANGLES
        .iter()
        .find(|(t, _)| *t == doc_type)
        .map(|(_, a)| *a)
        .unwrap_or(-1.85)
}

/// SplitMix64 hash → uniform `f32` in `[0, 1)`.
pub fn hash_unit(seed: u64) -> f32 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 40) as u32 as f32) / 16_777_216.0
}

/// Deterministic `0..1` hash of a UUID with a salt.
pub fn uuid_hash(id: Uuid, salt: u64) -> f32 {
    let b = id.as_u128();
    let lo = b as u64;
    let hi = (b >> 64) as u64;
    let mixed =
        lo ^ hi.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    hash_unit(mixed)
}

/// Planet model family (mapped to `ModelKind` by the app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanetKind {
    Terran,
    Ringed,
}

impl PlanetKind {
    /// Approximate bounding radius of the unit-scale GLB model.
    pub fn nominal_radius(self) -> f32 {
        match self {
            PlanetKind::Terran => 1.0,
            PlanetKind::Ringed => 2.1,
        }
    }

    /// Uniform mesh scale used in the scene.
    pub fn scale(self) -> f32 {
        match self {
            PlanetKind::Terran => 1.55,
            PlanetKind::Ringed => 0.95,
        }
    }

    /// Human-readable label (Projects overlay).
    pub fn label(self) -> &'static str {
        match self {
            PlanetKind::Terran => "Terran world",
            PlanetKind::Ringed => "Ringed giant",
        }
    }

    /// Visual radius in world units.
    pub fn visual_radius(self) -> f32 {
        self.nominal_radius() * self.scale()
    }
}

/// Planet position on the back arc around the black hole.
///
/// Projects spread over a back arc within ±0.62 rad (`-0.62 + i/(n-1) * 1.24`,
/// or 0 for a single project), radius 29.0–31.5, y 3.0–6.5. At the home view
/// the arc frames the black hole above the accretion disk.
pub fn project_position(index: usize, count: usize, id: Uuid) -> Vec3 {
    let angle = if count <= 1 {
        0.0
    } else {
        -0.62 + index as f32 / (count - 1) as f32 * 1.24
    };
    let h1 = uuid_hash(id, SALT_PLANET);
    let h2 = uuid_hash(id, SALT_MARKER);
    let radius = 29.0 + 2.5 * h1;
    let y = 3.0 + 3.5 * h2;
    Vec3::new(radius * angle.sin(), y, -radius * angle.cos())
}

/// Planet model for project `index`: even indices are terran ocean worlds,
/// odd indices are ringed gas giants (so neighbouring projects always differ).
pub fn planet_kind(index: usize, _id: Uuid) -> PlanetKind {
    if index % 2 == 0 {
        PlanetKind::Terran
    } else {
        PlanetKind::Ringed
    }
}

/// Constellation centre on the upper shell behind the black hole:
/// back-arc spread within ±0.66 rad (`-0.66 + (i+0.5)/n * 1.32`), radius
/// 38–41, y 11–14 — every constellation frames the top of the home view.
pub fn constellation_center(index: usize, count: usize, id: Uuid) -> Vec3 {
    let n = count.max(1) as f32;
    let angle = -0.66 + (index as f32 + 0.5) / n * 1.32;
    let radius = 38.0 + 3.0 * uuid_hash(id, SALT_PLANET);
    let y = 11.0 + 3.0 * uuid_hash(id, SALT_MARKER);
    Vec3::new(radius * angle.sin(), y, -radius * angle.cos())
}

/// Temporal Space fraction for a day offset: `off / 90` in the future,
/// `off / 30` in the past (`-1..=1`).
pub fn temporal_fraction(offset_days: i32) -> f32 {
    if offset_days >= 0 {
        offset_days as f32 / 90.0
    } else {
        offset_days as f32 / 30.0
    }
}

/// Temporal Space world position for a day offset from the anchor date.
///
/// Today sits behind/below the black hole at `(0, -8.5, -6)`;
/// `x = 60 * sign(f) * |f|^0.65`, `y = -8.5 - 1.5|f|`, `z = -6 - 3.5|f|`.
pub fn temporal_position(offset_days: i32) -> Vec3 {
    let f = temporal_fraction(offset_days);
    let a = f.abs();
    let x = 60.0 * f.signum() * a.powf(0.65);
    let y = -8.5 - 1.5 * a;
    let z = -6.0 - 3.5 * a;
    Vec3::new(x, y, z)
}

/// Fraction of the day (local time) at which a timed event starts, in
/// `0..=1`. All-day events sit at midday (`0.5`).
pub fn event_time_fraction(start: DateTime<Utc>, all_day: bool) -> f32 {
    if all_day {
        return 0.5;
    }
    let local = start.with_timezone(&Local);
    let secs =
        local.num_seconds_from_midnight() as f32 + local.nanosecond() as f32 / 1_000_000_000.0;
    (secs / 86_400.0).clamp(0.0, 1.0)
}

/// Offset of an event comet relative to its date star: local time fraction
/// mapped to ±0.6 along X, 0.8 + slot × 0.4 up, +0.5 toward the camera.
pub fn comet_offset(fraction: f32, slot: usize) -> Vec3 {
    Vec3::new((fraction - 0.5) * 1.2, 0.8 + 0.4 * slot as f32, 0.5)
}

/// Date-star color: past amber, future blue, today gold.
pub fn date_star_color(offset_days: i32) -> [f32; 3] {
    if offset_days < 0 {
        [0.82, 0.46, 0.30]
    } else if offset_days > 0 {
        [0.50, 0.72, 1.00]
    } else {
        [1.00, 0.80, 0.45]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectPlacement {
    pub id: Uuid,
    pub index: usize,
    pub pos: Vec3,
    pub kind: PlanetKind,
    pub scale: f32,
}

impl ProjectPlacement {
    pub fn visual_radius(&self) -> f32 {
        self.kind.visual_radius()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConstellationPlacement {
    pub id: Uuid,
    pub name: String,
    /// Linear RGB parsed from `Constellation::color` (fallback gold/blue).
    pub color: [f32; 3],
    pub center: Vec3,
    /// Member documents (docs with `constellation_id == id`, excluding
    /// project planets), sorted by angle around the centre for chain lines.
    pub members: Vec<Uuid>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DatePlacement {
    pub date: NaiveDate,
    /// Offset from the temporal anchor (window position).
    pub offset: i32,
    /// Offset from the real local today (past/future color + Today ring/size).
    pub offset_from_today: i32,
    pub pos: Vec3,
    pub is_today: bool,
    pub has_content: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CometPlacement {
    pub doc_id: Uuid,
    pub date: NaiveDate,
    pub pos: Vec3,
    pub scale: f32,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    pub location: Option<String>,
}

/// Complete deterministic layout for the current universe state.
#[derive(Clone, Debug, Default)]
pub struct SceneLayout {
    /// World position of every placed document (project docs sit above their
    /// planet; linked docs cluster around planets / constellation centres).
    pub doc_pos: HashMap<Uuid, Vec3>,
    pub projects: Vec<ProjectPlacement>,
    pub constellations: Vec<ConstellationPlacement>,
    pub dates: Vec<DatePlacement>,
    pub comets: Vec<CometPlacement>,
    /// Link edges `(source, target)` from `Universe::link_edges`.
    pub edges: Vec<(Uuid, Uuid)>,
    pub temporal_visible: bool,
    pub anchor: NaiveDate,
}

impl SceneLayout {
    /// Build the deterministic layout.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        docs: &[Document],
        constellations: &[Constellation],
        edges: Vec<(Uuid, Uuid)>,
        temporal_visible: bool,
        anchor: NaiveDate,
        today: NaiveDate,
        events: &[EventOccurrence],
    ) -> Self {
        let mut layout = Self {
            edges,
            temporal_visible,
            anchor,
            ..Default::default()
        };
        let mut placed: HashSet<Uuid> = HashSet::new();

        // Sorted doc list by UUID for deterministic iteration.
        let mut sorted_docs: Vec<&Document> = docs.iter().collect();
        sorted_docs.sort_by_key(|d| d.id);

        // ---- 1. Project planets ------------------------------------------
        let mut project_docs: Vec<&Document> = docs
            .iter()
            .filter(|d| d.doc_type == DocType::Project)
            .collect();
        project_docs.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
        let project_count = project_docs.len();
        let mut project_index: HashMap<Uuid, usize> = HashMap::new();
        for (i, p) in project_docs.iter().enumerate() {
            let pos = project_position(i, project_count, p.id);
            let kind = planet_kind(i, p.id);
            let scale = kind.scale();
            layout.projects.push(ProjectPlacement {
                id: p.id,
                index: i,
                pos,
                kind,
                scale,
            });
            project_index.insert(p.id, i);
            placed.insert(p.id);
            // Link endpoint for the project doc: above the planet.
            let marker = pos + Vec3::new(0.0, kind.visual_radius() + 1.1, 0.0);
            layout.doc_pos.insert(p.id, marker);
        }

        // ---- 2. Documents linked to projects (planet clusters) -----------
        let project_pos: HashMap<Uuid, Vec3> =
            layout.projects.iter().map(|p| (p.id, p.pos)).collect();
        let mut cluster_counter: HashMap<Uuid, usize> = HashMap::new();
        for doc in &sorted_docs {
            if placed.contains(&doc.id) {
                continue;
            }
            if let Some(pid) = doc.project_id {
                if let Some(planet_pos) = project_pos.get(&pid) {
                    let idx = *cluster_counter.entry(pid).or_insert(0);
                    cluster_counter.insert(pid, idx + 1);
                    let angle =
                        TAU * (uuid_hash(doc.id, SALT_CLUSTER_ANGLE) + idx as f32 * 0.618_034);
                    let radius = 4.0 + 2.2 * uuid_hash(doc.id, SALT_CLUSTER_RADIUS);
                    let y = -1.8 + 3.6 * uuid_hash(doc.id, SALT_CLUSTER_Y);
                    let pos =
                        *planet_pos + Vec3::new(radius * angle.cos(), y, radius * angle.sin());
                    layout.doc_pos.insert(doc.id, pos);
                    placed.insert(doc.id);
                }
            }
        }

        // ---- 3. Constellations -------------------------------------------
        for (j, c) in constellations.iter().enumerate() {
            let center = constellation_center(j, constellations.len(), c.id);
            let color = parse_hex_color(&c.color).unwrap_or([0.50, 0.68, 1.00]);
            let mut members: Vec<&Document> = sorted_docs
                .iter()
                .copied()
                .filter(|d| d.constellation_id == Some(c.id) && !placed.contains(&d.id))
                .collect();
            // Placement in deterministic golden-angle spiral.
            for (k, d) in members.iter().enumerate() {
                let angle = TAU * (uuid_hash(d.id, SALT_CONST_ANGLE) + k as f32 * 0.618_034);
                let radius = 3.2 + 2.0 * uuid_hash(d.id, SALT_CONST_RADIUS);
                let y = -1.6 + 3.2 * uuid_hash(d.id, SALT_CONST_Y);
                let pos = center + Vec3::new(radius * angle.cos(), y, radius * angle.sin());
                layout.doc_pos.insert(d.id, pos);
                placed.insert(d.id);
            }
            // Chain order: by angle around the centre (XZ plane), then UUID.
            members.sort_by(|a, b| {
                let pa = layout.doc_pos[&a.id] - center;
                let pb = layout.doc_pos[&b.id] - center;
                pa.z.atan2(pa.x)
                    .total_cmp(&pb.z.atan2(pb.x))
                    .then(a.id.cmp(&b.id))
            });
            layout.constellations.push(ConstellationPlacement {
                id: c.id,
                name: c.name.clone(),
                color,
                center,
                members: members.iter().map(|d| d.id).collect(),
            });
        }

        // ---- 4. Type sectors for everything else -------------------------
        for doc in &sorted_docs {
            if placed.contains(&doc.id) {
                continue;
            }
            let angle = sector_angle(doc.doc_type)
                + (uuid_hash(doc.id, SALT_SECTOR_JITTER) * 2.0 - 1.0) * 0.06;
            let radius = 23.0 + 9.0 * uuid_hash(doc.id, SALT_SECTOR_RADIUS);
            let y = -4.0 + 12.0 * uuid_hash(doc.id, SALT_SECTOR_Y);
            let pos = Vec3::new(radius * angle.sin(), y, -radius * angle.cos());
            layout.doc_pos.insert(doc.id, pos);
            placed.insert(doc.id);
        }

        // ---- 5. Temporal Space -------------------------------------------
        if temporal_visible {
            let content = dates_with_content(docs, events);
            let mut by_date: HashMap<NaiveDate, Vec3> = HashMap::new();
            for off in -30..=90 {
                let date = anchor + Duration::days(off as i64);
                let pos = temporal_position(off);
                by_date.insert(date, pos);
                layout.dates.push(DatePlacement {
                    date,
                    offset: off,
                    offset_from_today: (date - today).num_days() as i32,
                    pos,
                    is_today: date == today,
                    has_content: content.contains(&date),
                });
            }
            // Comets for event occurrences inside the window.
            let mut slots: HashMap<NaiveDate, usize> = HashMap::new();
            for occ in events {
                let date = occurrence_date(occ.start, occ.all_day);
                let Some(&date_pos) = by_date.get(&date) else {
                    continue;
                };
                let slot = *slots.entry(date).or_insert(0);
                slots.insert(date, slot + 1);
                let fraction = event_time_fraction(occ.start, occ.all_day);
                let pos = date_pos + comet_offset(fraction, slot);
                let scale = 0.26 + 0.04 * uuid_hash(occ.doc_id, SALT_COMET ^ (slot as u64));
                layout.comets.push(CometPlacement {
                    doc_id: occ.doc_id,
                    date,
                    pos,
                    scale,
                    title: occ.title.clone(),
                    start: occ.start,
                    end: occ.end,
                    all_day: occ.all_day,
                    location: occ.location.clone(),
                });
            }
        }

        layout
    }

    /// World position of a document or project planet.
    pub fn doc_position(&self, id: Uuid) -> Option<Vec3> {
        self.doc_pos.get(&id).copied()
    }

    /// Position of a project planet (falls back to the doc marker).
    pub fn planet(&self, project_id: Uuid) -> Option<&ProjectPlacement> {
        self.projects.iter().find(|p| p.id == project_id)
    }

    /// Position of a date star in the current Temporal window.
    pub fn date_star(&self, date: NaiveDate) -> Option<&DatePlacement> {
        self.dates.iter().find(|d| d.date == date)
    }

    /// True when a document is highlighted as a member of an active constellation.
    pub fn constellation_for_doc(&self, doc_id: Uuid) -> Option<&ConstellationPlacement> {
        self.constellations
            .iter()
            .find(|c| c.members.contains(&doc_id))
    }
}

/// Dates that have any content (events, daily docs, scheduled/due tasks) —
/// used to make those date stars slightly larger and brighter.
fn dates_with_content(docs: &[Document], events: &[EventOccurrence]) -> HashSet<NaiveDate> {
    let mut out = HashSet::new();
    for occ in events {
        out.insert(occurrence_date(occ.start, occ.all_day));
    }
    for d in docs {
        if let Some(date) = d.daily_date {
            out.insert(date);
        }
        if matches!(
            d.doc_type,
            DocType::Journal | DocType::Diary | DocType::Plan
        ) {
            out.insert(local_date_of(d.created_at));
        }
        if let Some(task) = &d.task {
            if let Some(date) = task.scheduled_date {
                out.insert(date);
            }
            if let Some(due) = task.due {
                out.insert(local_date_of(due));
            }
        }
        if let Some(ev) = &d.event {
            out.insert(occurrence_date(ev.start, ev.all_day));
        }
    }
    out
}

/// Weekday number with Monday = 0 (used by calendar helpers).
pub fn monday_index(date: NaiveDate) -> u32 {
    date.weekday().num_days_from_monday()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use glam::Vec2;
    use quazar_core::{Constellation, DocType, Document, EventOccurrence};

    fn doc(doc_type: DocType, title: &str) -> Document {
        Document::new(doc_type, title)
    }

    /// Build a demo-like universe: 3 constellations, 2 projects, linked docs,
    /// all sector types and a day of events.
    fn rich_scene(anchor: NaiveDate, temporal_visible: bool) -> SceneLayout {
        let mut docs = Vec::new();
        let non_project: Vec<DocType> = DocType::ALL
            .into_iter()
            .filter(|t| *t != DocType::Project)
            .collect();
        for i in 0..24 {
            docs.push(doc(non_project[i % non_project.len()], &format!("Doc {i}")));
        }
        let mut projects = Vec::new();
        for i in 0..2 {
            let p = doc(DocType::Project, &format!("Project {i}"));
            projects.push(p.id);
            docs.push(p);
        }
        for i in 0..3 {
            let mut d = doc(DocType::Task, &format!("Linked {i}"));
            d.project_id = Some(projects[i % 2]);
            docs.push(d);
        }
        let mut constellations = Vec::new();
        for (i, color) in ["#6ea8fe", "#f4a261", "#b388ff"].iter().enumerate() {
            constellations.push(Constellation {
                id: Uuid::new_v4(),
                name: format!("C {i}"),
                color: (*color).into(),
            });
        }
        for c in &constellations {
            for i in 0..3 {
                let mut d = doc(DocType::Knowledge, &format!("Member {i}"));
                d.constellation_id = Some(c.id);
                docs.push(d);
            }
        }
        let start = crate::format::local_datetime_to_utc(anchor, 9, 0);
        let events = vec![EventOccurrence {
            doc_id: docs[0].id,
            title: "Event".into(),
            start,
            end: start + Duration::hours(1),
            all_day: false,
            location: None,
        }];
        SceneLayout::build(
            &docs,
            &constellations,
            vec![],
            temporal_visible,
            anchor,
            anchor,
            &events,
        )
    }

    #[test]
    fn layout_is_deterministic_and_in_range() {
        let anchor = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        // Identical inputs must produce identical layouts (deterministic hashes).
        let mut docs = Vec::new();
        let non_project: Vec<DocType> = DocType::ALL
            .into_iter()
            .filter(|t| *t != DocType::Project)
            .collect();
        for i in 0..24 {
            docs.push(doc(non_project[i % non_project.len()], &format!("Doc {i}")));
        }
        let mut projects = Vec::new();
        for i in 0..2 {
            let p = doc(DocType::Project, &format!("Project {i}"));
            projects.push(p.id);
            docs.push(p);
        }
        for i in 0..3 {
            let mut d = doc(DocType::Task, &format!("Linked {i}"));
            d.project_id = Some(projects[i % 2]);
            docs.push(d);
        }
        let mut constellations = Vec::new();
        for (i, color) in ["#6ea8fe", "#f4a261", "#b388ff"].iter().enumerate() {
            constellations.push(Constellation {
                id: Uuid::new_v4(),
                name: format!("C {i}"),
                color: (*color).into(),
            });
        }
        for c in &constellations {
            for i in 0..3 {
                let mut d = doc(DocType::Knowledge, &format!("Member {i}"));
                d.constellation_id = Some(c.id);
                docs.push(d);
            }
        }
        let a = SceneLayout::build(&docs, &constellations, vec![], false, anchor, anchor, &[]);
        let b = SceneLayout::build(&docs, &constellations, vec![], false, anchor, anchor, &[]);
        assert_eq!(a.doc_pos.len(), b.doc_pos.len());
        for (id, pos) in &a.doc_pos {
            assert_eq!(b.doc_pos.get(id), Some(pos));
            assert!(pos.is_finite());
        }
        assert_eq!(a.projects.len(), 2);
        assert_eq!(a.constellations.len(), 3);
        assert!(a.dates.is_empty(), "temporal hidden -> no dates");
        assert!(b.dates.is_empty());

        // Project planets sit on the back arc at radius 29.0–31.5, y 3.0–6.5.
        for p in &a.projects {
            let r = (p.pos.x * p.pos.x + p.pos.z * p.pos.z).sqrt();
            assert!((29.0..=31.5).contains(&r), "planet radius {r}");
            assert!((3.0..=6.5).contains(&p.pos.y), "planet y {}", p.pos.y);
            assert!(p.pos.z < -20.0, "planet on back arc, z {}", p.pos.z);
            // Docs linked to the project cluster sit at radius 4.0–6.2 in the
            // XZ plane and y ±1.8, so the 3D distance is at most
            // sqrt(6.2² + 1.8²) ≈ 6.46 (checks are deterministic over hashes).
            for d in &docs {
                if d.project_id == Some(p.id) {
                    let pos = a.doc_pos[&d.id];
                    let delta = pos - p.pos;
                    let radial = (delta.x * delta.x + delta.z * delta.z).sqrt();
                    assert!(
                        (4.0..=6.2).contains(&radial),
                        "cluster radial distance {radial} at {pos}"
                    );
                    assert!(delta.y.abs() <= 1.8, "cluster y {} out of ±1.8", delta.y);
                    assert!((4.0..=6.5).contains(&delta.length()), "cluster at {pos}");
                }
            }
        }
        // Constellation centres on the upper shell, radius 38–41, y 11–14.
        for c in &a.constellations {
            let r = (c.center.x * c.center.x + c.center.z * c.center.z).sqrt();
            assert!((38.0..=41.0).contains(&r), "constellation radius {r}");
            assert!((11.0..=14.0).contains(&c.center.y));
            assert_eq!(c.members.len(), 3);
            for m in &c.members {
                let pos = a.doc_pos[m];
                let d = (pos - c.center).length();
                assert!((3.0..=5.6).contains(&d), "member distance {d}");
            }
        }
        // Sector documents sit at radius 23–32 with y in -4.0..=8.0.
        let placed_linked: HashSet<Uuid> = a
            .projects
            .iter()
            .flat_map(|p| {
                docs.iter()
                    .filter(move |d| d.project_id == Some(p.id))
                    .map(|d| d.id)
            })
            .chain(
                a.constellations
                    .iter()
                    .flat_map(|c| c.members.iter().copied()),
            )
            .chain(a.projects.iter().map(|p| p.id))
            .collect();
        for d in &docs {
            if placed_linked.contains(&d.id) {
                continue;
            }
            let pos = a.doc_pos[&d.id];
            let r = (pos.x * pos.x + pos.z * pos.z).sqrt();
            assert!((23.0..=32.0).contains(&r), "sector radius {r}");
            assert!((-4.0..=8.0).contains(&pos.y), "sector y {}", pos.y);
            // Narrow back arc: placed sector docs stay within ±1.0 rad.
            let angle = pos.x.atan2(-pos.z);
            assert!(angle.abs() <= 1.0, "sector angle {angle} out of narrow arc");
        }
    }

    #[test]
    fn sector_angles_stay_in_narrow_arc() {
        for (doc_type, angle) in SECTOR_ANGLES {
            assert!(
                (-0.95..=0.95).contains(&angle),
                "{doc_type:?} sector angle {angle} outside ±0.95 rad"
            );
        }
        // Ordering is left-to-right (past-ish negative → positive) and distinct.
        for pair in SECTOR_ANGLES.windows(2) {
            assert!(pair[0].1 < pair[1].1);
        }
        assert_eq!(sector_angle(DocType::Task), -0.93);
        assert_eq!(sector_angle(DocType::Mission), 0.93);
        assert_eq!(sector_angle(DocType::Diary), 0.10);
        for (t, _) in SECTOR_ANGLES {
            assert_eq!(
                sector_angle(t),
                SECTOR_ANGLES.iter().find(|(x, _)| *x == t).unwrap().1
            );
        }
    }

    #[test]
    fn home_view_frames_planets_and_constellations_in_front() {
        let anchor = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let layout = rich_scene(anchor, true);
        let cam = OrbitCamera::home();
        let aspect = 1440.0 / 900.0;
        let screen = Vec2::new(1440.0, 900.0);

        // Two project planets are visible left and right of the black hole.
        assert_eq!(layout.projects.len(), 2);
        let mut xs = Vec::new();
        for p in &layout.projects {
            assert!(
                p.pos.z <= 5.0,
                "planet behind the camera plane: {}",
                p.pos.z
            );
            let sp = cam
                .world_to_screen(p.pos, aspect, screen)
                .expect("project planet projects in front of the home camera");
            assert!(sp.in_front, "planet not in front: {p:?}");
            assert!(
                sp.ndc.x.abs() < 0.9 && sp.ndc.y.abs() < 0.9,
                "planet outside frame margins: ndc {:?}",
                sp.ndc
            );
            xs.push(sp.ndc.x);
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        assert!(
            xs[0] < -0.25,
            "left planet should sit left of the BH, got {xs:?}"
        );
        assert!(
            xs[1] > 0.25,
            "right planet should sit right of the BH, got {xs:?}"
        );

        // All three constellations are in frame and above the planets.
        assert_eq!(layout.constellations.len(), 3);
        for c in &layout.constellations {
            assert!(c.center.z <= 5.0);
            let sp = cam
                .world_to_screen(c.center, aspect, screen)
                .expect("constellation centre in front of the home camera");
            assert!(sp.in_front);
            assert!(
                sp.ndc.x.abs() < 0.9 && sp.ndc.y.abs() < 0.9,
                "constellation outside frame margins: ndc {:?}",
                sp.ndc
            );
            assert!(
                sp.ndc.y > 0.2,
                "constellation should frame the top: ndc {:?}",
                sp.ndc
            );
        }

        // No placed document sits in front of the BH plane (all z <= +5).
        for (id, pos) in &layout.doc_pos {
            assert!(
                pos.z <= 5.0,
                "doc {id} sits too close to the camera: z = {}",
                pos.z
            );
            let r = (pos.x * pos.x + pos.z * pos.z).sqrt();
            if r <= 35.0 {
                let sp = cam
                    .world_to_screen(*pos, aspect, screen)
                    .expect("near doc must be in front of the camera");
                assert!(sp.in_front, "near doc {id} is behind the camera: {pos:?}");
            }
        }
        // Temporal Space lives behind/below the BH as well.
        for d in &layout.dates {
            assert!(
                d.pos.z <= -6.0,
                "date star in front of BH plane: {}",
                d.pos.z
            );
            assert!(d.pos.y <= -8.5);
        }
        for c in &layout.comets {
            assert!(c.pos.z <= 5.0);
            assert!(
                c.scale >= 0.26 && c.scale <= 0.30,
                "comet scale {}",
                c.scale
            );
        }
    }

    #[test]
    fn planet_kinds_alternate_deterministically() {
        for i in 0..8usize {
            let id = Uuid::from_u128(i as u128 + 1);
            assert_eq!(planet_kind(i, id), planet_kind(i, id));
            assert_ne!(planet_kind(i, id), planet_kind(i + 1, id));
        }
        assert_eq!(planet_kind(0, Uuid::from_u128(1)), PlanetKind::Terran);
        assert_eq!(planet_kind(1, Uuid::from_u128(1)), PlanetKind::Ringed);
        assert_eq!(PlanetKind::Terran.scale(), 1.55);
        assert_eq!(PlanetKind::Ringed.scale(), 0.95);
        // A single project sits on the centre line.
        let p = project_position(0, 1, Uuid::from_u128(7));
        assert!(p.x.abs() < 1e-4);
        assert!(p.z < -28.0);
    }

    #[test]
    fn temporal_mapping_is_monotonic_left_to_right_with_today_at_origin() {
        let today = temporal_position(0);
        assert!(today.x.abs() < 1e-6, "today x = {}", today.x);
        assert!((today.y + 8.5).abs() < 1e-5);
        assert!((today.z + 6.0).abs() < 1e-5);
        let mut prev_x = f32::NEG_INFINITY;
        for off in -30..=90 {
            let p = temporal_position(off);
            assert!(p.x > prev_x, "x must increase with the day offset at {off}");
            prev_x = p.x;
            assert!(p.y <= -8.5, "temporal band stays below the BH: {}", p.y);
            assert!(
                p.z <= -6.0,
                "temporal band sits behind the BH plane: {}",
                p.z
            );
        }
        assert!(temporal_position(-30).x <= -60.0 + 1e-3);
        assert!(temporal_position(90).x >= 60.0 - 1e-3);
        // Past side is compressed more than the future side.
        assert!(temporal_fraction(-15) == -0.5);
        assert!((temporal_fraction(45) - 0.5).abs() < 1e-6);
        assert_eq!(date_star_color(-3), [0.82, 0.46, 0.30]);
        assert_eq!(date_star_color(3), [0.50, 0.72, 1.00]);
        assert_eq!(date_star_color(0), [1.00, 0.80, 0.45]);
    }

    #[test]
    fn temporal_layout_places_dates_and_comets() {
        let anchor = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let docs = vec![doc(DocType::Event, "Meeting")];
        let start = crate::format::local_datetime_to_utc(anchor, 6, 0);
        let events = vec![EventOccurrence {
            doc_id: docs[0].id,
            title: "Meeting".into(),
            start,
            end: start + Duration::hours(1),
            all_day: false,
            location: None,
        }];
        let layout = SceneLayout::build(&docs, &[], vec![], true, anchor, anchor, &events);
        assert_eq!(layout.dates.len(), 121);
        assert!(layout.dates.iter().any(|d| d.is_today && d.offset == 0));
        // Anchor == today: window offset and offset-from-today coincide.
        for d in &layout.dates {
            assert_eq!(d.offset_from_today, d.offset);
        }
        // With an anchor in the past, colour must still be relative to today:
        // the anchor date is older than today even though its window offset is 0.
        let past_anchor = anchor - Duration::days(10);
        let shifted = SceneLayout::build(&docs, &[], vec![], true, past_anchor, anchor, &[]);
        let anchor_star = shifted.date_star(past_anchor).unwrap();
        assert_eq!(anchor_star.offset, 0);
        assert_eq!(anchor_star.offset_from_today, -10);
        assert!(!anchor_star.is_today);
        let today_star = shifted.date_star(anchor).unwrap();
        assert_eq!(today_star.offset, 10);
        assert_eq!(today_star.offset_from_today, 0);
        assert!(today_star.is_today);
        assert_eq!(layout.comets.len(), 1);
        let comet = &layout.comets[0];
        let date_pos = layout.date_star(anchor).unwrap().pos;
        assert_eq!(comet.date, anchor);
        assert!(comet.pos.y > date_pos.y + 0.75);
        assert!(comet.pos.z > date_pos.z);
        let (a, b) = (temporal_position(0), temporal_position(1));
        assert!(a.x < b.x);
        // Event time fraction for 06:00 local is 0.25 -> comet shifted to the left (-0.3).
        let frac = event_time_fraction(start, false);
        assert!((frac - 0.25).abs() < 0.01, "fraction = {frac}");
        let off = comet_offset(frac, 0);
        assert!((off.x + 0.3).abs() < 0.02, "comet offset x = {}", off.x);
        assert!(off.x.abs() <= 0.6 + 1e-4);
        assert!((comet_offset(1.0, 0).x - 0.6).abs() < 1e-4);
        assert!((comet_offset(0.0, 0).x + 0.6).abs() < 1e-4);
        assert!((comet_offset(0.5, 2).y - 1.6).abs() < 1e-4);
        assert_eq!(event_time_fraction(start, true), 0.5);
    }

    #[test]
    fn date_with_content_detection_and_weekday_index() {
        let anchor = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(); // Saturday
        assert_eq!(monday_index(anchor), 5);
        let mut d = doc(DocType::Task, "Task");
        d.task.as_mut().unwrap().scheduled_date = Some(anchor);
        let layout = SceneLayout::build(&[d], &[], vec![], true, anchor, anchor, &[]);
        let star = layout.date_star(anchor).unwrap();
        assert!(star.has_content);
        assert!(star.is_today);
        let neighbor = layout.date_star(anchor + Duration::days(1)).unwrap();
        assert!(!neighbor.has_content);
    }
}
