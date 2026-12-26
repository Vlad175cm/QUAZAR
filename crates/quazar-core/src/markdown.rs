//! Markdown + YAML frontmatter handling, wikilinks, plain-text extraction and
//! sanitized HTML preview rendering.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::error::Result;
use crate::model::{
    AttachmentRef, DocType, Document, EventData, MissionData, ProjectData, TaskData,
};

// ---------------------------------------------------------------------------
// Frontmatter
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum TagsInput {
    List(Vec<String>),
    One(String),
}

fn deserialize_tags<'de, D>(deserializer: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<TagsInput>::deserialize(deserializer)?;
    Ok(match opt {
        None => Vec::new(),
        Some(TagsInput::List(list)) => list
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect(),
        Some(TagsInput::One(s)) => s
            .split([',', ' ', '\t', '\n'])
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect(),
    })
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// On-disk YAML frontmatter shape. Every field is optional when reading so
/// imported foreign Markdown files degrade gracefully.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Frontmatter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<Uuid>,
    #[serde(default, alias = "type", skip_serializing_if = "Option::is_none")]
    doc_type: Option<DocType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, deserialize_with = "deserialize_tags")]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_opened_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mission_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    constellation_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    daily_date: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task: Option<TaskData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    event: Option<EventData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<ProjectData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mission: Option<MissionData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<AttachmentRef>,
    #[serde(default, skip_serializing_if = "is_false")]
    pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

impl Frontmatter {
    fn from_document(doc: &Document) -> Self {
        Self {
            id: Some(doc.id),
            doc_type: Some(doc.doc_type),
            title: Some(doc.title.clone()),
            tags: doc.tags.clone(),
            created_at: Some(doc.created_at),
            updated_at: Some(doc.updated_at),
            last_opened_at: doc.last_opened_at,
            project_id: doc.project_id,
            mission_id: doc.mission_id,
            constellation_id: doc.constellation_id,
            daily_date: doc.daily_date,
            task: doc.task.clone(),
            event: doc.event.clone(),
            project: doc.project.clone(),
            mission: doc.mission.clone(),
            attachments: doc.attachments.clone(),
            pinned: doc.pinned,
            color: doc.color.clone(),
        }
    }
}

/// Serialize a document to a Markdown file with YAML frontmatter.
///
/// Layout:
///
/// ```text
/// ---
/// <yaml frontmatter>
/// ---
///
/// <markdown body>
/// ```
pub fn to_markdown(doc: &Document) -> Result<String> {
    let fm = Frontmatter::from_document(doc);
    let yaml = serde_yaml::to_string(&fm)?;
    let mut out = String::with_capacity(yaml.len() + doc.body.len() + 16);
    out.push_str("---\n");
    out.push_str(&yaml);
    if !yaml.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("---\n");
    if !doc.body.is_empty() {
        out.push('\n');
        out.push_str(&doc.body);
    }
    Ok(out)
}

/// Split raw Markdown into `(yaml, body_after_fence)`. Returns `None` when the
/// text does not start with a complete `--- ... ---` frontmatter block.
fn split_frontmatter(text: &str) -> Option<(&str, &str)> {
    let first_end = text.find('\n')?;
    let first_line = text[..first_end].trim_end_matches('\r');
    if first_line != "---" {
        return None;
    }
    let yaml_start = first_end + 1;
    let mut cursor = yaml_start;
    while cursor <= text.len() {
        let line_end = text[cursor..]
            .find('\n')
            .map(|p| cursor + p)
            .unwrap_or(text.len());
        let line = text[cursor..line_end].trim_end_matches('\r');
        if line == "---" || line == "..." {
            let yaml = &text[yaml_start..cursor];
            let after = if line_end < text.len() {
                line_end + 1
            } else {
                text.len()
            };
            return Some((yaml, &text[after..]));
        }
        if line_end >= text.len() {
            break;
        }
        cursor = line_end + 1;
    }
    None
}

fn strip_body_separator(body: &str) -> &str {
    if let Some(rest) = body.strip_prefix("\r\n") {
        rest
    } else if let Some(rest) = body.strip_prefix('\n') {
        rest
    } else {
        body
    }
}

/// Parse a document from Markdown text with YAML frontmatter.
///
/// Documents without frontmatter become [`DocType::Note`] with a generated
/// UUID, the first H1 as title (if any), and the whole text as body. Missing
/// frontmatter fields are filled with sensible defaults; malformed YAML or an
/// unknown document type is an error.
pub fn from_markdown(text: &str) -> Result<Document> {
    from_markdown_with_fallback(text, None)
}

/// Like [`from_markdown`], but uses `fallback_title` (typically the file stem)
/// when neither frontmatter nor the first H1 provides a title.
pub fn from_markdown_with_fallback(text: &str, fallback_title: Option<&str>) -> Result<Document> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let fallback = fallback_title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let Some((yaml, raw_body)) = split_frontmatter(text) else {
        let body = text.to_string();
        let title = first_h1(&body)
            .or_else(|| fallback.clone())
            .unwrap_or_else(|| DocType::Note.default_title().to_string());
        let mut doc = Document::new(DocType::Note, &title);
        doc.body = body;
        return Ok(doc);
    };

    let fm: Frontmatter = serde_yaml::from_str(yaml)?;
    let body = strip_body_separator(raw_body).to_string();
    let doc_type = fm.doc_type.unwrap_or(DocType::Note);
    let title = fm
        .title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .or_else(|| first_h1(&body))
        .or(fallback)
        .unwrap_or_else(|| doc_type.default_title().to_string());

    let now = Utc::now();
    let created_at = fm.created_at.or(fm.updated_at).unwrap_or(now);
    let updated_at = fm.updated_at.or(fm.created_at).unwrap_or(now);
    let task = fm
        .task
        .or_else(|| matches!(doc_type, DocType::Task).then(TaskData::default));
    let event = fm
        .event
        .or_else(|| matches!(doc_type, DocType::Event).then(EventData::default));
    let project = fm
        .project
        .or_else(|| matches!(doc_type, DocType::Project).then(ProjectData::default));
    let mission = fm
        .mission
        .or_else(|| matches!(doc_type, DocType::Mission).then(MissionData::default));

    Ok(Document {
        id: fm.id.unwrap_or_else(Uuid::new_v4),
        doc_type,
        title,
        body,
        tags: fm.tags,
        created_at,
        updated_at,
        last_opened_at: fm.last_opened_at,
        project_id: fm.project_id,
        mission_id: fm.mission_id,
        constellation_id: fm.constellation_id,
        daily_date: fm.daily_date,
        task,
        event,
        project,
        mission,
        attachments: fm.attachments,
        pinned: fm.pinned,
        color: fm.color,
    })
}

/// First ATX H1 heading (`# Title`) in `body`, ignoring fenced code blocks.
fn first_h1(body: &str) -> Option<String> {
    let mut fence: Option<(u8, usize)> = None;
    for line in body.lines() {
        if let Some((fc, flen)) = fence {
            if is_closing_fence(line, fc, flen) {
                fence = None;
            }
            continue;
        }
        if let Some(opening) = opening_fence(line) {
            fence = Some(opening);
            continue;
        }
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("# ") {
            let title = rest.trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Wikilinks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum Segment<'a> {
    Raw(&'a str),
    Wiki {
        embed: bool,
        raw: &'a str,
        inner: &'a str,
    },
}

fn line_end_of(input: &str, start: usize) -> usize {
    input[start..]
        .find('\n')
        .map(|p| start + p + 1)
        .unwrap_or(input.len())
}

fn stripped_fence_line(line: &str) -> Option<&str> {
    let no_eol = line.trim_end_matches(['\r', '\n']);
    let spaces = no_eol.bytes().take_while(|&b| b == b' ').count();
    if spaces > 3 {
        return None;
    }
    Some(&no_eol[spaces..])
}

pub(crate) fn opening_fence(line: &str) -> Option<(u8, usize)> {
    let t = stripped_fence_line(line)?;
    let first = *t.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let run = t.bytes().take_while(|&b| b == first).count();
    if run >= 3 {
        Some((first, run))
    } else {
        None
    }
}

pub(crate) fn is_closing_fence(line: &str, fence_char: u8, fence_len: usize) -> bool {
    let Some(t) = stripped_fence_line(line) else {
        return false;
    };
    let run = t.bytes().take_while(|&b| b == fence_char).count();
    run >= fence_len && t[run..].bytes().all(|b| b == b' ' || b == b'\t')
}

/// Find the end of an inline code span starting at `start` (which points at a
/// backtick). Returns the byte index just past the closing backtick run.
fn inline_code_end(input: &str, start: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    let n = bytes[start..].iter().take_while(|&&b| b == b'`').count();
    let mut j = start + n;
    while j < input.len() {
        if bytes[j] == b'`' {
            let run = bytes[j..].iter().take_while(|&&b| b == b'`').count();
            if run == n {
                return Some(j + run);
            }
            j += run;
        } else {
            j += 1;
        }
    }
    None
}

fn split_segments(input: &str) -> Vec<Segment<'_>> {
    let bytes = input.as_bytes();
    let len = input.len();
    let mut segments = Vec::new();
    let mut i = 0usize;
    let mut fence: Option<(u8, usize)> = None;

    while i < len {
        let at_line_start = i == 0 || bytes[i - 1] == b'\n';
        if (fence.is_some() || at_line_start) && i < len {
            let line_end = line_end_of(input, i);
            let line = &input[i..line_end];
            if let Some((fc, flen)) = fence {
                segments.push(Segment::Raw(line));
                i = line_end;
                if is_closing_fence(line, fc, flen) {
                    fence = None;
                }
                continue;
            } else if let Some(open) = opening_fence(line) {
                fence = Some(open);
                segments.push(Segment::Raw(line));
                i = line_end;
                continue;
            }
        }

        let b = bytes[i];
        if b == b'\n' {
            segments.push(Segment::Raw(&input[i..i + 1]));
            i += 1;
            continue;
        }
        if b == b'`' {
            if let Some(end) = inline_code_end(input, i) {
                segments.push(Segment::Raw(&input[i..end]));
                i = end;
                continue;
            }
            // Unmatched backtick: treat as plain text.
            segments.push(Segment::Raw(&input[i..i + 1]));
            i += 1;
            continue;
        }

        let embed = b == b'!' && input[i..].starts_with("![[");
        let wiki_start = if embed {
            i + 1
        } else if input[i..].starts_with("[[") {
            i
        } else {
            i + 1
        };

        if embed || wiki_start == i {
            let content_start = i + if embed { 3 } else { 2 };
            if let Some(rel_end) = input[content_start..].find("]]") {
                let close = content_start + rel_end;
                if !input[content_start..close].contains('\n') {
                    let inner = &input[content_start..close];
                    let target = inner
                        .split_once('|')
                        .map(|(t, _)| t)
                        .unwrap_or(inner)
                        .trim();
                    if !target.is_empty() {
                        let end = close + 2;
                        segments.push(Segment::Wiki {
                            embed,
                            raw: &input[i..end],
                            inner,
                        });
                        i = end;
                        continue;
                    }
                }
            }
        }

        // Plain text: consume up to the next interesting byte.
        let mut j = i + 1;
        while j < len {
            let c = bytes[j];
            if c == b'`' || c == b'[' || c == b'!' || c == b'\n' {
                break;
            }
            j += 1;
        }
        segments.push(Segment::Raw(&input[i..j]));
        i = j;
    }
    segments
}

/// Extract wikilink targets (`[[Title]]` / `[[Title|alias]]`) from Markdown.
///
/// Links inside fenced code blocks, inline code, and embeds (`![[...]]`) are
/// ignored. Results are trimmed and de-duplicated preserving first-seen order.
pub fn extract_wikilinks(body: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for seg in split_segments(body) {
        if let Segment::Wiki {
            embed: false,
            inner,
            ..
        } = seg
        {
            let target = inner
                .split_once('|')
                .map(|(t, _)| t)
                .unwrap_or(inner)
                .trim();
            if !target.is_empty() && seen.insert(target.to_lowercase()) {
                out.push(target.to_string());
            }
        }
    }
    out
}

/// Extract embed targets (`![[file.png]]` / `![[file.png|alias]]`) from
/// Markdown, ignoring code blocks and inline code.
pub(crate) fn extract_embeds(body: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for seg in split_segments(body) {
        if let Segment::Wiki {
            embed: true, inner, ..
        } = seg
        {
            let target = inner
                .split_once('|')
                .map(|(t, _)| t)
                .unwrap_or(inner)
                .trim();
            if !target.is_empty() && seen.insert(target.to_lowercase()) {
                out.push(target.to_string());
            }
        }
    }
    out
}

/// Extract Markdown image destinations (`![alt](dest)`) outside code blocks.
pub(crate) fn extract_image_targets(markdown: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for event in Parser::new_ext(markdown, md_options()) {
        if let Event::Start(Tag::Image { dest_url, .. }) = event {
            let target = dest_url.trim().to_string();
            if !target.is_empty() && seen.insert(target.to_lowercase()) {
                out.push(target);
            }
        }
    }
    out
}

/// Rewrite wikilinks that target `old_title` so they point to `new_title`.
///
/// Matching is case-insensitive after trimming; aliases and code blocks are
/// preserved unchanged.
pub fn rewrite_wikilinks(body: &str, old_title: &str, new_title: &str) -> String {
    let old = old_title.trim();
    let new = new_title.trim();
    if old.is_empty() || old == new {
        return body.to_string();
    }
    let old_lower = old.to_lowercase();
    let mut out = String::with_capacity(body.len());
    for seg in split_segments(body) {
        match seg {
            Segment::Raw(raw) => out.push_str(raw),
            Segment::Wiki {
                embed: true,
                raw,
                inner: _,
            } => out.push_str(raw),
            Segment::Wiki {
                embed: false,
                inner,
                ..
            } => {
                let (target_raw, alias) = match inner.split_once('|') {
                    Some((t, a)) => (t, Some(a)),
                    None => (inner, None),
                };
                let target = target_raw.trim();
                if target.to_lowercase() == old_lower {
                    match alias {
                        Some(alias) => {
                            out.push_str("[[");
                            out.push_str(new);
                            out.push('|');
                            out.push_str(alias);
                            out.push_str("]]");
                        }
                        None => {
                            out.push_str("[[");
                            out.push_str(new);
                            out.push_str("]]");
                        }
                    }
                } else {
                    out.push_str("[[");
                    out.push_str(inner);
                    out.push_str("]]");
                }
            }
        }
    }
    out
}

fn encode_href(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        let c = *b;
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'~') {
            out.push(c as char);
        } else {
            out.push('%');
            out.push_str(&format!("{c:02X}"));
        }
    }
    out
}

fn escape_md_label(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' | '[' | ']' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' | '\r' => out.push(' '),
            other => out.push(other),
        }
    }
    out
}

/// Convert wikilinks and embeds to Markdown links (`quazar://doc/...` and
/// `quazar://attachment/...`) so the Markdown parser can consume them.
fn wikilinks_to_markdown(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len() + 32);
    for seg in split_segments(markdown) {
        match seg {
            Segment::Raw(raw) => out.push_str(raw),
            Segment::Wiki { embed, inner, .. } => {
                let (target_raw, alias_raw) = match inner.split_once('|') {
                    Some((t, a)) => (t, a),
                    None => (inner, ""),
                };
                let target = target_raw.trim();
                let alias = alias_raw.trim();
                let label = if alias.is_empty() { target } else { alias };
                out.push('[');
                out.push_str(&escape_md_label(label));
                out.push_str("](quazar://");
                out.push_str(if embed { "attachment" } else { "doc" });
                out.push('/');
                out.push_str(&encode_href(target));
                out.push(')');
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Plain text / excerpts
// ---------------------------------------------------------------------------

fn md_options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// Strip Markdown syntax and raw HTML, returning readable plain text with
/// whitespace collapsed to single spaces.
pub fn plain_text(markdown: &str) -> String {
    let parser = Parser::new_ext(markdown, md_options());
    let mut raw = String::new();
    for event in parser {
        match event {
            Event::Text(t) => raw.push_str(&t),
            Event::Code(t) => raw.push_str(&t),
            Event::InlineMath(t) | Event::DisplayMath(t) => {
                raw.push_str(&t);
                raw.push(' ');
            }
            Event::SoftBreak | Event::HardBreak => raw.push(' '),
            Event::TaskListMarker(checked) => {
                raw.push_str(if checked { "[x] " } else { "[ ] " });
            }
            Event::Rule => raw.push(' '),
            Event::End(TagEnd::Paragraph)
            | Event::End(TagEnd::Heading(_))
            | Event::End(TagEnd::Item)
            | Event::End(TagEnd::BlockQuote(_))
            | Event::End(TagEnd::TableRow) => raw.push(' '),
            Event::End(TagEnd::TableCell) => raw.push(' '),
            // Raw HTML and HTML blocks are omitted from plain text.
            Event::Html(_) | Event::InlineHtml(_) => {}
            Event::FootnoteReference(_) => {}
            _ => {}
        }
    }
    let mut out = String::with_capacity(raw.len());
    let mut in_space = true;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            out.push(ch);
            in_space = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Plain-text excerpt of at most `max_chars` characters (including the
/// trailing `…` when truncated).
pub fn excerpt(markdown: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let text = plain_text(markdown);
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text;
    }
    let budget = max_chars.saturating_sub(1);
    let mut cut = budget;
    if let Some(last_space) = chars[..budget].iter().rposition(|c| c.is_whitespace()) {
        if last_space > budget / 2 {
            cut = last_space;
        }
    }
    let mut out: String = chars[..cut].iter().collect();
    while out.ends_with(' ') {
        out.pop();
    }
    out.push('…');
    out
}

// ---------------------------------------------------------------------------
// Sanitized HTML preview
// ---------------------------------------------------------------------------

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn has_scheme(s: &str) -> Option<&str> {
    let colon = s.find(':')?;
    let scheme = &s[..colon];
    let mut chars = scheme.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return None;
    }
    Some(scheme)
}

/// Allowlist for link hrefs: `http`, `https`, `mailto`, `quazar`, fragments
/// and safe relative paths. Anything else (javascript:, data:, file:, ...)
/// is rejected.
fn sanitize_href(dest: &str) -> Option<String> {
    // Reject control characters (ASCII C0/C1 and Unicode controls) anywhere in
    // the destination before any trimming or scheme/path checks: browsers strip
    // tabs/newlines inside schemes (e.g. "java\tscript:").
    if dest.chars().any(char::is_control) {
        return None;
    }
    let d = dest.trim();
    if d.is_empty() {
        return None;
    }
    if d.starts_with('#') {
        return Some(d.to_string());
    }
    if d.starts_with("//") {
        return None;
    }
    if let Some(scheme) = has_scheme(d) {
        let lower = scheme.to_ascii_lowercase();
        if matches!(lower.as_str(), "http" | "https" | "mailto" | "quazar") {
            return Some(d.to_string());
        }
        return None;
    }
    if d.starts_with('/') || d.starts_with('\\') {
        return None;
    }
    if d.split(['/', '\\']).any(|seg| seg == "..") {
        return None;
    }
    Some(d.to_string())
}

/// Images are only rendered when they point to a safe relative path. External
/// URLs, data URLs and absolute paths fall back to alt text.
fn is_safe_relative_image(dest: &str) -> bool {
    if dest.chars().any(char::is_control) {
        return false;
    }
    let d = dest.trim();
    if d.is_empty() || d.starts_with('/') || d.starts_with('\\') || d.starts_with("//") {
        return false;
    }
    if has_scheme(d).is_some() {
        return false;
    }
    !d.split(['/', '\\']).any(|seg| seg == "..")
}

fn html_attr(s: &str) -> String {
    escape_html(s)
}

/// Render sanitized HTML for previews.
///
/// * Raw HTML is escaped, never emitted as markup.
/// * Links are restricted to `http`, `https`, `mailto`, `quazar`, fragments
///   and relative paths.
/// * External images are replaced by their alt text; only safe relative image
///   paths produce `<img>` tags.
/// * Wikilinks become `<a href="quazar://doc/Target">label</a>` and embeds
///   become `<a href="quazar://attachment/File">label</a>`.
pub fn render_markdown_preview(markdown: &str) -> String {
    let prepared = wikilinks_to_markdown(markdown);
    let parser = Parser::new_ext(&prepared, md_options());
    let mut out = String::new();
    let mut stack: Vec<&'static str> = Vec::new();
    let mut image_depth: usize = 0;
    let mut in_thead = false;

    for event in parser {
        if image_depth > 0 {
            match event {
                Event::Text(t) => out.push_str(&escape_html(&t)),
                Event::Code(t) => out.push_str(&escape_html(&t)),
                Event::SoftBreak | Event::HardBreak => out.push(' '),
                Event::Html(t) | Event::InlineHtml(t) => out.push_str(&escape_html(&t)),
                Event::Start(_) => stack.push(""),
                Event::End(TagEnd::Image) => {
                    image_depth = image_depth.saturating_sub(1);
                    let close = stack.pop().unwrap_or("");
                    out.push_str(close);
                }
                Event::End(_) => {
                    let close = stack.pop().unwrap_or("");
                    out.push_str(close);
                }
                _ => {}
            }
            continue;
        }

        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    out.push_str("<p>");
                    stack.push("</p>\n");
                }
                Tag::Heading { level, .. } => {
                    let n = heading_number(level);
                    out.push_str(&format!("<h{n}>"));
                    let close: &'static str = match n {
                        1 => "</h1>\n",
                        2 => "</h2>\n",
                        3 => "</h3>\n",
                        4 => "</h4>\n",
                        5 => "</h5>\n",
                        _ => "</h6>\n",
                    };
                    stack.push(close);
                }
                Tag::BlockQuote(_) => {
                    out.push_str("<blockquote>\n");
                    stack.push("</blockquote>\n");
                }
                Tag::CodeBlock(kind) => {
                    match kind {
                        CodeBlockKind::Fenced(lang) if !lang.trim().is_empty() => {
                            let lang = lang.trim();
                            out.push_str(&format!(
                                "<pre><code class=\"language-{}\">",
                                html_attr(lang)
                            ));
                        }
                        _ => out.push_str("<pre><code>"),
                    }
                    stack.push("</code></pre>\n");
                }
                Tag::List(Some(1)) => {
                    out.push_str("<ol>\n");
                    stack.push("</ol>\n");
                }
                Tag::List(Some(start)) => {
                    out.push_str(&format!("<ol start=\"{start}\">\n"));
                    stack.push("</ol>\n");
                }
                Tag::List(None) => {
                    out.push_str("<ul>\n");
                    stack.push("</ul>\n");
                }
                Tag::Item => {
                    out.push_str("<li>");
                    stack.push("</li>\n");
                }
                Tag::Table(_) => {
                    out.push_str("<table>\n");
                    stack.push("</table>\n");
                }
                Tag::TableHead => {
                    in_thead = true;
                    out.push_str("<thead><tr>");
                    stack.push("</tr></thead>\n");
                }
                Tag::TableRow => {
                    out.push_str("<tr>");
                    stack.push("</tr>\n");
                }
                Tag::TableCell => {
                    if in_thead {
                        out.push_str("<th>");
                        stack.push("</th>");
                    } else {
                        out.push_str("<td>");
                        stack.push("</td>");
                    }
                }
                Tag::Emphasis => {
                    out.push_str("<em>");
                    stack.push("</em>");
                }
                Tag::Strong => {
                    out.push_str("<strong>");
                    stack.push("</strong>");
                }
                Tag::Strikethrough => {
                    out.push_str("<del>");
                    stack.push("</del>");
                }
                Tag::Link {
                    dest_url, title, ..
                } => {
                    if let Some(href) = sanitize_href(&dest_url) {
                        out.push_str("<a href=\"");
                        out.push_str(&html_attr(&href));
                        out.push('"');
                        if !title.is_empty() {
                            out.push_str(" title=\"");
                            out.push_str(&html_attr(&title));
                            out.push('"');
                        }
                        out.push('>');
                        stack.push("</a>");
                    } else {
                        out.push_str("<span class=\"link-disabled\">");
                        stack.push("</span>");
                    }
                }
                Tag::Image { dest_url, .. } => {
                    image_depth += 1;
                    if is_safe_relative_image(&dest_url) {
                        out.push_str("<img src=\"");
                        out.push_str(&html_attr(dest_url.trim()));
                        out.push_str("\" alt=\"");
                        stack.push("\" loading=\"lazy\">");
                    } else {
                        out.push_str("<span class=\"image-alt\">");
                        stack.push("</span>");
                    }
                }
                Tag::HtmlBlock
                | Tag::FootnoteDefinition(_)
                | Tag::MetadataBlock(_)
                | Tag::DefinitionList
                | Tag::DefinitionListTitle
                | Tag::DefinitionListDefinition => {
                    stack.push("");
                }
            },
            Event::End(tag) => {
                let close = stack.pop().unwrap_or("");
                out.push_str(close);
                if matches!(tag, TagEnd::TableHead) {
                    in_thead = false;
                }
            }
            Event::Text(t) => out.push_str(&escape_html(&t)),
            Event::Code(t) => {
                out.push_str("<code>");
                out.push_str(&escape_html(&t));
                out.push_str("</code>");
            }
            Event::InlineMath(t) => {
                out.push_str("<code class=\"math\">");
                out.push_str(&escape_html(&t));
                out.push_str("</code>");
            }
            Event::DisplayMath(t) => {
                out.push_str("<span class=\"math\">");
                out.push_str(&escape_html(&t));
                out.push_str("</span>");
            }
            Event::Html(t) | Event::InlineHtml(t) => out.push_str(&escape_html(&t)),
            Event::FootnoteReference(label) => {
                out.push_str("[^");
                out.push_str(&escape_html(&label));
                out.push(']');
            }
            Event::SoftBreak => out.push('\n'),
            Event::HardBreak => out.push_str("<br>\n"),
            Event::Rule => out.push_str("<hr>\n"),
            Event::TaskListMarker(checked) => {
                if checked {
                    out.push_str("<input type=\"checkbox\" disabled checked>");
                } else {
                    out.push_str("<input type=\"checkbox\" disabled>");
                }
            }
        }
    }
    out
}

fn heading_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}
