//! Calendar events, recurrence expansion and daily documents.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Local, Months, NaiveDate, Utc};
use uuid::Uuid;

use crate::error::Result;
use crate::model::{DailyKind, DocType, Document, EventOccurrence, Recurrence, RecurrenceFreq};
use crate::universe::Universe;

/// Hard cap on occurrences emitted per event.
const MAX_EVENT_OCCURRENCES: usize = 400;
/// Safety cap on expansion loop iterations for a single event.
const MAX_EXPANSION_ITERATIONS: usize = 100_000;

/// Calendar date of an instant in the system's local time zone (the same
/// timezone the UI uses for day grids and date labels).
pub(crate) fn local_date(dt: DateTime<Utc>) -> NaiveDate {
    dt.with_timezone(&Local).date_naive()
}

/// Calendar date used for day-grid placement: all-day events use the UTC
/// date part of their stored (UTC midnight) timestamps; timed events use the
/// local-calendar date of their instant.
fn event_date(dt: DateTime<Utc>, all_day: bool) -> NaiveDate {
    if all_day {
        dt.date_naive()
    } else {
        local_date(dt)
    }
}

fn overlaps_dates(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    from: NaiveDate,
    to: NaiveDate,
    all_day: bool,
) -> bool {
    let start_date = event_date(start, all_day);
    let end_date = if end < start {
        start_date
    } else {
        event_date(end, all_day)
    };
    start_date <= to && end_date >= from
}

fn occurrence_of(doc: &Document, start: DateTime<Utc>, end: DateTime<Utc>) -> EventOccurrence {
    let event = doc.event.as_ref().expect("event checked by caller");
    EventOccurrence {
        doc_id: doc.id,
        title: doc.title.clone(),
        start,
        end,
        all_day: event.all_day,
        location: event.location.clone(),
    }
}

/// Start of occurrence number `k` (zero-based), computed from the series
/// anchor. Monthly/yearly additions are calendar-aware with day clamping and
/// keep the anchor day where possible (Jan 31 -> Feb 28 -> Mar 31).
fn occurrence_start_at(base: DateTime<Utc>, rec: &Recurrence, k: i64) -> Option<DateTime<Utc>> {
    if k < 0 {
        return None;
    }
    let interval = i64::from(rec.step());
    match rec.freq {
        RecurrenceFreq::Daily => {
            let days = interval.checked_mul(k)?;
            base.checked_add_signed(Duration::try_days(days)?)
        }
        RecurrenceFreq::Weekly => {
            let days = interval.checked_mul(k)?.checked_mul(7)?;
            base.checked_add_signed(Duration::try_days(days)?)
        }
        RecurrenceFreq::Monthly => {
            let months = u32::try_from(interval.checked_mul(k)?).ok()?;
            base.checked_add_months(Months::new(months))
        }
        RecurrenceFreq::Yearly => {
            let months = u32::try_from(interval.checked_mul(k)?.checked_mul(12)?).ok()?;
            base.checked_add_months(Months::new(months))
        }
    }
}

fn occurrences_for_doc(doc: &Document, from: NaiveDate, to: NaiveDate) -> Vec<EventOccurrence> {
    let Some(event) = &doc.event else {
        return Vec::new();
    };
    let duration = if event.end >= event.start {
        event.end - event.start
    } else {
        Duration::zero()
    };

    let all_day = event.all_day;
    let Some(rec) = event.recurrence.as_ref() else {
        if overlaps_dates(event.start, event.end, from, to, all_day) {
            return vec![occurrence_of(doc, event.start, event.end)];
        }
        return Vec::new();
    };

    let mut out = Vec::new();
    let until = rec.until;
    let base_start = event.start;

    // Daily/weekly series can be fast-forwarded analytically so that events
    // created long ago still expand cheaply for far-future ranges.
    let fast_forward_days: Option<i64> = match rec.freq {
        RecurrenceFreq::Daily => Some(i64::from(rec.step())),
        RecurrenceFreq::Weekly => i64::from(rec.step()).checked_mul(7),
        _ => None,
    };

    let mut k: i64 = 0;
    if let Some(step_days) = fast_forward_days {
        if step_days > 0 {
            // Start at least a couple of days before `from` as a UTC
            // approximation of local midnight; the overlap filter below does
            // the exact local-date comparison.
            let conservative_start = (from - Duration::days(2))
                .and_hms_opt(0, 0, 0)
                .expect("valid midnight")
                .and_utc();
            let threshold = conservative_start - duration;
            if base_start < threshold {
                let step_ms = step_days.saturating_mul(86_400_000);
                let diff_ms = (threshold - base_start).num_milliseconds();
                if step_ms > 0 && diff_ms > 0 {
                    k = (diff_ms + step_ms - 1) / step_ms;
                }
            }
        }
    }

    let mut iterations = 0usize;
    loop {
        if out.len() >= MAX_EVENT_OCCURRENCES || iterations >= MAX_EXPANSION_ITERATIONS {
            break;
        }
        iterations += 1;
        let Some(occ_start) = occurrence_start_at(base_start, rec, k) else {
            break;
        };
        if event_date(occ_start, all_day) > to {
            break;
        }
        if let Some(limit) = until {
            if event_date(occ_start, all_day) > limit {
                break;
            }
        }
        let Some(occ_end) = occ_start.checked_add_signed(duration) else {
            break;
        };
        if overlaps_dates(occ_start, occ_end, from, to, all_day) {
            out.push(occurrence_of(doc, occ_start, occ_end));
        }
        k = match k.checked_add(1) {
            Some(next) => next,
            None => break,
        };
    }
    out
}

impl Universe {
    /// Event occurrences overlapping the inclusive date range `from..=to`,
    /// sorted by start time. Recurring events are expanded (Daily, Weekly,
    /// Monthly, Yearly with interval and `until`), capped at 400 occurrences
    /// per event.
    ///
    /// Timed events are placed on the local-calendar date of their start/end
    /// instants. All-day events use the date part of their stored UTC
    /// timestamps (store them at UTC midnight of the calendar dates).
    pub fn events_between(&self, from: NaiveDate, to: NaiveDate) -> Vec<EventOccurrence> {
        if from > to {
            return Vec::new();
        }
        let mut out = Vec::new();
        for doc in &self.docs {
            if doc.event.is_some() {
                out.extend(occurrences_for_doc(doc, from, to));
            }
        }
        out.sort_by(|a, b| {
            a.start
                .cmp(&b.start)
                .then_with(|| a.end.cmp(&b.end))
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.doc_id.cmp(&b.doc_id))
        });
        out
    }

    /// Event occurrences on a single date.
    pub fn events_on(&self, date: NaiveDate) -> Vec<EventOccurrence> {
        self.events_between(date, date)
    }

    /// Find or lazily create the Journal/Plan document for `date`.
    ///
    /// New titles are `"Journal — 26 Dec 2026"` / `"Plan — 26 Dec 2026"`
    /// (`%d %b %Y`) with `daily_date = Some(date)`.
    pub fn ensure_daily_doc(&mut self, date: NaiveDate, kind: DailyKind) -> Result<Uuid> {
        let doc_type = kind.doc_type();
        if let Some(existing) = self
            .docs
            .iter()
            .find(|d| d.doc_type == doc_type && d.daily_date == Some(date))
        {
            return Ok(existing.id);
        }
        let title = format!("{} — {}", kind.label(), date.format("%d %b %Y"));
        let mut doc = Document::new(doc_type, &title);
        doc.daily_date = Some(date);
        let id = doc.id;
        self.upsert_doc(doc)?;
        Ok(id)
    }

    /// Documents relevant to a day view: documents with `daily_date == date`;
    /// journal/diary/plan documents created on that local calendar date; tasks
    /// scheduled or due on that local date; and events occurring on that date
    /// (including recurring occurrences).
    pub fn docs_on_date(&self, date: NaiveDate) -> Vec<Uuid> {
        let event_ids: HashSet<Uuid> = self
            .events_on(date)
            .into_iter()
            .map(|occ| occ.doc_id)
            .collect();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for doc in &self.docs {
            let mut include = doc.daily_date == Some(date);
            if !include {
                match doc.doc_type {
                    DocType::Journal | DocType::Diary | DocType::Plan => {
                        include = local_date(doc.created_at) == date;
                    }
                    DocType::Task => {
                        if let Some(task) = &doc.task {
                            let scheduled = task.scheduled_date == Some(date);
                            let due = task.due.is_some_and(|d| local_date(d) == date);
                            include = scheduled || due;
                        }
                    }
                    DocType::Event => {
                        include = event_ids.contains(&doc.id);
                    }
                    _ => {}
                }
            }
            if include && seen.insert(doc.id) {
                out.push(doc.id);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EventData, Recurrence, RecurrenceFreq};
    use chrono::TimeZone;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn dt(y: i32, m: u32, d: u32, h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
    }

    fn event_doc(title: &str, start: DateTime<Utc>, end: DateTime<Utc>) -> Document {
        let mut doc = Document::new(DocType::Event, title);
        let event = doc.event.as_mut().unwrap();
        event.start = start;
        event.end = end;
        doc
    }

    #[test]
    fn multi_day_and_overlap_inclusive() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let doc = event_doc("Conference", dt(2026, 12, 24, 12), dt(2026, 12, 26, 12));
        u.upsert_doc(doc).unwrap();
        assert!(u
            .events_between(date(2026, 12, 23), date(2026, 12, 23))
            .is_empty());
        assert_eq!(
            u.events_between(date(2026, 12, 25), date(2026, 12, 25))
                .len(),
            1
        );
        assert_eq!(u.events_on(date(2026, 12, 26)).len(), 1);
        assert!(u.events_on(date(2026, 12, 27)).is_empty());
        // Invalid range yields no occurrences.
        assert!(u
            .events_between(date(2026, 12, 27), date(2026, 12, 1))
            .is_empty());
    }

    #[test]
    fn daily_weekly_monthly_yearly_expansion_with_until() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();

        let mut daily = event_doc("Daily", dt(2026, 12, 20, 12), dt(2026, 12, 20, 13));
        daily.event.as_mut().unwrap().recurrence = Some(Recurrence::new(
            RecurrenceFreq::Daily,
            2,
            Some(date(2026, 12, 26)),
        ));
        u.upsert_doc(daily).unwrap();

        let mut weekly = event_doc("Weekly", dt(2026, 12, 21, 12), dt(2026, 12, 21, 13));
        weekly.event.as_mut().unwrap().recurrence =
            Some(Recurrence::new(RecurrenceFreq::Weekly, 1, None));
        u.upsert_doc(weekly).unwrap();

        let mut monthly = event_doc("Monthly", dt(2026, 1, 31, 12), dt(2026, 1, 31, 13));
        monthly.event.as_mut().unwrap().recurrence =
            Some(Recurrence::new(RecurrenceFreq::Monthly, 1, None));
        u.upsert_doc(monthly).unwrap();

        let mut yearly = event_doc("Yearly", dt(2024, 2, 29, 12), dt(2024, 2, 29, 13));
        yearly.event.as_mut().unwrap().recurrence =
            Some(Recurrence::new(RecurrenceFreq::Yearly, 1, None));
        u.upsert_doc(yearly).unwrap();

        // Dec 20..27: daily (even days) on 20,22,24,26 (stops at until 26);
        // weekly on 21 and 28 (28 outside); monthly gives Jan 31, Feb 28...
        let occ = u.events_between(date(2026, 12, 20), date(2026, 12, 27));
        let daily_dates: Vec<NaiveDate> = occ
            .iter()
            .filter(|o| o.title == "Daily")
            .map(|o| o.start.date_naive())
            .collect();
        assert_eq!(
            daily_dates,
            vec![
                date(2026, 12, 20),
                date(2026, 12, 22),
                date(2026, 12, 24),
                date(2026, 12, 26)
            ]
        );
        let weekly_dates: Vec<NaiveDate> = occ
            .iter()
            .filter(|o| o.title == "Weekly")
            .map(|o| o.start.date_naive())
            .collect();
        assert_eq!(weekly_dates, vec![date(2026, 12, 21)]);
        let monthly_dates: Vec<NaiveDate> = occ
            .iter()
            .filter(|o| o.title == "Monthly")
            .map(|o| o.start.date_naive())
            .collect();
        assert!(monthly_dates.is_empty());

        // Monthly clamping keeps the anchor day where possible:
        // Jan 31 -> Feb 28 -> Mar 31 -> Apr 30.
        let occ = u.events_between(date(2026, 1, 1), date(2026, 4, 30));
        let monthly_dates: Vec<NaiveDate> = occ
            .iter()
            .filter(|o| o.title == "Monthly")
            .map(|o| o.start.date_naive())
            .collect();
        assert_eq!(
            monthly_dates,
            vec![
                date(2026, 1, 31),
                date(2026, 2, 28),
                date(2026, 3, 31),
                date(2026, 4, 30)
            ]
        );

        // Yearly leap-day series keeps Feb 29 in leap years.
        let occ = u.events_between(date(2024, 1, 1), date(2028, 12, 31));
        let yearly_dates: Vec<NaiveDate> = occ
            .iter()
            .filter(|o| o.title == "Yearly")
            .map(|o| o.start.date_naive())
            .collect();
        assert_eq!(
            yearly_dates,
            vec![
                date(2024, 2, 29),
                date(2025, 2, 28),
                date(2026, 2, 28),
                date(2027, 2, 28),
                date(2028, 2, 29)
            ]
        );
    }

    #[test]
    fn expansion_is_capped_at_400_per_event() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let mut daily = event_doc("Forever", dt(2020, 1, 1, 12), dt(2020, 1, 1, 13));
        daily.event.as_mut().unwrap().recurrence =
            Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
        u.upsert_doc(daily).unwrap();
        // 10 years (~3650 days) but capped at 400 occurrences.
        let occ = u.events_between(date(2020, 1, 1), date(2030, 1, 1));
        assert_eq!(occ.len(), 400);
        let occ2 = u.events_between(date(2021, 6, 1), date(2021, 6, 30));
        assert_eq!(occ2.len(), 30);
        assert_eq!(occ2[0].start.date_naive(), date(2021, 6, 1));
    }

    #[test]
    fn all_day_event_compares_date_parts() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let mut doc = Document::new(DocType::Event, "Holiday");
        let event: &mut EventData = doc.event.as_mut().unwrap();
        event.start = dt(2026, 12, 26, 0);
        event.end = dt(2026, 12, 27, 0);
        event.all_day = true;
        event.location = Some("Home".into());
        u.upsert_doc(doc).unwrap();
        let occ = u.events_on(date(2026, 12, 26));
        assert_eq!(occ.len(), 1);
        assert!(occ[0].all_day);
        assert_eq!(occ[0].location.as_deref(), Some("Home"));
        assert_eq!(u.events_on(date(2026, 12, 27)).len(), 1);
    }
}
