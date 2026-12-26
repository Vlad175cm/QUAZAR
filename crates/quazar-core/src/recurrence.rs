//! Calendar-aware recurrence arithmetic.
//!
//! Recurring series are always computed from an explicit anchor plus `k`
//! calendar steps, never by repeatedly stepping an already-clamped value, so
//! month-end and leap-day series do not drift (Jan 31 -> Feb 28 -> Mar 31,
//! Feb 29 -> ... -> Feb 29 in the next leap year).
//!
//! Timed recurrences work in local wall-clock terms: the anchor is a local
//! naive date-time, calendar steps are applied to that naive value, and the
//! result is resolved back to UTC with the policy:
//!
//! * ambiguous local times (DST fall-back) -> the earliest valid instant;
//! * nonexistent local times (DST spring-forward) -> shifted forward minute by
//!   minute to the first valid instant (e.g. 02:30 -> 03:00 in a one-hour gap).
//!
//! All-day events and date-only series use plain calendar dates.

use chrono::{
    DateTime, Days, Duration, Local, LocalResult, Months, NaiveDate, NaiveDateTime, TimeZone, Utc,
};

use crate::model::{Recurrence, RecurrenceFreq};

/// Safety cap on iterations when searching for the next occurrence.
pub(crate) const MAX_RECURRENCE_ITERATIONS: i64 = 100_000;

/// Add `k` recurrence steps (`k >= 0`) to a local wall-clock anchor.
pub(crate) fn step_local_naive(
    anchor: NaiveDateTime,
    rec: &Recurrence,
    k: i64,
) -> Option<NaiveDateTime> {
    if k < 0 {
        return None;
    }
    let interval = i64::from(rec.step());
    match rec.freq {
        RecurrenceFreq::Daily => {
            let days = interval.checked_mul(k)?;
            anchor.checked_add_signed(Duration::try_days(days)?)
        }
        RecurrenceFreq::Weekly => {
            let days = interval.checked_mul(k)?.checked_mul(7)?;
            anchor.checked_add_signed(Duration::try_days(days)?)
        }
        RecurrenceFreq::Monthly => {
            let months = u32::try_from(interval.checked_mul(k)?).ok()?;
            anchor.checked_add_months(Months::new(months))
        }
        RecurrenceFreq::Yearly => {
            let months = u32::try_from(interval.checked_mul(k)?.checked_mul(12)?).ok()?;
            anchor.checked_add_months(Months::new(months))
        }
    }
}

/// Add `k` recurrence steps (`k >= 0`) to a calendar date anchor.
pub(crate) fn step_date(anchor: NaiveDate, rec: &Recurrence, k: i64) -> Option<NaiveDate> {
    if k < 0 {
        return None;
    }
    let interval = i64::from(rec.step());
    match rec.freq {
        RecurrenceFreq::Daily => {
            let days = u64::try_from(interval.checked_mul(k)?).ok()?;
            anchor.checked_add_days(Days::new(days))
        }
        RecurrenceFreq::Weekly => {
            let days = u64::try_from(interval.checked_mul(k)?.checked_mul(7)?).ok()?;
            anchor.checked_add_days(Days::new(days))
        }
        RecurrenceFreq::Monthly => {
            let months = u32::try_from(interval.checked_mul(k)?).ok()?;
            anchor.checked_add_months(Months::new(months))
        }
        RecurrenceFreq::Yearly => {
            let months = u32::try_from(interval.checked_mul(k)?.checked_mul(12)?).ok()?;
            anchor.checked_add_months(Months::new(months))
        }
    }
}

/// Resolve a local wall-clock naive date-time in `tz` to a UTC instant.
///
/// Ambiguous local times resolve to the earliest valid instant; nonexistent
/// local times are shifted forward minute by minute to the first valid
/// instant.
pub(crate) fn resolve_in_tz<Tz: TimeZone>(tz: &Tz, naive: NaiveDateTime) -> DateTime<Utc> {
    fn earliest<Tz: TimeZone>(first: DateTime<Tz>, second: DateTime<Tz>) -> DateTime<Utc> {
        let a = first.with_timezone(&Utc);
        let b = second.with_timezone(&Utc);
        if a <= b {
            a
        } else {
            b
        }
    }

    match tz.from_local_datetime(&naive) {
        LocalResult::Single(dt) => dt.with_timezone(&Utc),
        LocalResult::Ambiguous(a, b) => earliest(a, b),
        LocalResult::None => {
            let mut shifted = naive;
            for _ in 0..(48 * 60) {
                let Some(next) = shifted.checked_add_signed(Duration::minutes(1)) else {
                    break;
                };
                shifted = next;
                match tz.from_local_datetime(&shifted) {
                    LocalResult::Single(dt) => return dt.with_timezone(&Utc),
                    LocalResult::Ambiguous(a, b) => return earliest(a, b),
                    LocalResult::None => {}
                }
            }
            // Unreachable for real time zones within 48 hours; fall back to UTC.
            naive.and_utc()
        }
    }
}

/// Resolve a local wall-clock naive date-time in the system time zone.
pub(crate) fn resolve_local(naive: NaiveDateTime) -> DateTime<Utc> {
    resolve_in_tz(&Local, naive)
}

/// Local wall-clock naive representation of a UTC instant.
pub(crate) fn local_naive(dt: DateTime<Utc>) -> NaiveDateTime {
    dt.with_timezone(&Local).naive_local()
}

/// Local calendar date of a UTC instant.
pub(crate) fn local_date(dt: DateTime<Utc>) -> NaiveDate {
    dt.with_timezone(&Local).date_naive()
}

/// Start of occurrence `k` (zero-based) for a timed series anchored at a local
/// wall-clock naive date-time. `k == 0` resolves the anchor itself.
pub(crate) fn timed_occurrence_local(
    anchor_local: NaiveDateTime,
    rec: &Recurrence,
    k: i64,
) -> Option<DateTime<Utc>> {
    let naive = step_local_naive(anchor_local, rec, k)?;
    Some(resolve_local(naive))
}

/// Start of occurrence `k` (zero-based) for an event series.
///
/// * `k == 0` returns the stored `base` instant unchanged.
/// * Timed events preserve the local wall-clock time of `base` across DST.
/// * All-day events step in plain UTC date-time terms (calendar date math).
pub(crate) fn event_occurrence_start(
    base: DateTime<Utc>,
    rec: &Recurrence,
    k: i64,
    all_day: bool,
) -> Option<DateTime<Utc>> {
    if k < 0 {
        return None;
    }
    if k == 0 {
        return Some(base);
    }
    if all_day {
        let anchor = base.naive_utc();
        step_local_naive(anchor, rec, k).map(|naive| naive.and_utc())
    } else {
        timed_occurrence_local(local_naive(base), rec, k)
    }
}

/// First occurrence of a timed series, anchored at local naive `anchor_local`,
/// strictly after `threshold`. Candidate steps start at `k = 1`.
pub(crate) fn next_timed_after(
    anchor_local: NaiveDateTime,
    rec: &Recurrence,
    threshold: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    for k in 1..=MAX_RECURRENCE_ITERATIONS {
        let naive = step_local_naive(anchor_local, rec, k)?;
        let instant = resolve_local(naive);
        if instant > threshold {
            return Some(instant);
        }
    }
    None
}

/// First calendar date of a date-only series, anchored at `anchor`, strictly
/// after `threshold`. Candidate steps start at `k = 1`.
pub(crate) fn next_date_after_anchor(
    anchor: NaiveDate,
    rec: &Recurrence,
    threshold: NaiveDate,
) -> Option<NaiveDate> {
    for k in 1..=MAX_RECURRENCE_ITERATIONS {
        let date = step_date(anchor, rec, k)?;
        if date > threshold {
            return Some(date);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RecurrenceFreq;

    fn rec(freq: RecurrenceFreq, interval: u32) -> Recurrence {
        Recurrence::new(freq, interval, None)
    }

    fn naive(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn monthly_and_yearly_stepping_from_anchor_never_drifts() {
        let monthly = rec(RecurrenceFreq::Monthly, 1);
        let anchor = naive(2026, 1, 31, 9, 0);
        let expected = [
            naive(2026, 1, 31, 9, 0),
            naive(2026, 2, 28, 9, 0),
            naive(2026, 3, 31, 9, 0),
            naive(2026, 4, 30, 9, 0),
            naive(2026, 5, 31, 9, 0),
        ];
        for (k, want) in expected.iter().enumerate() {
            assert_eq!(step_local_naive(anchor, &monthly, k as i64), Some(*want));
        }

        let yearly = rec(RecurrenceFreq::Yearly, 1);
        let leap = naive(2024, 2, 29, 8, 30);
        let expected = [
            naive(2024, 2, 29, 8, 30),
            naive(2025, 2, 28, 8, 30),
            naive(2026, 2, 28, 8, 30),
            naive(2027, 2, 28, 8, 30),
            naive(2028, 2, 29, 8, 30),
        ];
        for (k, want) in expected.iter().enumerate() {
            assert_eq!(step_local_naive(leap, &yearly, k as i64), Some(*want));
        }

        let daily = rec(RecurrenceFreq::Daily, 2);
        assert_eq!(
            step_local_naive(anchor, &daily, 3),
            Some(naive(2026, 2, 6, 9, 0))
        );
        let weekly = rec(RecurrenceFreq::Weekly, 1);
        assert_eq!(
            step_local_naive(anchor, &weekly, 2),
            Some(naive(2026, 2, 14, 9, 0))
        );

        // Date-only stepping uses the same anchor discipline.
        assert_eq!(
            step_date(date(2026, 1, 31), &monthly, 2),
            Some(date(2026, 3, 31))
        );
        assert_eq!(
            step_date(date(2024, 2, 29), &yearly, 4),
            Some(date(2028, 2, 29))
        );
        assert_eq!(step_local_naive(anchor, &monthly, -1), None);
    }

    // Deterministic miniature DST timezone (UTC+1 winter, UTC+2 summer).
    // 2026 transitions: spring gap 2026-03-29 02:00..03:00 local,
    // fall-back fold 2026-10-25 02:00..03:00 local.
    #[derive(Debug, Clone, Copy)]
    struct TestTz;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct TestOffset(i32);

    impl chrono::Offset for TestOffset {
        fn fix(&self) -> chrono::FixedOffset {
            chrono::FixedOffset::east_opt(self.0 * 3600).unwrap()
        }
    }

    fn test_offset_for_utc(utc: &NaiveDateTime) -> i32 {
        let spring = naive(2026, 3, 29, 1, 0); // 03:00 CEST local
        let autumn = naive(2026, 10, 25, 1, 0); // 02:00 CET local
        if *utc >= spring && *utc < autumn {
            2
        } else {
            1
        }
    }

    impl TimeZone for TestTz {
        type Offset = TestOffset;

        fn from_offset(_offset: &Self::Offset) -> Self {
            TestTz
        }

        fn offset_from_local_date(&self, local: &NaiveDate) -> LocalResult<Self::Offset> {
            self.offset_from_local_datetime(&local.and_hms_opt(12, 0, 0).unwrap())
        }

        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<Self::Offset> {
            let mut valid: Vec<(DateTime<TestTz>, TestOffset)> = Vec::new();
            for off in [1i32, 2i32] {
                let utc = *local - Duration::hours(i64::from(off));
                if test_offset_for_utc(&utc) == off {
                    let dt = TestTz.from_utc_datetime(&utc);
                    valid.push((dt, TestOffset(off)));
                }
            }
            match valid.len() {
                0 => LocalResult::None,
                1 => LocalResult::Single(valid[0].1),
                _ => {
                    if valid[0].0 <= valid[1].0 {
                        LocalResult::Ambiguous(valid[0].1, valid[1].1)
                    } else {
                        LocalResult::Ambiguous(valid[1].1, valid[0].1)
                    }
                }
            }
        }

        fn offset_from_utc_date(&self, utc: &NaiveDate) -> Self::Offset {
            TestOffset(test_offset_for_utc(&utc.and_hms_opt(0, 0, 0).unwrap()))
        }

        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> Self::Offset {
            TestOffset(test_offset_for_utc(utc))
        }
    }

    #[test]
    fn dst_resolution_policy_is_deterministic() {
        // Normal winter time: 09:00 local = 08:00 UTC.
        assert_eq!(
            resolve_in_tz(&TestTz, naive(2026, 3, 1, 9, 0)),
            naive(2026, 3, 1, 8, 0).and_utc()
        );
        // Normal summer time: 09:00 local = 07:00 UTC.
        assert_eq!(
            resolve_in_tz(&TestTz, naive(2026, 4, 1, 9, 0)),
            naive(2026, 4, 1, 7, 0).and_utc()
        );
        // Spring-forward gap: 02:30 does not exist -> first valid instant 03:00 CEST.
        let gap = resolve_in_tz(&TestTz, naive(2026, 3, 29, 2, 30));
        assert_eq!(gap, naive(2026, 3, 29, 1, 0).and_utc());
        let local_gap = gap.with_timezone(&TestTz);
        assert_eq!(
            local_gap.time(),
            chrono::NaiveTime::from_hms_opt(3, 0, 0).unwrap()
        );
        // Fall-back fold: 02:30 happens twice -> earliest instant (CEST, 00:30 UTC).
        let fold = resolve_in_tz(&TestTz, naive(2026, 10, 25, 2, 30));
        assert_eq!(fold, naive(2026, 10, 25, 0, 30).and_utc());
    }

    #[test]
    fn weekly_series_keeps_local_wall_clock_across_dst() {
        // Weekly 09:00 local across the spring transition; with 4 steps the
        // last occurrence is 2026-04-26 09:00 local.
        for k in 0..=5 {
            let local =
                step_local_naive(naive(2026, 3, 1, 9, 0), &rec(RecurrenceFreq::Weekly, 1), k)
                    .unwrap();
            assert_eq!(
                local.time(),
                chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap()
            );
            let instant = resolve_in_tz(&TestTz, local);
            let back = instant.with_timezone(&TestTz).naive_local();
            assert_eq!(back, local, "wall clock must survive resolution");
        }
    }
}
