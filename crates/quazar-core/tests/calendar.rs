mod common;

use common::{date, dt, new_universe, reopen};
use quazar_core::{
    DailyKind, DocType, Document, EventData, Recurrence, RecurrenceFreq, TaskStatus, Universe,
};
use uuid::Uuid;

fn add_event(
    u: &mut Universe,
    title: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
    build: impl FnOnce(&mut EventData),
) -> Uuid {
    let mut doc = Document::new(DocType::Event, title);
    {
        let event = doc.event.as_mut().unwrap();
        event.start = start;
        event.end = end;
        build(event);
    }
    let id = doc.id;
    u.upsert_doc(doc).unwrap();
    id
}

#[test]
fn events_between_includes_overlaps_and_expands_recurrences() {
    let (_tmp, mut u) = new_universe();

    let conference = add_event(
        &mut u,
        "Conference",
        dt(2026, 6, 9, 9, 0),
        dt(2026, 6, 11, 17, 0),
        |event| {
            event.location = Some("Main Hall".into());
        },
    );
    let single = add_event(
        &mut u,
        "Dentist",
        dt(2026, 6, 10, 12, 0),
        dt(2026, 6, 10, 13, 0),
        |_| {},
    );
    let daily = add_event(
        &mut u,
        "Standup",
        dt(2026, 6, 8, 12, 0),
        dt(2026, 6, 8, 12, 15),
        |event| {
            event.recurrence = Some(Recurrence::new(
                RecurrenceFreq::Daily,
                1,
                Some(date(2026, 6, 12)),
            ));
        },
    );
    let weekly = add_event(
        &mut u,
        "Retro",
        dt(2026, 6, 2, 12, 0),
        dt(2026, 6, 2, 13, 0),
        |event| {
            event.recurrence = Some(Recurrence::new(RecurrenceFreq::Weekly, 1, None));
        },
    );
    let launch = add_event(
        &mut u,
        "Launch Day",
        dt(2026, 6, 10, 0, 0),
        dt(2026, 6, 12, 0, 0),
        |event| {
            event.all_day = true;
        },
    );
    let _outside = add_event(
        &mut u,
        "Far Away",
        dt(2026, 7, 1, 10, 0),
        dt(2026, 7, 1, 11, 0),
        |_| {},
    );

    let occ = u.events_between(date(2026, 6, 10), date(2026, 6, 11));
    // Sorted by start.
    assert!(occ.windows(2).all(|w| w[0].start <= w[1].start));
    let titles: Vec<&str> = occ.iter().map(|o| o.title.as_str()).collect();
    // Conference overlaps both days (single occurrence, not duplicated).
    assert_eq!(occ.iter().filter(|o| o.doc_id == conference).count(), 1);
    assert_eq!(occ.iter().filter(|o| o.doc_id == single).count(), 1);
    // Daily standup on the 10th and 11th.
    assert_eq!(occ.iter().filter(|o| o.doc_id == daily).count(), 2);
    // Weekly retro from Jun 2 lands on Jun 9 and Jun 16; only none in 10..11.
    assert_eq!(occ.iter().filter(|o| o.doc_id == weekly).count(), 0);
    // All-day launch overlaps both days (single occurrence).
    assert_eq!(occ.iter().filter(|o| o.doc_id == launch).count(), 1);
    assert!(titles.contains(&"Conference"));
    assert!(titles.contains(&"Dentist"));
    assert!(titles.contains(&"Standup"));
    assert!(titles.contains(&"Launch Day"));
    assert!(!titles.contains(&"Far Away"));

    let launch_occ = occ.iter().find(|o| o.doc_id == launch).unwrap();
    assert!(launch_occ.all_day);
    let conference_occ = occ.iter().find(|o| o.doc_id == conference).unwrap();
    assert_eq!(conference_occ.location.as_deref(), Some("Main Hall"));

    // Until is inclusive for the daily series: 8,9,10,11,12 = 5 occurrences.
    let daily_occ = u.events_between(date(2026, 6, 8), date(2026, 6, 30));
    let standups: Vec<_> = daily_occ.iter().filter(|o| o.doc_id == daily).collect();
    assert_eq!(standups.len(), 5);
    assert_eq!(
        standups.last().unwrap().start.date_naive(),
        date(2026, 6, 12)
    );
    assert_eq!(
        standups[0].end - standups[0].start,
        chrono::Duration::minutes(15)
    );

    // events_on is inclusive single-date.
    let on_11 = u.events_on(date(2026, 6, 11));
    assert!(!on_11.iter().any(|o| o.doc_id == single));
    assert!(on_11.iter().any(|o| o.doc_id == daily));
    assert!(on_11.iter().any(|o| o.doc_id == conference));
    assert!(on_11.iter().any(|o| o.doc_id == launch));

    // Invalid range and empty range.
    assert!(u
        .events_between(date(2026, 6, 12), date(2026, 6, 10))
        .is_empty());
    assert!(u.events_on(date(2020, 1, 1)).is_empty());
}

#[test]
fn ensure_daily_doc_is_lazy_reused_and_persisted() {
    let (_tmp, mut u) = new_universe();
    let day = date(2026, 12, 26);
    assert!(u.docs.is_empty());

    let journal = u.ensure_daily_doc(day, DailyKind::Journal).unwrap();
    assert_eq!(u.docs.len(), 1);
    let doc = u.get(journal).unwrap();
    assert_eq!(doc.doc_type, DocType::Journal);
    assert_eq!(doc.title, "Journal — 26 Dec 2026");
    assert_eq!(doc.daily_date, Some(day));
    assert!(doc.body.is_empty());

    // Second call returns the same document without creating another.
    assert_eq!(
        u.ensure_daily_doc(day, DailyKind::Journal).unwrap(),
        journal
    );
    assert_eq!(u.docs.len(), 1);

    let plan = u.ensure_daily_doc(day, DailyKind::Plan).unwrap();
    assert_ne!(plan, journal);
    let plan_doc = u.get(plan).unwrap();
    assert_eq!(plan_doc.doc_type, DocType::Plan);
    assert_eq!(plan_doc.title, "Plan — 26 Dec 2026");
    assert_eq!(plan_doc.daily_date, Some(day));
    assert_eq!(u.docs.len(), 2);

    // Another date creates its own daily document.
    let other_day = date(2026, 12, 25);
    let other_journal = u.ensure_daily_doc(other_day, DailyKind::Journal).unwrap();
    assert_ne!(other_journal, journal);
    assert_eq!(u.get(other_journal).unwrap().title, "Journal — 25 Dec 2026");
    // Single-digit days use the same `%d %b %Y` format.
    let single_digit = u
        .ensure_daily_doc(date(2027, 1, 5), DailyKind::Plan)
        .unwrap();
    assert_eq!(u.get(single_digit).unwrap().title, "Plan — 05 Jan 2027");

    // Persisted across a reload; no duplicates on repeated calls.
    let mut reopened = reopen(&u);
    assert_eq!(reopened.docs.len(), 4);
    assert_eq!(
        reopened.ensure_daily_doc(day, DailyKind::Journal).unwrap(),
        journal
    );
    assert_eq!(
        reopened.ensure_daily_doc(day, DailyKind::Plan).unwrap(),
        plan
    );
    assert_eq!(reopened.docs.len(), 4);
}

#[test]
fn docs_on_date_collects_daily_docs_tasks_and_events() {
    let (_tmp, mut u) = new_universe();
    let day = date(2030, 5, 15);

    let journal = u.ensure_daily_doc(day, DailyKind::Journal).unwrap();
    let plan = u.ensure_daily_doc(day, DailyKind::Plan).unwrap();

    // Diary created on that date without daily_date still counts.
    let mut diary = Document::new(DocType::Diary, "Diary entry");
    diary.created_at = dt(2030, 5, 15, 12, 0);
    diary.updated_at = diary.created_at;
    let diary_id = diary.id;
    u.upsert_doc(diary).unwrap();

    // A plain note created on that day is not date-bound.
    let mut note = Document::new(DocType::Note, "Random note");
    note.created_at = dt(2030, 5, 15, 12, 0);
    let _note_id = note.id;
    u.upsert_doc(note).unwrap();

    // Tasks: scheduled, due, and off-date.
    let mut scheduled = Document::new(DocType::Task, "Scheduled task");
    scheduled.task.as_mut().unwrap().scheduled_date = Some(day);
    let scheduled_id = scheduled.id;
    u.upsert_doc(scheduled).unwrap();

    let mut due = Document::new(DocType::Task, "Due task");
    due.task.as_mut().unwrap().due = Some(dt(2030, 5, 15, 10, 0));
    let due_id = due.id;
    u.upsert_doc(due).unwrap();

    let mut other_day = Document::new(DocType::Task, "Other day task");
    other_day.task.as_mut().unwrap().scheduled_date = Some(date(2030, 5, 16));
    other_day.task.as_mut().unwrap().due = Some(dt(2030, 5, 16, 10, 0));
    other_day.task.as_mut().unwrap().status = TaskStatus::Todo;
    let _ = other_day.id;
    u.upsert_doc(other_day).unwrap();

    // Events: one on the day, one recurring across it, one elsewhere.
    let event_on = add_event(
        &mut u,
        "Picnic",
        dt(2030, 5, 15, 14, 0),
        dt(2030, 5, 15, 16, 0),
        |_| {},
    );
    let recurring = add_event(
        &mut u,
        "Daily standup",
        dt(2030, 5, 10, 12, 0),
        dt(2030, 5, 10, 12, 15),
        |event| {
            event.recurrence = Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
        },
    );
    let event_elsewhere = add_event(
        &mut u,
        "Elsewhere",
        dt(2030, 5, 20, 12, 0),
        dt(2030, 5, 20, 13, 0),
        |_| {},
    );

    let ids = u.docs_on_date(day);
    for expected in [
        journal,
        plan,
        diary_id,
        scheduled_id,
        due_id,
        event_on,
        recurring,
    ] {
        assert!(
            ids.contains(&expected),
            "missing {expected} in docs_on_date"
        );
    }
    assert!(!ids.contains(&_note_id));
    assert!(!ids.contains(&event_elsewhere));
    assert_eq!(ids.len(), 7);
}

#[test]
fn weekly_timed_event_keeps_local_wall_clock_across_dst() {
    // DST exercise: run with TZ=Europe/Berlin (transition 2026-03-29) or
    // TZ=America/New_York (transition 2026-03-08). Also passes under TZ=UTC,
    // Asia/Tokyo, Pacific/Honolulu and other zones without DST transitions.
    let (_tmp, mut u) = new_universe();
    let start = common::local_dt(2026, 3, 1, 9, 0);
    let start_local = start.with_timezone(&chrono::Local).naive_local();
    assert_eq!(
        start_local.time(),
        chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap()
    );

    let mut doc = Document::new(DocType::Event, "Weekly sync");
    let event = doc.event.as_mut().unwrap();
    event.start = start;
    event.end = start + chrono::Duration::hours(1);
    event.recurrence = Some(Recurrence::new(RecurrenceFreq::Weekly, 1, None));
    let id = doc.id;
    u.upsert_doc(doc).unwrap();

    let occ = u.events_between(date(2026, 3, 1), date(2026, 4, 12));
    let weekly: Vec<_> = occ.iter().filter(|o| o.doc_id == id).collect();
    // Mar 1, 8, 15, 22, 29, Apr 5, 12
    assert_eq!(weekly.len(), 7, "occurrences: {weekly:?}");
    for (i, occurrence) in weekly.iter().enumerate() {
        let local = occurrence.start.with_timezone(&chrono::Local).naive_local();
        assert_eq!(
            local.time(),
            chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
            "occurrence {i} drifted to {local}"
        );
        assert_eq!(
            local.date(),
            date(2026, 3, 1) + chrono::Duration::days(7 * i as i64),
            "occurrence {i} date"
        );
    }
    // The UTC instants actually change across the DST switch (where one
    // exists): a wall-clock implementation still spans the same local times.
    let last_local = weekly.last().unwrap().start.with_timezone(&chrono::Local);
    assert_eq!(
        last_local.time(),
        chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap()
    );
}
