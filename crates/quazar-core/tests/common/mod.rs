#![allow(dead_code)]

use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone, Utc};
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

/// Resolve a local wall-clock date-time to UTC using the same policy as the
/// core: earliest valid instant for ambiguous times, shift forward minute by
/// minute for nonexistent DST-gap times.
pub fn local_dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
    local_date_dt(date(y, m, d), h, min)
}

/// Same as [`local_dt`] for an already built `NaiveDate`.
pub fn local_date_dt(day: NaiveDate, h: u32, min: u32) -> DateTime<Utc> {
    let naive = day.and_hms_opt(h, min, 0).unwrap();
    if let Some(dt) = Local.from_local_datetime(&naive).earliest() {
        return dt.with_timezone(&Utc);
    }
    let mut shifted = naive;
    for _ in 0..(48 * 60) {
        shifted += Duration::minutes(1);
        if let Some(dt) = Local.from_local_datetime(&shifted).earliest() {
            return dt.with_timezone(&Utc);
        }
    }
    naive.and_utc()
}
