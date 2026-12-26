mod common;

use std::collections::HashSet;

use chrono::{Duration, Local};
use common::reopen;
use quazar_core::{
    checklist_progress, seed_demo_universe, DailyKind, DocType, ProjectStatus, RecurrenceFreq,
    TaskStatus, Universe,
};

#[test]
fn seed_demo_creates_a_rich_showcase() {
    let tmp = tempfile::tempdir().unwrap();
    let mut u = Universe::create(&tmp.path().join("demo"), "Demo", "gargantua").unwrap();
    let created = seed_demo_universe(&mut u).unwrap();
    assert!(created >= 30, "expected a rich demo, got {created} docs");
    assert_eq!(u.docs.len(), created);

    // Every document type is represented.
    for doc_type in DocType::ALL {
        assert!(
            u.docs.iter().any(|d| d.doc_type == doc_type),
            "missing doc type {doc_type}"
        );
    }

    // Constellations.
    let names: Vec<&str> = u
        .meta
        .constellations
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, vec!["Programming", "Personal", "Ideas"]);
    assert!(u
        .meta
        .constellations
        .iter()
        .all(|c| c.color.starts_with('#')));
    assert!(u.docs.iter().any(|d| d.constellation_id.is_some()));
    assert!(u.docs.iter().all(|d| d.constellation_id.is_some()));

    // Projects and linked tasks.
    let vlswm = u
        .docs
        .iter()
        .find(|d| d.title == "VLSWM" && d.doc_type == DocType::Project)
        .expect("VLSWM project");
    assert_eq!(
        vlswm.project.as_ref().unwrap().status,
        ProjectStatus::Active
    );
    let quazar = u
        .docs
        .iter()
        .find(|d| d.title == "QUAZAR" && d.doc_type == DocType::Project)
        .expect("QUAZAR project");
    let vl_tasks = u.tasks_for_project(vlswm.id);
    assert_eq!(vl_tasks.len(), 5);
    assert_eq!(u.project_progress(vlswm.id), (1, 5));
    let q_tasks = u.tasks_for_project(quazar.id);
    assert!(q_tasks.len() >= 4);
    assert_eq!(u.project_progress(quazar.id).0, 1);

    // Tasks: priorities, checklists, recurrences of all four frequencies,
    // reminders, and at least one completed task.
    let tasks: Vec<_> = u
        .docs
        .iter()
        .filter(|d| d.doc_type == DocType::Task)
        .collect();
    assert!(tasks.len() >= 11);
    let freqs: HashSet<RecurrenceFreq> = tasks
        .iter()
        .filter_map(|d| d.task.as_ref())
        .filter_map(|t| t.recurrence.as_ref())
        .map(|r| r.freq)
        .collect();
    for freq in [
        RecurrenceFreq::Daily,
        RecurrenceFreq::Weekly,
        RecurrenceFreq::Monthly,
        RecurrenceFreq::Yearly,
    ] {
        assert!(freqs.contains(&freq), "demo lacks {freq} recurrence");
    }
    assert!(tasks
        .iter()
        .filter_map(|d| d.task.as_ref())
        .any(|t| t.status == TaskStatus::Done));
    assert!(
        tasks
            .iter()
            .filter_map(|d| d.task.as_ref())
            .filter(|t| !t.reminders.is_empty())
            .count()
            >= 2
    );
    assert!(tasks.iter().any(|d| checklist_progress(&d.body).1 >= 2));

    // Mission with stages and progress.
    let mission = u
        .docs
        .iter()
        .find(|d| d.title == "Learn Rust" && d.doc_type == DocType::Mission)
        .expect("Learn Rust mission");
    let mission_data = mission.mission.as_ref().unwrap();
    assert_eq!(mission_data.stages.len(), 5);
    assert!((mission_data.progress() - 0.6).abs() < f32::EPSILON);
    let rust = u
        .docs
        .iter()
        .find(|d| d.title == "Rust" && d.doc_type == DocType::Knowledge)
        .expect("Rust knowledge");
    assert_eq!(rust.mission_id, Some(mission.id));
    assert!(
        u.backlinks(rust.id).len() >= 3,
        "Rust should be densely linked"
    );
    assert!(!u.link_edges().is_empty());

    // Events around today: fixed events, recurring events, all-day event.
    let today = Local::now().date_naive();
    let todays = u.events_on(today);
    let today_titles: HashSet<&str> = todays.iter().map(|o| o.title.as_str()).collect();
    assert!(today_titles.contains("Design Review"));
    assert!(today_titles.contains("Focus Block"));
    assert!(today_titles.contains("QUAZAR Launch Day"));
    let launch = todays
        .iter()
        .find(|o| o.title == "QUAZAR Launch Day")
        .unwrap();
    assert!(launch.all_day);
    let upcoming = u.events_between(today, today + Duration::days(21));
    let standups = upcoming
        .iter()
        .filter(|o| o.title == "Team Standup")
        .count();
    assert!(standups >= 2, "weekly standup should recur, got {standups}");
    let past = u.events_on(today - Duration::days(5));
    assert!(past.iter().any(|o| o.title == "Past Hack Night"));

    // Journal and Plan for today exist, are linked from docs_on_date, and are
    // not duplicated on lazy creation.
    let journal = u.ensure_daily_doc(today, DailyKind::Journal).unwrap();
    let plan = u.ensure_daily_doc(today, DailyKind::Plan).unwrap();
    assert_eq!(
        u.ensure_daily_doc(today, DailyKind::Journal).unwrap(),
        journal
    );
    assert_eq!(u.ensure_daily_doc(today, DailyKind::Plan).unwrap(), plan);
    assert!(u.get(journal).unwrap().title.starts_with("Journal — "));
    assert!(u.get(plan).unwrap().title.starts_with("Plan — "));
    assert!(!u.get(journal).unwrap().body.is_empty());
    assert!(!u.get(plan).unwrap().body.is_empty());
    let day_docs = u.docs_on_date(today);
    assert!(day_docs.contains(&journal));
    assert!(day_docs.contains(&plan));
    assert!(!u.tasks_for_date(today).is_empty());

    // Attachment document with a generated PNG.
    let attachment_doc = u
        .docs
        .iter()
        .find(|d| d.doc_type == DocType::AttachmentDoc)
        .expect("attachment doc");
    assert_eq!(attachment_doc.attachments.len(), 1);
    let att = &attachment_doc.attachments[0];
    assert_eq!(att.filename, "quazar-mockup.png");
    assert_eq!(att.mime.as_deref(), Some("image/png"));
    let att_path = u
        .attachment_path(attachment_doc.id, att)
        .expect("mockup attachment exists");
    let bytes = std::fs::read(att_path).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert!(bytes.len() > 100);

    // Search works over the seeded index.
    let hits = u.search("black hole", None).unwrap();
    assert!(hits.iter().any(|h| h.title == "Black Holes"));
    let projects = u.search("", Some(DocType::Project)).unwrap();
    assert_eq!(projects.len(), 2);

    // Idempotent: seeding a non-empty universe does nothing.
    let count = u.docs.len();
    assert_eq!(seed_demo_universe(&mut u).unwrap(), 0);
    assert_eq!(u.docs.len(), count);

    // Everything survives reload, including index and attachments.
    let reloaded = reopen(&u);
    assert_eq!(reloaded.docs.len(), count);
    assert!(reloaded
        .docs
        .iter()
        .any(|d| d.doc_type == DocType::AttachmentDoc));
    assert!(reloaded
        .search("black hole", None)
        .unwrap()
        .iter()
        .any(|h| h.title == "Black Holes"));
    let att_after = reloaded
        .docs
        .iter()
        .find(|d| d.doc_type == DocType::AttachmentDoc)
        .unwrap();
    assert!(reloaded
        .attachment_path(att_after.id, &att_after.attachments[0])
        .is_some());
}

#[test]
fn seed_demo_skips_universe_with_existing_docs() {
    let (_tmp, mut u) = common::new_universe();
    u.create_doc(DocType::Note, "Existing").unwrap();
    assert_eq!(seed_demo_universe(&mut u).unwrap(), 0);
    assert_eq!(u.docs.len(), 1);
    assert_eq!(u.docs[0].title, "Existing");
}
