//! Demo universe generator: a rich showcase with every document type.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use uuid::Uuid;

use crate::error::Result;
use crate::model::{
    DailyKind, DocType, Document, MissionData, MissionStage, Priority, Recurrence, RecurrenceFreq,
    Reminder, TaskStatus,
};
use crate::recurrence::{local_date, resolve_local};
use crate::universe::Universe;

/// Build a timed demo instant at the given local wall-clock time.
fn day_at(today: NaiveDate, offset_days: i64, hour: u32, minute: u32) -> DateTime<Utc> {
    let date = today + Duration::days(offset_days);
    let naive = date
        .and_hms_opt(hour, minute, 0)
        .expect("demo hour/minute are valid");
    resolve_local(naive)
}

/// Build an all-day boundary instant: UTC midnight of the calendar date.
fn utc_midnight(today: NaiveDate, offset_days: i64) -> DateTime<Utc> {
    let date = today + Duration::days(offset_days);
    date.and_hms_opt(0, 0, 0)
        .expect("midnight is valid")
        .and_utc()
}

fn tags(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

fn new_doc(
    doc_type: DocType,
    title: &str,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    build: impl FnOnce(&mut Document),
) -> Document {
    let mut doc = Document::new(doc_type, title);
    doc.created_at = created_at;
    doc.updated_at = updated_at;
    build(&mut doc);
    doc
}

fn add(u: &mut Universe, doc: Document, created: &mut usize) -> Result<Uuid> {
    let id = doc.id;
    u.upsert_doc(doc)?;
    *created += 1;
    Ok(id)
}

fn edit(u: &mut Universe, id: Uuid, change: impl FnOnce(&mut Document)) -> Result<()> {
    let mut doc = u
        .get(id)
        .cloned()
        .ok_or_else(|| crate::error::QuazarError::NotFound(format!("document {id}")))?;
    change(&mut doc);
    u.upsert_doc(doc)
}

/// Populate an empty universe with a showcase of ~36 documents covering every
/// document type, wikilinks, tasks with recurrences/reminders, events around
/// today, projects, a mission, daily documents, constellations and a generated
/// PNG attachment.
///
/// Returns the number of documents created (`0` when the universe already has
/// documents; seeding is skipped in that case).
pub fn seed_demo_universe(u: &mut Universe) -> Result<usize> {
    if !u.docs.is_empty() {
        return Ok(0);
    }
    let now = Utc::now();
    let today = local_date(now);
    let yesterday = today - Duration::days(1);
    let plan_title = format!("Plan — {}", today.format("%d %b %Y"));
    let mut created = 0usize;

    // --- Constellations ----------------------------------------------------
    let programming = u.create_constellation("Programming", "#6ea8fe")?;
    let personal = u.create_constellation("Personal", "#f4a261")?;
    let ideas = u.create_constellation("Ideas", "#b388ff")?;

    // --- Projects ----------------------------------------------------------
    let vl = new_doc(
        DocType::Project,
        "VLSWM",
        now - Duration::days(40),
        now - Duration::days(1),
        |doc| {
            doc.tags = tags(&["project", "wayland", "compositor"]);
            doc.constellation_id = Some(programming);
            doc.body = "# VLSWM\n\nA small Wayland compositor for the `vlswm` desktop.\n\n\
Goal: a fast, minimal tiling stack in [[Rust]].\n\n\
- Kernel-side foundation in [[QUAZAR]]\n- Design notes: [[Meeting Notes — Design Review]]\n- Reading: [[Reading List]]\n"
                .to_string();
        },
    );
    let vl = add(u, vl, &mut created)?;

    let quazar = new_doc(
        DocType::Project,
        "QUAZAR",
        now - Duration::days(30),
        now - Duration::hours(5),
        |doc| {
            doc.tags = tags(&["project", "quazar", "rust"]);
            doc.constellation_id = Some(programming);
            doc.body = "# QUAZAR\n\nAn immersive 3D personal knowledge base written in [[Rust]].\n\n\
Documents are stars, projects are planets and events are comets orbiting a black hole.\n\n\
- Start here: [[Welcome to QUAZAR]]\n- Concept notes: [[Ideas for QUAZAR]]\n- Physics inspo: [[Black Holes]]\n"
                .to_string();
        },
    );
    let quazar = add(u, quazar, &mut created)?;

    // --- Mission -----------------------------------------------------------
    let mission = new_doc(
        DocType::Mission,
        "Learn Rust",
        now - Duration::days(25),
        now - Duration::days(2),
        |doc| {
            doc.tags = tags(&["learning", "rust"]);
            doc.constellation_id = Some(programming);
            doc.mission = Some(MissionData {
                stages: vec![
                    MissionStage {
                        title: "Ownership, borrowing and lifetimes".into(),
                        done: true,
                    },
                    MissionStage {
                        title: "Traits, generics and iterators".into(),
                        done: true,
                    },
                    MissionStage {
                        title: "Error handling with Result".into(),
                        done: true,
                    },
                    MissionStage {
                        title: "Async Rust and tokio".into(),
                        done: false,
                    },
                    MissionStage {
                        title: "Ship a real project in Rust".into(),
                        done: false,
                    },
                ],
                completed_at: None,
            });
            doc.body = "# Learn Rust\n\nA mission to reach Rust fluency.\n\n\
Reference: [[Rust]]\n\nPractice project: [[QUAZAR]]\n\n- [x] Finish the book\n- [x] Build a small CLI\n- [ ] Write an async service\n"
                .to_string();
        },
    );
    let mission = add(u, mission, &mut created)?;

    let cosmos_mission = new_doc(
        DocType::Mission,
        "Explore the Cosmos",
        now - Duration::days(20),
        now - Duration::days(4),
        |doc| {
            doc.tags = tags(&["learning", "space"]);
            doc.constellation_id = Some(ideas);
            doc.mission = Some(MissionData {
                stages: vec![
                    MissionStage {
                        title: "Understand event horizons".into(),
                        done: true,
                    },
                    MissionStage {
                        title: "Learn gravitational lensing".into(),
                        done: false,
                    },
                    MissionStage {
                        title: "Read about accretion disks".into(),
                        done: false,
                    },
                ],
                completed_at: None,
            });
            doc.body = "Exploring astrophysics one note at a time.\n\nStart with [[Black Holes]] and [[Zettelkasten]].\n"
                .to_string();
        },
    );
    let cosmos_mission = add(u, cosmos_mission, &mut created)?;

    // --- Knowledge ---------------------------------------------------------
    let rust = new_doc(
        DocType::Knowledge,
        "Rust",
        now - Duration::days(28),
        now - Duration::hours(8),
        |doc| {
            doc.tags = tags(&["rust", "programming", "language"]);
            doc.constellation_id = Some(programming);
            doc.mission_id = Some(mission);
            doc.body = "# Rust\n\nA systems programming language focused on **safety**, speed and concurrency.\n\n\
## Core ideas\n\n- Ownership and borrowing\n- Zero-cost abstractions\n- Fearless concurrency\n\n\
## Links\n\n- Used by [[QUAZAR]] and [[VLSWM]]\n- Method: [[Zettelkasten]]\n- Related: [[Black Holes]]\n\n\
```rust\nfn main() {\n    println!(\"Hello, QUAZAR\");\n}\n```\n"
                .to_string();
        },
    );
    let _rust = add(u, rust, &mut created)?;

    let black_holes = new_doc(
        DocType::Knowledge,
        "Black Holes",
        now - Duration::days(18),
        now - Duration::days(3),
        |doc| {
            doc.tags = tags(&["space", "physics", "quazar"]);
            doc.constellation_id = Some(ideas);
            doc.mission_id = Some(cosmos_mission);
            doc.body = "# Black Holes\n\nA region of spacetime where gravity is so strong that nothing can escape.\n\n\
Gargantua in *Interstellar* is the visual inspiration for [[QUAZAR]].\n\n\
- Event horizon\n- Photon ring\n- Accretion disk with Doppler asymmetry\n\n\
See also [[Rust]] and [[Zettelkasten]].\n"
                .to_string();
        },
    );
    let _black_holes = add(u, black_holes, &mut created)?;

    let zettel = new_doc(
        DocType::Knowledge,
        "Zettelkasten",
        now - Duration::days(14),
        now - Duration::days(2),
        |doc| {
            doc.tags = tags(&["notes", "method"]);
            doc.constellation_id = Some(ideas);
            doc.body = "# Zettelkasten\n\nA note-taking method built on small, densely linked notes.\n\n\
QUAZAR applies it with `[[wikilinks]]` between notes such as [[Rust]], [[Markdown Syntax]] and [[Welcome to QUAZAR]].\n"
                .to_string();
        },
    );
    let _zettel = add(u, zettel, &mut created)?;

    let markdown_syntax = new_doc(
        DocType::Knowledge,
        "Markdown Syntax",
        now - Duration::days(12),
        now - Duration::days(2),
        |doc| {
            doc.tags = tags(&["markdown", "reference"]);
            doc.constellation_id = Some(programming);
            doc.body = "# Markdown Syntax\n\nQUAZAR documents are Markdown with YAML frontmatter.\n\n\
## Code fences\n\nLinks inside code are ignored, e.g. `[[Rust]]` and:\n\n\
```markdown\nSee [[Rust]] for details.\n```\n\n\
## Tables\n\n| Feature | Syntax |\n| --- | --- |\n| Bold | `**text**` |\n| Link | `[text](url)` |\n\n\
## Tasks\n\n- [x] Learn headings\n- [ ] Try the preview\n\n\
Real link: [[Zettelkasten]].\n"
                .to_string();
        },
    );
    let _markdown_syntax = add(u, markdown_syntax, &mut created)?;

    // --- Notes -------------------------------------------------------------
    let welcome = new_doc(
        DocType::Note,
        "Welcome to QUAZAR",
        now - Duration::days(29),
        now - Duration::hours(2),
        |doc| {
            doc.tags = tags(&["quazar", "start"]);
            doc.constellation_id = Some(ideas);
            doc.pinned = true;
            doc.color = Some("#ffcc66".to_string());
            doc.body = "# Welcome to QUAZAR\n\nThis is your personal universe: a file-first knowledge base orbiting a black hole.\n\n\
## Start exploring\n\n- Project: [[QUAZAR]]\n- Language: [[Rust]]\n- Method: [[Zettelkasten]]\n- Inspiration: [[Black Holes]]\n\n\
> Click a star to open its document. Rename a note and every wikilink follows.\n\n\
- [x] Create a universe\n- [x] Seed the demo\n- [ ] Write your first note\n"
                .to_string();
        },
    );
    let _welcome = add(u, welcome, &mut created)?;

    let quazar_ideas = new_doc(
        DocType::Note,
        "Ideas for QUAZAR",
        now - Duration::days(9),
        now - Duration::days(1),
        |doc| {
            doc.tags = tags(&["ideas", "quazar"]);
            doc.constellation_id = Some(ideas);
            doc.body = "# Ideas for QUAZAR\n\n- Constellations as glowing clusters\n- Comets for events\n- Supernova when a [[QUAZAR]] project completes\n- Backlinks panel next to [[VLSWM]] tasks\n"
                .to_string();
        },
    );
    let _quazar_ideas = add(u, quazar_ideas, &mut created)?;

    let meeting = new_doc(
        DocType::Note,
        "Meeting Notes — Design Review",
        now - Duration::days(2),
        now - Duration::days(1),
        |doc| {
            doc.tags = tags(&["meeting", "design"]);
            doc.constellation_id = Some(programming);
            doc.body = "# Meeting Notes — Design Review\n\nAttendees: design + engineering.\n\n\
## Decisions\n\n- Keep the black hole as the only permanent UI element\n- [[QUAZAR]] editor opens as a floating glass window\n- [[VLSWM]] compositor work continues in parallel\n\n## Follow-ups\n\n- [ ] Sketch radial menu states\n- [x] Pick amber palette\n"
                .to_string();
        },
    );
    let _meeting = add(u, meeting, &mut created)?;

    let gratitude = new_doc(
        DocType::Note,
        "Gratitude — December",
        now - Duration::days(6),
        now - Duration::days(6),
        |doc| {
            doc.tags = tags(&["personal", "gratitude"]);
            doc.constellation_id = Some(personal);
            doc.body = "# Gratitude — December\n\n- Quiet mornings with coffee\n- A working compiler\n- Time to build [[QUAZAR]]\n"
                .to_string();
        },
    );
    let _gratitude = add(u, gratitude, &mut created)?;

    // --- Lists -------------------------------------------------------------
    let reading_list = new_doc(
        DocType::List,
        "Reading List",
        now - Duration::days(16),
        now - Duration::days(2),
        |doc| {
            doc.tags = tags(&["books", "reading"]);
            doc.constellation_id = Some(personal);
            doc.body = "# Reading List\n\n| Title | Author | Status |\n| --- | --- | --- |\n\
| The Rust Programming Language | Klabnik & Nichols | Reading |\n\
| Designing Data-Intensive Applications | Kleppmann | Done |\n\
| The Black Hole War | Susskind | Next |\n\nRelated: [[Rust]], [[Black Holes]].\n"
                .to_string();
        },
    );
    let _reading_list = add(u, reading_list, &mut created)?;

    let groceries = new_doc(
        DocType::List,
        "Weekly Groceries",
        now - Duration::days(1),
        now - Duration::hours(6),
        |doc| {
            doc.tags = tags(&["personal", "shopping"]);
            doc.constellation_id = Some(personal);
            doc.body = "# Weekly Groceries\n\n- [x] Coffee beans\n- [ ] Oat milk\n- [ ] Sourdough bread\n- [ ] Blueberries\n- [ ] Dark chocolate\n"
                .to_string();
        },
    );
    let _groceries = add(u, groceries, &mut created)?;

    // --- Tasks: VLSWM (5) --------------------------------------------------
    let vl_t1 = new_doc(
        DocType::Task,
        "Design compositor layout",
        now - Duration::days(12),
        now - Duration::days(2),
        |doc| {
            doc.project_id = Some(vl);
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["vlswm", "design"]);
            doc.body =
                "- [x] Collect window rules\n- [x] Sketch tiling grid\n- [x] Review with team\n"
                    .to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.status = TaskStatus::Done;
            task.priority = Priority::High;
            task.due = Some(day_at(today, -2, 17, 0));
            task.scheduled_date = Some(today - Duration::days(4));
            task.completed_at = Some(day_at(today, -2, 15, 30));
        },
    );
    let _vl_t1 = add(u, vl_t1, &mut created)?;

    let vl_t2 = new_doc(
        DocType::Task,
        "Implement workspace switcher",
        now - Duration::days(5),
        now - Duration::hours(3),
        |doc| {
            doc.project_id = Some(vl);
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["vlswm", "code"]);
            doc.body = "- [x] Parse keybindings\n- [x] Animate workspace slide\n- [ ] Handle multi-monitor edge cases\n".to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.status = TaskStatus::InProgress;
            task.priority = Priority::High;
            task.scheduled_date = Some(today);
            task.due = Some(day_at(today, 2, 18, 0));
        },
    );
    let _vl_t2 = add(u, vl_t2, &mut created)?;

    let vl_t3 = new_doc(
        DocType::Task,
        "Write IPC protocol docs",
        now - Duration::days(3),
        now - Duration::hours(1),
        |doc| {
            doc.project_id = Some(vl);
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["vlswm", "docs"]);
            doc.body = "- [ ] Document socket messages\n- [ ] Add sequence diagrams\n- [ ] Publish in [[VLSWM]]\n".to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.priority = Priority::Medium;
            task.scheduled_date = Some(today + Duration::days(1));
            task.due = Some(day_at(today, 5, 12, 0));
            task.reminders.push(Reminder {
                at: now + Duration::hours(3),
                message: Some("Review IPC protocol draft".into()),
                fired: false,
            });
        },
    );
    let _vl_t3 = add(u, vl_t3, &mut created)?;

    let vl_t4 = new_doc(
        DocType::Task,
        "Polish animations",
        now - Duration::days(2),
        now - Duration::hours(4),
        |doc| {
            doc.project_id = Some(vl);
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["vlswm", "ui"]);
            doc.body = "- [ ] Ease workspace transitions\n- [ ] Tune spring damping\n".to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.priority = Priority::Low;
            task.scheduled_date = Some(today + Duration::days(3));
            task.due = Some(day_at(today, 7, 10, 0));
            task.recurrence = Some(Recurrence::new(RecurrenceFreq::Weekly, 1, None));
        },
    );
    let _vl_t4 = add(u, vl_t4, &mut created)?;

    let vl_t5 = new_doc(
        DocType::Task,
        "Release VLSWM 0.1",
        now - Duration::days(1),
        now - Duration::hours(2),
        |doc| {
            doc.project_id = Some(vl);
            doc.mission_id = Some(mission);
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["vlswm", "release"]);
            doc.body = "- [ ] Tag the release\n- [ ] Write changelog\n- [ ] Announce to friends\n"
                .to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.priority = Priority::High;
            task.due = Some(day_at(today, 10, 16, 0));
        },
    );
    let _vl_t5 = add(u, vl_t5, &mut created)?;

    // --- Tasks: QUAZAR (4) -------------------------------------------------
    let q_t1 = new_doc(
        DocType::Task,
        "Implement core data layer",
        now - Duration::days(10),
        now - Duration::days(1),
        |doc| {
            doc.project_id = Some(quazar);
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["quazar", "core", "rust"]);
            doc.body = "- [x] Markdown + frontmatter\n- [x] SQLite FTS5 index\n- [x] Backups and restore\n".to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.status = TaskStatus::Done;
            task.priority = Priority::High;
            task.due = Some(day_at(today, -1, 18, 0));
            task.scheduled_date = Some(today - Duration::days(3));
            task.completed_at = Some(day_at(today, -1, 17, 0));
        },
    );
    let _q_t1 = add(u, q_t1, &mut created)?;

    let q_t2 = new_doc(
        DocType::Task,
        "Draw black hole shader",
        now - Duration::days(4),
        now - Duration::hours(1),
        |doc| {
            doc.project_id = Some(quazar);
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["quazar", "shader", "wgpu"]);
            doc.body = "- [x] Photon ring\n- [ ] Accretion disk turbulence\n- [ ] Bloom pass\n\nInspired by [[Black Holes]].\n".to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.status = TaskStatus::InProgress;
            task.priority = Priority::Urgent;
            task.scheduled_date = Some(today);
            task.due = Some(day_at(today, 1, 16, 0));
        },
    );
    let _q_t2 = add(u, q_t2, &mut created)?;

    let q_t3 = new_doc(
        DocType::Task,
        "Build radial menu",
        now - Duration::days(3),
        now - Duration::hours(7),
        |doc| {
            doc.project_id = Some(quazar);
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["quazar", "ui"]);
            doc.body = "Menu entries: New Note, New Journal, New Plan, New Task, New Event, Calendar, Search, Missions, Projects, Universes, Settings.\n\nSpec: [[Ideas for QUAZAR]].\n".to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.priority = Priority::Medium;
            task.scheduled_date = Some(today);
            task.due = Some(day_at(today, 4, 12, 0));
        },
    );
    let _q_t3 = add(u, q_t3, &mut created)?;

    let q_t4 = new_doc(
        DocType::Task,
        "Generate ambient audio",
        now - Duration::days(2),
        now - Duration::days(2),
        |doc| {
            doc.project_id = Some(quazar);
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["quazar", "audio"]);
            doc.body = "- [ ] Compose two ambient loops\n- [ ] Synthesize SFX\n- [ ] Balance master volume\n".to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.priority = Priority::Low;
            task.scheduled_date = Some(today + Duration::days(2));
            task.due = Some(day_at(today, 6, 18, 0));
        },
    );
    let _q_t4 = add(u, q_t4, &mut created)?;

    // --- Tasks: personal + recurrences (4) ---------------------------------
    let morning = new_doc(
        DocType::Task,
        "Morning review",
        now - Duration::days(7),
        now,
        |doc| {
            doc.constellation_id = Some(personal);
            doc.tags = tags(&["routine", "daily"]);
            doc.body = format!(
                "- [ ] Review [[{plan_title}]]\n- [ ] Check [[Weekly Groceries]]\n- [ ] Read a page of [[Rust]]\n"
            );
            let task = doc.task.as_mut().expect("task defaults");
            task.priority = Priority::Medium;
            task.scheduled_date = Some(today);
            task.due = Some(day_at(today, 0, 12, 0));
            task.recurrence = Some(Recurrence::new(RecurrenceFreq::Daily, 1, None));
            task.reminders.push(Reminder {
                at: now + Duration::hours(2),
                message: Some("Start your morning review".into()),
                fired: false,
            });
        },
    );
    let _morning = add(u, morning, &mut created)?;

    let weekly_planning = new_doc(
        DocType::Task,
        "Weekly planning",
        now - Duration::days(8),
        now - Duration::days(1),
        |doc| {
            doc.constellation_id = Some(personal);
            doc.tags = tags(&["routine", "weekly"]);
            doc.body = "Pick three priorities for the week.\n\n- Review [[Reading List]]\n- Check projects [[QUAZAR]] and [[VLSWM]]\n".to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.priority = Priority::High;
            task.scheduled_date = Some(today);
            task.due = Some(day_at(today, 3, 17, 0));
            task.recurrence = Some(Recurrence::new(RecurrenceFreq::Weekly, 1, None));
            task.reminders.push(Reminder {
                at: day_at(today, 3, 16, 30),
                message: Some("Plan next week".into()),
                fired: false,
            });
        },
    );
    let _weekly_planning = add(u, weekly_planning, &mut created)?;

    let finance = new_doc(
        DocType::Task,
        "Monthly finance check",
        now - Duration::days(15),
        now - Duration::days(5),
        |doc| {
            doc.constellation_id = Some(personal);
            doc.tags = tags(&["routine", "finance"]);
            doc.body =
                "- [ ] Categorize expenses\n- [ ] Review subscriptions\n- [ ] Move savings\n"
                    .to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.priority = Priority::Medium;
            task.scheduled_date = Some(today + Duration::days(5));
            task.due = Some(day_at(today, 5, 18, 0));
            task.recurrence = Some(Recurrence::new(RecurrenceFreq::Monthly, 1, None));
        },
    );
    let _finance = add(u, finance, &mut created)?;

    let health = new_doc(
        DocType::Task,
        "Annual health check",
        now - Duration::days(30),
        now - Duration::days(10),
        |doc| {
            doc.constellation_id = Some(personal);
            doc.tags = tags(&["health", "yearly"]);
            doc.body = "- [ ] Book appointment\n- [ ] Prepare questions\n".to_string();
            let task = doc.task.as_mut().expect("task defaults");
            task.priority = Priority::Low;
            task.scheduled_date = Some(today + Duration::days(12));
            task.due = Some(day_at(today, 12, 10, 0));
            task.recurrence = Some(Recurrence::new(RecurrenceFreq::Yearly, 1, None));
        },
    );
    let _health = add(u, health, &mut created)?;

    // --- Events (5) --------------------------------------------------------
    let review = new_doc(
        DocType::Event,
        "Design Review",
        now - Duration::days(2),
        now - Duration::days(2),
        |doc| {
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["meeting"]);
            doc.body = "Walk through the latest QUAZAR designs.\n\nNotes: [[Meeting Notes — Design Review]]\n".to_string();
            let event = doc.event.as_mut().expect("event defaults");
            event.start = day_at(today, 0, 12, 0);
            event.end = day_at(today, 0, 13, 30);
            event.location = Some("Observatory Room".into());
            event.reminders.push(Reminder {
                at: day_at(today, 0, 11, 30),
                message: Some("Design Review starts in 30 minutes".into()),
                fired: true,
            });
        },
    );
    let _review = add(u, review, &mut created)?;

    let standup = new_doc(
        DocType::Event,
        "Team Standup",
        now - Duration::days(10),
        now - Duration::days(1),
        |doc| {
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["meeting", "routine"]);
            doc.body = "Weekly sync with the team.\n\nSee [[VLSWM]] and [[QUAZAR]].\n".to_string();
            let event = doc.event.as_mut().expect("event defaults");
            event.start = day_at(today, 1, 12, 0);
            event.end = day_at(today, 1, 12, 30);
            event.location = Some("Hangout".into());
            event.recurrence = Some(Recurrence::new(
                RecurrenceFreq::Weekly,
                1,
                Some(today + Duration::days(60)),
            ));
            event.reminders.push(Reminder {
                at: day_at(today, 1, 9, 45),
                message: Some("Standup in 15 minutes".into()),
                fired: false,
            });
        },
    );
    let _standup = add(u, standup, &mut created)?;

    let focus = new_doc(
        DocType::Event,
        "Focus Block",
        now - Duration::days(7),
        now - Duration::days(7),
        |doc| {
            doc.constellation_id = Some(personal);
            doc.tags = tags(&["focus", "routine"]);
            doc.body = "Deep work on [[QUAZAR]].\n".to_string();
            let event = doc.event.as_mut().expect("event defaults");
            event.start = day_at(today, 0, 12, 0);
            event.end = day_at(today, 0, 14, 0);
            event.recurrence = Some(Recurrence::new(
                RecurrenceFreq::Daily,
                1,
                Some(today + Duration::days(14)),
            ));
        },
    );
    let _focus = add(u, focus, &mut created)?;

    let launch = new_doc(
        DocType::Event,
        "QUAZAR Launch Day",
        now - Duration::days(5),
        now - Duration::days(2),
        |doc| {
            doc.constellation_id = Some(ideas);
            doc.tags = tags(&["quazar", "milestone"]);
            doc.body = "Celebrate shipping [[QUAZAR]]! See [[Welcome to QUAZAR]].\n".to_string();
            let event = doc.event.as_mut().expect("event defaults");
            event.start = utc_midnight(today, 0);
            event.end = utc_midnight(today, 2);
            event.all_day = true;
            event.location = Some("Everywhere".into());
        },
    );
    let _launch = add(u, launch, &mut created)?;

    let hack_night = new_doc(
        DocType::Event,
        "Past Hack Night",
        now - Duration::days(8),
        now - Duration::days(8),
        |doc| {
            doc.constellation_id = Some(programming);
            doc.tags = tags(&["community", "rust"]);
            doc.body = "Late-night coding with friends.\n\nWe prototyped [[Rust]] tooling and sketched [[QUAZAR]].\n".to_string();
            let event = doc.event.as_mut().expect("event defaults");
            event.start = day_at(today, -5, 12, 0);
            event.end = day_at(today, -5, 14, 0);
            event.location = Some("Makerspace".into());
        },
    );
    let _hack_night = add(u, hack_night, &mut created)?;

    // --- Daily docs: Journal, Plan (today) and Diary (yesterday) -----------
    let journal = u.ensure_daily_doc(today, DailyKind::Journal)?;
    created += 1;
    edit(u, journal, |doc| {
        doc.constellation_id = Some(personal);
        doc.tags = tags(&["journal"]);
        doc.body = "# Morning pages\n\nWoke up curious about [[Black Holes]] and finished a chapter of [[Rust]].\n\n\
Today I want to make progress on [[QUAZAR]].\n\nGrateful for: [[Gratitude — December]].\n\n- [ ] Morning review\n- [ ] Deep work block\n- [ ] Evening walk\n".to_string();
    })?;

    let plan = u.ensure_daily_doc(today, DailyKind::Plan)?;
    created += 1;
    edit(u, plan, |doc| {
        doc.constellation_id = Some(personal);
        doc.tags = tags(&["plan"]);
        doc.body = "# Plan\n\n## Top priorities\n\n1. [[Implement workspace switcher]] for [[VLSWM]]\n2. [[Draw black hole shader]] for [[QUAZAR]]\n3. [[Morning review]]\n\n## Schedule\n\n- 09:00 Focus block\n- 14:00 [[Design Review]]\n\n- [ ] Finish shader prototype\n- [ ] Write journal entry\n- [ ] Read [[Zettelkasten]]\n".to_string();
    })?;

    let diary_title = format!("Diary — {}", yesterday.format("%d %b %Y"));
    let diary = new_doc(
        DocType::Diary,
        &diary_title,
        day_at(today, -1, 21, 30),
        day_at(today, -1, 21, 30),
        |doc| {
            doc.daily_date = Some(yesterday);
            doc.constellation_id = Some(personal);
            doc.tags = tags(&["diary"]);
            doc.body = "A calm day. Walked by the river, read about [[Rust]] and sketched ideas for [[QUAZAR]].\n".to_string();
        },
    );
    let _diary = add(u, diary, &mut created)?;

    // --- Attachment document ----------------------------------------------
    let mockup = new_doc(
        DocType::AttachmentDoc,
        "QUAZAR Design Mockup",
        now - Duration::days(2),
        now - Duration::days(2),
        |doc| {
            doc.constellation_id = Some(ideas);
            doc.tags = tags(&["quazar", "design"]);
            doc.body = "Mockup of the singularity view.\n\n![[quazar-mockup.png]]\n\nSee [[QUAZAR]] and [[Black Holes]].\n".to_string();
        },
    );
    let mockup_id = add(u, mockup, &mut created)?;
    let png = tiny_png(64, 40);
    u.add_attachment_bytes(mockup_id, "quazar-mockup.png", &png)?;

    Ok(created)
}

// ---------------------------------------------------------------------------
// Tiny PNG generator (no external crates)
// ---------------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&crc_input);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    out
}

/// Generate a small RGBA PNG (amber accretion glow around a dark shadow).
fn tiny_png(width: u32, height: u32) -> Vec<u8> {
    let header = png_chunk(b"IHDR", &{
        let mut h = Vec::with_capacity(13);
        h.extend_from_slice(&width.to_be_bytes());
        h.extend_from_slice(&height.to_be_bytes());
        h.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, no interlace
        h
    });

    let mut raw = Vec::with_capacity(((width as usize) * 4 + 1) * height as usize);
    let cx = (width as f32 - 1.0) / 2.0;
    let cy = (height as f32 - 1.0) / 2.0;
    let radius = (width as f32).min(height as f32) * 0.5;
    for y in 0..height {
        raw.push(0); // filter type 0 (None)
        for x in 0..width {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt() / radius.max(1.0);
            let (r, g, b) = if dist < 0.22 {
                (4u8, 4u8, 8u8)
            } else {
                let glow = (1.0 - (dist - 0.45).abs() * 2.0).clamp(0.0, 1.0);
                (
                    (40.0 + 210.0 * glow).min(255.0) as u8,
                    (20.0 + 140.0 * glow).min(255.0) as u8,
                    (10.0 + 50.0 * glow).min(255.0) as u8,
                )
            };
            raw.extend_from_slice(&[r, g, b, 255]);
        }
    }

    // zlib stream using a single uncompressed deflate block (raw < 64 KiB).
    let len = raw.len() as u16;
    let mut zlib = Vec::with_capacity(raw.len() + 16);
    zlib.extend_from_slice(&[0x78, 0x01, 0x01]);
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let idat = png_chunk(b"IDAT", &zlib);
    let iend = png_chunk(b"IEND", &[]);

    let mut png = Vec::with_capacity(8 + header.len() + idat.len() + iend.len());
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    png.extend_from_slice(&header);
    png.extend_from_slice(&idat);
    png.extend_from_slice(&iend);
    png
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_png_is_valid_structure() {
        let png = tiny_png(32, 20);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        // PNG files are always at least 67 bytes and this one is larger.
        assert!(png.len() > 100);
    }
}
