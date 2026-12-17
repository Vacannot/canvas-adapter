//! "At a glance" dashboard sections beyond upcoming/late assignments.
//!
//! FROZEN CONTRACT (see PLAN.md, Phase 2). Each section module exposes:
//!   - a `#[derive(Debug, Clone, Default, Serialize)]` section struct,
//!   - `pub async fn fetch(client: &CanvasClient, ctx: &GlanceContext) -> Result<Section, CanvasError>`,
//!   - `pub fn render(section: &Section) -> String` (plain text, titled, friendly empty state).
//!
//! Section owners must not change `GlanceContext` or this file's helpers.

use chrono::{DateTime, Utc};

use crate::models::Course;

pub mod grades;
pub mod news;
pub mod schedule;

/// Shared inputs for every section fetch. `now` is injectable for deterministic tests.
#[derive(Debug, Clone)]
pub struct GlanceContext {
    pub now: DateTime<Utc>,
    /// Look-ahead window for future items (events, to-dos).
    pub days_ahead: u32,
    /// Look-back window for recent items (announcements, feedback).
    pub days_back: u32,
    /// Relevant (active, current-term) courses, already fetched by the caller.
    pub courses: Vec<Course>,
}

impl GlanceContext {
    /// `course_<id>` context codes for every relevant course (for `context_codes[]` params).
    pub fn context_codes(&self) -> Vec<String> {
        self.courses
            .iter()
            .map(|c| format!("course_{}", c.id))
            .collect()
    }

    /// Short display label for a course id; falls back to `course <id>` when unknown.
    pub fn course_label(&self, course_id: i64) -> String {
        self.courses
            .iter()
            .find(|c| c.id == course_id)
            .map(course_label)
            .unwrap_or_else(|| format!("course {course_id}"))
    }
}

/// Short display label: trimmed `course_code` if present, else the course name.
pub fn course_label(course: &Course) -> String {
    match course.course_code.as_deref() {
        Some(code) if !code.trim().is_empty() => code.trim().to_string(),
        _ => course.name.clone(),
    }
}

/// Parse a Canvas `context_code` like `course_123` into `123`.
pub fn course_id_from_context_code(code: &str) -> Option<i64> {
    code.strip_prefix("course_")?.parse().ok()
}
