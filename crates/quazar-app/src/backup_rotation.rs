//! Automatic backup policy: daily snapshot on startup (when enabled and the
//! newest backup is older than 24 h) plus retention of the newest 7 backups
//! (daily) and the newest backup of each of up to 4 older ISO weeks (weekly).
//!
//! The retention selection is a pure function over `BackupInfo` so it can be
//! unit-tested without touching the filesystem.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Duration, Utc};
use quazar_core::{BackupInfo, Universe};

/// Backups kept unconditionally as daily snapshots.
pub const DAILY_KEEP: usize = 7;
/// Maximum number of older ISO weeks contributing one weekly keeper each.
pub const WEEKLY_KEEP_WEEKS: usize = 4;

/// Choose which backups to delete (oldest / redundant entries).
///
/// `backups` may be in any order. Sorting is newest-first by `created_at`
/// (ties broken by path for determinism):
/// 1. the newest [`DAILY_KEEP`] backups are always kept;
/// 2. ISO weeks already represented among those daily keepers are marked as
///    covered, so older backups from the same week are never recounted as a
///    "new" weekly keeper (a mid-week top-7 selection spans two ISO weeks);
/// 3. among the remaining older backups from ISO weeks not yet represented,
///    keep the newest backup of each week, up to [`WEEKLY_KEEP_WEEKS`] weekly
///    keepers (newest weeks first);
/// 4. everything else is returned for deletion.
pub fn backups_to_prune(backups: &[BackupInfo]) -> Vec<PathBuf> {
    let mut sorted: Vec<&BackupInfo> = backups.iter().collect();
    sorted.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| a.path.cmp(&b.path))
    });

    let mut keep: HashSet<PathBuf> = HashSet::new();
    for b in sorted.iter().take(DAILY_KEEP) {
        keep.insert(b.path.clone());
    }

    // Seed the covered ISO weeks from the daily keepers: their weeks already
    // have a kept representative, so older backups from those weeks must not
    // consume a weekly slot (and push out a genuinely older week).
    let mut seen_weeks: HashSet<(i32, u32)> = sorted
        .iter()
        .take(DAILY_KEEP)
        .map(|b| {
            let week = b.created_at.iso_week();
            (week.year(), week.week())
        })
        .collect();
    // Newest backup per older, not-yet-represented ISO week.
    let mut weekly_keepers: Vec<PathBuf> = Vec::new();
    for b in sorted.iter().skip(DAILY_KEEP) {
        let week = b.created_at.iso_week();
        let key = (week.year(), week.week());
        if seen_weeks.insert(key) {
            weekly_keepers.push(b.path.clone());
            if weekly_keepers.len() >= WEEKLY_KEEP_WEEKS {
                break;
            }
        }
    }
    keep.extend(weekly_keepers);

    sorted
        .iter()
        .filter(|b| !keep.contains(&b.path))
        .map(|b| b.path.clone())
        .collect()
}

/// Run the startup backup policy for an opened universe:
/// - create a snapshot when there is no backup yet or the newest is older
///   than 24 hours;
/// - prune backups outside the 7-daily + 4-weekly retention window.
///
/// Failures are logged as warnings; this never panics and never deletes files
/// outside `universe.backups_dir()`.
pub fn run_auto_backup(universe: &Universe) {
    let now = Utc::now();
    let existing = universe.list_backups();
    let due = match existing.first() {
        None => true,
        Some(newest) => now.signed_duration_since(newest.created_at) > Duration::hours(24),
    };
    if due {
        match universe.backup_now() {
            Ok(path) => {
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "backup".to_string());
                log::info!("automatic backup created: {name}");
            }
            Err(e) => log::warn!("automatic backup failed: {e}"),
        }
    }

    let backups = universe.list_backups();
    let prune = backups_to_prune(&backups);
    let dir = universe.backups_dir();
    for path in prune {
        if path.parent() != Some(dir.as_path()) {
            log::warn!("refusing to prune a backup outside the backups directory");
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                log::info!("pruned old backup: {name}");
            }
            Err(e) => log::warn!("could not prune old backup {path:?}: {e}"),
        }
    }
}

/// Convenience for UI/tests: path sanity check used before deleting.
pub fn is_safe_backup_path(path: &Path, backups_dir: &Path) -> bool {
    path.parent() == Some(backups_dir) && path.extension().is_some_and(|e| e == "zip")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone};

    fn at(year: i32, month: u32, day: u32, hour: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, 0, 0)
            .single()
            .expect("valid timestamp")
    }

    fn backup(created_at: chrono::DateTime<Utc>) -> BackupInfo {
        let name = created_at
            .format("quazar-backup-%Y%m%d-%H%M%S.zip")
            .to_string();
        BackupInfo {
            path: PathBuf::from("/tmp/vault/backups").join(name),
            created_at,
            size: 1024,
        }
    }

    fn kept_paths(backups: &[BackupInfo]) -> Vec<PathBuf> {
        let prune: HashSet<PathBuf> = backups_to_prune(backups).into_iter().collect();
        backups
            .iter()
            .filter(|b| !prune.contains(&b.path))
            .map(|b| b.path.clone())
            .collect()
    }

    #[test]
    fn retention_of_daily_backups_is_7_daily_plus_4_weekly() {
        // 35 consecutive daily backups (newest first for readability).
        let start = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let mut backups: Vec<BackupInfo> = (0..35)
            .map(|i| {
                let d = start - Duration::days(i);
                backup(at(d.year(), d.month(), d.day(), 3))
            })
            .collect();
        // Shuffle input order to prove the function sorts internally.
        backups.reverse();

        let kept = kept_paths(&backups);
        let pruned = backups_to_prune(&backups);
        assert_eq!(kept.len(), 11, "7 daily + 4 weekly keepers expected");
        assert_eq!(pruned.len(), backups.len() - 11);

        // The 7 newest are always kept.
        for i in 0..7 {
            let d = start - Duration::days(i);
            let b = backup(at(d.year(), d.month(), d.day(), 3));
            assert!(kept.contains(&b.path), "newest backup {i} must be kept");
        }
        // Every other kept backup is the newest of its ISO week, and there are
        // exactly 4 distinct older ISO weeks represented.
        let mut weeks = HashSet::new();
        for path in &kept {
            let b = backups.iter().find(|b| &b.path == path).unwrap();
            let is_daily = (0..7).any(|i| {
                let day = start - Duration::days(i);
                b.created_at.date_naive() == day
            });
            if !is_daily {
                let w = b.created_at.iso_week();
                assert!(
                    weeks.insert((w.year(), w.week())),
                    "at most one weekly keeper per ISO week"
                );
                // Nothing older from the same week is kept.
                let older_same_week = backups.iter().any(|other| {
                    other.created_at < b.created_at
                        && other.created_at.iso_week() == b.created_at.iso_week()
                        && kept.contains(&other.path)
                });
                assert!(!older_same_week, "only the newest backup of a week is kept");
            }
        }
        assert_eq!(weeks.len(), 4, "four weekly keepers expected for 35 days");
    }

    #[test]
    fn same_week_multiple_backups_keep_only_newest_weekly() {
        // Newest 7 daily backups: 20..26 Dec 2026.
        let mut backups: Vec<BackupInfo> = (20..=26).map(|d| backup(at(2026, 12, d, 4))).collect();
        // Older ISO week (14..20 Dec): three backups on different days.
        let older_week = [
            at(2026, 12, 14, 9),
            at(2026, 12, 16, 9),
            at(2026, 12, 18, 9),
        ];
        for t in older_week {
            backups.push(backup(t));
        }
        // Even older week (7..13 Dec): two backups.
        let older_week_2 = [at(2026, 12, 8, 9), at(2026, 12, 11, 9)];
        for t in older_week_2 {
            backups.push(backup(t));
        }

        let kept = kept_paths(&backups);
        // The top-7 (20..26 Dec) already spans ISO weeks 51 (Sun 20 Dec) and
        // 52 (Mon 21..Sat 26 Dec). Week 51 is therefore covered: the older
        // 14/16/18 Dec backups must NOT be recounted as a weekly keeper.
        // Weekly keepers: only week 50 (newest 11 Dec); week 51 extras are pruned.
        assert_eq!(kept.len(), 8);
        assert!(kept.contains(&backup(at(2026, 12, 11, 9)).path));
        assert!(!kept.contains(&backup(at(2026, 12, 18, 9)).path));
        assert!(!kept.contains(&backup(at(2026, 12, 14, 9)).path));
        assert!(!kept.contains(&backup(at(2026, 12, 16, 9)).path));
        assert!(!kept.contains(&backup(at(2026, 12, 8, 9)).path));
        for d in 20..=26 {
            assert!(kept.contains(&backup(at(2026, 12, d, 4)).path));
        }
    }

    #[test]
    fn mid_week_top_seven_weeks_are_not_recounted_as_weekly() {
        // "Today" is Wednesday 23 Dec 2026 (ISO week 52: Mon 21 .. Sun 27).
        // Top-7 daily keepers: 23,22,21 Dec (week 52) and 20,19,18,17 Dec
        // (week 51, Mon 14 .. Sun 20). So weeks 51 and 52 are already covered.
        let mut backups: Vec<BackupInfo> = [23, 22, 21, 20, 19, 18, 17]
            .into_iter()
            .map(|d| backup(at(2026, 12, d, 4)))
            .collect();
        // Older backups still inside covered week 51: must be pruned, not kept.
        backups.push(backup(at(2026, 12, 16, 9)));
        backups.push(backup(at(2026, 12, 15, 9)));
        // Four genuinely older ISO weeks: 50, 49, 48, 47 (newest of each kept).
        let older = [
            at(2026, 12, 10, 9), // week 50 (7..13 Dec)
            at(2026, 12, 3, 9),  // week 49 (30 Nov .. 6 Dec)
            at(2026, 11, 26, 9), // week 48 (23..29 Nov)
            at(2026, 11, 19, 9), // week 47 (16..22 Nov)
        ];
        for t in older {
            backups.push(backup(t));
        }
        // Even older week 46 must be dropped (only 4 weekly keepers allowed).
        backups.push(backup(at(2026, 11, 12, 9)));

        let kept = kept_paths(&backups);
        assert_eq!(kept.len(), 7 + 4, "7 daily + 4 genuinely older weeks");
        for d in [23, 22, 21, 20, 19, 18, 17] {
            assert!(kept.contains(&backup(at(2026, 12, d, 4)).path));
        }
        for t in older {
            assert!(
                kept.contains(&backup(t).path),
                "weekly keeper {t} should be kept"
            );
        }
        // Covered-week extras and the 5th older week are pruned.
        assert!(!kept.contains(&backup(at(2026, 12, 16, 9)).path));
        assert!(!kept.contains(&backup(at(2026, 12, 15, 9)).path));
        assert!(!kept.contains(&backup(at(2026, 11, 12, 9)).path));
    }

    #[test]
    fn fifteen_daily_backups_keep_newest_7_and_newest_of_each_older_iso_week() {
        // 15 consecutive days: older 8 days span at most three ISO weeks, so
        // the kept count is 7 + (1..=3) depending on week boundaries.
        let start = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap(); // Sunday
        let backups: Vec<BackupInfo> = (0..15)
            .map(|i| {
                let d = start - Duration::days(i);
                backup(at(d.year(), d.month(), d.day(), 1))
            })
            .collect();
        let kept = kept_paths(&backups);
        let top_weeks: HashSet<(i32, u32)> = backups[..7]
            .iter()
            .map(|b| {
                let w = b.created_at.iso_week();
                (w.year(), w.week())
            })
            .collect();
        // Only ISO weeks not already covered by the newest-7 keepers count.
        let older_weeks: HashSet<(i32, u32)> = backups[7..]
            .iter()
            .filter_map(|b| {
                let w = b.created_at.iso_week();
                let key = (w.year(), w.week());
                (!top_weeks.contains(&key)).then_some(key)
            })
            .collect();
        assert_eq!(kept.len(), 7 + older_weeks.len());
        assert!(kept.len() <= 10);
        for b in backups.iter().take(7) {
            assert!(kept.contains(&b.path));
        }
        // Each older week keeps exactly its newest backup.
        for week in &older_weeks {
            let newest = backups[7..]
                .iter()
                .filter(|b| {
                    let w = b.created_at.iso_week();
                    (w.year(), w.week()) == *week
                })
                .max_by_key(|b| b.created_at)
                .unwrap();
            assert!(kept.contains(&newest.path));
            assert_eq!(
                backups[7..]
                    .iter()
                    .filter(|b| {
                        let w = b.created_at.iso_week();
                        (w.year(), w.week()) == *week && kept.contains(&b.path)
                    })
                    .count(),
                1
            );
        }
    }

    #[test]
    fn fewer_than_seven_backups_are_all_kept_and_none_pruned() {
        let backups: Vec<BackupInfo> = (0..5).map(|i| backup(at(2026, 12, 20 + i, 2))).collect();
        assert!(backups_to_prune(&backups).is_empty());
        assert_eq!(kept_paths(&backups).len(), 5);
        assert!(backups_to_prune(&[]).is_empty());
    }

    #[test]
    fn safe_backup_path_requires_direct_child_zip() {
        let dir = PathBuf::from("/tmp/vault/backups");
        assert!(is_safe_backup_path(
            &dir.join("quazar-backup-20261227-030000.zip"),
            &dir
        ));
        assert!(!is_safe_backup_path(
            &dir.join("sub/quazar-backup-20261227-030000.zip"),
            &dir
        ));
        assert!(!is_safe_backup_path(
            &dir.join("quazar-backup-20261227-030000.txt"),
            &dir
        ));
        assert!(!is_safe_backup_path(
            &PathBuf::from("/tmp/vault/docs/x.zip"),
            &dir
        ));
    }
}
