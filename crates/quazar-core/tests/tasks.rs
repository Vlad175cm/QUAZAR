mod common;

use chrono::{Duration, Local, Months, Utc};
use common::{dt, new_universe, reopen};
use quazar_core::{
    checklist_progress, DocType, Document, EventData, MissionData, MissionStage, Priority,
    ProjectStatus, Recurrence, RecurrenceFreq, Reminder, TaskCompletion, TaskData, TaskStatus,
    Universe,
};
use uuid::Uuid;

fn add_task(u: &mut Universe, title: &str, build: impl FnOnce(&mut TaskData)) -> Uuid {
    let mut doc = Document::new(DocType::Task, title);
    build(doc.task.as_mut().expect("task defaults"));
    let id = doc.id;
    u.upsert_doc(doc).unwrap();
    id
}

#[test]
fn complete_simple_task_and_subtasks() {
    let (_tmp, mut u) = new_universe();
    let id = u.create_doc(DocType::Task, "Simple task").unwrap();
    let mut doc = u.get(id).unwrap().clone();
    doc.body = "- [ ] first\n- [x] second\n- [X] third\nnot a task\n".into();
    u.upsert_doc(doc).unwrap();
    assert_eq!(checklist_progress(&u.get(id).unwrap().body), (2, 3));

    let result = u.complete_task(id).unwrap();
    assert_eq!(result, TaskCompletion::Done);
    let after = u.get(id).unwrap().clone();
    let task = after.task.as_ref().unwrap();
    assert_eq!(task.status, TaskStatus::Done);
    assert!(task.completed_at.is_some());
    assert_eq!(
        after.body,
        "- [ ] first\n- [x] second\n- [X] third\nnot a task\n"
    );
    let reloaded = reopen(&u);
    assert_eq!(
        reloaded.get(id).unwrap().task.as_ref().unwrap().status,
        TaskStatus::Done
    );
    assert_eq!(checklist_progress(&reloaded.get(id).unwrap().body), (2, 3));

    // Completing a done task stays Done and does not error.
    assert_eq!(u.complete_task(id).unwrap(), TaskCompletion::Done);
    // Completing a cancelled recurring task marks it Done without recurring.
    let cancelled = add_task(&mut u, "Cancelled", |task| {
        task.status = TaskStatus::Cancelled;
        task.due = Some(Utc::now() - Duration::days(3));
        task.recurrence = Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
    });
    assert_eq!(u.complete_task(cancelled).unwrap(), TaskCompletion::Done);
    let cancelled_after = u.get(cancelled).unwrap().clone();
    assert_eq!(
        cancelled_after.task.as_ref().unwrap().status,
        TaskStatus::Done
    );
    assert!(cancelled_after
        .task
        .as_ref()
        .unwrap()
        .completed_at
        .is_some());

    // Error cases.
    assert!(u.complete_task(Uuid::new_v4()).is_err());
    let note = u.create_doc(DocType::Note, "Not a task").unwrap();
    assert!(u.complete_task(note).is_err());
}

#[test]
fn recurring_daily_and_weekly_advance_and_shift_reminders() {
    let (_tmp, mut u) = new_universe();
    let now = Utc::now();

    // --- Daily ---
    let old_due = now - Duration::days(2) - Duration::hours(1);
    let old_scheduled = old_due.with_timezone(&Local).date_naive();
    let reminder_at = old_due - Duration::minutes(30);
    let daily = add_task(&mut u, "Daily habit", |task| {
        task.priority = Priority::High;
        task.due = Some(old_due);
        task.scheduled_date = Some(old_scheduled);
        task.recurrence = Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
        task.reminders.push(Reminder {
            at: reminder_at,
            message: Some("Time for habit".into()),
            fired: true,
        });
    });
    let before = Utc::now();
    let result = u.complete_task(daily).unwrap();
    let TaskCompletion::Recurred {
        next_due,
        next_scheduled,
    } = result
    else {
        panic!("expected Recurred");
    };
    let mut expected_due = old_due;
    while expected_due <= now {
        expected_due += Duration::days(1);
    }
    assert_eq!(next_due, Some(expected_due));
    assert!(next_due.unwrap() > now);
    let local_today = Local::now().date_naive();
    let mut expected_scheduled = old_scheduled;
    while expected_scheduled <= local_today {
        expected_scheduled += Duration::days(1);
    }
    assert_eq!(next_scheduled, Some(expected_scheduled));
    let after = u.get(daily).unwrap().clone();
    let task = after.task.as_ref().unwrap();
    assert_eq!(task.status, TaskStatus::Todo);
    assert_eq!(task.due, next_due);
    assert_eq!(task.scheduled_date, next_scheduled);
    assert_eq!(task.priority, Priority::High);
    let completed_at = task.completed_at.expect("completed_at set");
    assert!(completed_at >= before && completed_at <= Utc::now());
    let delta = expected_due - old_due;
    assert_eq!(task.reminders[0].at, reminder_at + delta);
    assert!(!task.reminders[0].fired);
    assert_eq!(task.reminders[0].message.as_deref(), Some("Time for habit"));
    assert_eq!(
        task.recurrence.as_ref().unwrap().freq,
        RecurrenceFreq::Daily
    );
    let reloaded = reopen(&u);
    assert_eq!(
        reloaded.get(daily).unwrap().task.as_ref().unwrap().due,
        next_due
    );

    // --- Weekly ---
    let old_due = now - Duration::days(10);
    let weekly = add_task(&mut u, "Weekly review", |task| {
        task.due = Some(old_due);
        task.scheduled_date = Some(old_due.date_naive());
        task.recurrence = Some(Recurrence::new(RecurrenceFreq::Weekly, 1, None));
        task.reminders.push(Reminder {
            at: old_due - Duration::hours(1),
            message: None,
            fired: true,
        });
    });
    let result = u.complete_task(weekly).unwrap();
    let TaskCompletion::Recurred {
        next_due,
        next_scheduled,
    } = result
    else {
        panic!("expected Recurred");
    };
    let mut expected_due = old_due;
    while expected_due <= now {
        expected_due += Duration::days(7);
    }
    assert_eq!(next_due, Some(expected_due));
    assert_eq!(next_scheduled, Some(expected_due.date_naive()));
    let task = u.get(weekly).unwrap().task.as_ref().unwrap();
    // 10 days ago + 14 days = 4 days in the future; reminder shifts 14 days.
    assert_eq!(next_due, Some(old_due + Duration::days(14)));
    assert_eq!(
        task.reminders[0].at,
        old_due - Duration::hours(1) + Duration::days(14)
    );
    assert!(!task.reminders[0].fired);
}

#[test]
fn recurring_monthly_yearly_and_until_handling() {
    let (_tmp, mut u) = new_universe();
    let now = Utc::now();
    let today = Local::now().date_naive();
    let far_until = Some(today + Duration::days(4000));

    // --- Monthly ---
    let old_due = now - Duration::days(40);
    let monthly = add_task(&mut u, "Monthly report", |task| {
        task.due = Some(old_due);
        task.recurrence = Some(Recurrence::new(RecurrenceFreq::Monthly, 1, far_until));
    });
    let result = u.complete_task(monthly).unwrap();
    let TaskCompletion::Recurred { next_due, .. } = result else {
        panic!("expected Recurred for monthly");
    };
    let mut expected = old_due;
    while expected <= now {
        expected = expected.checked_add_months(Months::new(1)).unwrap();
    }
    assert_eq!(next_due, Some(expected));
    assert!(next_due.unwrap() > now);
    assert_eq!(
        u.get(monthly).unwrap().task.as_ref().unwrap().status,
        TaskStatus::Todo
    );

    // --- Yearly ---
    let old_due = now - Duration::days(400);
    let yearly = add_task(&mut u, "Yearly review", |task| {
        task.due = Some(old_due);
        task.recurrence = Some(Recurrence::new(RecurrenceFreq::Yearly, 1, far_until));
    });
    let result = u.complete_task(yearly).unwrap();
    let TaskCompletion::Recurred { next_due, .. } = result else {
        panic!("expected Recurred for yearly");
    };
    let mut expected = old_due;
    while expected <= now {
        expected = expected.checked_add_months(Months::new(12)).unwrap();
    }
    assert_eq!(next_due, Some(expected));
    assert!(next_due.unwrap() > now);

    // --- Past until: mark done instead of recurring ---
    let old_due = now - Duration::days(5);
    let ended = add_task(&mut u, "Ended series", |task| {
        task.due = Some(old_due);
        task.recurrence = Some(Recurrence::new(
            RecurrenceFreq::Daily,
            1,
            Some(today - Duration::days(2)),
        ));
    });
    assert_eq!(u.complete_task(ended).unwrap(), TaskCompletion::Done);
    let ended_doc = u.get(ended).unwrap().clone();
    let ended_task = ended_doc.task.as_ref().unwrap();
    assert_eq!(ended_task.status, TaskStatus::Done);
    assert_eq!(ended_task.due, Some(old_due));
    assert!(ended_task.completed_at.is_some());

    // --- Future until: recurs normally ---
    let old_due = now - Duration::days(1);
    let active = add_task(&mut u, "Active series", |task| {
        task.due = Some(old_due);
        task.recurrence = Some(Recurrence::new(
            RecurrenceFreq::Daily,
            1,
            Some(today + Duration::days(10)),
        ));
    });
    let result = u.complete_task(active).unwrap();
    let TaskCompletion::Recurred { next_due, .. } = result else {
        panic!("expected Recurred within until");
    };
    assert!(next_due.unwrap() > now);
    assert!(next_due.unwrap().date_naive() <= today + Duration::days(10));

    // --- Recurrence without any date anchor schedules the next day ---
    let anchorless = add_task(&mut u, "No dates", |task| {
        task.recurrence = Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
    });
    let result = u.complete_task(anchorless).unwrap();
    match result {
        TaskCompletion::Recurred {
            next_due,
            next_scheduled,
        } => {
            assert!(next_due.is_none());
            assert_eq!(next_scheduled, Some(today + Duration::days(1)));
        }
        other => panic!("expected Recurred, got {other:?}"),
    }
}

#[test]
fn roll_over_recurring_handles_missed_and_ended_tasks() {
    let (_tmp, mut u) = new_universe();
    let now = dt(2026, 12, 26, 12, 0);

    let overdue = add_task(&mut u, "Overdue daily", |task| {
        task.due = Some(dt(2026, 12, 20, 9, 0));
        task.scheduled_date = Some(common::date(2026, 12, 20));
        task.recurrence = Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
        task.reminders.push(Reminder {
            at: dt(2026, 12, 20, 8, 0),
            message: Some("daily".into()),
            fired: true,
        });
    });
    let future = add_task(&mut u, "Future daily", |task| {
        task.due = Some(dt(2026, 12, 30, 9, 0));
        task.scheduled_date = Some(common::date(2026, 12, 30));
        task.recurrence = Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
    });
    let ended = add_task(&mut u, "Expired", |task| {
        task.due = Some(dt(2026, 12, 20, 9, 0));
        task.recurrence = Some(Recurrence::new(
            RecurrenceFreq::Daily,
            1,
            Some(common::date(2026, 12, 22)),
        ));
    });
    let plain_overdue = add_task(&mut u, "Plain overdue", |task| {
        task.due = Some(dt(2026, 12, 20, 9, 0));
    });

    let moved = u.roll_over_recurring(now).unwrap();
    assert_eq!(moved, 2);

    let doc = u.get(overdue).unwrap().clone();
    let task = doc.task.as_ref().unwrap();
    assert_eq!(task.status, TaskStatus::Todo);
    assert_eq!(task.due, Some(dt(2026, 12, 27, 9, 0)));
    assert_eq!(task.scheduled_date, Some(common::date(2026, 12, 27)));
    assert_eq!(task.reminders[0].at, dt(2026, 12, 27, 8, 0));
    assert!(!task.reminders[0].fired);
    assert!(task.completed_at.is_none());

    assert_eq!(
        u.get(future).unwrap().task.as_ref().unwrap().due,
        Some(dt(2026, 12, 30, 9, 0))
    );
    let ended_doc = u.get(ended).unwrap().clone();
    let ended_task = ended_doc.task.as_ref().unwrap();
    assert_eq!(ended_task.status, TaskStatus::Done);
    assert_eq!(ended_task.completed_at, Some(now));
    // Non-recurring tasks are never touched by rollover.
    let plain = u.get(plain_overdue).unwrap().clone();
    assert_eq!(plain.task.as_ref().unwrap().status, TaskStatus::Todo);
    assert_eq!(
        plain.task.as_ref().unwrap().due,
        Some(dt(2026, 12, 20, 9, 0))
    );

    // Idempotent on the second call.
    assert_eq!(u.roll_over_recurring(now).unwrap(), 0);

    let reloaded = reopen(&u);
    assert_eq!(
        reloaded.get(overdue).unwrap().task.as_ref().unwrap().due,
        Some(dt(2026, 12, 27, 9, 0))
    );
}

#[test]
fn tasks_for_date_overdue_sorting() {
    let (_tmp, mut u) = new_universe();
    let day = common::date(2030, 5, 15);

    let low = add_task(&mut u, "A low scheduled", |task| {
        task.priority = Priority::Low;
        task.scheduled_date = Some(day);
    });
    let high_later = add_task(&mut u, "B high later", |task| {
        task.priority = Priority::High;
        task.due = Some(dt(2030, 5, 15, 13, 0));
    });
    let high_earlier = add_task(&mut u, "C high earlier", |task| {
        task.priority = Priority::High;
        task.due = Some(dt(2030, 5, 15, 12, 0));
    });
    let _done = add_task(&mut u, "D done urgent", |task| {
        task.priority = Priority::Urgent;
        task.due = Some(dt(2030, 5, 15, 11, 0));
        task.status = TaskStatus::Done;
    });
    let urgent = add_task(&mut u, "E urgent open", |task| {
        task.priority = Priority::Urgent;
        task.status = TaskStatus::InProgress;
        task.due = Some(dt(2030, 5, 15, 11, 0));
    });
    let _other_day = add_task(&mut u, "F tomorrow", |task| {
        task.scheduled_date = Some(common::date(2030, 5, 16));
    });

    assert_eq!(
        u.tasks_for_date(day),
        vec![urgent, high_earlier, high_later, low]
    );

    let past = add_task(&mut u, "G yesterday", |task| {
        task.priority = Priority::Low;
        task.due = Some(dt(2030, 5, 14, 23, 0));
    });
    let now = dt(2030, 5, 15, 14, 0);
    assert_eq!(
        u.overdue_tasks(now),
        vec![past, urgent, high_earlier, high_later]
    );
    assert!(u.overdue_tasks(dt(2030, 5, 13, 0, 0)).is_empty());
}

#[test]
fn project_tasks_progress_and_completion() {
    let (_tmp, mut u) = new_universe();
    let project = u.create_doc(DocType::Project, "Project X").unwrap();
    let mut done_doc = Document::new(DocType::Task, "Done task");
    done_doc.project_id = Some(project);
    done_doc.task.as_mut().unwrap().status = TaskStatus::Done;
    let done = done_doc.id;
    u.upsert_doc(done_doc).unwrap();
    let mut open_doc = Document::new(DocType::Task, "Open task");
    open_doc.project_id = Some(project);
    open_doc.task.as_mut().unwrap().priority = Priority::High;
    let open = open_doc.id;
    u.upsert_doc(open_doc).unwrap();
    let mut cancelled_doc = Document::new(DocType::Task, "Cancelled task");
    cancelled_doc.project_id = Some(project);
    cancelled_doc.task.as_mut().unwrap().status = TaskStatus::Cancelled;
    let cancelled = cancelled_doc.id;
    u.upsert_doc(cancelled_doc).unwrap();
    let _unlinked = add_task(&mut u, "Unlinked", |task| {
        task.priority = Priority::Urgent;
    });

    let linked = u.tasks_for_project(project);
    assert_eq!(linked.len(), 3);
    assert_eq!(linked[0], open, "open tasks sort before done/cancelled");
    assert!(linked.contains(&done));
    assert!(linked.contains(&cancelled));
    assert_eq!(u.project_progress(project), (1, 3));
    assert_eq!(u.project_progress(Uuid::new_v4()), (0, 0));

    u.complete_project(project).unwrap();
    let doc = u.get(project).unwrap().clone();
    let project_data = doc.project.as_ref().unwrap();
    assert_eq!(project_data.status, ProjectStatus::Completed);
    assert!(project_data.completed_at.is_some());
    let reloaded = reopen(&u);
    assert_eq!(
        reloaded
            .get(project)
            .unwrap()
            .project
            .as_ref()
            .unwrap()
            .status,
        ProjectStatus::Completed
    );
    let note = u.create_doc(DocType::Note, "Not a project").unwrap();
    assert!(u.complete_project(note).is_err());
    assert!(u.complete_project(Uuid::new_v4()).is_err());
}

#[test]
fn mission_progress_helper() {
    let empty = MissionData::default();
    assert!((empty.progress() - 0.0).abs() < f32::EPSILON);
    assert_eq!(empty.progress_counts(), (0, 0));

    let mission = MissionData {
        stages: vec![
            MissionStage {
                title: "One".into(),
                done: true,
            },
            MissionStage {
                title: "Two".into(),
                done: false,
            },
            MissionStage {
                title: "Three".into(),
                done: true,
            },
            MissionStage {
                title: "Four".into(),
                done: false,
            },
        ],
        completed_at: None,
    };
    assert!((mission.progress() - 0.5).abs() < f32::EPSILON);
    assert_eq!(mission.progress_counts(), (2, 4));
}

#[test]
fn due_reminders_and_mark_fired() {
    let (_tmp, mut u) = new_universe();
    let now = dt(2026, 12, 26, 12, 0);

    let task_id = add_task(&mut u, "Task One", |task| {
        task.reminders = vec![
            Reminder {
                at: now - Duration::hours(1),
                message: Some("past".into()),
                fired: false,
            },
            Reminder {
                at: now + Duration::hours(1),
                message: Some("future".into()),
                fired: false,
            },
            Reminder {
                at: now - Duration::hours(2),
                message: None,
                fired: false,
            },
            Reminder {
                at: now - Duration::hours(3),
                message: Some("already fired".into()),
                fired: true,
            },
        ];
    });

    let mut event = Document::new(DocType::Event, "Event One");
    let event_data: &mut EventData = event.event.as_mut().unwrap();
    event_data.reminders = vec![
        Reminder {
            at: now - Duration::minutes(30),
            message: Some("event soon".into()),
            fired: false,
        },
        Reminder {
            at: now - Duration::minutes(10),
            message: Some("   ".into()),
            fired: false,
        },
    ];
    let event_id = event.id;
    u.upsert_doc(event).unwrap();
    let _note = u.create_doc(DocType::Note, "No reminders").unwrap();

    let due = u.due_reminders(now);
    assert_eq!(
        due,
        vec![
            (task_id, 2, "Task One".to_string()),
            (task_id, 0, "past".to_string()),
            (event_id, 0, "event soon".to_string()),
            (event_id, 1, "Event One".to_string()),
        ]
    );
    // Nothing due before the earliest reminder.
    assert!(u.due_reminders(dt(2026, 12, 26, 9, 0)).is_empty());

    u.mark_reminder_fired(task_id, 0).unwrap();
    let due_after = u.due_reminders(now);
    assert!(!due_after
        .iter()
        .any(|(id, idx, _)| *id == task_id && *idx == 0));
    assert_eq!(due_after.len(), 3);
    let reloaded = reopen(&u);
    assert!(
        reloaded
            .get(task_id)
            .unwrap()
            .task
            .as_ref()
            .unwrap()
            .reminders[0]
            .fired
    );

    assert!(u.mark_reminder_fired(task_id, 99).is_err());
    assert!(u.mark_reminder_fired(event_id, 99).is_err());
    let note = u
        .docs
        .iter()
        .find(|d| d.title == "No reminders")
        .unwrap()
        .id;
    assert!(u.mark_reminder_fired(note, 0).is_err());
    assert!(u.mark_reminder_fired(Uuid::new_v4(), 0).is_err());
}
