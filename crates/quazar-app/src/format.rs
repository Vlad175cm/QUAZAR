//! Pure formatting, parsing and small text helpers shared by the UI.
//!
//! All user-visible dates use International English (`26 Dec 2026`), 24-hour
//! time and a Monday-first week. Timestamps are stored in UTC by `quazar-core`
//! and displayed in the system local timezone.

use chrono::{
    DateTime, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc,
};
use eframe::egui::Color32;
use pulldown_cmark::{Event as MdEvent, Options, Parser};

/// Format a calendar date as `26 Dec 2026`.
pub fn fmt_date(date: NaiveDate) -> String {
    date.format("%d %b %Y").to_string()
}

/// Format a calendar date with a short weekday prefix: `Sat, 26 Dec 2026`.
pub fn fmt_date_weekday(date: NaiveDate) -> String {
    date.format("%a, %d %b %Y").to_string()
}

/// Full weekday name (`Saturday`).
pub fn fmt_weekday(date: NaiveDate) -> String {
    date.format("%A").to_string()
}

/// Local date + 24-hour time: `26 Dec 2026 18:00`.
pub fn fmt_datetime_utc(dt: DateTime<Utc>) -> String {
    dt.with_timezone(&Local)
        .format("%d %b %Y %H:%M")
        .to_string()
}

/// Local date + 24-hour time from a local timestamp.
pub fn fmt_datetime_local(dt: DateTime<Local>) -> String {
    dt.format("%d %b %Y %H:%M").to_string()
}

/// Local 24-hour time: `18:00`.
pub fn fmt_time_utc(dt: DateTime<Utc>) -> String {
    dt.with_timezone(&Local).format("%H:%M").to_string()
}

/// Month title for a `(year, month)` pair: `December 2026`.
pub fn fmt_month_year(year: i32, month: u32) -> String {
    NaiveDate::from_ymd_opt(year, month.clamp(1, 12), 1)
        .map(|d| d.format("%B %Y").to_string())
        .unwrap_or_else(|| format!("{year:04}-{month:02}"))
}

/// Absolute path or file name for display (last component).
pub fn file_name_of(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// Human-readable byte size: `512 B`, `1.4 KB`, `2.0 MB`.
pub fn fmt_bytes(size: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let s = size as f64;
    if s < KB {
        format!("{size} B")
    } else if s < MB {
        format!("{:.1} KB", s / KB)
    } else {
        format!("{:.1} MB", s / MB)
    }
}

/// Format a UTC timestamp as the local `YYYY-MM-DD HH:MM` edit string.
pub fn utc_to_input_datetime(dt: DateTime<Utc>) -> String {
    dt.with_timezone(&Local)
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

/// Format a calendar date as the `YYYY-MM-DD` edit string.
pub fn date_to_input(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// Parse `YYYY-MM-DD HH:MM` as local time and convert to UTC.
pub fn parse_local_datetime(s: &str) -> Result<DateTime<Utc>, String> {
    let trimmed = s.trim();
    let ndt = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S"))
        .map_err(|_| "Use YYYY-MM-DD HH:MM".to_string())?;
    match Local.from_local_datetime(&ndt) {
        LocalResult::Single(dt) => Ok(dt.with_timezone(&Utc)),
        LocalResult::Ambiguous(a, _) => Ok(a.with_timezone(&Utc)),
        LocalResult::None => Err("That local time does not exist".to_string()),
    }
}

/// Parse `YYYY-MM-DD` as a calendar date.
pub fn parse_local_date(s: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").map_err(|_| "Use YYYY-MM-DD".to_string())
}

/// Convert a local date to UTC midnight (the representation used by all-day events).
pub fn date_to_utc_midnight(date: NaiveDate) -> DateTime<Utc> {
    date.and_hms_opt(0, 0, 0)
        .map(|ndt| Utc.from_utc_datetime(&ndt))
        .unwrap_or_else(Utc::now)
}

/// Local calendar date to a UTC timestamp at the given local wall-clock time.
pub fn local_datetime_to_utc(date: NaiveDate, hour: u32, minute: u32) -> DateTime<Utc> {
    let ndt = date
        .and_hms_opt(hour.min(23), minute.min(59), 0)
        .unwrap_or_else(|| date.and_hms_opt(0, 0, 0).unwrap_or_default());
    match Local.from_local_datetime(&ndt) {
        LocalResult::Single(dt) => dt.with_timezone(&Utc),
        LocalResult::Ambiguous(a, _) => a.with_timezone(&Utc),
        LocalResult::None => Utc.from_utc_datetime(&ndt),
    }
}

/// Next full local hour strictly after `now` (used for new events).
pub fn next_local_full_hour(now: DateTime<Local>) -> DateTime<Local> {
    let base = now + Duration::hours(1);
    base.with_minute(0)
        .and_then(|d| d.with_second(0))
        .and_then(|d| d.with_nanosecond(0))
        .unwrap_or(base)
}

/// Local calendar date of a UTC timestamp.
pub fn local_date_of(dt: DateTime<Utc>) -> NaiveDate {
    dt.with_timezone(&Local).date_naive()
}

/// Calendar date an event occurrence is placed on: UTC date for all-day
/// events, local date of the start for timed events.
pub fn occurrence_date(start: DateTime<Utc>, all_day: bool) -> NaiveDate {
    if all_day {
        start.date_naive()
    } else {
        local_date_of(start)
    }
}

/// Convert a timed event range into an all-day range (UTC midnight of the
/// local calendar dates). The all-day end date is **inclusive**: a same-day
/// timed event maps to `start_date == end_date` (one day).
pub fn convert_timed_to_all_day(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let start_date = local_date_of(start);
    let mut end_date = local_date_of(end);
    if end_date < start_date {
        end_date = start_date;
    }
    (
        date_to_utc_midnight(start_date),
        date_to_utc_midnight(end_date),
    )
}

/// Convert an all-day range (inclusive end date, UTC midnight) into a timed
/// range. A single-day all-day event becomes 09:00–10:00 local on that day;
/// a multi-day event becomes 09:00 on the first day to 17:00 on the last day.
pub fn convert_all_day_to_timed(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let start_date = start.date_naive();
    let mut end_date = end.date_naive();
    if end_date < start_date {
        end_date = start_date;
    }
    if end_date == start_date {
        (
            local_datetime_to_utc(start_date, 9, 0),
            local_datetime_to_utc(start_date, 10, 0),
        )
    } else {
        (
            local_datetime_to_utc(start_date, 9, 0),
            local_datetime_to_utc(end_date, 17, 0),
        )
    }
}

/// Validate an event range using core semantics: timed events need
/// `end > start`; all-day events (UTC midnight, inclusive end date) need
/// `end_date >= start_date` (start == end is a valid single day).
pub fn validate_event_range(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    all_day: bool,
) -> Result<(), String> {
    if all_day {
        if end.date_naive() >= start.date_naive() {
            Ok(())
        } else {
            Err("End date must be on or after start date".to_string())
        }
    } else if end > start {
        Ok(())
    } else {
        Err("End must be after start".to_string())
    }
}

/// Day badge relative to today: `Today`, `Tomorrow`, `Yesterday` or `None`.
pub fn relative_day_badge(date: NaiveDate, today: NaiveDate) -> Option<&'static str> {
    if date == today {
        Some("Today")
    } else if date == today + Duration::days(1) {
        Some("Tomorrow")
    } else if date == today - Duration::days(1) {
        Some("Yesterday")
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------

/// sRGB channel (`0..=1`) to linear RGB.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear RGB channel to sRGB (`0..=1`).
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Convert linear RGB (`0..=1`) to an opaque egui color.
pub fn linear_to_color32(rgb: [f32; 3]) -> Color32 {
    Color32::from_rgb(
        (linear_to_srgb(rgb[0]) * 255.0).round().clamp(0.0, 255.0) as u8,
        (linear_to_srgb(rgb[1]) * 255.0).round().clamp(0.0, 255.0) as u8,
        (linear_to_srgb(rgb[2]) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Parse `#rrggbb` / `rrggbb` / `#rgb` into linear RGB (`0..=1`).
/// Returns `None` for malformed input.
pub fn parse_hex_color(hex: &str) -> Option<[f32; 3]> {
    let s = hex.trim().trim_start_matches('#');
    // Slicing below uses byte indices; reject non-ASCII input up front so
    // multibyte characters can never split a code point (and panic).
    if !s.is_ascii() {
        return None;
    }
    let (r, g, b) = match s.len() {
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            (r, g, b)
        }
        3 => {
            let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
            (r, g, b)
        }
        _ => return None,
    };
    Some([
        srgb_to_linear(r as f32 / 255.0),
        srgb_to_linear(g as f32 / 255.0),
        srgb_to_linear(b as f32 / 255.0),
    ])
}

/// Parse a hex color and convert it back to an sRGB egui color (for UI dots).
/// Malformed values fall back to cool blue (`#9ecbff`).
pub fn hex_to_color32(hex: &str) -> Color32 {
    let rgb = parse_hex_color(hex)
        .unwrap_or_else(|| parse_hex_color("#9ecbff").unwrap_or([0.35, 0.6, 1.0]));
    linear_to_color32(rgb)
}

// ---------------------------------------------------------------------------
// Markdown checklist helper
// ---------------------------------------------------------------------------

/// Parser options shared by the checklist helper and the Markdown preview so
/// task-list indices always agree between the two.
pub fn markdown_options() -> Options {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts
}

/// Byte range of the `[ ]` / `[x]` / `[X]` marker of the `index`-th task-list
/// item, in the same order the preview renders them (fenced/indented code,
/// quotes and duplicates are handled by pulldown-cmark itself).
fn task_marker_range(body: &str, index: usize) -> Option<std::ops::Range<usize>> {
    let mut seen = 0usize;
    for (event, range) in Parser::new_ext(body, markdown_options()).into_offset_iter() {
        if matches!(event, MdEvent::TaskListMarker(_)) {
            if seen == index {
                return Some(range);
            }
            seen += 1;
        }
    }
    None
}

/// Number of GFM task-list items in `body` (real task markers, ignoring code
/// blocks and non-task lines).
pub fn checklist_item_count(body: &str) -> usize {
    Parser::new_ext(body, markdown_options())
        .filter(|event| matches!(event, MdEvent::TaskListMarker(_)))
        .count()
}

/// Toggle the `index`-th (0-based, document order) task-list item in `body`,
/// returning the new body. Returns `None` when the index is out of range.
///
/// The marker is located with the same pulldown-cmark parser/options as the
/// preview, so indices cannot desync on fenced code, indented code,
/// blockquotes or duplicate lines.
pub fn toggle_checklist_item(body: &str, index: usize) -> Option<String> {
    let range = task_marker_range(body, index)?;
    let bytes = body.as_bytes();
    let start = range.start;
    if start + 2 >= bytes.len() || bytes[start] != b'[' || bytes[start + 2] != b']' {
        return None;
    }
    let new_state = match bytes[start + 1] {
        b' ' => b'x',
        b'x' | b'X' => b' ',
        _ => return None,
    };
    let mut out = String::with_capacity(body.len());
    out.push_str(&body[..start + 1]);
    out.push(new_state as char);
    out.push_str(&body[start + 2..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_and_time_formatting_is_international_english() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        assert_eq!(fmt_date(d), "26 Dec 2026");
        assert_eq!(fmt_date_weekday(d), "Sat, 26 Dec 2026");
        assert_eq!(fmt_weekday(d), "Saturday");
        assert_eq!(fmt_month_year(2026, 12), "December 2026");
        assert_eq!(date_to_input(d), "2026-12-26");
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(2048), "2.0 KB");

        // Round trip via local time.
        let dt = parse_local_datetime("2026-12-26 18:05").unwrap();
        assert_eq!(fmt_datetime_utc(dt), "26 Dec 2026 18:05");
        assert_eq!(utc_to_input_datetime(dt), "2026-12-26 18:05");
        assert_eq!(fmt_time_utc(dt), "18:05");
        assert!(parse_local_datetime("2026-12-26").is_err());
        assert!(parse_local_datetime("garbage").is_err());
        assert!(parse_local_date("2026-12-26").is_ok());
        assert!(parse_local_date("12/26/2026").is_err());
    }

    #[test]
    fn relative_day_badges() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        assert_eq!(relative_day_badge(today, today), Some("Today"));
        assert_eq!(
            relative_day_badge(today + Duration::days(1), today),
            Some("Tomorrow")
        );
        assert_eq!(
            relative_day_badge(today - Duration::days(1), today),
            Some("Yesterday")
        );
        assert_eq!(relative_day_badge(today + Duration::days(5), today), None);
    }

    #[test]
    fn hex_color_parsing_and_conversion() {
        let lin = parse_hex_color("#6ea8fe").unwrap();
        assert!((linear_to_srgb(lin[0]) - 0x6e as f32 / 255.0).abs() < 1e-3);
        assert!((linear_to_srgb(lin[1]) - 0xa8 as f32 / 255.0).abs() < 1e-3);
        assert!((linear_to_srgb(lin[2]) - 0xfe as f32 / 255.0).abs() < 1e-3);
        assert_eq!(parse_hex_color("#fff"), parse_hex_color("ffffff"));
        assert!(parse_hex_color("#12").is_none());
        assert!(parse_hex_color("zzzzzz").is_none());
        assert_eq!(linear_to_color32([1.0, 1.0, 1.0]), Color32::WHITE);
        assert_eq!(linear_to_color32([0.0, 0.0, 0.0]), Color32::BLACK);
    }

    #[test]
    fn checklist_toggle_helper_flips_the_right_item() {
        let body = "# Notes\n\n- [ ] first\n- [x] second\n  - [ ] nested\n- regular\n";
        assert_eq!(checklist_item_count(body), 3);
        let toggled = toggle_checklist_item(body, 0).unwrap();
        assert_eq!(
            toggled,
            "# Notes\n\n- [x] first\n- [x] second\n  - [ ] nested\n- regular\n"
        );
        let toggled = toggle_checklist_item(body, 1).unwrap();
        assert!(toggled.contains("- [ ] second"));
        let toggled = toggle_checklist_item(body, 2).unwrap();
        assert!(toggled.contains("  - [x] nested"));
        assert!(toggle_checklist_item(body, 3).is_none());
        // Windows line endings and missing trailing newline are preserved.
        let crlf = "- [ ] one\r\n- [x] two";
        assert_eq!(
            toggle_checklist_item(crlf, 1).unwrap(),
            "- [ ] one\r\n- [ ] two"
        );
        // Non-task lines are ignored.
        assert_eq!(
            checklist_item_count("- just a list item\n- [y] nope\n[x] nope"),
            0
        );
    }

    #[test]
    fn all_day_and_next_hour_helpers() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let midnight = date_to_utc_midnight(d);
        assert_eq!(occurrence_date(midnight, true), d);
        let dt = parse_local_datetime("2026-12-26 18:00").unwrap();
        assert_eq!(occurrence_date(dt, false), d);

        let local = Local.with_ymd_and_hms(2026, 12, 26, 18, 42, 10).unwrap();
        let next = next_local_full_hour(local);
        assert_eq!(next.hour(), 19);
        assert_eq!(next.minute(), 0);
        assert_eq!(next.second(), 0);
    }

    #[test]
    fn hex_color_rejects_non_ascii_without_panicking() {
        for bad in ["éa", "aкbcd", "#éa", "é", "#ééé", "0xéa"] {
            assert!(
                parse_hex_color(bad).is_none(),
                "non-ASCII input {bad:?} must be rejected"
            );
            // hex_to_color32 must never panic and falls back to the default blue.
            let c = hex_to_color32(bad);
            assert_eq!(c, hex_to_color32("#9ecbff"));
        }
        // Mixed ASCII around multibyte chars is also rejected safely.
        assert!(parse_hex_color("aéa").is_none());
        assert!(parse_hex_color("  #6ea8fe  ").is_some());
    }

    #[test]
    fn all_day_conversion_helpers() {
        let d26 = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let d27 = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();

        // Single-day timed 09:00–10:00 -> all-day same start/end date (one day).
        let start = parse_local_datetime("2026-12-26 09:00").unwrap();
        let end = parse_local_datetime("2026-12-26 10:00").unwrap();
        let (a_start, a_end) = convert_timed_to_all_day(start, end);
        assert_eq!(a_start, date_to_utc_midnight(d26));
        assert_eq!(a_end, date_to_utc_midnight(d26));
        assert!(validate_event_range(a_start, a_end, true).is_ok());

        // Back to timed: single-day all-day -> 09:00–10:00 local on the same day.
        let (t_start, t_end) = convert_all_day_to_timed(a_start, a_end);
        assert_eq!(t_start, start);
        assert_eq!(t_end, end);
        assert!(validate_event_range(t_start, t_end, false).is_ok());

        // Multi-day timed (26th 18:00 → 27th 10:00) -> all-day 26..=27.
        let m_start = parse_local_datetime("2026-12-26 18:00").unwrap();
        let m_end = parse_local_datetime("2026-12-27 10:00").unwrap();
        let (a_start, a_end) = convert_timed_to_all_day(m_start, m_end);
        assert_eq!(a_start, date_to_utc_midnight(d26));
        assert_eq!(a_end, date_to_utc_midnight(d27));
        assert!(validate_event_range(a_start, a_end, true).is_ok());

        // Multi-day all-day -> timed 09:00 on the first day to 17:00 on the last.
        let (t_start, t_end) = convert_all_day_to_timed(a_start, a_end);
        assert_eq!(t_start, parse_local_datetime("2026-12-26 09:00").unwrap());
        assert_eq!(t_end, parse_local_datetime("2026-12-27 17:00").unwrap());
        assert!(validate_event_range(t_start, t_end, false).is_ok());

        // All-day start == end is valid (one day); end before start is invalid.
        assert!(
            validate_event_range(date_to_utc_midnight(d26), date_to_utc_midnight(d26), true)
                .is_ok()
        );
        assert!(
            validate_event_range(date_to_utc_midnight(d27), date_to_utc_midnight(d26), true)
                .is_err()
        );
        // Timed events still require end > start.
        assert!(validate_event_range(start, start, false).is_err());
        assert!(validate_event_range(end, start, false).is_err());
        // Invalid all-day (end before start) converts to a same-day timed range.
        let (t_start, t_end) =
            convert_all_day_to_timed(date_to_utc_midnight(d26), date_to_utc_midnight(d27));
        assert!(t_end > t_start);
    }

    #[test]
    fn checklist_toggle_ignores_fenced_code_before_real_items() {
        let body = "```\n- [ ] inside fence\n```\n\n- [ ] real one\n- [x] real two\n";
        assert_eq!(checklist_item_count(body), 2);
        let toggled = toggle_checklist_item(body, 0).unwrap();
        assert!(
            toggled.contains("- [ ] inside fence"),
            "fence must stay untouched"
        );
        assert!(toggled.contains("- [x] real one"));
        assert!(toggled.contains("- [x] real two"));
        let toggled = toggle_checklist_item(body, 1).unwrap();
        assert!(toggled.contains("- [ ] real two"));
        assert!(toggled.contains("- [ ] real one"));
        assert!(toggle_checklist_item(body, 2).is_none());
    }

    #[test]
    fn checklist_toggle_ignores_indented_code_and_handles_blockquotes() {
        // 4-space indented code block is not a task list.
        let indented = "    - [ ] indented code\n\n- [ ] real\n";
        assert_eq!(checklist_item_count(indented), 1);
        let toggled = toggle_checklist_item(indented, 0).unwrap();
        assert!(toggled.contains("    - [ ] indented code"));
        assert!(toggled.contains("- [x] real"));

        // Blockquote task item is a real task marker and toggles in order.
        let quoted = "> - [ ] quoted\n\n- [ ] normal\n";
        assert_eq!(checklist_item_count(quoted), 2);
        let toggled0 = toggle_checklist_item(quoted, 0).unwrap();
        assert!(toggled0.contains("> - [x] quoted"));
        assert!(toggled0.contains("- [ ] normal"));
        let toggled1 = toggle_checklist_item(quoted, 1).unwrap();
        assert!(toggled1.contains("> - [ ] quoted"));
        assert!(toggled1.contains("- [x] normal"));
    }

    #[test]
    fn checklist_toggle_handles_duplicate_lines_and_upper_x() {
        let dup = "- [ ] same\n- [ ] same\n";
        assert_eq!(checklist_item_count(dup), 2);
        let first = toggle_checklist_item(dup, 0).unwrap();
        assert_eq!(first, "- [x] same\n- [ ] same\n");
        let second = toggle_checklist_item(dup, 1).unwrap();
        assert_eq!(second, "- [ ] same\n- [x] same\n");
        assert_eq!(
            toggle_checklist_item("- [X] done\n", 0).unwrap(),
            "- [ ] done\n"
        );
    }
}
