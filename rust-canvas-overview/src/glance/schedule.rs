//! Calendar events & planner to-do section. OWNER: Worker D.

use chrono::{DateTime, Utc};
use comfy_table::presets::ASCII_FULL;
use comfy_table::{Cell, ContentArrangement, Table};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{course_id_from_context_code, GlanceContext};
use crate::client::CanvasClient;
use crate::error::CanvasError;

/// Canvas caps `context_codes[]` at 10 per calendar request.
const CONTEXT_CODES_PER_REQUEST: usize = 10;
/// Planner statuses that mean the item no longer needs action.
const DONE_STATUSES: [&str; 3] = ["submitted", "graded", "excused"];

#[derive(Debug, Clone, Default, Serialize)]
pub struct ScheduleEvent {
    pub course_id: Option<i64>,
    pub course: String,
    pub title: String,
    pub start_at: Option<DateTime<Utc>>,
    pub end_at: Option<DateTime<Utc>>,
    pub all_day: bool,
    pub location: Option<String>,
    pub html_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TodoItem {
    pub course_id: Option<i64>,
    pub course: String,
    pub title: String,
    /// Canvas `plannable_type`, e.g. "assignment", "quiz", "discussion_topic", "planner_note".
    pub kind: String,
    pub due_at: Option<DateTime<Utc>>,
    /// Truthy keys from the planner `submissions` object: "submitted", "graded", "missing",
    /// "late", "excused", "needs_grading", "has_feedback".
    pub status: Vec<String>,
    pub html_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ScheduleSection {
    pub events: Vec<ScheduleEvent>,
    pub todo: Vec<TodoItem>,
}

#[derive(Debug, Default, Deserialize)]
struct RawCalendarEvent {
    #[serde(default)]
    title: String,
    #[serde(default)]
    start_at: Option<DateTime<Utc>>,
    #[serde(default)]
    end_at: Option<DateTime<Utc>>,
    #[serde(default)]
    all_day: bool,
    #[serde(default)]
    location_name: Option<String>,
    #[serde(default)]
    context_code: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RawPlannable {
    #[serde(default)]
    title: String,
}

#[derive(Debug, Default, Deserialize)]
struct RawPlannerItem {
    #[serde(default)]
    plannable_type: String,
    #[serde(default)]
    plannable: RawPlannable,
    #[serde(default)]
    plannable_date: Option<DateTime<Utc>>,
    #[serde(default)]
    course_id: Option<i64>,
    #[serde(default)]
    context_code: Option<String>,
    #[serde(default)]
    submissions: Value,
    #[serde(default)]
    html_url: Option<String>,
}

/// Truthy keys of the planner `submissions` object; empty for `false`/non-objects.
fn truthy_submission_keys(value: &Value) -> Vec<String> {
    match value {
        Value::Object(map) => map
            .iter()
            .filter(|(_, v)| is_truthy(v))
            .map(|(k, _)| k.clone())
            .collect(),
        _ => Vec::new(),
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty() && s != "false",
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        _ => false,
    }
}

pub async fn fetch(
    client: &CanvasClient,
    ctx: &GlanceContext,
) -> Result<ScheduleSection, CanvasError> {
    let mut section = ScheduleSection::default();
    let codes = ctx.context_codes();
    if codes.is_empty() {
        return Ok(section);
    }

    let start_date = ctx.now.to_rfc3339();
    let end_date = (ctx.now + chrono::Duration::days(i64::from(ctx.days_ahead))).to_rfc3339();

    // (a) Calendar events, chunked to <= 10 context codes per request.
    let mut calendar_any_ok = false;
    let mut first_err: Option<CanvasError> = None;
    for chunk in codes.chunks(CONTEXT_CODES_PER_REQUEST) {
        let mut params: Vec<(&str, String)> = vec![
            ("type", "event".to_string()),
            ("start_date", start_date.clone()),
            ("end_date", end_date.clone()),
            ("per_page", "100".to_string()),
        ];
        for code in chunk {
            params.push(("context_codes[]", code.clone()));
        }
        match client
            .get_paginated::<RawCalendarEvent>("/api/v1/calendar_events", &params)
            .await
        {
            Ok(raw_events) => {
                calendar_any_ok = true;
                for raw in raw_events {
                    let course_id = raw
                        .context_code
                        .as_deref()
                        .and_then(course_id_from_context_code);
                    section.events.push(ScheduleEvent {
                        course_id,
                        course: course_id.map(|id| ctx.course_label(id)).unwrap_or_default(),
                        title: raw.title,
                        start_at: raw.start_at,
                        end_at: raw.end_at,
                        all_day: raw.all_day,
                        location: raw.location_name,
                        html_url: raw.html_url,
                    });
                }
            }
            Err(err) => {
                tracing::warn!(%err, "calendar events request failed, skipping chunk");
                first_err.get_or_insert(err);
            }
        }
    }

    // (b) Planner to-do items, one request for all relevant courses.
    let mut params: Vec<(&str, String)> = vec![
        ("start_date", start_date),
        ("end_date", end_date),
        ("per_page", "100".to_string()),
    ];
    for code in &codes {
        params.push(("context_codes[]", code.clone()));
    }
    let mut todo_any_ok = false;
    match client
        .get_paginated::<RawPlannerItem>("/api/v1/planner/items", &params)
        .await
    {
        Ok(raw_items) => {
            todo_any_ok = true;
            for raw in raw_items {
                let status = truthy_submission_keys(&raw.submissions);
                if status.iter().any(|s| DONE_STATUSES.contains(&s.as_str())) {
                    continue;
                }
                let course_id = raw.course_id.or_else(|| {
                    raw.context_code
                        .as_deref()
                        .and_then(course_id_from_context_code)
                });
                section.todo.push(TodoItem {
                    course_id,
                    course: course_id.map(|id| ctx.course_label(id)).unwrap_or_default(),
                    title: raw.plannable.title,
                    kind: raw.plannable_type,
                    due_at: raw.plannable_date,
                    status,
                    html_url: raw.html_url,
                });
            }
        }
        Err(err) => {
            tracing::warn!(%err, "planner items request failed, skipping");
            first_err.get_or_insert(err);
        }
    }

    section
        .events
        .sort_by_key(|event| (event.start_at.is_none(), event.start_at));
    section
        .todo
        .sort_by_key(|item| (item.due_at.is_none(), item.due_at));

    if !calendar_any_ok && !todo_any_ok {
        return Err(
            first_err.unwrap_or_else(|| CanvasError::Http("schedule endpoints failed".to_string()))
        );
    }

    Ok(section)
}

fn event_time_range(event: &ScheduleEvent) -> String {
    if event.all_day {
        return "all day".to_string();
    }
    match (event.start_at, event.end_at) {
        (Some(start), Some(end)) => {
            format!("{}\u{2013}{}", start.format("%H:%M"), end.format("%H:%M"))
        }
        (Some(start), None) => start.format("%H:%M").to_string(),
        _ => "-".to_string(),
    }
}

fn render_events(section: &ScheduleSection) -> String {
    let mut out = String::from("SCHEDULE\n");
    if section.events.is_empty() {
        out.push_str("  No events scheduled.\n");
        return out;
    }

    let mut current_day: Option<String> = None;
    for event in &section.events {
        let day = event
            .start_at
            .map(|dt| dt.format("%a %Y-%m-%d").to_string())
            .unwrap_or_else(|| "No start date".to_string());
        if current_day.as_ref() != Some(&day) {
            if current_day.is_some() {
                out.push('\n');
            }
            out.push_str(&day);
            out.push('\n');
            current_day = Some(day);
        }
        let mut line = format!(
            "  {}  {}  {}",
            event_time_range(event),
            event.course,
            event.title
        );
        if let Some(location) = &event.location {
            line.push_str(&format!(" @ {location}"));
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn format_due(due: Option<DateTime<Utc>>) -> String {
    match due {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => "-".to_string(),
    }
}

fn render_todo(section: &ScheduleSection) -> String {
    let mut out = String::from("\nTO-DO\n");
    if section.todo.is_empty() {
        out.push_str("  Nothing on your to-do list.\n");
        return out;
    }

    let mut table = Table::new();
    table
        .load_preset(ASCII_FULL)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec!["Course", "Item", "Type", "Due", "Status"]);

    for item in &section.todo {
        let status = if item.status.is_empty() {
            "-".to_string()
        } else {
            item.status.join(", ")
        };
        table.add_row(vec![
            Cell::new(&item.course),
            Cell::new(&item.title),
            Cell::new(&item.kind),
            Cell::new(format_due(item.due_at)),
            Cell::new(status),
        ]);
    }

    out.push_str(&table.to_string());
    out.push('\n');
    out
}

pub fn render(section: &ScheduleSection) -> String {
    let mut out = render_events(section);
    out.push_str(&render_todo(section));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truthy_keys_ignore_false_and_non_objects() {
        let value = serde_json::json!({"submitted": false, "missing": true, "late": "false"});
        assert_eq!(truthy_submission_keys(&value), vec!["missing"]);
        assert!(truthy_submission_keys(&serde_json::json!(false)).is_empty());
        assert!(truthy_submission_keys(&serde_json::Value::Null).is_empty());
    }
}
