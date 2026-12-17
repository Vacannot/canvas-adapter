//! Calendar events & planner to-do section. OWNER: Worker D. Replace the stub bodies only.

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::GlanceContext;
use crate::client::CanvasClient;
use crate::error::CanvasError;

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

pub async fn fetch(
    _client: &CanvasClient,
    _ctx: &GlanceContext,
) -> Result<ScheduleSection, CanvasError> {
    Ok(ScheduleSection::default())
}

pub fn render(_section: &ScheduleSection) -> String {
    String::from("SCHEDULE\n  (not implemented)\n")
}
