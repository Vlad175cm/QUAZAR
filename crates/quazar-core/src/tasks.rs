//! Task completion, recurrence, scheduling queries and reminders.

use std::cmp::Ordering;

use chrono::{DateTime, Days, Duration, Months, NaiveDate, Utc};
use uuid::Uuid;

use crate::calendar::local_date;
use crate::error::{QuazarError, Result};
use crate::model::{
    DocType, Document, Priority, ProjectData, ProjectStatus, Recurrence, RecurrenceFreq,
    TaskCompletion, TaskStatus,
};
use crate::universe::Universe;

// ---------------------------------------------------------------------------
// Recurrence helpers (shared with calendar event expansion)
// ---------------------------------------------------------------------------

/// Advance a UTC date-time by one recurrence step (calendar-aware for
/// monthly/yearly with day clamping).
pub(crate) fn advance_dt_once(dt: DateTime<Utc>, rec: &Recurrence) -> Option<DateTime<Utc>> {
    let n = rec.step();
    match rec.freq {
        RecurrenceFreq::Daily => {
            let days = Duration::try_days(i64::from(n))?;
            dt.checked_add_signed(days)
        }
        RecurrenceFreq::Weekly => {
            let days = Duration::try_days(i64::from(n).checked_mul(7)?)?;
            dt.checked_add_signed(days)
        }
        RecurrenceFreq::Monthly => dt.checked_add_months(Months::new(n)),
        RecurrenceFreq::Yearly => {
            let months = n.checked_mul(12)?;
            dt.checked_add_months(Months::new(months))
        }
    }
}

/// Advance a calendar date by one recurrence step.
pub(crate) fn advance_date_once(date: NaiveDate, rec: &Recurrence) -> Option<NaiveDate> {
    let n = rec.step();
    match rec.freq {
        RecurrenceFreq::Daily => date.checked_add_days(Days::new(u64::from(n))),
        RecurrenceFreq::Weekly => {
            let days = u64::from(n).checked_mul(7)?;
            date.checked_add_days(Days::new(days))
        }
        RecurrenceFreq::Monthly => date.checked_add_months(Months::new(n)),
        RecurrenceFreq::Yearly => {
            let months = n.checked_mul(12)?;
            date.checked_add_months(Months::new(months))
        }
    }
}

const MAX_RECURRENCE_STEPS: usize = 100_000;

/// First occurrence strictly after `threshold`, stepping from `anchor`.
///
/// * If `anchor` is in the future (`anchor > threshold`), returns the next
///   occurrence after `anchor`.
/// * If `anchor` is at or before `threshold`, returns the first occurrence
///   after `threshold` (skipping missed ones).
pub(crate) fn next_datetime_after(
    anchor: DateTime<Utc>,
    rec: &Recurrence,
    threshold: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let mut candidate = anchor;
    for _ in 0..MAX_RECURRENCE_STEPS {
        candidate = advance_dt_once(candidate, rec)?;
        if candidate > threshold {
            return Some(candidate);
        }
    }
    None
}

/// Date counterpart of [`next_datetime_after`].
pub(crate) fn next_date_after(
    anchor: NaiveDate,
    rec: &Recurrence,
    threshold: NaiveDate,
) -> Option<NaiveDate> {
    let mut candidate = anchor;
    for _ in 0..MAX_RECURRENCE_STEPS {
        candidate = advance_date_once(candidate, rec)?;
        if candidate > threshold {
            return Some(candidate);
        }
    }
    None
}

fn reminder_shift(
    old_due: Option<DateTime<Utc>>,
    next_due: Option<DateTime<Utc>>,
    old_scheduled: Option<NaiveDate>,
    next_scheduled: Option<NaiveDate>,
    today: NaiveDate,
) -> Duration {
    if let (Some(old), Some(new)) = (old_due, next_due) {
        if new != old {
            return new - old;
        }
    }
    if let Some(old) = old_scheduled {
        if let Some(new) = next_scheduled {
            let days = (new - old).num_days();
            if days != 0 {
                return Duration::try_days(days).unwrap_or_else(Duration::zero);
            }
        }
    } else if old_due.is_none() {
        if let Some(new) = next_scheduled {
            let days = (new - today).num_days();
            return Duration::try_days(days).unwrap_or_else(Duration::zero);
        }
    }
    Duration::zero()
}

fn shift_reminders(task: &mut crate::model::TaskData, delta: Duration) {
    for reminder in &mut task.reminders {
        if let Some(shifted) = reminder.at.checked_add_signed(delta) {
            reminder.at = shifted;
        }
        reminder.fired = false;
    }
}

fn set_task_done(doc: &mut Document, now: DateTime<Utc>) {
    if let Some(task) = doc.task.as_mut() {
        task.status = TaskStatus::Done;
        task.completed_at = Some(now);
    }
}

/// Split a Markdown body into checklist items. Returns `(done, total)` for
/// task-list lines such as `- [ ] item` / `- [x] item`.
pub fn checklist_progress(body: &str) -> (u32, u32) {
    let mut done = 0u32;
    let mut total = 0u32;
    for line in body.lines() {
        let trimmed = line.trim_start();
        let rest = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "));
        let Some(rest) = rest else {
            continue;
        };
        let Some(rest) = rest.strip_prefix('[') else {
            continue;
        };
        let mut chars = rest.chars();
        let mark = chars.next();
        let close = chars.next();
        if close == Some(']') && matches!(mark, Some(' ') | Some('x') | Some('X')) {
            total += 1;
            if matches!(mark, Some('x') | Some('X')) {
                done += 1;
            }
        }
    }
    (done, total)
}

// ---------------------------------------------------------------------------
// Task operations
// ---------------------------------------------------------------------------

/// Sort key for project task listings: open flag, priority, deadline, title, id.
type ProjectTaskSortKey = (bool, Priority, Option<DateTime<Utc>>, String, Uuid);

impl Universe {
    /// Mark a task done. If the task is open and has a recurrence rule, the
    /// next occurrence is computed (calendar-aware, respecting `until`); the
    /// task is then reopened (`Todo`) with advanced dates and shifted,
    /// unfired reminders, returning [`TaskCompletion::Recurred`].
    ///
    /// Completing a task that is already `Done` or `Cancelled` marks it
    /// `Done` with `completed_at` set; it does not recur.
    pub fn complete_task(&mut self, id: Uuid) -> Result<TaskCompletion> {
        self.complete_task_impl(id, Utc::now())
    }

    pub(crate) fn complete_task_impl(
        &mut self,
        id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<TaskCompletion> {
        let mut doc = self
            .get(id)
            .cloned()
            .ok_or_else(|| QuazarError::NotFound(format!("document {id}")))?;
        let task = doc
            .task
            .as_ref()
            .ok_or_else(|| QuazarError::InvalidInput(format!("document {id} is not a task")))?;

        if !task.status.is_open() {
            set_task_done(&mut doc, now);
            self.upsert_doc(doc)?;
            return Ok(TaskCompletion::Done);
        }
        let Some(rec) = task.recurrence.clone() else {
            set_task_done(&mut doc, now);
            self.upsert_doc(doc)?;
            return Ok(TaskCompletion::Done);
        };

        let today = local_date(now);
        let old_due = task.due;
        let old_scheduled = task.scheduled_date;

        let mut overflow = false;
        let next_due = match old_due {
            Some(due) => match next_datetime_after(due, &rec, now.max(due)) {
                Some(value) => Some(value),
                None => {
                    overflow = true;
                    None
                }
            },
            None => None,
        };
        let next_scheduled = match old_scheduled {
            Some(date) => match next_date_after(date, &rec, today.max(date)) {
                Some(value) => Some(value),
                None => {
                    overflow = true;
                    None
                }
            },
            None => None,
        };
        let (next_due, next_scheduled) = if old_due.is_none() && old_scheduled.is_none() {
            let synthesized = next_date_after(today, &rec, today);
            if synthesized.is_none() {
                overflow = true;
            }
            (None, synthesized)
        } else {
            (next_due, next_scheduled)
        };

        if overflow {
            set_task_done(&mut doc, now);
            self.upsert_doc(doc)?;
            return Ok(TaskCompletion::Done);
        }

        if let Some(until) = rec.until {
            let due_past_until = next_due.is_some_and(|d| local_date(d) > until);
            let scheduled_past_until = next_scheduled.is_some_and(|d| d > until);
            if due_past_until || scheduled_past_until {
                set_task_done(&mut doc, now);
                self.upsert_doc(doc)?;
                return Ok(TaskCompletion::Done);
            }
        }

        let delta = reminder_shift(old_due, next_due, old_scheduled, next_scheduled, today);
        {
            let task = doc.task.as_mut().expect("task checked above");
            task.due = next_due;
            task.scheduled_date = next_scheduled;
            task.status = TaskStatus::Todo;
            task.completed_at = Some(now);
            shift_reminders(task, delta);
        }
        self.upsert_doc(doc)?;
        Ok(TaskCompletion::Recurred {
            next_due,
            next_scheduled,
        })
    }

    /// Roll missed recurring tasks forward to the first occurrence after
    /// `now` (or mark them done if the series ended by `until`). Only open
    /// tasks whose anchor is overdue are touched. Returns the number of tasks
    /// updated.
    pub fn roll_over_recurring(&mut self, now: DateTime<Utc>) -> Result<usize> {
        let ids: Vec<Uuid> = self
            .docs
            .iter()
            .filter(|d| {
                d.task
                    .as_ref()
                    .is_some_and(|t| t.status.is_open() && t.recurrence.is_some())
            })
            .map(|d| d.id)
            .collect();
        let today = local_date(now);
        let mut changed = 0usize;

        for id in ids {
            let Some(original) = self.get(id).cloned() else {
                continue;
            };
            let Some(task) = original.task.as_ref() else {
                continue;
            };
            let Some(rec) = task.recurrence.clone() else {
                continue;
            };
            let old_due = task.due;
            let old_scheduled = task.scheduled_date;
            let due_overdue = old_due.is_some_and(|d| d <= now);
            let scheduled_overdue = old_scheduled.is_some_and(|d| d <= today);
            if !due_overdue && !scheduled_overdue {
                continue;
            }

            let next_due = match old_due {
                Some(due) if due <= now => next_datetime_after(due, &rec, now.max(due)),
                other => other,
            };
            let next_scheduled = match old_scheduled {
                Some(date) if date <= today => next_date_after(date, &rec, today.max(date)),
                other => other,
            };
            let overflow = (old_due.is_some() && next_due.is_none())
                || (old_scheduled.is_some() && next_scheduled.is_none());
            let past_until = rec.until.is_some_and(|until| {
                next_due.is_some_and(|d| local_date(d) > until)
                    || next_scheduled.is_some_and(|d| d > until)
            });
            if overflow || past_until {
                let mut doc = original;
                set_task_done(&mut doc, now);
                self.upsert_doc(doc)?;
                changed += 1;
                continue;
            }
            if next_due == old_due && next_scheduled == old_scheduled {
                continue;
            }
            let delta = reminder_shift(old_due, next_due, old_scheduled, next_scheduled, today);
            let mut doc = original;
            {
                let task = doc.task.as_mut().expect("task checked above");
                task.due = next_due;
                task.scheduled_date = next_scheduled;
                shift_reminders(task, delta);
            }
            self.upsert_doc(doc)?;
            changed += 1;
        }
        Ok(changed)
    }

    /// Open tasks scheduled for or due on `date` (local calendar date), sorted
    /// by priority (highest first) then deadline (earliest first).
    pub fn tasks_for_date(&self, date: NaiveDate) -> Vec<Uuid> {
        let mut items: Vec<(Priority, Option<DateTime<Utc>>, String, Uuid)> = self
            .docs
            .iter()
            .filter_map(|doc| {
                let task = doc.task.as_ref()?;
                if !task.status.is_open() {
                    return None;
                }
                let on_scheduled = task.scheduled_date == Some(date);
                let on_due = task.due.is_some_and(|d| local_date(d) == date);
                if !on_scheduled && !on_due {
                    return None;
                }
                Some((task.priority, task.due, doc.title.clone(), doc.id))
            })
            .collect();
        items.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| match (a.1, b.1) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                })
                .then_with(|| a.2.cmp(&b.2))
        });
        items.into_iter().map(|item| item.3).collect()
    }

    /// Open tasks whose deadline is before `now`, most overdue first.
    pub fn overdue_tasks(&self, now: DateTime<Utc>) -> Vec<Uuid> {
        let mut items: Vec<(DateTime<Utc>, Priority, String, Uuid)> = self
            .docs
            .iter()
            .filter_map(|doc| {
                let task = doc.task.as_ref()?;
                if !task.status.is_open() {
                    return None;
                }
                let due = task.due?;
                if due >= now {
                    return None;
                }
                Some((due, task.priority, doc.title.clone(), doc.id))
            })
            .collect();
        items.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        items.into_iter().map(|item| item.3).collect()
    }

    /// All tasks linked to a project via `project_id`.
    pub fn tasks_for_project(&self, project_id: Uuid) -> Vec<Uuid> {
        let mut items: Vec<ProjectTaskSortKey> = self
            .docs
            .iter()
            .filter_map(|doc| {
                if doc.project_id != Some(project_id) {
                    return None;
                }
                let task = doc.task.as_ref()?;
                Some((
                    task.status.is_open(),
                    task.priority,
                    task.due,
                    doc.title.clone(),
                    doc.id,
                ))
            })
            .collect();
        // open tasks first, then by priority, then deadline (None last), title
        items.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| match (a.2, b.2) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                })
                .then_with(|| a.3.cmp(&b.3))
        });
        items.into_iter().map(|item| item.4).collect()
    }

    /// `(done, total)` task counts for a project.
    pub fn project_progress(&self, project_id: Uuid) -> (u32, u32) {
        let mut done = 0u32;
        let mut total = 0u32;
        for doc in &self.docs {
            if doc.project_id != Some(project_id) {
                continue;
            }
            let Some(task) = doc.task.as_ref() else {
                continue;
            };
            total += 1;
            if task.status == TaskStatus::Done {
                done += 1;
            }
        }
        (done, total)
    }

    /// Mark a project completed (sets `status = Completed` and `completed_at`).
    pub fn complete_project(&mut self, id: Uuid) -> Result<()> {
        let mut doc = self
            .get(id)
            .cloned()
            .ok_or_else(|| QuazarError::NotFound(format!("document {id}")))?;
        if doc.doc_type != DocType::Project && doc.project.is_none() {
            return Err(QuazarError::InvalidInput(format!(
                "document {id} is not a project"
            )));
        }
        let now = Utc::now();
        let project = doc.project.get_or_insert_with(ProjectData::default);
        project.status = ProjectStatus::Completed;
        project.completed_at = Some(now);
        self.upsert_doc(doc)
    }

    /// Reminders (task and event) that are unfired and due at or before `now`.
    /// Returns `(doc_id, reminder_index, message)`, where `reminder_index` is
    /// the index within the task's or event's `reminders` vector. The message
    /// falls back to the document title. Sorted by reminder time.
    pub fn due_reminders(&self, now: DateTime<Utc>) -> Vec<(Uuid, usize, String)> {
        let mut due: Vec<(DateTime<Utc>, Uuid, usize, String)> = Vec::new();
        for doc in &self.docs {
            if let Some(task) = doc.task.as_ref() {
                for (idx, reminder) in task.reminders.iter().enumerate() {
                    if !reminder.fired && reminder.at <= now {
                        let message = reminder
                            .message
                            .clone()
                            .filter(|m| !m.trim().is_empty())
                            .unwrap_or_else(|| doc.title.clone());
                        due.push((reminder.at, doc.id, idx, message));
                    }
                }
            } else if let Some(event) = doc.event.as_ref() {
                for (idx, reminder) in event.reminders.iter().enumerate() {
                    if !reminder.fired && reminder.at <= now {
                        let message = reminder
                            .message
                            .clone()
                            .filter(|m| !m.trim().is_empty())
                            .unwrap_or_else(|| doc.title.clone());
                        due.push((reminder.at, doc.id, idx, message));
                    }
                }
            }
        }
        due.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        due.into_iter()
            .map(|(_, id, idx, message)| (id, idx, message))
            .collect()
    }

    /// Mark a reminder as fired and persist the document.
    pub fn mark_reminder_fired(&mut self, doc_id: Uuid, idx: usize) -> Result<()> {
        let mut doc = self
            .get(doc_id)
            .cloned()
            .ok_or_else(|| QuazarError::NotFound(format!("document {doc_id}")))?;
        let reminders = if let Some(task) = doc.task.as_mut() {
            Some(&mut task.reminders)
        } else {
            doc.event.as_mut().map(|event| &mut event.reminders)
        };
        let reminders = reminders.ok_or_else(|| {
            QuazarError::InvalidInput(format!("document {doc_id} has no reminders"))
        })?;
        let reminder = reminders
            .get_mut(idx)
            .ok_or_else(|| QuazarError::NotFound(format!("reminder index {idx}")))?;
        reminder.fired = true;
        self.upsert_doc(doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Reminder;

    fn dt(y: i32, m: u32, d: u32, h: u32) -> DateTime<Utc> {
        use chrono::TimeZone;
        Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
    }

    fn dtm(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        use chrono::TimeZone;
        Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn rec(freq: RecurrenceFreq, interval: u32, until: Option<NaiveDate>) -> Recurrence {
        Recurrence::new(freq, interval, until)
    }

    #[test]
    fn daily_weekly_stepping() {
        let d = rec(RecurrenceFreq::Daily, 2, None);
        assert_eq!(
            next_datetime_after(dt(2026, 1, 1, 9), &d, dt(2026, 1, 1, 9)),
            Some(dt(2026, 1, 3, 9))
        );
        assert_eq!(
            next_datetime_after(dt(2026, 1, 1, 9), &d, dt(2026, 1, 5, 10)),
            Some(dt(2026, 1, 7, 9))
        );
        let w = rec(RecurrenceFreq::Weekly, 1, None);
        assert_eq!(
            next_date_after(date(2026, 12, 21), &w, date(2026, 12, 21)),
            Some(date(2026, 12, 28))
        );
    }

    #[test]
    fn monthly_clamps_day_and_yearly_handles_leap_day() {
        let m = rec(RecurrenceFreq::Monthly, 1, None);
        assert_eq!(
            next_datetime_after(dt(2026, 1, 31, 9), &m, dt(2026, 1, 31, 9)),
            Some(dt(2026, 2, 28, 9))
        );
        assert_eq!(
            next_date_after(date(2028, 1, 31), &m, date(2028, 1, 31)),
            Some(date(2028, 2, 29))
        );
        let y = rec(RecurrenceFreq::Yearly, 1, None);
        assert_eq!(
            next_date_after(date(2024, 2, 29), &y, date(2024, 2, 29)),
            Some(date(2025, 2, 28))
        );
        // Zero interval is clamped to 1 and never loops forever.
        let bad = rec(RecurrenceFreq::Monthly, 0, None);
        assert_eq!(
            next_date_after(date(2026, 1, 31), &bad, date(2026, 1, 31)),
            Some(date(2026, 2, 28))
        );
    }

    #[test]
    fn checklist_progress_counts_markers() {
        let body = "- [ ] one\n- [x] two\n  * [X] three\n- [ ] four\nnot a task\n";
        assert_eq!(checklist_progress(body), (2, 4));
        assert_eq!(checklist_progress(""), (0, 0));
    }

    #[test]
    fn complete_recurring_task_with_fixed_now() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let id = u.create_doc(DocType::Task, "Daily standup").unwrap();
        let mut doc = u.get(id).unwrap().clone();
        let now = dt(2026, 12, 26, 12);
        let task = doc.task.as_mut().unwrap();
        task.due = Some(dt(2026, 12, 25, 9));
        task.scheduled_date = Some(date(2026, 12, 25));
        task.priority = Priority::High;
        task.reminders.push(Reminder {
            at: dtm(2026, 12, 25, 8, 30),
            message: Some("standup".into()),
            fired: true,
        });
        task.recurrence = Some(rec(RecurrenceFreq::Daily, 1, Some(date(2027, 1, 10))));
        u.upsert_doc(doc).unwrap();

        let result = u.complete_task_impl(id, now).unwrap();
        match result {
            TaskCompletion::Recurred {
                next_due,
                next_scheduled,
            } => {
                assert_eq!(next_due, Some(dt(2026, 12, 27, 9)));
                assert_eq!(next_scheduled, Some(date(2026, 12, 27)));
            }
            other => panic!("expected Recurred, got {other:?}"),
        }
        let after = u.get(id).unwrap();
        let task = after.task.as_ref().unwrap();
        assert_eq!(task.status, TaskStatus::Todo);
        assert_eq!(task.completed_at, Some(now));
        assert_eq!(task.due, Some(dt(2026, 12, 27, 9)));
        assert_eq!(task.reminders[0].at, dtm(2026, 12, 27, 8, 30));
        assert!(!task.reminders[0].fired);
        assert_eq!(task.priority, Priority::High);
    }

    #[test]
    fn complete_recurring_task_past_until_marks_done() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let id = u.create_doc(DocType::Task, "Series").unwrap();
        let mut doc = u.get(id).unwrap().clone();
        let task = doc.task.as_mut().unwrap();
        task.due = Some(dt(2026, 12, 20, 9));
        task.recurrence = Some(rec(RecurrenceFreq::Daily, 1, Some(date(2026, 12, 24))));
        u.upsert_doc(doc).unwrap();

        let result = u.complete_task_impl(id, dt(2026, 12, 26, 12)).unwrap();
        assert_eq!(result, TaskCompletion::Done);
        let after = u.get(id).unwrap().clone();
        let task = after.task.as_ref().unwrap();
        assert_eq!(task.status, TaskStatus::Done);
        assert_eq!(task.completed_at, Some(dt(2026, 12, 26, 12)));
        assert_eq!(task.due, Some(dt(2026, 12, 20, 9)));
    }

    #[test]
    fn roll_over_skips_missed_occurrences() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let id = u.create_doc(DocType::Task, "Water plants").unwrap();
        let mut doc = u.get(id).unwrap().clone();
        let task = doc.task.as_mut().unwrap();
        task.due = Some(dt(2026, 12, 20, 9));
        task.scheduled_date = Some(date(2026, 12, 20));
        task.recurrence = Some(rec(RecurrenceFreq::Weekly, 1, None));
        task.reminders.push(Reminder {
            at: dt(2026, 12, 20, 8),
            message: None,
            fired: true,
        });
        u.upsert_doc(doc).unwrap();

        let moved = u.roll_over_recurring(dt(2026, 12, 26, 12)).unwrap();
        assert_eq!(moved, 1);
        let doc = u.get(id).unwrap().clone();
        let task = doc.task.as_ref().unwrap();
        assert_eq!(task.status, TaskStatus::Todo);
        assert_eq!(task.due, Some(dt(2026, 12, 27, 9)));
        assert_eq!(task.scheduled_date, Some(date(2026, 12, 27)));
        assert_eq!(task.reminders[0].at, dt(2026, 12, 27, 8));
        assert!(!task.reminders[0].fired);
        // A second rollover with the same `now` changes nothing.
        assert_eq!(u.roll_over_recurring(dt(2026, 12, 26, 12)).unwrap(), 0);
    }
}
