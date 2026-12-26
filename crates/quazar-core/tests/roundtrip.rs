use chrono::{NaiveDate, TimeZone, Utc};
use quazar_core::{
    from_markdown, from_markdown_with_fallback, to_markdown, AttachmentRef, DocType, Document,
    EventData, MissionData, MissionStage, Priority, ProjectData, ProjectStatus, Recurrence,
    RecurrenceFreq, Reminder, TaskData, TaskStatus, Universe,
};
use uuid::Uuid;

fn full_task_doc() -> Document {
    let mut doc = Document::new(DocType::Task, "Ship QUAZAR");
    doc.body =
        "# Ship QUAZAR\n\n- [ ] build\n- [x] design\n\nSee [[Rust]] and `[[code]]`.\n".into();
    doc.tags = vec!["work".into(), "rust".into()];
    doc.created_at = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
    doc.updated_at = Utc.with_ymd_and_hms(2026, 2, 3, 4, 5, 6).unwrap();
    doc.last_opened_at = Some(Utc.with_ymd_and_hms(2026, 2, 4, 5, 6, 7).unwrap());
    doc.project_id = Some(Uuid::from_u128(0x1111));
    doc.mission_id = Some(Uuid::from_u128(0x2222));
    doc.constellation_id = Some(Uuid::from_u128(0x3333));
    doc.daily_date = Some(NaiveDate::from_ymd_opt(2026, 2, 3).unwrap());
    doc.task = Some(TaskData {
        status: TaskStatus::InProgress,
        priority: Priority::Urgent,
        due: Some(Utc.with_ymd_and_hms(2026, 2, 10, 9, 30, 0).unwrap()),
        scheduled_date: Some(NaiveDate::from_ymd_opt(2026, 2, 5).unwrap()),
        parent_id: Some(Uuid::from_u128(0x4444)),
        recurrence: Some(Recurrence::new(
            RecurrenceFreq::Monthly,
            2,
            Some(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()),
        )),
        due_anchor: Some(
            NaiveDate::from_ymd_opt(2026, 1, 31)
                .unwrap()
                .and_hms_opt(9, 30, 0)
                .unwrap(),
        ),
        scheduled_anchor: Some(NaiveDate::from_ymd_opt(2026, 2, 5).unwrap()),
        reminders: vec![
            Reminder {
                at: Utc.with_ymd_and_hms(2026, 2, 10, 8, 0, 0).unwrap(),
                message: Some("Standup".into()),
                fired: false,
            },
            Reminder {
                at: Utc.with_ymd_and_hms(2026, 2, 9, 8, 0, 0).unwrap(),
                message: None,
                fired: true,
            },
        ],
        completed_at: Some(Utc.with_ymd_and_hms(2026, 2, 1, 10, 0, 0).unwrap()),
    });
    doc.attachments = vec![AttachmentRef {
        filename: "spec.pdf".into(),
        stored_name: "0123456789ab-spec.pdf".into(),
        sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
        size: 12345,
        mime: Some("application/pdf".into()),
    }];
    doc.pinned = true;
    doc.color = Some("#ffaa00".into());
    doc
}

fn full_event_doc() -> Document {
    let mut doc = Document::new(DocType::Event, "Launch party");
    doc.body = "Celebrate!\n".into();
    doc.tags = vec!["party".into()];
    doc.event = Some(EventData {
        start: Utc.with_ymd_and_hms(2026, 3, 1, 18, 0, 0).unwrap(),
        end: Utc.with_ymd_and_hms(2026, 3, 1, 21, 0, 0).unwrap(),
        all_day: false,
        location: Some("Observatory".into()),
        reminders: vec![Reminder {
            at: Utc.with_ymd_and_hms(2026, 3, 1, 17, 30, 0).unwrap(),
            message: Some("Leave now".into()),
            fired: false,
        }],
        recurrence: Some(Recurrence::new(RecurrenceFreq::Yearly, 1, None)),
    });
    doc
}

fn full_project_doc() -> Document {
    let mut doc = Document::new(DocType::Project, "Apollo");
    doc.body = "Project body\n".into();
    doc.project = Some(ProjectData {
        status: ProjectStatus::Completed,
        completed_at: Some(Utc.with_ymd_and_hms(2026, 4, 5, 6, 7, 8).unwrap()),
    });
    doc
}

fn full_mission_doc() -> Document {
    let mut doc = Document::new(DocType::Mission, "Reach orbit");
    doc.body = "Mission body\n".into();
    doc.mission = Some(MissionData {
        stages: vec![
            MissionStage {
                title: "Design".into(),
                done: true,
            },
            MissionStage {
                title: "Build".into(),
                done: false,
            },
        ],
        completed_at: None,
    });
    doc
}

#[test]
fn frontmatter_roundtrip_preserves_every_field() {
    for doc in [
        full_task_doc(),
        full_event_doc(),
        full_project_doc(),
        full_mission_doc(),
    ] {
        let markdown = to_markdown(&doc).unwrap();
        assert!(markdown.starts_with("---\n"));
        let parsed = from_markdown(&markdown).unwrap();
        assert_eq!(parsed, doc, "roundtrip changed document {}", doc.title);
    }
}

#[test]
fn roundtrip_all_doc_types_and_bodies() {
    let mut docs = Vec::new();
    for doc_type in DocType::ALL {
        let mut doc = Document::new(doc_type, "");
        assert_eq!(doc.title, doc_type.default_title());
        doc.title = format!("Sample {}", doc_type.label());
        doc.body = format!(
            "# {}\n\nBody with **bold**, `code`, [[Links]] and unicode — Привет 🌌\n\n---\n\nTrailing.\n",
            doc.title
        );
        doc.tags = vec!["a".into(), "b".into()];
        docs.push(doc);
    }
    for doc in &docs {
        let markdown = to_markdown(doc).unwrap();
        let parsed = from_markdown(&markdown).unwrap();
        assert_eq!(&parsed, doc);
        assert_eq!(parsed.doc_type, doc.doc_type);
    }
    // Every type got its structured defaults where applicable.
    assert!(docs
        .iter()
        .find(|d| d.doc_type == DocType::Task)
        .unwrap()
        .task
        .is_some());
    assert!(docs
        .iter()
        .find(|d| d.doc_type == DocType::Event)
        .unwrap()
        .event
        .is_some());
    assert!(docs
        .iter()
        .find(|d| d.doc_type == DocType::Project)
        .unwrap()
        .project
        .is_some());
    assert!(docs
        .iter()
        .find(|d| d.doc_type == DocType::Mission)
        .unwrap()
        .mission
        .is_some());
    assert!(docs
        .iter()
        .find(|d| d.doc_type == DocType::Note)
        .unwrap()
        .task
        .is_none());
}

#[test]
fn body_edge_cases_roundtrip_exactly() {
    for body in [
        "",
        "plain",
        "\nleading blank line",
        "\n\n\nmultiple leading",
        "---\nlooks like frontmatter\n---\n",
        "trailing spaces   \n\n",
        "Привет мир\n\tindented code?\n",
    ] {
        let mut doc = Document::new(DocType::Note, "Edge");
        doc.body = body.to_string();
        let markdown = to_markdown(&doc).unwrap();
        let parsed = from_markdown(&markdown).unwrap();
        assert_eq!(parsed.body, body, "body mismatch for {body:?}");
        assert_eq!(parsed, doc);
    }
}

#[test]
fn markdown_without_frontmatter_becomes_note_with_h1_or_fallback_title() {
    let doc = from_markdown("# Hello World\n\nSome text\n").unwrap();
    assert_eq!(doc.doc_type, DocType::Note);
    assert_eq!(doc.title, "Hello World");
    assert_eq!(doc.body, "# Hello World\n\nSome text\n");

    let doc = from_markdown_with_fallback("Just text\n", Some("my-file")).unwrap();
    assert_eq!(doc.title, "my-file");
    assert_eq!(doc.body, "Just text\n");

    let doc = from_markdown("Just text\n").unwrap();
    assert_eq!(doc.title, "Untitled note");
}

#[test]
fn lenient_frontmatter_parsing() {
    // Missing fields, unknown fields, `type` alias and string tags.
    let text = "---\n\
type: knowledge\n\
title: Imported\n\
tags: alpha, beta\n\
created: 2024-01-01\n\
unknown_field: 42\n\
---\n\
Body here\n";
    let doc = from_markdown(text).unwrap();
    assert_eq!(doc.doc_type, DocType::Knowledge);
    assert_eq!(doc.title, "Imported");
    assert_eq!(doc.tags, vec!["alpha".to_string(), "beta".to_string()]);
    assert_eq!(doc.body, "Body here\n");

    // Missing title falls back to the first H1 from the body.
    let text = "---\ndoc_type: note\n---\n\n# Derived Title\n\nText\n";
    let doc = from_markdown(text).unwrap();
    assert_eq!(doc.title, "Derived Title");
    assert_eq!(doc.body, "# Derived Title\n\nText\n");

    // Malformed YAML / unknown doc type are errors.
    assert!(from_markdown("---\nid: [broken\n---\n").is_err());
    assert!(from_markdown("---\ndoc_type: alien\n---\n").is_err());
}

#[test]
fn universe_persists_all_doc_types_across_reload() {
    let dir = tempfile::tempdir().unwrap();
    let mut u = Universe::create(&dir.path().join("u"), "Persist", "gargantua").unwrap();
    for doc_type in DocType::ALL {
        let mut doc = Document::new(doc_type, &format!("Doc {}", doc_type.label()));
        doc.body = format!("Body of {}\n\n[[Rust]]", doc_type.label());
        doc.tags = vec!["persist".into()];
        doc.pinned = doc_type == DocType::Note;
        if doc_type == DocType::Task {
            doc.task.as_mut().unwrap().priority = Priority::High;
            doc.task.as_mut().unwrap().due =
                Some(Utc.with_ymd_and_hms(2026, 5, 5, 9, 0, 0).unwrap());
        }
        u.upsert_doc(doc).unwrap();
    }
    let before = u.docs.clone();
    let reopened = Universe::open(&u.dir).unwrap();
    assert_eq!(reopened.docs.len(), DocType::ALL.len());
    for doc in &before {
        let loaded = reopened.get(doc.id).expect("doc reloaded");
        assert_eq!(loaded, doc);
    }
}
