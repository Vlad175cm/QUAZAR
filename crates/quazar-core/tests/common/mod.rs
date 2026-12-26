#![allow(dead_code)]

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use quazar_core::Universe;
use tempfile::TempDir;

/// Create an isolated universe in a fresh temp directory.
pub fn new_universe() -> (TempDir, Universe) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("universe");
    let universe = Universe::create(&path, "Test Universe", "gargantua").expect("create universe");
    (dir, universe)
}

/// Reopen a universe from disk (keeping its tempdir alive in the caller).
pub fn reopen(universe: &Universe) -> Universe {
    Universe::open(&universe.dir).expect("reopen universe")
}

pub fn dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
}

pub fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}
