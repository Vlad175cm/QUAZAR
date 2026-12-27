//! Deterministic 2D world layout: planets for projects, orbiting member
//! stars, constellations on the upper arc, type-sector stars, the Temporal
//! Space date lane and comets — plus pure hit-testing helpers.
//!
//! Everything here is deterministic (sorted by `created_at`, then `id`) so the
//! universe always looks the same for the same vault and can be unit-tested
//! without a window.

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use chrono::{Duration, NaiveDate};
use macroquad::prelude::Vec2;
use quazar_core::{DocType, Document, EventOccurrence, UniverseMeta};
use uuid::Uuid;

use crate::camera::Camera;
use crate::format::occurrence_date;

/// Y coordinate of the Temporal Space date lane (world space).
pub const TEMPORAL_Y: f32 = 176.0;
/// Number of past days shown in Temporal Space.
pub const TEMPORAL_PAST_DAYS: i64 = 30;
/// Number of future days shown in Temporal Space.
pub const TEMPORAL_FUTURE_DAYS: i64 = 90;
/// Black hole hover ellipse radii (logical pixels).
pub const BH_HIT_RX: f32 = 60.0;
pub const BH_HIT_RY: f32 = 36.0;
/// Document-star hit radius (world pixels at zoom 1).
pub const STAR_HIT: f32 = 9.0;
/// Planet hit radius.
pub const PLANET_HIT: f32 = 20.0;

/// Placement category of a star.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Sector,
    ConstellationMember,
    ProjectMember,
}

/// A clickable document star.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldNode {
    pub id: Uuid,
    pub pos: Vec2,
    pub doc_type: DocType,
    pub kind: NodeKind,
    pub hit_radius: f32,
}

/// A project rendered as a planet with orbiting member stars.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanetNode {
    pub project_id: Uuid,
    pub pos: Vec2,
    /// Sprite name in [`crate::assets::Assets`].
    pub sprite: &'static str,
    /// On-screen sprite width at zoom 1 (height keeps the sprite's aspect).
    pub sprite_w: f32,
    pub hit_radius: f32,
    pub members: Vec<WorldNode>,
}

/// A constellation: anchor, members and display metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct ConstellationNode {
    pub id: Uuid,
    pub name: String,
    pub color_hex: String,
    pub anchor: Vec2,
    pub members: Vec<WorldNode>,
}

/// An event occurrence shown as a comet near its date star.
#[derive(Clone, Debug, PartialEq)]
pub struct CometNode {
    pub doc_id: Uuid,
    pub date: NaiveDate,
    pub pos: Vec2,
}

/// A clickable date star in Temporal Space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DateStar {
    pub date: NaiveDate,
    pub pos: Vec2,
    pub is_today: bool,
}

/// Complete deterministic world layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldLayout {
    pub planets: Vec<PlanetNode>,
    pub constellations: Vec<ConstellationNode>,
    pub stars: Vec<WorldNode>,
    pub comets: Vec<CometNode>,
    pub dates: Vec<DateStar>,
    pub temporal_visible: bool,
    pub anchor: Option<NaiveDate>,
    pub today: Option<NaiveDate>,
    /// Every document's world position (planets use their planet position).
    pub by_id: HashMap<Uuid, Vec2>,
}

/// Result of a scene hit test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneHit {
    /// Black hole (opens the radial menu).
    BlackHole,
    /// A document (star, planet, orbiting member or comet).
    Doc(Uuid),
    /// A date star in Temporal Space.
    Date(NaiveDate),
}

/// Small deterministic hash → `[0, 1)`.
pub fn hash01(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    (x & 0x00ff_ffff) as f32 / 16_777_216.0
}

/// Signed deterministic jitter in `[-1, 1]`.
pub fn hash_signed(seed: u32) -> f32 {
    hash01(seed) * 2.0 - 1.0
}

fn clamp_world(p: Vec2) -> Vec2 {
    Vec2::new(p.x.clamp(-332.0, 332.0), p.y.clamp(-192.0, 192.0))
}

/// Planet slots for projects. Two projects sit at lower-left / lower-right of
/// the black hole, matching the concept layout.
pub fn project_slot(index: usize) -> Vec2 {
    const SLOTS: [(f32, f32); 6] = [
        (-155.0, 95.0),
        (155.0, 95.0),
        (0.0, 124.0),
        (-248.0, 62.0),
        (248.0, 62.0),
        (-84.0, 148.0),
    ];
    if index < SLOTS.len() {
        Vec2::new(SLOTS[index].0, SLOTS[index].1)
    } else {
        let extra = (index - SLOTS.len()) as f32;
        let angle = 0.35 * std::f32::consts::PI + extra * 0.9;
        clamp_world(Vec2::new(
            angle.cos() * 230.0 + hash_signed(index as u32 * 31 + 7) * 14.0,
            angle.sin() * 110.0 + 20.0,
        ))
    }
}

/// Orbit position of the `k`-th member around a planet at `planet`.
pub fn orbit_position(planet: Vec2, planet_index: usize, k: usize) -> Vec2 {
    let ring = (k / 8) as f32;
    let slot = k % 8;
    let radius = 31.0 + ring * 15.0 + (slot % 2) as f32 * 7.0;
    let angle = -2.3 + planet_index as f32 * 0.55 + slot as f32 * (TAU / 8.0);
    clamp_world(planet + Vec2::new(angle.cos(), angle.sin()) * radius)
}

/// Anchor of the `i`-th constellation out of `count`, on the upper arc.
pub fn constellation_anchor(count: usize, i: usize) -> Vec2 {
    let count = count.max(1);
    let t = (i as f32 + 0.5) / count as f32;
    let angle = -0.80 * std::f32::consts::PI + t * 0.60 * std::f32::consts::PI;
    Vec2::new(angle.cos() * 190.0, angle.sin() * 170.0)
}

/// Scatter position of the `k`-th member around a constellation anchor.
pub fn constellation_member(anchor: Vec2, constellation_index: usize, k: usize) -> Vec2 {
    let radius = 15.0 + (k % 3) as f32 * 7.0 + (k / 9) as f32 * 9.0;
    let angle = 0.9 + constellation_index as f32 * 0.73 + k as f32 * 2.399_963;
    clamp_world(anchor + Vec2::new(angle.cos(), angle.sin()) * radius)
}

/// Base angle (in units of π, y down) for a document type's sector.
/// Sectors cover the upper arc and the left/right flanks, leaving the bottom
/// Temporal lane and the planet slots clear.
pub fn sector_angle_pi(doc_type: DocType) -> f32 {
    match doc_type {
        DocType::Note => -0.86,
        DocType::Journal => -0.68,
        DocType::Diary => -0.52,
        DocType::Event => -0.36,
        DocType::Knowledge => -0.20,
        DocType::Plan => -0.04,
        DocType::Task => 0.14,
        DocType::Project => 0.0,
        DocType::Mission => 0.84,
        DocType::List => 0.95,
        DocType::AttachmentDoc => -0.95,
    }
}

/// Deterministic sector position for the `j`-th document of type `doc_type`.
pub fn sector_position(doc_type: DocType, j: usize, global_index: usize) -> Vec2 {
    let base = sector_angle_pi(doc_type) * std::f32::consts::PI;
    let seed = (doc_type as u32 + 1) * 977 + j as u32 * 131 + global_index as u32 * 17;
    let spread = 0.085 * std::f32::consts::PI * if j == 0 { 0.25 } else { 1.0 };
    let angle = base + hash_signed(seed) * spread + (j / 4) as f32 * 0.09 * std::f32::consts::PI;
    let rx = 232.0 + 72.0 * hash01(seed.wrapping_mul(7).wrapping_add(3));
    let ry = 102.0 + 44.0 * hash01(seed.wrapping_mul(13).wrapping_add(5));
    clamp_world(Vec2::new(angle.cos() * rx, angle.sin() * ry))
}

/// X coordinate of a date star `offset` days from the temporal anchor.
pub fn temporal_x(offset: i64) -> f32 {
    if offset < 0 {
        -((-offset).min(TEMPORAL_PAST_DAYS) as f32 / TEMPORAL_PAST_DAYS as f32) * 300.0
    } else {
        (offset.min(TEMPORAL_FUTURE_DAYS) as f32 / TEMPORAL_FUTURE_DAYS as f32) * 310.0
    }
}

/// World position of the date star for `date` relative to `anchor`.
pub fn date_world_pos(date: NaiveDate, anchor: NaiveDate) -> Vec2 {
    Vec2::new(temporal_x((date - anchor).num_days()), TEMPORAL_Y)
}

fn sort_docs<'a>(docs: impl Iterator<Item = &'a Document>) -> Vec<&'a Document> {
    let mut v: Vec<&Document> = docs.collect();
    v.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    v
}

/// Compute the deterministic layout for a universe.
///
/// `occurrences` are the expanded event occurrences (from
/// `Universe::events_between(anchor - 30, anchor + 90)`); they are only
/// placed when Temporal Space is visible.
pub fn compute_layout(
    docs: &[Document],
    meta: &UniverseMeta,
    today: NaiveDate,
    anchor: NaiveDate,
    occurrences: &[EventOccurrence],
) -> WorldLayout {
    let mut layout = WorldLayout {
        temporal_visible: meta.temporal_visible,
        anchor: Some(anchor),
        today: Some(today),
        ..Default::default()
    };
    let mut placed: HashSet<Uuid> = HashSet::new();

    // 1. Projects → planets.
    let projects = sort_docs(docs.iter().filter(|d| d.doc_type == DocType::Project));
    let project_ids: HashSet<Uuid> = projects.iter().map(|p| p.id).collect();
    for (pi, project) in projects.iter().enumerate() {
        let pos = project_slot(pi);
        let (sprite, sprite_w) = if pi % 2 == 0 {
            ("planet_terran", 32.0)
        } else {
            ("planet_ringed", 40.0)
        };
        let mut members_sorted: Vec<&Document> = docs
            .iter()
            .filter(|d| {
                d.doc_type == DocType::Task
                    && d.project_id == Some(project.id)
                    && !placed.contains(&d.id)
            })
            .collect();
        members_sorted.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut members = Vec::new();
        for (k, m) in members_sorted.iter().enumerate() {
            let mpos = orbit_position(pos, pi, k);
            placed.insert(m.id);
            layout.by_id.insert(m.id, mpos);
            members.push(WorldNode {
                id: m.id,
                pos: mpos,
                doc_type: m.doc_type,
                kind: NodeKind::ProjectMember,
                hit_radius: STAR_HIT,
            });
        }
        placed.insert(project.id);
        layout.by_id.insert(project.id, pos);
        layout.planets.push(PlanetNode {
            project_id: project.id,
            pos,
            sprite,
            sprite_w,
            hit_radius: PLANET_HIT,
            members,
        });
    }
    // Tasks referencing a missing project still count as placed=false and fall
    // through to constellations/sectors; tasks of existing projects are placed.

    // 2. Constellations → upper-arc clusters.
    let n_const = meta.constellations.len();
    for (ci, c) in meta.constellations.iter().enumerate() {
        let anchor_pos = constellation_anchor(n_const, ci);
        let members_sorted: Vec<&Document> = sort_docs(
            docs.iter()
                .filter(|d| d.constellation_id == Some(c.id) && !placed.contains(&d.id)),
        );
        let mut members = Vec::new();
        for (k, m) in members_sorted.iter().enumerate() {
            let mpos = constellation_member(anchor_pos, ci, k);
            placed.insert(m.id);
            layout.by_id.insert(m.id, mpos);
            members.push(WorldNode {
                id: m.id,
                pos: mpos,
                doc_type: m.doc_type,
                kind: NodeKind::ConstellationMember,
                hit_radius: STAR_HIT,
            });
        }
        layout.constellations.push(ConstellationNode {
            id: c.id,
            name: c.name.clone(),
            color_hex: c.color.clone(),
            anchor: anchor_pos,
            members,
        });
    }

    // 3. Every other document → type sector.
    let rest = sort_docs(docs.iter().filter(|d| {
        !placed.contains(&d.id) && d.doc_type != DocType::Project && !project_ids.contains(&d.id)
    }));
    let mut type_counts: HashMap<DocType, usize> = HashMap::new();
    for (gi, d) in rest.iter().enumerate() {
        let j = *type_counts.get(&d.doc_type).unwrap_or(&0);
        type_counts.insert(d.doc_type, j + 1);
        let pos = sector_position(d.doc_type, j, gi);
        placed.insert(d.id);
        layout.by_id.insert(d.id, pos);
        layout.stars.push(WorldNode {
            id: d.id,
            pos,
            doc_type: d.doc_type,
            kind: NodeKind::Sector,
            hit_radius: STAR_HIT,
        });
    }

    // 4. Temporal Space: date lane and comets.
    if meta.temporal_visible {
        let mut dates = Vec::new();
        for offset in -TEMPORAL_PAST_DAYS..=TEMPORAL_FUTURE_DAYS {
            if let Some(d) = anchor.checked_add_signed(Duration::days(offset)) {
                dates.push(DateStar {
                    date: d,
                    pos: Vec2::new(temporal_x(offset), TEMPORAL_Y),
                    is_today: d == today,
                });
            }
        }
        layout.dates = dates;
        let mut slot_by_date: HashMap<NaiveDate, usize> = HashMap::new();
        for occ in occurrences {
            let date = occurrence_date(occ.start, occ.all_day);
            let offset = (date - anchor).num_days();
            if !(-TEMPORAL_PAST_DAYS..=TEMPORAL_FUTURE_DAYS).contains(&offset) {
                continue;
            }
            let slot = *slot_by_date.get(&date).unwrap_or(&0);
            slot_by_date.insert(date, slot + 1);
            let x = (temporal_x(offset) + 1.0).clamp(-312.0, 318.0);
            let y = TEMPORAL_Y - 13.0 - (slot % 3) as f32 * 9.0;
            layout.comets.push(CometNode {
                doc_id: occ.doc_id,
                date,
                pos: Vec2::new(x, y),
            });
        }
    }

    layout
}

/// Where is a document in the world? Planets report their planet position.
pub fn doc_pos(layout: &WorldLayout, id: Uuid) -> Option<Vec2> {
    layout.by_id.get(&id).copied()
}

/// Hit test in logical screen coordinates.
pub fn hit_test(
    layout: &WorldLayout,
    cam: &Camera,
    screen: Vec2,
    bh_screen: Vec2,
) -> Option<SceneHit> {
    let mut best: Option<(f32, SceneHit)> = None;
    let mut consider = |world: Vec2, hit_r: f32, hit: SceneHit| {
        let s = cam.world_to_screen(world);
        let d = s.distance(screen);
        if d <= hit_r * cam.current.zoom.max(0.6) * 1.05 && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, hit));
        }
    };
    for p in &layout.planets {
        consider(p.pos, p.hit_radius, SceneHit::Doc(p.project_id));
        for m in &p.members {
            consider(m.pos, m.hit_radius + 1.5, SceneHit::Doc(m.id));
        }
    }
    for c in &layout.constellations {
        for m in &c.members {
            consider(m.pos, m.hit_radius + 1.5, SceneHit::Doc(m.id));
        }
    }
    for s in &layout.stars {
        consider(s.pos, s.hit_radius + 1.5, SceneHit::Doc(s.id));
    }
    for c in &layout.comets {
        consider(c.pos, 12.0, SceneHit::Doc(c.doc_id));
    }
    if let Some((_, hit)) = best {
        return Some(hit);
    }
    // Date stars: nearest column within 8 px when Temporal Space is visible.
    if layout.temporal_visible {
        let mut best_date: Option<(f32, NaiveDate)> = None;
        for d in &layout.dates {
            let s = cam.world_to_screen(d.pos);
            if (s.y - screen.y).abs() <= 8.0 * cam.current.zoom
                && (s.x - screen.x).abs() <= 8.5 * cam.current.zoom
                && best_date.is_none_or(|(bd, _)| (s.x - screen.x).abs() < bd)
            {
                best_date = Some(((s.x - screen.x).abs(), d.date));
            }
        }
        if let Some((_, date)) = best_date {
            return Some(SceneHit::Date(date));
        }
    }
    // Black hole ellipse.
    let ex = (screen.x - bh_screen.x) / (BH_HIT_RX * cam.current.zoom.max(0.75));
    let ey = (screen.y - bh_screen.y) / (BH_HIT_RY * cam.current.zoom.max(0.75));
    if ex * ex + ey * ey <= 1.0 {
        return Some(SceneHit::BlackHole);
    }
    None
}

// ---------------------------------------------------------------------------
// Parallax background scatter
// ---------------------------------------------------------------------------

/// A deterministic background star on a parallax layer.
#[derive(Clone, Copy, Debug)]
pub struct BgStar {
    pub x: f32,
    pub y: f32,
    pub parallax: f32,
    pub size: f32,
    pub base: f32,
    pub phase: f32,
    pub speed: f32,
    pub warm: bool,
}

/// Parallax tile size for the background layers (covers the view even at the
/// lowest zoom step of 0.5).
pub const BG_TILE_W: f32 = 1440.0;
pub const BG_TILE_H: f32 = 900.0;

/// Deterministic background star field: 360 tiny stars on three depth layers.
pub fn bg_stars() -> Vec<BgStar> {
    const DEPTHS: [f32; 3] = [0.10, 0.22, 0.40];
    let mut out = Vec::with_capacity(360);
    for i in 0..360u32 {
        let s = i.wrapping_mul(2_654_435_761).wrapping_add(97);
        let depth = DEPTHS[(i as usize) % 3];
        let big = hash01(s.wrapping_add(11)) > 0.82;
        out.push(BgStar {
            x: hash01(s) * BG_TILE_W,
            y: hash01(s.wrapping_add(1)) * BG_TILE_H,
            parallax: depth,
            size: if big { 2.0 } else { 1.0 },
            base: 0.35 + 0.65 * hash01(s.wrapping_add(2)),
            phase: hash01(s.wrapping_add(3)) * TAU,
            speed: 0.6 + 1.8 * hash01(s.wrapping_add(4)),
            warm: hash01(s.wrapping_add(5)) > 0.62,
        });
    }
    out
}

/// A deterministic asteroid in the parallax layer.
#[derive(Clone, Copy, Debug)]
pub struct BgAsteroid {
    pub x: f32,
    pub y: f32,
    pub sprite: &'static str,
    pub parallax: f32,
}

/// Deterministic mid-layer asteroids (parallax 0.62–0.78).
pub fn bg_asteroids() -> Vec<BgAsteroid> {
    const SPRITES: [&str; 3] = ["asteroid_a", "asteroid_b", "asteroid_c"];
    (0..9u32)
        .map(|i| {
            let s = i.wrapping_mul(1_294_721).wrapping_add(333);
            BgAsteroid {
                x: hash01(s) * BG_TILE_W,
                y: hash01(s.wrapping_add(1)) * BG_TILE_H,
                sprite: SPRITES[(i as usize) % 3],
                parallax: 0.62 + 0.16 * hash01(s.wrapping_add(2)),
            }
        })
        .collect()
}

/// Wrap a background layer coordinate into screen space. Returns all visible
/// copies (the layer tiles seamlessly every `tile` units).
pub fn wrap_layer(pos: Vec2, cam: &Camera, parallax: f32, tile: Vec2, view: Vec2) -> Option<Vec2> {
    let shift = cam.current.center * parallax * cam.current.zoom;
    let mut x = (pos.x - shift.x).rem_euclid(tile.x);
    let mut y = (pos.y - shift.y).rem_euclid(tile.y);
    if x > view.x {
        x -= tile.x;
    }
    if y > view.y {
        y -= tile.y;
    }
    if x + 4.0 >= 0.0 && y + 4.0 >= 0.0 && x < view.x && y < view.y {
        Some(Vec2::new(x, y))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use quazar_core::{Constellation, DocType, Document, UniverseMeta};

    fn meta_with(constellations: &[&str], temporal: bool) -> UniverseMeta {
        let mut meta = UniverseMeta::new("Test", "gargantua");
        meta.temporal_visible = temporal;
        meta.constellations = constellations
            .iter()
            .enumerate()
            .map(|(i, name)| Constellation {
                id: Uuid::from_u128(0x1000 + i as u128),
                name: name.to_string(),
                color: "#9ecbff".to_string(),
            })
            .collect();
        meta
    }

    fn doc(t: DocType, title: &str, secs: i64) -> Document {
        let mut d = Document::new(t, title);
        d.id = Uuid::from_u128(0x2000 + secs as u128);
        d.created_at =
            Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap() + Duration::seconds(secs);
        d
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()
    }

    #[test]
    fn planets_follow_project_parity_and_members_orbit() {
        let mut p1 = doc(DocType::Project, "Alpha", 1);
        p1.id = Uuid::from_u128(0xA1);
        let mut p2 = doc(DocType::Project, "Beta", 2);
        p2.id = Uuid::from_u128(0xA2);
        let mut t1 = doc(DocType::Task, "Task 1", 3);
        t1.project_id = Some(p1.id);
        let mut t2 = doc(DocType::Task, "Task 2", 4);
        t2.project_id = Some(p1.id);
        let mut t3 = doc(DocType::Task, "Task 3", 5);
        t3.project_id = Some(p2.id);
        let docs = vec![p1.clone(), p2.clone(), t1.clone(), t2.clone(), t3.clone()];
        let meta = meta_with(&[], false);
        let layout = compute_layout(&docs, &meta, today(), today(), &[]);

        assert_eq!(layout.planets.len(), 2);
        assert_eq!(layout.planets[0].project_id, p1.id);
        assert_eq!(layout.planets[0].pos, Vec2::new(-155.0, 95.0));
        assert_eq!(layout.planets[0].sprite, "planet_terran");
        assert_eq!(layout.planets[1].project_id, p2.id);
        assert_eq!(layout.planets[1].pos, Vec2::new(155.0, 95.0));
        assert_eq!(layout.planets[1].sprite, "planet_ringed");
        assert_eq!(layout.planets[0].members.len(), 2);
        assert_eq!(layout.planets[1].members.len(), 1);
        for m in layout.planets[0]
            .members
            .iter()
            .chain(&layout.planets[1].members)
        {
            let planet = if m.id == t3.id { p2.id } else { p1.id };
            let pos = layout.by_id[&planet];
            let d = m.pos.distance(pos);
            assert!((28.0..=52.0).contains(&d), "member orbit distance {d}");
        }
        // Member tasks do not appear as free sector stars.
        assert!(layout.stars.is_empty());
        // Every doc has a position.
        for d in &docs {
            assert!(layout.by_id.contains_key(&d.id));
        }
    }

    #[test]
    fn constellations_sit_on_upper_arc_and_scatter_members() {
        let meta = meta_with(&["Programming", "Personal", "Ideas"], false);
        let mut docs = Vec::new();
        for (ci, c) in meta.constellations.iter().enumerate() {
            for k in 0..4 {
                let mut d = doc(DocType::Note, &format!("n{ci}-{k}"), (ci * 10 + k) as i64);
                d.constellation_id = Some(c.id);
                docs.push(d);
            }
        }
        let layout = compute_layout(&docs, &meta, today(), today(), &[]);
        assert_eq!(layout.constellations.len(), 3);
        let a: Vec<Vec2> = layout.constellations.iter().map(|c| c.anchor).collect();
        assert!(a[0].x < -80.0 && a[0].y < -100.0);
        assert!(a[1].x.abs() < 10.0 && a[1].y < -150.0);
        assert!(a[2].x > 80.0 && a[2].y < -100.0);
        for c in &layout.constellations {
            assert_eq!(c.members.len(), 4);
            for m in &c.members {
                let d = m.pos.distance(c.anchor);
                assert!((13.0..=32.0).contains(&d), "member distance {d}");
                assert!(m.pos.x.abs() <= 332.0 && m.pos.y.abs() <= 192.0);
            }
        }
        assert!(layout.stars.is_empty());
    }

    #[test]
    fn sector_docs_stay_in_default_view_and_avoid_temporal_lane() {
        let meta = meta_with(&[], true);
        let docs: Vec<Document> = [
            DocType::Note,
            DocType::Journal,
            DocType::Diary,
            DocType::Event,
            DocType::Task,
            DocType::Plan,
            DocType::Mission,
            DocType::Knowledge,
            DocType::List,
            DocType::AttachmentDoc,
        ]
        .iter()
        .enumerate()
        .flat_map(|(ti, t)| {
            (0..4).map(move |i| doc(*t, &format!("{}-{i}", t.as_str()), (ti * 4 + i) as i64))
        })
        .collect();
        let layout = compute_layout(&docs, &meta, today(), today(), &[]);
        assert_eq!(layout.stars.len(), docs.len());
        for s in &layout.stars {
            assert!(s.pos.x.abs() <= 332.0, "x bound {}", s.pos.x);
            assert!(s.pos.y.abs() <= 192.0, "y bound {}", s.pos.y);
            // Sector stars stay out of the Temporal lane band.
            assert!(s.pos.y < 150.0, "sector star {} at y={}", s.id, s.pos.y);
        }
        // Deterministic: recomputing yields identical layout.
        let again = compute_layout(&docs, &meta, today(), today(), &[]);
        assert_eq!(layout, again);
        // Shuffled input order produces the same layout (sorted internally).
        let mut shuffled = docs.clone();
        shuffled.reverse();
        let other = compute_layout(&shuffled, &meta, today(), today(), &[]);
        assert_eq!(layout.stars, other.stars);
    }

    #[test]
    fn every_doc_appears_exactly_once_in_layout() {
        let meta = meta_with(&["Alpha"], true);
        let cid = meta.constellations[0].id;
        let mut p = doc(DocType::Project, "Proj", 0);
        p.id = Uuid::from_u128(0xB1);
        let mut m1 = doc(DocType::Task, "T1", 1);
        m1.project_id = Some(p.id);
        m1.constellation_id = Some(cid);
        let mut c1 = doc(DocType::Note, "In constellation", 2);
        c1.constellation_id = Some(cid);
        let mut deleted_project_task = doc(DocType::Task, "Orphan", 3);
        deleted_project_task.project_id = Some(Uuid::from_u128(0xDEAD));
        let free = doc(DocType::List, "Free list", 4);
        let docs = vec![
            p.clone(),
            m1.clone(),
            c1.clone(),
            deleted_project_task.clone(),
            free.clone(),
        ];
        let layout = compute_layout(&docs, &meta, today(), today(), &[]);
        let mut count: HashMap<Uuid, usize> = HashMap::new();
        for planet in &layout.planets {
            *count.entry(planet.project_id).or_default() += 1;
            for m in &planet.members {
                *count.entry(m.id).or_default() += 1;
            }
        }
        for c in &layout.constellations {
            for m in &c.members {
                *count.entry(m.id).or_default() += 1;
            }
        }
        for s in &layout.stars {
            *count.entry(s.id).or_default() += 1;
        }
        for d in &docs {
            assert_eq!(
                count.get(&d.id),
                Some(&1),
                "doc {:?} must appear once",
                d.title
            );
            assert!(layout.by_id.contains_key(&d.id));
        }
        // Task linked to a project is placed with the planet even if also in a
        // constellation; the orphan task falls through to a sector star.
        assert!(layout.planets[0].members.iter().any(|m| m.id == m1.id));
        assert!(layout.stars.iter().any(|s| s.id == deleted_project_task.id));
        assert!(layout.stars.iter().any(|s| s.id == free.id));
    }

    #[test]
    fn temporal_dates_and_comets_only_when_visible() {
        let meta_hidden = meta_with(&[], false);
        let meta_shown = meta_with(&[], true);
        let base = today();
        let occ = EventOccurrence {
            doc_id: Uuid::from_u128(0xC1),
            title: "Meeting".into(),
            start: crate::format::local_datetime_to_utc(base, 9, 0),
            end: crate::format::local_datetime_to_utc(base, 10, 0),
            all_day: false,
            location: None,
        };
        let hidden = compute_layout(&[], &meta_hidden, base, base, std::slice::from_ref(&occ));
        assert!(hidden.dates.is_empty() && hidden.comets.is_empty());

        let shown = compute_layout(&[], &meta_shown, base, base, std::slice::from_ref(&occ));
        assert_eq!(
            shown.dates.len() as i64,
            TEMPORAL_PAST_DAYS + TEMPORAL_FUTURE_DAYS + 1
        );
        let today_star = shown.dates.iter().find(|d| d.is_today).unwrap();
        assert_eq!(today_star.date, base);
        assert!((today_star.pos.x).abs() < 1e-4, "today at x≈0");
        assert_eq!(today_star.pos.y, TEMPORAL_Y);
        let first = shown.dates.first().unwrap();
        let last = shown.dates.last().unwrap();
        assert_eq!(first.date, base - Duration::days(30));
        assert!((first.pos.x + 300.0).abs() < 1e-4);
        assert_eq!(last.date, base + Duration::days(90));
        assert!((last.pos.x - 310.0).abs() < 1e-4);

        assert_eq!(shown.comets.len(), 1);
        let comet = &shown.comets[0];
        assert_eq!(comet.doc_id, occ.doc_id);
        assert_eq!(comet.date, base);
        assert!(comet.pos.x > 0.0 && comet.pos.x < 5.0);
        assert!(comet.pos.y < TEMPORAL_Y - 5.0 && comet.pos.y > TEMPORAL_Y - 30.0);

        // Events outside the window (or another anchor) are skipped.
        let far = compute_layout(
            &[],
            &meta_shown,
            base,
            base + Duration::days(50),
            std::slice::from_ref(&occ),
        );
        assert!(far.comets.is_empty());
        assert!(far.dates.iter().all(|d| !d.is_today));
    }

    #[test]
    fn hit_testing_bh_star_planet_date_and_comet() {
        let meta = meta_with(&["Group"], true);
        let cid = meta.constellations[0].id;
        let mut p = doc(DocType::Project, "Proj", 0);
        p.id = Uuid::from_u128(0xD1);
        let star = doc(DocType::Note, "Star", 1);
        let mut cm = doc(DocType::Note, "Cluster member", 2);
        cm.constellation_id = Some(cid);
        let base = today();
        let occ = EventOccurrence {
            doc_id: Uuid::from_u128(0xD9),
            title: "Ev".into(),
            start: crate::format::local_datetime_to_utc(base + Duration::days(2), 9, 0),
            end: crate::format::local_datetime_to_utc(base + Duration::days(2), 10, 0),
            all_day: false,
            location: None,
        };
        let layout = compute_layout(
            &[p.clone(), star.clone(), cm.clone()],
            &meta,
            base,
            base,
            &[occ],
        );
        let mut cam = Camera::new();
        let bh = cam.world_to_screen(Vec2::ZERO);

        // Black hole center and inside ellipse.
        assert_eq!(hit_test(&layout, &cam, bh, bh), Some(SceneHit::BlackHole));
        assert_eq!(
            hit_test(&layout, &cam, bh + Vec2::new(40.0, 20.0), bh),
            Some(SceneHit::BlackHole)
        );
        // Outside the ellipse is empty space.
        assert_eq!(
            hit_test(&layout, &cam, bh + Vec2::new(90.0, 70.0), bh),
            None
        );

        // Planet, sector star, constellation member.
        let planet_screen = cam.world_to_screen(layout.by_id[&p.id]);
        assert_eq!(
            hit_test(&layout, &cam, planet_screen + Vec2::new(6.0, -4.0), bh),
            Some(SceneHit::Doc(p.id))
        );
        let star_screen = cam.world_to_screen(layout.by_id[&star.id]);
        assert_eq!(
            hit_test(&layout, &cam, star_screen + Vec2::new(3.0, 2.0), bh),
            Some(SceneHit::Doc(star.id))
        );
        let member_screen = cam.world_to_screen(layout.by_id[&cm.id]);
        assert_eq!(
            hit_test(&layout, &cam, member_screen, bh),
            Some(SceneHit::Doc(cm.id))
        );

        // Date star.
        let date = base + Duration::days(10);
        let date_screen = cam.world_to_screen(date_world_pos(date, base));
        assert_eq!(
            hit_test(&layout, &cam, date_screen + Vec2::new(0.0, -3.0), bh),
            Some(SceneHit::Date(date))
        );
        // Comet.
        let comet_screen = cam.world_to_screen(layout.comets[0].pos);
        assert_eq!(
            hit_test(&layout, &cam, comet_screen + Vec2::new(4.0, 0.0), bh),
            Some(SceneHit::Doc(Uuid::from_u128(0xD9)))
        );
        // A miss 30px away from everything.
        assert_eq!(hit_test(&layout, &cam, Vec2::new(5.0, 5.0), bh), None);

        // Hit tests follow camera pan/zoom.
        cam.set_pose(
            crate::camera::CameraPose::new(Vec2::new(40.0, 10.0), 1.5),
            true,
        );
        let bh2 = cam.world_to_screen(Vec2::ZERO);
        let star2 = cam.world_to_screen(layout.by_id[&star.id]);
        assert_eq!(hit_test(&layout, &cam, bh2, bh2), Some(SceneHit::BlackHole));
        assert_eq!(
            hit_test(&layout, &cam, star2, bh2),
            Some(SceneHit::Doc(star.id))
        );
    }

    #[test]
    fn background_scatter_is_deterministic_and_layered() {
        let a = bg_stars();
        let b = bg_stars();
        assert_eq!(a.len(), 360);
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter()) {
            assert_eq!(x.x.to_bits(), y.x.to_bits());
            assert_eq!(x.parallax, y.parallax);
            assert!([0.10, 0.22, 0.40].contains(&x.parallax));
            assert!(x.x >= 0.0 && x.x < BG_TILE_W);
            assert!(x.y >= 0.0 && x.y < BG_TILE_H);
            assert!(x.size == 1.0 || x.size == 2.0);
        }
        assert_eq!(bg_asteroids().len(), 9);
    }

    #[test]
    fn wrap_layer_tiles_seamlessly_with_parallax() {
        let mut cam = Camera::new();
        let tile = Vec2::new(BG_TILE_W, BG_TILE_H);
        let view = Vec2::new(720.0, 450.0);
        let p = Vec2::new(100.0, 80.0);
        let s0 = wrap_layer(p, &cam, 0.25, tile, view).unwrap();
        assert!((s0.x - 100.0).abs() < 1e-3 && (s0.y - 80.0).abs() < 1e-3);
        // A point wrapped by exactly one tile lands on the same pixel.
        let s1 = wrap_layer(p + tile, &cam, 0.25, tile, view).unwrap();
        assert!((s1.x - s0.x).abs() < 1e-3 && (s1.y - s0.y).abs() < 1e-3);
        // Panning moves far layers less than the main layer.
        cam.set_pose(
            crate::camera::CameraPose::new(Vec2::new(200.0, 0.0), 1.0),
            true,
        );
        let moved = wrap_layer(p, &cam, 0.25, tile, view).unwrap();
        assert!((s0.x - moved.x - 50.0).abs() < 1e-3);
    }
}
