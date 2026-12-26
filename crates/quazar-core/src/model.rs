//! Data model for QUAZAR documents, metadata and query results.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{QuazarError, Result};

/// All document types supported by QUAZAR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocType {
    Note,
    Journal,
    Diary,
    Event,
    Task,
    Plan,
    Project,
    Mission,
    Knowledge,
    List,
    AttachmentDoc,
}

impl DocType {
    /// Every document type, in a stable order (used by menus and pickers).
    pub const ALL: [DocType; 11] = [
        DocType::Note,
        DocType::Journal,
        DocType::Diary,
        DocType::Event,
        DocType::Task,
        DocType::Plan,
        DocType::Project,
        DocType::Mission,
        DocType::Knowledge,
        DocType::List,
        DocType::AttachmentDoc,
    ];

    /// Snake-case identifier used in frontmatter and the SQLite index.
    pub fn as_str(self) -> &'static str {
        match self {
            DocType::Note => "note",
            DocType::Journal => "journal",
            DocType::Diary => "diary",
            DocType::Event => "event",
            DocType::Task => "task",
            DocType::Plan => "plan",
            DocType::Project => "project",
            DocType::Mission => "mission",
            DocType::Knowledge => "knowledge",
            DocType::List => "list",
            DocType::AttachmentDoc => "attachment_doc",
        }
    }

    /// Human-readable English label for UI use.
    pub fn label(self) -> &'static str {
        match self {
            DocType::Note => "Note",
            DocType::Journal => "Journal",
            DocType::Diary => "Diary",
            DocType::Event => "Event",
            DocType::Task => "Task",
            DocType::Plan => "Plan",
            DocType::Project => "Project",
            DocType::Mission => "Mission",
            DocType::Knowledge => "Knowledge",
            DocType::List => "List",
            DocType::AttachmentDoc => "Attachment",
        }
    }

    /// Default title used when a document is created with an empty title.
    pub fn default_title(self) -> &'static str {
        match self {
            DocType::Note => "Untitled note",
            DocType::Journal => "Untitled journal",
            DocType::Diary => "Untitled diary",
            DocType::Event => "Untitled event",
            DocType::Task => "Untitled task",
            DocType::Plan => "Untitled plan",
            DocType::Project => "Untitled project",
            DocType::Mission => "Untitled mission",
            DocType::Knowledge => "Untitled knowledge",
            DocType::List => "Untitled list",
            DocType::AttachmentDoc => "Untitled attachments",
        }
    }
}

impl fmt::Display for DocType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DocType {
    type Err = QuazarError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim() {
            "note" => Ok(DocType::Note),
            "journal" => Ok(DocType::Journal),
            "diary" => Ok(DocType::Diary),
            "event" => Ok(DocType::Event),
            "task" => Ok(DocType::Task),
            "plan" => Ok(DocType::Plan),
            "project" => Ok(DocType::Project),
            "mission" => Ok(DocType::Mission),
            "knowledge" => Ok(DocType::Knowledge),
            "list" => Ok(DocType::List),
            "attachment_doc" => Ok(DocType::AttachmentDoc),
            other => Err(QuazarError::InvalidInput(format!(
                "unknown document type: {other}"
            ))),
        }
    }
}

/// Task lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Todo,
    InProgress,
    Done,
    Cancelled,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Todo => "todo",
            TaskStatus::InProgress => "in_progress",
            TaskStatus::Done => "done",
            TaskStatus::Cancelled => "cancelled",
        }
    }

    /// True when the task is still actionable (todo or in progress).
    pub fn is_open(self) -> bool {
        matches!(self, TaskStatus::Todo | TaskStatus::InProgress)
    }
}

impl fmt::Display for TaskStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TaskStatus {
    type Err = QuazarError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim() {
            "todo" => Ok(TaskStatus::Todo),
            "in_progress" => Ok(TaskStatus::InProgress),
            "done" => Ok(TaskStatus::Done),
            "cancelled" => Ok(TaskStatus::Cancelled),
            other => Err(QuazarError::InvalidInput(format!(
                "unknown task status: {other}"
            ))),
        }
    }
}

/// Task priority. Ordered from lowest (`None`) to highest (`Urgent`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    #[default]
    None,
    Low,
    Medium,
    High,
    Urgent,
}

impl Priority {
    pub fn as_str(self) -> &'static str {
        match self {
            Priority::None => "none",
            Priority::Low => "low",
            Priority::Medium => "medium",
            Priority::High => "high",
            Priority::Urgent => "urgent",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Priority::None => "None",
            Priority::Low => "Low",
            Priority::Medium => "Medium",
            Priority::High => "High",
            Priority::Urgent => "Urgent",
        }
    }
}

impl fmt::Display for Priority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Priority {
    type Err = QuazarError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim() {
            "none" => Ok(Priority::None),
            "low" => Ok(Priority::Low),
            "medium" => Ok(Priority::Medium),
            "high" => Ok(Priority::High),
            "urgent" => Ok(Priority::Urgent),
            other => Err(QuazarError::InvalidInput(format!(
                "unknown priority: {other}"
            ))),
        }
    }
}

/// Project status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatus {
    #[default]
    Active,
    Completed,
}

impl ProjectStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectStatus::Active => "active",
            ProjectStatus::Completed => "completed",
        }
    }
}

impl fmt::Display for ProjectStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Recurrence frequency for tasks and events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecurrenceFreq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl RecurrenceFreq {
    pub fn as_str(self) -> &'static str {
        match self {
            RecurrenceFreq::Daily => "daily",
            RecurrenceFreq::Weekly => "weekly",
            RecurrenceFreq::Monthly => "monthly",
            RecurrenceFreq::Yearly => "yearly",
        }
    }
}

impl fmt::Display for RecurrenceFreq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Recurrence rule shared by tasks and events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recurrence {
    pub freq: RecurrenceFreq,
    /// Repeat interval in units of `freq`; values below 1 are treated as 1.
    #[serde(default = "default_interval")]
    pub interval: u32,
    /// Last date (inclusive) on which the series may occur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<NaiveDate>,
    /// Legacy cache kept only for serde compatibility with earlier vault
    /// files. The core ignores it and recomputes recurring event reminder
    /// offsets dynamically from each reminder's current `at` value; new
    /// writes leave it empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminder_offsets: Vec<Option<i64>>,
}

fn default_interval() -> u32 {
    1
}

impl Recurrence {
    pub fn new(freq: RecurrenceFreq, interval: u32, until: Option<NaiveDate>) -> Self {
        Self {
            freq,
            interval: interval.max(1),
            until,
            reminder_offsets: Vec::new(),
        }
    }

    /// Effective interval, clamped to at least 1.
    pub fn step(&self) -> u32 {
        self.interval.max(1)
    }
}

/// A reminder attached to a task or an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub fired: bool,
}

/// Structured task metadata stored in frontmatter.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskData {
    pub status: TaskStatus,
    pub priority: Priority,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<Recurrence>,
    /// Local wall-clock anchor (naive local date-time) for recurring `due`
    /// dates. Managed by the core when completing or rolling over recurring
    /// tasks so month-end and leap-day series never drift.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_anchor: Option<chrono::NaiveDateTime>,
    /// Calendar-date anchor for recurring `scheduled_date` values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_anchor: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<Reminder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<DateTime<Utc>>,
}

/// Structured event metadata stored in frontmatter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventData {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<Reminder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<Recurrence>,
}

impl Default for EventData {
    /// Default event: next full UTC hour, lasting one hour.
    fn default() -> Self {
        let start = next_hour_utc();
        Self {
            start,
            end: start + Duration::hours(1),
            all_day: false,
            location: None,
            reminders: Vec::new(),
            recurrence: None,
        }
    }
}

fn next_hour_utc() -> DateTime<Utc> {
    let base = Utc::now() + Duration::hours(1);
    base.with_minute(0)
        .and_then(|d| d.with_second(0))
        .and_then(|d| d.with_nanosecond(0))
        .unwrap_or(base)
}

/// Structured project metadata stored in frontmatter.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectData {
    pub status: ProjectStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<DateTime<Utc>>,
}

/// One stage of a mission.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MissionStage {
    pub title: String,
    #[serde(default)]
    pub done: bool,
}

/// Structured mission metadata stored in frontmatter.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MissionData {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<MissionStage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<DateTime<Utc>>,
}

impl MissionData {
    /// Fraction of completed stages in `0.0..=1.0`; `0.0` when there are no stages.
    pub fn progress(&self) -> f32 {
        if self.stages.is_empty() {
            return 0.0;
        }
        let done = self.stages.iter().filter(|s| s.done).count();
        done as f32 / self.stages.len() as f32
    }

    /// Number of completed stages and total number of stages.
    pub fn progress_counts(&self) -> (u32, u32) {
        let done = self.stages.iter().filter(|s| s.done).count() as u32;
        (done, self.stages.len() as u32)
    }
}

/// Reference to a file stored under `attachments/<doc-uuid>/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRef {
    /// Original file name as supplied by the user.
    pub filename: String,
    /// Name of the file on disk inside `attachments/<doc-uuid>/`.
    pub stored_name: String,
    /// Lower-case hex SHA-256 of the file contents.
    pub sha256: String,
    /// Size in bytes.
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
}

/// A named visual group of documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Constellation {
    pub id: Uuid,
    pub name: String,
    pub color: String,
}

/// Metadata stored in `<universe>/universe.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UniverseMeta {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    #[serde(default = "default_palette")]
    pub palette: String,
    #[serde(default)]
    pub temporal_visible: bool,
    #[serde(default)]
    pub constellations: Vec<Constellation>,
}

fn default_format_version() -> u32 {
    1
}

fn default_palette() -> String {
    "gargantua".to_string()
}

impl UniverseMeta {
    /// Metadata for a brand new universe. Format version is 1.
    pub fn new(name: &str, palette: &str) -> Self {
        let name = name.trim();
        let palette = palette.trim();
        Self {
            id: Uuid::new_v4(),
            name: if name.is_empty() {
                "Universe".to_string()
            } else {
                name.to_string()
            },
            created_at: Utc::now(),
            format_version: 1,
            palette: if palette.is_empty() {
                "gargantua".to_string()
            } else {
                palette.to_string()
            },
            temporal_visible: false,
            constellations: Vec::new(),
        }
    }
}

/// A single QUAZAR document: Markdown body plus typed metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub id: Uuid,
    pub doc_type: DocType,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub last_opened_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub project_id: Option<Uuid>,
    #[serde(default)]
    pub mission_id: Option<Uuid>,
    #[serde(default)]
    pub constellation_id: Option<Uuid>,
    #[serde(default)]
    pub daily_date: Option<NaiveDate>,
    #[serde(default)]
    pub task: Option<TaskData>,
    #[serde(default)]
    pub event: Option<EventData>,
    #[serde(default)]
    pub project: Option<ProjectData>,
    #[serde(default)]
    pub mission: Option<MissionData>,
    #[serde(default)]
    pub attachments: Vec<AttachmentRef>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub color: Option<String>,
}

impl Document {
    /// Create a document with sensible defaults for its type.
    ///
    /// Task, Event, Project and Mission documents get their structured data
    /// initialized. Timestamps are set to the current UTC time and the body is
    /// empty. An empty title falls back to the type's default title.
    pub fn new(doc_type: DocType, title: &str) -> Self {
        let title = title.trim();
        let title = if title.is_empty() {
            doc_type.default_title().to_string()
        } else {
            title.to_string()
        };
        let now = Utc::now();
        let task = matches!(doc_type, DocType::Task).then(TaskData::default);
        let event = matches!(doc_type, DocType::Event).then(EventData::default);
        let project = matches!(doc_type, DocType::Project).then(ProjectData::default);
        let mission = matches!(doc_type, DocType::Mission).then(MissionData::default);
        Self {
            id: Uuid::new_v4(),
            doc_type,
            title,
            body: String::new(),
            tags: Vec::new(),
            created_at: now,
            updated_at: now,
            last_opened_at: None,
            project_id: None,
            mission_id: None,
            constellation_id: None,
            daily_date: None,
            task,
            event,
            project,
            mission,
            attachments: Vec::new(),
            pinned: false,
            color: None,
        }
    }

    /// True when this document carries task data.
    pub fn is_task(&self) -> bool {
        self.task.is_some()
    }
}

/// Summary returned by [`crate::Universe::list`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UniverseSummary {
    pub id: Uuid,
    pub name: String,
    pub dir: PathBuf,
    pub doc_count: usize,
    pub palette: String,
}

/// Entry stored in `.trash/<trash-id>/trash.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashItem {
    pub trash_id: String,
    pub doc_id: Uuid,
    pub title: String,
    pub doc_type: DocType,
    pub deleted_at: DateTime<Utc>,
}

/// One occurrence of an event, possibly expanded from a recurrence rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventOccurrence {
    pub doc_id: Uuid,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    pub location: Option<String>,
}

/// One search result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub id: Uuid,
    pub title: String,
    pub doc_type: DocType,
    pub snippet: String,
    pub score: f32,
}

/// Result of completing a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskCompletion {
    /// The task is now done and has no further occurrence.
    Done,
    /// The task recurred; it is open again with the next dates.
    Recurred {
        next_due: Option<DateTime<Utc>>,
        next_scheduled: Option<NaiveDate>,
    },
}

/// Report produced by [`crate::Universe::import_markdown_dir`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub imported: usize,
    pub skipped: usize,
    pub warnings: Vec<String>,
}

/// Metadata about a backup zip file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupInfo {
    pub path: PathBuf,
    pub created_at: DateTime<Utc>,
    pub size: u64,
}

/// Kind of lazily-created daily document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailyKind {
    Journal,
    Plan,
}

impl DailyKind {
    /// Document type created for this daily kind.
    pub fn doc_type(self) -> DocType {
        match self {
            DailyKind::Journal => DocType::Journal,
            DailyKind::Plan => DocType::Plan,
        }
    }

    /// English label used in daily document titles.
    pub fn label(self) -> &'static str {
        match self {
            DailyKind::Journal => "Journal",
            DailyKind::Plan => "Plan",
        }
    }
}
