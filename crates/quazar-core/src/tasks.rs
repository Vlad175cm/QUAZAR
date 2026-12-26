//! Task completion, recurrence, scheduling queries and reminders.

use std::cmp::Ordering;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use uuid::Uuid;

use crate::calendar::event_date;
use crate::error::{QuazarError, Result};
use crate::markdown::{is_closing_fence, opening_fence};
use crate::model::{
    DocType, Document, EventData, Priority, ProjectData, ProjectStatus, Recurrence, TaskCompletion,
    TaskStatus,
};
use crate::recurrence::{
    event_occurrence_start, local_date, local_naive, next_date_after_anchor, next_timed_after,
    resolve_local, step_date, MAX_RECURRENCE_ITERATIONS,
};
use crate::universe::Universe;

// ---------------------------------------------------------------------------
// Recurrence helpers
// ---------------------------------------------------------------------------

/// First occurrence of a timed series, anchored at `anchor_local`, strictly
/// after `threshold`.
fn next_due_occurrence(
    anchor_local: NaiveDateTime,
    rec: &Recurrence,
    threshold: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    next_timed_after(anchor_local, rec, threshold)
}

fn abs_duration(delta: Duration) -> Duration {
    if delta < Duration::zero() {
        -delta
    } else {
        delta
    }
}

/// Occurrence start nearest `reminder_at` for a timed recurring event.
fn nearest_timed_occurrence_start(
    event_start: DateTime<Utc>,
    rec: &Recurrence,
    reminder_at: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let mut best: Option<(Duration, DateTime<Utc>)> = None;
    for k in 0..=MAX_RECURRENCE_ITERATIONS {
        let occ = event_occurrence_start(event_start, rec, k, false)?;
        if let Some(until) = rec.until {
            if event_date(occ, false) > until {
                break;
            }
        }
        let dist = abs_duration(occ - reminder_at);
        if best.is_none_or(|(best_dist, _)| dist < best_dist) {
            best = Some((dist, occ));
        }
        if occ >= reminder_at {
            // Later occurrences are strictly farther from `reminder_at`.
            break;
        }
    }
    best.map(|(_, occ)| occ)
}

/// All-day occurrence date nearest the reminder's local calendar date.
fn nearest_allday_occurrence_date(
    event_start: DateTime<Utc>,
    rec: &Recurrence,
    local_day: NaiveDate,
) -> Option<NaiveDate> {
    let base_date = event_start.date_naive();
    let mut best: Option<(i64, NaiveDate)> = None;
    for k in 0..=MAX_RECURRENCE_ITERATIONS {
        let d = step_date(base_date, rec, k)?;
        if let Some(until) = rec.until {
            if d > until {
                break;
            }
        }
        let dist = (d - local_day).num_days().abs();
        if best.is_none_or(|(best_dist, _)| dist < best_dist) {
            best = Some((dist, d));
        }
        if d >= local_day {
            break;
        }
    }
    best.map(|(_, d)| d)
}

fn all_day_occurrence_date(
    event_start: DateTime<Utc>,
    rec: &Recurrence,
    k: i64,
) -> Option<NaiveDate> {
    let d = step_date(event_start.date_naive(), rec, k)?;
    if let Some(until) = rec.until {
        if d > until {
            return None;
        }
    }
    Some(d)
}

/// Next reminder instant of a recurring event strictly after `threshold`.
///
/// Offsets are recomputed dynamically from the occurrence nearest
/// `reminder.at` (so editing/adding/removing reminders or poisoning the
/// legacy `Recurrence::reminder_offsets` cache can never produce stale
/// behaviour):
///
/// * timed events: `offset = reminder.at - nearest occurrence start`;
/// * all-day events: the reminder is interpreted as a local wall-clock time
///   on a local date relative to the occurrence date, so a 09:00 local
///   reminder stays 09:00 local across DST transitions.
fn next_event_reminder_after(
    event: &EventData,
    rec: &Recurrence,
    reminder_at: DateTime<Utc>,
    threshold: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    if event.all_day {
        let reminder_local = local_naive(reminder_at);
        let nearest = nearest_allday_occurrence_date(event.start, rec, reminder_local.date())?;
        let day_offset = (reminder_local.date() - nearest).num_days();
        let time = reminder_local.time();
        let offset = Duration::try_days(day_offset)?;
        for k in 0..=MAX_RECURRENCE_ITERATIONS {
            let Some(date) = all_day_occurrence_date(event.start, rec, k) else {
                break;
            };
            let Some(target_date) = date.checked_add_signed(offset) else {
                break;
            };
            let candidate = resolve_local(target_date.and_time(time));
            if candidate > threshold {
                return Some(candidate);
            }
        }
        None
    } else {
        let nearest = nearest_timed_occurrence_start(event.start, rec, reminder_at)?;
        let offset = reminder_at - nearest;
        for k in 0..=MAX_RECURRENCE_ITERATIONS {
            let occ = event_occurrence_start(event.start, rec, k, false)?;
            if let Some(until) = rec.until {
                if event_date(occ, false) > until {
                    break;
                }
            }
            let candidate = occ.checked_add_signed(offset)?;
            if candidate > threshold {
                return Some(candidate);
            }
        }
        None
    }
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
/// task-list lines such as `- [ ] item` / `- [x] item`. Lines inside fenced
/// code blocks (``` or ~~~) are ignored.
pub fn checklist_progress(body: &str) -> (u32, u32) {
    let mut done = 0u32;
    let mut total = 0u32;
    let mut fence: Option<(u8, usize)> = None;
    for line in body.lines() {
        if let Some((fence_char, fence_len)) = fence {
            if is_closing_fence(line, fence_char, fence_len) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = opening_fence(line) {
            fence = Some(open);
            continue;
        }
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
            self.upsert_doc_internal(doc)?;
            return Ok(TaskCompletion::Done);
        }
        let Some(rec) = task.recurrence.clone() else {
            set_task_done(&mut doc, now);
            self.upsert_doc_internal(doc)?;
            return Ok(TaskCompletion::Done);
        };

        let today = local_date(now);
        let old_due = task.due;
        let old_scheduled = task.scheduled_date;
        let mut due_anchor = task.due_anchor;
        let mut scheduled_anchor = task.scheduled_anchor;

        let mut overflow = false;
        let next_due = match old_due {
            Some(due) => {
                let anchor_local = due_anchor.unwrap_or_else(|| local_naive(due));
                due_anchor = Some(anchor_local);
                match next_due_occurrence(anchor_local, &rec, now.max(due)) {
                    Some(value) => Some(value),
                    None => {
                        overflow = true;
                        None
                    }
                }
            }
            None => None,
        };
        let next_scheduled = match old_scheduled {
            Some(date) => {
                let anchor = scheduled_anchor.unwrap_or(date);
                scheduled_anchor = Some(anchor);
                match next_date_after_anchor(anchor, &rec, today.max(date)) {
                    Some(value) => Some(value),
                    None => {
                        overflow = true;
                        None
                    }
                }
            }
            None => None,
        };
        let (next_due, next_scheduled) = if old_due.is_none() && old_scheduled.is_none() {
            scheduled_anchor = Some(today);
            let synthesized = next_date_after_anchor(today, &rec, today);
            if synthesized.is_none() {
                overflow = true;
            }
            (None, synthesized)
        } else {
            (next_due, next_scheduled)
        };

        if overflow {
            set_task_done(&mut doc, now);
            self.upsert_doc_internal(doc)?;
            return Ok(TaskCompletion::Done);
        }

        if let Some(until) = rec.until {
            let due_past_until = next_due.is_some_and(|d| local_date(d) > until);
            let scheduled_past_until = next_scheduled.is_some_and(|d| d > until);
            if due_past_until || scheduled_past_until {
                set_task_done(&mut doc, now);
                self.upsert_doc_internal(doc)?;
                return Ok(TaskCompletion::Done);
            }
        }

        let delta = reminder_shift(old_due, next_due, old_scheduled, next_scheduled, today);
        {
            let task = doc.task.as_mut().expect("task checked above");
            task.due = next_due;
            task.scheduled_date = next_scheduled;
            task.due_anchor = due_anchor;
            task.scheduled_anchor = scheduled_anchor;
            task.status = TaskStatus::Todo;
            task.completed_at = Some(now);
            shift_reminders(task, delta);
        }
        self.upsert_doc_internal(doc)?;
        Ok(TaskCompletion::Recurred {
            next_due,
            next_scheduled,
        })
    }

    /// Roll missed recurring tasks forward to the first occurrence after
    /// `now` (or mark them done if the series ended by `until`). Only open
    /// tasks whose anchor is overdue are touched: a `due` at or before `now`,
    /// or a `scheduled_date` strictly before today (local calendar date). A
    /// task scheduled for today is not overdue. Returns the number of tasks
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
            let scheduled_overdue = old_scheduled.is_some_and(|d| d < today);
            if !due_overdue && !scheduled_overdue {
                continue;
            }

            let mut due_anchor = task.due_anchor;
            let mut scheduled_anchor = task.scheduled_anchor;
            let next_due = match old_due {
                Some(due) if due <= now => {
                    let anchor_local = due_anchor.unwrap_or_else(|| local_naive(due));
                    due_anchor = Some(anchor_local);
                    next_due_occurrence(anchor_local, &rec, now.max(due))
                }
                other => other,
            };
            let next_scheduled = match old_scheduled {
                Some(date) if date < today => {
                    let anchor = scheduled_anchor.unwrap_or(date);
                    scheduled_anchor = Some(anchor);
                    next_date_after_anchor(anchor, &rec, today.max(date))
                }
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
                self.upsert_doc_internal(doc)?;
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
                task.due_anchor = due_anchor;
                task.scheduled_anchor = scheduled_anchor;
                shift_reminders(task, delta);
            }
            self.upsert_doc_internal(doc)?;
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
        self.upsert_doc_internal(doc)
    }

    /// Reminders (task and event) that are unfired and due at or before `now`.
    /// Returns `(doc_id, reminder_index, message)`, where `reminder_index` is
    /// the index within the task's or event's `reminders` vector. The message
    /// falls back to the document title. Sorted by reminder time.
    ///
    /// For non-recurring tasks/events a reminder is due when
    /// `!fired && at <= now`. For recurring events each reminder is
    /// interpreted as an offset from `event.start`: `reminder.at` always holds
    /// the next pending occurrence's reminder instant
    /// (`occurrence_start + offset`), advanced by [`Universe::mark_reminder_fired`].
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
                // A recurring event whose `until` precedes its first
                // occurrence has no occurrences and therefore no reminders.
                let empty_series = event.recurrence.as_ref().is_some_and(|rec| {
                    rec.until
                        .is_some_and(|until| event_date(event.start, event.all_day) > until)
                });
                if empty_series {
                    continue;
                }
                for (idx, reminder) in event.reminders.iter().enumerate() {
                    // `reminder.at` is the pending occurrence's reminder
                    // instant (occurrence start + offset), so it is due when
                    // it is unfired and at or before now.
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
    ///
    /// * Non-recurring tasks/events: sets `fired = true`.
    /// * Recurring events: the reminder offset is recomputed dynamically from
    ///   the occurrence nearest `reminder.at`; `reminder.at` advances to the
    ///   first occurrence reminder strictly after `max(reminder.at, now)`
    ///   (respecting `until`, keeping `fired = false`). Using `now` prevents a
    ///   burst of stale reminders after downtime. When no further occurrence
    ///   exists the reminder is marked `fired = true`.
    pub fn mark_reminder_fired(&mut self, doc_id: Uuid, idx: usize) -> Result<()> {
        self.mark_reminder_fired_at(doc_id, idx, Utc::now())
    }

    /// Deterministic variant of [`Universe::mark_reminder_fired`] with an
    /// explicit `now` (used by tests and clock-aware callers).
    pub(crate) fn mark_reminder_fired_at(
        &mut self,
        doc_id: Uuid,
        idx: usize,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut doc = self
            .get(doc_id)
            .cloned()
            .ok_or_else(|| QuazarError::NotFound(format!("document {doc_id}")))?;

        if let Some(task) = doc.task.as_mut() {
            let reminder = task
                .reminders
                .get_mut(idx)
                .ok_or_else(|| QuazarError::NotFound(format!("reminder index {idx}")))?;
            reminder.fired = true;
            return self.upsert_doc_internal(doc);
        }

        let Some(event) = doc.event.as_ref() else {
            return Err(QuazarError::InvalidInput(format!(
                "document {doc_id} has no reminders"
            )));
        };
        let reminder = event
            .reminders
            .get(idx)
            .ok_or_else(|| QuazarError::NotFound(format!("reminder index {idx}")))?
            .clone();
        if reminder.fired {
            // Non-recurring already fired, or a recurring series that ended:
            // keep it fired and persist the document as before.
            let target = &mut doc.event.as_mut().expect("event checked above").reminders[idx];
            target.fired = true;
            return self.upsert_doc_internal(doc);
        }

        let is_recurring = event.recurrence.is_some();
        let next_at = match event.recurrence.as_ref() {
            Some(rec) => {
                // Advance past both the current slot and the real clock so a
                // reminder missed during downtime does not fire for every
                // skipped occurrence in a burst.
                let threshold = reminder.at.max(now);
                next_event_reminder_after(event, rec, reminder.at, threshold)
            }
            None => None,
        };

        let target = &mut doc.event.as_mut().expect("event checked above").reminders[idx];
        match (is_recurring, next_at) {
            (true, Some(at)) => {
                target.at = at;
                target.fired = false;
            }
            _ => {
                target.fired = true;
            }
        }
        self.upsert_doc_internal(doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{RecurrenceFreq, Reminder};
    use chrono::Local;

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

    fn local(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        use chrono::TimeZone;
        let naive = NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap();
        // Always use the earliest valid instant for ambiguous local times.
        match Local.from_local_datetime(&naive).earliest() {
            Some(dt) => dt.with_timezone(&Utc),
            None => crate::recurrence::resolve_local(naive),
        }
    }

    #[test]
    fn next_occurrence_keeps_calendar_anchor() {
        // Daily/weekly date stepping.
        let w = rec(RecurrenceFreq::Weekly, 1, None);
        assert_eq!(
            next_date_after_anchor(date(2026, 12, 21), &w, date(2026, 12, 21)),
            Some(date(2026, 12, 28))
        );
        // Monthly series never drifts: Jan 31 -> Feb 28 -> Mar 31 -> Apr 30.
        let m = rec(RecurrenceFreq::Monthly, 1, None);
        assert_eq!(
            next_date_after_anchor(date(2026, 1, 31), &m, date(2026, 1, 31)),
            Some(date(2026, 2, 28))
        );
        assert_eq!(
            next_date_after_anchor(date(2026, 1, 31), &m, date(2026, 2, 28)),
            Some(date(2026, 3, 31))
        );
        assert_eq!(
            next_date_after_anchor(date(2026, 1, 31), &m, date(2026, 3, 31)),
            Some(date(2026, 4, 30))
        );
        assert_eq!(
            next_date_after_anchor(date(2028, 1, 31), &m, date(2028, 1, 31)),
            Some(date(2028, 2, 29))
        );
        // Yearly leap-day series returns to Feb 29 in leap years.
        let y = rec(RecurrenceFreq::Yearly, 1, None);
        assert_eq!(
            next_date_after_anchor(date(2024, 2, 29), &y, date(2024, 2, 29)),
            Some(date(2025, 2, 28))
        );
        assert_eq!(
            next_date_after_anchor(date(2024, 2, 29), &y, date(2027, 2, 28)),
            Some(date(2028, 2, 29))
        );
        // Timed occurrence from an explicit local anchor.
        let anchor_local = date(2026, 1, 31).and_hms_opt(9, 0, 0).unwrap();
        let threshold = crate::recurrence::resolve_local(anchor_local);
        let next = next_due_occurrence(anchor_local, &m, threshold).unwrap();
        assert_eq!(
            local_naive(next),
            date(2026, 2, 28).and_hms_opt(9, 0, 0).unwrap()
        );
        let next2 = next_due_occurrence(anchor_local, &m, next).unwrap();
        assert_eq!(
            local_naive(next2),
            date(2026, 3, 31).and_hms_opt(9, 0, 0).unwrap()
        );
        // Zero interval is clamped to 1 and never loops forever.
        let bad = rec(RecurrenceFreq::Monthly, 0, None);
        assert_eq!(
            next_date_after_anchor(date(2026, 1, 31), &bad, date(2026, 1, 31)),
            Some(date(2026, 2, 28))
        );
    }

    #[test]
    fn checklist_progress_counts_markers_and_skips_code_fences() {
        let body = "- [ ] one\n- [x] two\n  * [X] three\n- [ ] four\nnot a task\n";
        assert_eq!(checklist_progress(body), (2, 4));
        assert_eq!(checklist_progress(""), (0, 0));

        let with_code = "\
- [x] real done
- [ ] real open

```md
- [x] fake in backtick fence
- [ ] fake too
```

~~~
- [x] fake in tilde fence
~~~

- [ ] after fences
";
        assert_eq!(checklist_progress(with_code), (1, 3));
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

    #[test]
    fn complete_monthly_and_yearly_tasks_keep_anchor_without_drift() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();

        // Monthly task anchored on Jan 31: Feb 28 -> Mar 31 -> Apr 30 -> May 31.
        let monthly = u.create_doc(DocType::Task, "Monthly report").unwrap();
        let mut doc = u.get(monthly).unwrap().clone();
        doc.task.as_mut().unwrap().due = Some(local(2026, 1, 31, 9, 0));
        doc.task.as_mut().unwrap().recurrence = Some(rec(RecurrenceFreq::Monthly, 1, None));
        u.upsert_doc(doc).unwrap();
        let expected = [
            date(2026, 2, 28),
            date(2026, 3, 31),
            date(2026, 4, 30),
            date(2026, 5, 31),
        ];
        for (idx, want) in expected.iter().enumerate() {
            let current_due = u.get(monthly).unwrap().task.as_ref().unwrap().due.unwrap();
            let now = current_due + Duration::hours(2);
            let result = u.complete_task_impl(monthly, now).unwrap();
            let TaskCompletion::Recurred { next_due, .. } = result else {
                panic!("expected monthly recurrence step {idx}");
            };
            let next_local = local_naive(next_due.unwrap());
            assert_eq!(next_local.date(), *want, "monthly step {idx}");
            assert_eq!(
                next_local.time(),
                chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
                "time of day must be preserved"
            );
        }
        let task = u.get(monthly).unwrap().task.as_ref().unwrap().clone();
        assert_eq!(task.due_anchor, Some(local_naive(local(2026, 1, 31, 9, 0))));

        // Yearly task anchored on Feb 29 2024 returns to Feb 29 in 2028.
        let yearly = u.create_doc(DocType::Task, "Leap review").unwrap();
        let mut doc = u.get(yearly).unwrap().clone();
        doc.task.as_mut().unwrap().due = Some(local(2024, 2, 29, 9, 0));
        doc.task.as_mut().unwrap().recurrence = Some(rec(RecurrenceFreq::Yearly, 1, None));
        u.upsert_doc(doc).unwrap();
        let expected_dates = [
            date(2025, 2, 28),
            date(2026, 2, 28),
            date(2027, 2, 28),
            date(2028, 2, 29),
        ];
        for (idx, want) in expected_dates.iter().enumerate() {
            let current_due = u.get(yearly).unwrap().task.as_ref().unwrap().due.unwrap();
            let now = current_due + Duration::hours(2);
            let TaskCompletion::Recurred { next_due, .. } =
                u.complete_task_impl(yearly, now).unwrap()
            else {
                panic!("expected yearly recurrence step {idx}");
            };
            assert_eq!(
                local_naive(next_due.unwrap()).date(),
                *want,
                "yearly step {idx}"
            );
        }
    }

    #[test]
    fn complete_weekly_task_keeps_local_wall_clock_across_dst() {
        // Weekly 09:00 local across the northern-hemisphere spring DST switch
        // (e.g. Europe/Berlin 2026-03-29, America/New_York 2026-03-08).
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let id = u.create_doc(DocType::Task, "Weekly review").unwrap();
        let mut doc = u.get(id).unwrap().clone();
        let start = local(2026, 3, 22, 9, 0);
        doc.task.as_mut().unwrap().due = Some(start);
        doc.task.as_mut().unwrap().recurrence = Some(rec(RecurrenceFreq::Weekly, 1, None));
        u.upsert_doc(doc).unwrap();

        let now = local(2026, 3, 23, 12, 0);
        let TaskCompletion::Recurred { next_due, .. } = u.complete_task_impl(id, now).unwrap()
        else {
            panic!("expected weekly recurrence");
        };
        let next_local = local_naive(next_due.unwrap());
        assert_eq!(next_local.date(), date(2026, 3, 29));
        assert_eq!(
            next_local.time(),
            chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
            "weekly wall-clock time must survive DST"
        );
    }

    #[test]
    fn roll_over_does_not_advance_task_scheduled_today() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let today = date(2026, 12, 26);
        let now = local(2026, 12, 26, 9, 0);

        // Scheduled today, no due.
        let scheduled_only = u.create_doc(DocType::Task, "Today only").unwrap();
        let mut doc = u.get(scheduled_only).unwrap().clone();
        {
            let task = doc.task.as_mut().unwrap();
            task.scheduled_date = Some(today);
            task.recurrence = Some(rec(RecurrenceFreq::Daily, 1, None));
        }
        u.upsert_doc(doc).unwrap();

        // Scheduled today with a due date later today.
        let scheduled_and_due = u.create_doc(DocType::Task, "Today with due").unwrap();
        let mut doc = u.get(scheduled_and_due).unwrap().clone();
        let due_today = local(2026, 12, 26, 12, 0);
        {
            let task = doc.task.as_mut().unwrap();
            task.scheduled_date = Some(today);
            task.due = Some(due_today);
            task.recurrence = Some(rec(RecurrenceFreq::Daily, 1, None));
            task.reminders.push(Reminder {
                at: local(2026, 12, 26, 11, 0),
                message: Some("before noon".into()),
                fired: false,
            });
        }
        u.upsert_doc(doc).unwrap();

        let before_a = u.get(scheduled_only).unwrap().clone();
        let before_b = u.get(scheduled_and_due).unwrap().clone();
        assert_eq!(u.roll_over_recurring(now).unwrap(), 0);
        assert_eq!(u.get(scheduled_only).unwrap(), &before_a);
        assert_eq!(u.get(scheduled_and_due).unwrap(), &before_b);
        let task_b = u.get(scheduled_and_due).unwrap().task.as_ref().unwrap();
        assert_eq!(task_b.scheduled_date, Some(today));
        assert_eq!(task_b.due, Some(due_today));
        assert_eq!(task_b.reminders[0].at, local(2026, 12, 26, 11, 0));
    }

    #[test]
    fn recurring_event_reminders_fire_for_each_occurrence() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let start = dt(2026, 6, 1, 10);
        let rec_rule = rec(RecurrenceFreq::Daily, 1, None);
        let mut doc = Document::new(DocType::Event, "Daily standup");
        let event = doc.event.as_mut().unwrap();
        event.start = start;
        event.end = start + Duration::minutes(30);
        event.recurrence = Some(rec_rule.clone());
        event.reminders.push(Reminder {
            at: start - Duration::minutes(30),
            message: Some("Standup soon".into()),
            fired: false,
        });
        let id = doc.id;
        u.upsert_doc(doc).unwrap();

        let day1_reminder = start - Duration::minutes(30);
        let day2_start =
            event_occurrence_start(start, &rec_rule, 1, false).expect("day 2 occurrence");
        let day2_reminder = day2_start - Duration::minutes(30);
        assert!(day2_start > start);

        // Before the reminder time: nothing due.
        assert!(u
            .due_reminders(day1_reminder - Duration::minutes(5))
            .is_empty());
        // Day 1 at 09:35 (reminder was 09:30).
        let day1_now = day1_reminder + Duration::minutes(5);
        assert_eq!(
            u.due_reminders(day1_now),
            vec![(id, 0, "Standup soon".to_string())]
        );
        // Firing advances reminder.at to the next occurrence's reminder.
        u.mark_reminder_fired_at(id, 0, day1_now).unwrap();
        let after = u.get(id).unwrap().event.as_ref().unwrap().reminders[0].clone();
        assert_eq!(after.at, day2_reminder);
        assert!(!after.fired);
        assert!(u.due_reminders(day1_now).is_empty());

        // Day 2 at 09:35: the reminder fires again.
        let day2_now = day2_reminder + Duration::minutes(5);
        assert_eq!(
            u.due_reminders(day2_now),
            vec![(id, 0, "Standup soon".to_string())]
        );
        u.mark_reminder_fired_at(id, 0, day2_now).unwrap();
        let day3_start =
            event_occurrence_start(start, &rec_rule, 2, false).expect("day 3 occurrence");
        assert_eq!(
            u.get(id).unwrap().event.as_ref().unwrap().reminders[0].at,
            day3_start - Duration::minutes(30)
        );
        // Legacy cache is never written; starts empty and stays empty.
        assert!(u
            .get(id)
            .unwrap()
            .event
            .as_ref()
            .unwrap()
            .recurrence
            .as_ref()
            .unwrap()
            .reminder_offsets
            .is_empty());
    }

    #[test]
    fn recurring_event_reminder_keeps_anchor_for_monthly_series() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let start = local(2026, 1, 31, 10, 0);
        let rec_rule = rec(RecurrenceFreq::Monthly, 1, None);
        let mut doc = Document::new(DocType::Event, "Monthly sync");
        let event = doc.event.as_mut().unwrap();
        event.start = start;
        event.end = start + Duration::minutes(30);
        event.recurrence = Some(rec_rule.clone());
        event.reminders.push(Reminder {
            at: start - Duration::minutes(30),
            message: None,
            fired: false,
        });
        let id = doc.id;
        u.upsert_doc(doc).unwrap();

        let feb = event_occurrence_start(start, &rec_rule, 1, false).unwrap();
        let mar = event_occurrence_start(start, &rec_rule, 2, false).unwrap();
        let apr = event_occurrence_start(start, &rec_rule, 3, false).unwrap();
        assert_eq!(local_naive(feb).date(), date(2026, 2, 28));
        assert_eq!(local_naive(mar).date(), date(2026, 3, 31));
        assert_eq!(local_naive(apr).date(), date(2026, 4, 30));

        // Jan 31 -> Feb 28.
        u.mark_reminder_fired_at(id, 0, local(2026, 1, 31, 9, 35))
            .unwrap();
        assert_eq!(
            u.get(id).unwrap().event.as_ref().unwrap().reminders[0].at,
            feb - Duration::minutes(30)
        );
        // Fire the Feb occurrence -> anchor day is restored for March 31.
        u.mark_reminder_fired_at(id, 0, local(2026, 2, 28, 9, 35))
            .unwrap();
        assert_eq!(
            u.get(id).unwrap().event.as_ref().unwrap().reminders[0].at,
            mar - Duration::minutes(30)
        );
        // Fire March 31 -> April 30 (not a drifted April 28).
        u.mark_reminder_fired_at(id, 0, local(2026, 3, 31, 9, 35))
            .unwrap();
        assert_eq!(
            u.get(id).unwrap().event.as_ref().unwrap().reminders[0].at,
            apr - Duration::minutes(30)
        );
        // Reload keeps the pending instant and produces the same next result.
        let mut reloaded = Universe::open(&u.dir).unwrap();
        assert_eq!(
            reloaded.get(id).unwrap().event.as_ref().unwrap().reminders[0].at,
            apr - Duration::minutes(30)
        );
        let may = event_occurrence_start(start, &rec_rule, 4, false).unwrap();
        assert_eq!(local_naive(may).date(), date(2026, 5, 31));
        reloaded
            .mark_reminder_fired_at(id, 0, local(2026, 4, 30, 9, 35))
            .unwrap();
        assert_eq!(
            reloaded.get(id).unwrap().event.as_ref().unwrap().reminders[0].at,
            may - Duration::minutes(30)
        );
    }

    #[test]
    fn recurring_event_reminder_for_later_occurrence_is_computed_dynamically() {
        // Monthly Jan 31 event; a reminder added for the Mar 31 occurrence at
        // 09:30 must advance to Apr 30 09:30 (not Apr 28 09:30).
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let start = local(2026, 1, 31, 10, 0);
        let rec_rule = rec(RecurrenceFreq::Monthly, 1, None);
        let mut doc = Document::new(DocType::Event, "Monthly sync");
        let event = doc.event.as_mut().unwrap();
        event.start = start;
        event.end = start + Duration::minutes(30);
        event.recurrence = Some(rec_rule.clone());
        let mar = event_occurrence_start(start, &rec_rule, 2, false).unwrap();
        let apr = event_occurrence_start(start, &rec_rule, 3, false).unwrap();
        assert_eq!(local_naive(mar).date(), date(2026, 3, 31));
        assert_eq!(local_naive(apr).date(), date(2026, 4, 30));
        event.reminders.push(Reminder {
            at: mar - Duration::minutes(30),
            message: None,
            fired: false,
        });
        let id = doc.id;
        u.upsert_doc(doc).unwrap();

        u.mark_reminder_fired_at(id, 0, local(2026, 3, 31, 9, 35))
            .unwrap();
        let next_at = u.get(id).unwrap().event.as_ref().unwrap().reminders[0].at;
        assert_eq!(next_at, apr - Duration::minutes(30));
        assert_eq!(
            local_naive(next_at),
            date(2026, 4, 30).and_hms_opt(9, 30, 0).unwrap()
        );
    }

    #[test]
    fn recurring_event_reminder_edits_and_readds_ignore_stale_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let start = local(2026, 6, 1, 10, 0);
        let rec_rule = rec(RecurrenceFreq::Daily, 1, None);
        let mut doc = Document::new(DocType::Event, "Daily sync");
        let event = doc.event.as_mut().unwrap();
        event.start = start;
        event.end = start + Duration::minutes(30);
        let mut recurrence = rec_rule.clone();
        // Simulate a stale cache written by an older version (-30 minutes).
        recurrence.reminder_offsets = vec![Some(-30 * 60 * 1000)];
        event.recurrence = Some(recurrence);
        event.reminders.push(Reminder {
            at: start - Duration::minutes(30),
            message: None,
            fired: false,
        });
        let id = doc.id;
        u.upsert_doc(doc).unwrap();

        // Edit the reminder from -30m to -10m; cached -30m must be ignored.
        let mut edited = u.get(id).unwrap().clone();
        edited.event.as_mut().unwrap().reminders[0].at = start - Duration::minutes(10);
        u.upsert_doc(edited).unwrap();
        u.mark_reminder_fired_at(id, 0, start - Duration::minutes(5))
            .unwrap();
        let day2_start =
            event_occurrence_start(start, &rec_rule, 1, false).expect("day 2 occurrence");
        assert_eq!(
            u.get(id).unwrap().event.as_ref().unwrap().reminders[0].at,
            day2_start - Duration::minutes(10)
        );

        // Delete and re-add the reminder at the same index with -15m; stale
        // cache at that index must not be reused.
        let mut removed = u.get(id).unwrap().clone();
        removed.event.as_mut().unwrap().reminders.clear();
        u.upsert_doc(removed).unwrap();
        let mut readded = u.get(id).unwrap().clone();
        readded.event.as_mut().unwrap().reminders.push(Reminder {
            at: day2_start - Duration::minutes(15),
            message: None,
            fired: false,
        });
        u.upsert_doc(readded).unwrap();
        u.mark_reminder_fired_at(id, 0, day2_start - Duration::minutes(10))
            .unwrap();
        let day3_start =
            event_occurrence_start(start, &rec_rule, 2, false).expect("day 3 occurrence");
        assert_eq!(
            u.get(id).unwrap().event.as_ref().unwrap().reminders[0].at,
            day3_start - Duration::minutes(15)
        );
    }

    #[test]
    fn recurring_event_reminder_marks_done_when_until_ends() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let start = dt(2026, 6, 1, 10);
        let rec_rule = rec(RecurrenceFreq::Daily, 1, Some(date(2026, 6, 2)));
        let mut doc = Document::new(DocType::Event, "Short series");
        let event = doc.event.as_mut().unwrap();
        event.start = start;
        event.end = start + Duration::minutes(30);
        event.recurrence = Some(rec_rule.clone());
        event.reminders.push(Reminder {
            at: start - Duration::minutes(30),
            message: None,
            fired: false,
        });
        let id = doc.id;
        u.upsert_doc(doc).unwrap();

        // Fire day 1 -> advances to day 2.
        u.mark_reminder_fired_at(id, 0, start - Duration::minutes(25))
            .unwrap();
        let day2_start =
            event_occurrence_start(start, &rec_rule, 1, false).expect("day 2 occurrence");
        let day2_reminder = day2_start - Duration::minutes(30);
        assert_eq!(
            u.get(id).unwrap().event.as_ref().unwrap().reminders[0].at,
            day2_reminder
        );
        // Day 2 reminder is due at that time (message falls back to title).
        assert_eq!(
            u.due_reminders(day2_reminder + Duration::minutes(1)),
            vec![(id, 0, "Short series".to_string())]
        );
        // Firing the last occurrence marks the reminder fired (series ended).
        u.mark_reminder_fired_at(id, 0, day2_reminder + Duration::minutes(5))
            .unwrap();
        let reminder = u.get(id).unwrap().event.as_ref().unwrap().reminders[0].clone();
        assert!(reminder.fired);
        assert!(u
            .due_reminders(day2_reminder + Duration::days(5))
            .is_empty());
        // Firing again keeps it finished.
        u.mark_reminder_fired_at(id, 0, day2_reminder + Duration::days(10))
            .unwrap();
        assert!(u.get(id).unwrap().event.as_ref().unwrap().reminders[0].fired);
    }

    #[test]
    fn recurring_allday_reminder_stays_local_time_across_dst() {
        // Weekly all-day Sundays starting 2026-03-01 with a 09:00 local
        // reminder. Passes in every timezone; with TZ=Europe/Berlin (DST on
        // 2026-03-29) or TZ=America/New_York (DST on 2026-03-08) an
        // instant-offset implementation would drift to 10:00 local.
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let first_date = date(2026, 3, 1);
        let rec_rule = rec(RecurrenceFreq::Weekly, 1, None);
        let mut doc = Document::new(DocType::Event, "All-day Sunday");
        let event = doc.event.as_mut().unwrap();
        event.start = first_date.and_hms_opt(0, 0, 0).unwrap().and_utc();
        event.end = first_date.and_hms_opt(23, 59, 0).unwrap().and_utc();
        event.all_day = true;
        event.recurrence = Some(rec_rule.clone());
        event.reminders.push(Reminder {
            at: local(2026, 3, 1, 9, 0),
            message: Some("morning".into()),
            fired: false,
        });
        let id = doc.id;
        u.upsert_doc(doc).unwrap();

        let nine = chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        for week in 0..6 {
            let current_date = first_date + Duration::days(7 * week);
            let expected = resolve_local(current_date.and_hms_opt(9, 0, 0).unwrap());
            let reminder = u.get(id).unwrap().event.as_ref().unwrap().reminders[0].clone();
            assert_eq!(reminder.at, expected, "week {week} instant");
            let local_reminder = reminder.at.with_timezone(&Local).naive_local();
            assert_eq!(local_reminder.date(), current_date, "week {week}");
            assert_eq!(local_reminder.time(), nine, "week {week}");
            let now = reminder.at + Duration::minutes(5);
            u.mark_reminder_fired_at(id, 0, now).unwrap();
        }
        let last = u.get(id).unwrap().event.as_ref().unwrap().reminders[0].clone();
        let last_local = last.at.with_timezone(&Local).naive_local();
        assert_eq!(last_local.time(), nine);
        assert_eq!(last_local.date(), first_date + Duration::days(7 * 6));
    }

    #[test]
    fn recurring_event_reminder_after_downtime_skips_to_next_real_occurrence() {
        // Daily 10:00 event with a 09:30 reminder; app closed for 5 days.
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let start = local(2026, 6, 1, 10, 0);
        let rec_rule = rec(RecurrenceFreq::Daily, 1, None);
        let mut doc = Document::new(DocType::Event, "Daily standup");
        let event = doc.event.as_mut().unwrap();
        event.start = start;
        event.end = start + Duration::minutes(30);
        event.recurrence = Some(rec_rule.clone());
        let day1_reminder = start - Duration::minutes(30);
        event.reminders.push(Reminder {
            at: day1_reminder,
            message: Some("Standup soon".into()),
            fired: false,
        });
        let id = doc.id;
        u.upsert_doc(doc).unwrap();

        // Reopen on day 6 at 12:00: the stale reminder is due once.
        let reopen_now = local(2026, 6, 6, 12, 0);
        assert_eq!(
            u.due_reminders(reopen_now),
            vec![(id, 0, "Standup soon".to_string())]
        );
        // First mark jumps past the 5 missed occurrences to the next real
        // one (day 7 at 09:30): no burst of stale reminders.
        u.mark_reminder_fired_at(id, 0, reopen_now).unwrap();
        let next_at = u.get(id).unwrap().event.as_ref().unwrap().reminders[0].at;
        assert_eq!(next_at, local(2026, 6, 7, 9, 30));
        assert!(u.due_reminders(reopen_now).is_empty());
        assert!(u.due_reminders(next_at - Duration::minutes(1)).is_empty());
        // Next real occurrence still fires normally.
        let day7_now = local(2026, 6, 7, 9, 35);
        assert_eq!(
            u.due_reminders(day7_now),
            vec![(id, 0, "Standup soon".to_string())]
        );
    }

    fn due_local(u: &Universe, id: Uuid) -> chrono::NaiveDateTime {
        local_naive(u.get(id).unwrap().task.as_ref().unwrap().due.unwrap())
    }

    #[test]
    fn upsert_reconciles_task_anchors_on_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let id = u.create_doc(DocType::Task, "Anchor edits").unwrap();
        let mut doc = u.get(id).unwrap().clone();
        {
            let task = doc.task.as_mut().unwrap();
            task.due = Some(local(2026, 1, 31, 10, 0));
            task.recurrence = Some(rec(RecurrenceFreq::Monthly, 1, None));
        }
        u.upsert_doc(doc).unwrap();
        let anchor_jan31 = local_naive(local(2026, 1, 31, 10, 0));
        let task = u.get(id).unwrap().task.as_ref().unwrap();
        assert_eq!(task.due_anchor, Some(anchor_jan31));
        assert_eq!(task.scheduled_anchor, None);

        // Complete Jan 31 -> Feb 28, anchor remains Jan 31.
        let TaskCompletion::Recurred { next_due, .. } =
            u.complete_task_impl(id, local(2026, 2, 1, 12, 0)).unwrap()
        else {
            panic!("expected recurrence");
        };
        assert_eq!(
            local_naive(next_due.unwrap()),
            date(2026, 2, 28).and_hms_opt(10, 0, 0).unwrap()
        );
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().due_anchor,
            Some(anchor_jan31)
        );

        // Edit due to Mar 15 10:00 via upsert_doc -> anchor resets; next
        // completion steps from Mar 15 (Apr 15), not from the stale Jan 31.
        let mut doc = u.get(id).unwrap().clone();
        doc.task.as_mut().unwrap().due = Some(local(2026, 3, 15, 10, 0));
        u.upsert_doc(doc).unwrap();
        let anchor_mar15 = local_naive(local(2026, 3, 15, 10, 0));
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().due_anchor,
            Some(anchor_mar15)
        );
        let TaskCompletion::Recurred { next_due, .. } =
            u.complete_task_impl(id, local(2026, 3, 16, 12, 0)).unwrap()
        else {
            panic!("expected recurrence");
        };
        assert_eq!(
            local_naive(next_due.unwrap()),
            date(2026, 4, 15).and_hms_opt(10, 0, 0).unwrap()
        );

        // Change frequency monthly -> weekly -> anchor resets to current due
        // (Apr 15 10:00); next completion is Apr 22 (weekly from Apr 15).
        let mut doc = u.get(id).unwrap().clone();
        doc.task.as_mut().unwrap().recurrence = Some(rec(RecurrenceFreq::Weekly, 1, None));
        u.upsert_doc(doc).unwrap();
        let anchor_apr15 = local_naive(local(2026, 4, 15, 10, 0));
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().due_anchor,
            Some(anchor_apr15)
        );
        let TaskCompletion::Recurred { next_due, .. } =
            u.complete_task_impl(id, local(2026, 4, 16, 12, 0)).unwrap()
        else {
            panic!("expected recurrence");
        };
        assert_eq!(
            local_naive(next_due.unwrap()),
            date(2026, 4, 22).and_hms_opt(10, 0, 0).unwrap()
        );

        // Clear due -> anchor cleared; re-add due -> fresh anchor (no stale).
        let mut doc = u.get(id).unwrap().clone();
        doc.task.as_mut().unwrap().due = None;
        u.upsert_doc(doc).unwrap();
        assert_eq!(u.get(id).unwrap().task.as_ref().unwrap().due_anchor, None);
        let mut doc = u.get(id).unwrap().clone();
        doc.task.as_mut().unwrap().due = Some(local(2026, 5, 10, 10, 0));
        u.upsert_doc(doc).unwrap();
        let anchor_may10 = local_naive(local(2026, 5, 10, 10, 0));
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().due_anchor,
            Some(anchor_may10)
        );
        let TaskCompletion::Recurred { next_due, .. } =
            u.complete_task_impl(id, local(2026, 5, 11, 12, 0)).unwrap()
        else {
            panic!("expected recurrence");
        };
        assert_eq!(
            local_naive(next_due.unwrap()),
            date(2026, 5, 17).and_hms_opt(10, 0, 0).unwrap()
        );

        // scheduled_date edits reconcile scheduled_anchor independently; only
        // `until` changes keep both anchors; removing recurrence clears both.
        let mut doc = u.get(id).unwrap().clone();
        doc.task.as_mut().unwrap().scheduled_date = Some(date(2026, 5, 10));
        u.upsert_doc(doc).unwrap();
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().scheduled_anchor,
            Some(date(2026, 5, 10))
        );
        let mut doc = u.get(id).unwrap().clone();
        doc.task.as_mut().unwrap().scheduled_date = Some(date(2026, 6, 1));
        u.upsert_doc(doc).unwrap();
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().scheduled_anchor,
            Some(date(2026, 6, 1))
        );
        let mut doc = u.get(id).unwrap().clone();
        doc.task.as_mut().unwrap().scheduled_date = None;
        u.upsert_doc(doc).unwrap();
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().scheduled_anchor,
            None
        );

        let mut doc = u.get(id).unwrap().clone();
        doc.task.as_mut().unwrap().scheduled_date = Some(date(2026, 6, 1));
        u.upsert_doc(doc).unwrap();
        let before_until = u.get(id).unwrap().task.as_ref().unwrap().due_anchor;
        let mut doc = u.get(id).unwrap().clone();
        doc.task
            .as_mut()
            .unwrap()
            .recurrence
            .as_mut()
            .unwrap()
            .until = Some(date(2027, 1, 1));
        u.upsert_doc(doc).unwrap();
        let after_until = u.get(id).unwrap().task.as_ref().unwrap();
        assert_eq!(
            after_until.due_anchor, before_until,
            "until change keeps anchor"
        );
        assert_eq!(after_until.scheduled_anchor, Some(date(2026, 6, 1)));

        let mut doc = u.get(id).unwrap().clone();
        doc.task.as_mut().unwrap().recurrence = None;
        u.upsert_doc(doc).unwrap();
        let task = u.get(id).unwrap().task.as_ref().unwrap();
        assert!(task.due_anchor.is_none());
        assert!(task.scheduled_anchor.is_none());
    }

    #[test]
    fn until_only_edit_does_not_reset_monthly_anchor() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let id = u.create_doc(DocType::Task, "Until only").unwrap();
        let mut doc = u.get(id).unwrap().clone();
        {
            let task = doc.task.as_mut().unwrap();
            task.due = Some(local(2026, 1, 31, 10, 0));
            task.recurrence = Some(rec(RecurrenceFreq::Monthly, 1, None));
        }
        u.upsert_doc(doc).unwrap();
        let anchor = local_naive(local(2026, 1, 31, 10, 0));
        let _ = u.complete_task_impl(id, local(2026, 2, 1, 12, 0)).unwrap();
        assert_eq!(due_local(&u, id).date(), date(2026, 2, 28));

        let mut doc = u.get(id).unwrap().clone();
        doc.task
            .as_mut()
            .unwrap()
            .recurrence
            .as_mut()
            .unwrap()
            .until = Some(date(2027, 1, 1));
        u.upsert_doc(doc).unwrap();
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().due_anchor,
            Some(anchor),
            "changing only until must keep the original anchor"
        );
        let TaskCompletion::Recurred { next_due, .. } =
            u.complete_task_impl(id, local(2026, 3, 1, 12, 0)).unwrap()
        else {
            panic!("expected recurrence");
        };
        assert_eq!(
            local_naive(next_due.unwrap()),
            date(2026, 3, 31).and_hms_opt(10, 0, 0).unwrap()
        );
    }

    #[test]
    fn task_data_conversion_initializes_and_reconciles_anchors() {
        let tmp = tempfile::tempdir().unwrap();
        let mut u = Universe::create(tmp.path(), "Test", "gargantua").unwrap();
        let id = u.create_doc(DocType::Note, "Convert").unwrap();
        let mut doc = u.get(id).unwrap().clone();
        doc.doc_type = DocType::Task;
        doc.task = Some(crate::model::TaskData {
            due: Some(local(2026, 7, 31, 10, 0)),
            recurrence: Some(rec(RecurrenceFreq::Monthly, 1, None)),
            ..Default::default()
        });
        u.upsert_doc(doc).unwrap();
        let anchor_jul31 = local_naive(local(2026, 7, 31, 10, 0));
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().due_anchor,
            Some(anchor_jul31)
        );

        // Remove task data completely, then recreate with a different due and
        // a stale anchor supplied by the caller: old task was None, so the
        // anchor is reinitialized from the new due.
        let mut doc = u.get(id).unwrap().clone();
        doc.doc_type = DocType::Note;
        doc.task = None;
        u.upsert_doc(doc).unwrap();
        assert!(u.get(id).unwrap().task.is_none());
        let mut doc = u.get(id).unwrap().clone();
        doc.doc_type = DocType::Task;
        doc.task = Some(crate::model::TaskData {
            due: Some(local(2026, 10, 31, 10, 0)),
            recurrence: Some(rec(RecurrenceFreq::Monthly, 1, None)),
            due_anchor: Some(anchor_jul31),
            ..Default::default()
        });
        u.upsert_doc(doc).unwrap();
        let anchor_oct31 = local_naive(local(2026, 10, 31, 10, 0));
        assert_eq!(
            u.get(id).unwrap().task.as_ref().unwrap().due_anchor,
            Some(anchor_oct31)
        );
    }
}
