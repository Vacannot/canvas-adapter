use chrono::{DateTime, Utc};
use comfy_table::presets::ASCII_FULL;
use comfy_table::{Cell, ContentArrangement, Table};
use serde::Serialize;

use crate::cli::Section;
use crate::glance;
use crate::models::Course;
use crate::overview::{DueItem, Overview};

/// One rendered dashboard section: the text output plus the JSON payload.
pub enum SectionBody {
    Ok {
        text: String,
        json: serde_json::Value,
    },
    Failed(String),
}

fn course_label(course: &Course) -> String {
    match course.course_code.as_deref() {
        Some(code) if !code.trim().is_empty() => code.trim().to_string(),
        _ => course.name.clone(),
    }
}

fn format_due(due: Option<DateTime<Utc>>) -> String {
    match due {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => "-".to_string(),
    }
}

fn format_points(points: Option<f64>) -> String {
    match points {
        Some(p) if p.fract() == 0.0 => format!("{p:.0}"),
        Some(p) => format!("{p}"),
        None => "-".to_string(),
    }
}

fn items_table(items: &[DueItem]) -> Table {
    let mut table = Table::new();
    table
        .load_preset(ASCII_FULL)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec!["Course", "Assignment", "Due (UTC)", "Points"]);

    for item in items {
        table.add_row(vec![
            Cell::new(course_label(&item.course)),
            Cell::new(&item.assignment.name),
            Cell::new(format_due(item.assignment.due_at)),
            Cell::new(format_points(item.assignment.points_possible)),
        ]);
    }

    table
}

pub fn render_upcoming(overview: &Overview) -> String {
    let mut out = String::new();

    let window_days = overview.window_days;
    out.push_str(&format!("UPCOMING (next {window_days} days)\n"));
    if overview.upcoming.is_empty() {
        out.push_str(&format!("  Nothing due in the next {window_days} days.\n"));
    } else {
        out.push_str(&items_table(&overview.upcoming).to_string());
        out.push('\n');
    }

    out
}

pub fn render_late(overview: &Overview) -> String {
    let mut out = String::from("LATE / MISSING\n");
    if overview.late.is_empty() {
        out.push_str("  No late assignments - you're all caught up.\n");
    } else {
        out.push_str(&items_table(&overview.late).to_string());
        out.push('\n');
    }

    out
}

pub fn render_table(overview: &Overview) -> String {
    format!("{}\n{}", render_upcoming(overview), render_late(overview))
}

/// Render the assembled dashboard sections, separated by blank lines.
pub fn render_dashboard(parts: &[(Section, SectionBody)]) -> String {
    let mut out = String::new();
    for (index, (section, body)) in parts.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        match body {
            SectionBody::Ok { text, .. } => {
                out.push_str(text.trim_end_matches('\n'));
                out.push('\n');
            }
            SectionBody::Failed(error) => {
                out.push_str(section.title());
                out.push_str("\n  (unavailable: ");
                out.push_str(error);
                out.push_str(")\n");
            }
        }
    }
    out
}

/// Render the dashboard as a single JSON object: `generated_at`, `courses`
/// and one key per selected section; a failing section becomes
/// `{"error": "<message>"}`.
pub fn render_dashboard_json(
    now: DateTime<Utc>,
    courses: &[Course],
    parts: &[(Section, SectionBody)],
) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(&dashboard_json_value(now, courses, parts))
}

/// The dashboard JSON object (see `render_dashboard_json`) as a `serde_json::Value`.
pub fn dashboard_json_value(
    now: DateTime<Utc>,
    courses: &[Course],
    parts: &[(Section, SectionBody)],
) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    map.insert(
        "generated_at".to_string(),
        serde_json::json!(now.to_rfc3339()),
    );
    map.insert(
        "courses".to_string(),
        serde_json::Value::Array(
            courses
                .iter()
                .map(|course| {
                    serde_json::json!({
                        "id": course.id,
                        "name": course.name,
                        "label": glance::course_label(course),
                    })
                })
                .collect(),
        ),
    );
    for (section, body) in parts {
        let value = match body {
            SectionBody::Ok { json, .. } => json.clone(),
            SectionBody::Failed(error) => serde_json::json!({ "error": error }),
        };
        map.insert(section.json_key().to_string(), value);
    }
    serde_json::Value::Object(map)
}

#[derive(Serialize)]
struct JsonDueItem {
    course: String,
    course_id: i64,
    assignment: String,
    assignment_id: i64,
    due_at: String,
    points_possible: Option<f64>,
    html_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    days_until_due: Option<i64>,
}

#[derive(Serialize)]
struct JsonOverview {
    upcoming: Vec<JsonDueItem>,
    late: Vec<JsonDueItem>,
}

fn to_json_item(item: &DueItem, now: DateTime<Utc>) -> JsonDueItem {
    let days_until_due = item.assignment.due_at.map(|due| (due - now).num_days());

    JsonDueItem {
        course: course_label(&item.course),
        course_id: item.course.id,
        assignment: item.assignment.name.clone(),
        assignment_id: item.assignment.id,
        due_at: item
            .assignment
            .due_at
            .map(|due| due.to_rfc3339())
            .unwrap_or_default(),
        points_possible: item.assignment.points_possible,
        html_url: item.assignment.html_url.clone(),
        days_until_due,
    }
}

/// One due item in the established JSON shape (shared by the dashboard output).
pub fn due_item_json(item: &DueItem, now: DateTime<Utc>) -> serde_json::Value {
    serde_json::to_value(to_json_item(item, now)).unwrap_or(serde_json::Value::Null)
}

pub fn render_json(overview: &Overview) -> Result<String, serde_json::Error> {
    let now = Utc::now();
    let payload = JsonOverview {
        upcoming: overview
            .upcoming
            .iter()
            .map(|item| to_json_item(item, now))
            .collect(),
        late: overview
            .late
            .iter()
            .map(|item| to_json_item(item, now))
            .collect(),
    };

    serde_json::to_string_pretty(&payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_overview_renders_both_empty_states() {
        let out = render_table(&Overview::default());
        assert!(out.contains("UPCOMING"));
        assert!(out.contains("LATE / MISSING"));
        assert!(out.contains("Nothing due"));
        assert!(out.contains("No late assignments"));
    }

    #[test]
    fn empty_overview_json_has_stable_shape() {
        let json = render_json(&Overview::default()).expect("serialize");
        let value: serde_json::Value = serde_json::from_str(&json).expect("parse");
        assert_eq!(value["upcoming"], serde_json::json!([]));
        assert_eq!(value["late"], serde_json::json!([]));
    }
}
