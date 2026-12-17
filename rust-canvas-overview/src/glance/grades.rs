//! Grades & recent feedback section. OWNER: Worker B. Replace the stub bodies only.

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::GlanceContext;
use crate::client::CanvasClient;
use crate::error::CanvasError;

#[derive(Debug, Clone, Default, Serialize)]
pub struct CourseGrade {
    pub course_id: i64,
    pub course: String,
    pub current_score: Option<f64>,
    pub current_grade: Option<String>,
    pub final_score: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RecentFeedback {
    pub course_id: i64,
    pub course: String,
    pub assignment_id: i64,
    pub assignment: String,
    pub score: Option<f64>,
    pub points_possible: Option<f64>,
    pub grade: Option<String>,
    pub graded_at: Option<DateTime<Utc>>,
    pub comment_count: usize,
    pub html_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GradesSection {
    pub grades: Vec<CourseGrade>,
    pub recent_feedback: Vec<RecentFeedback>,
}

pub async fn fetch(
    _client: &CanvasClient,
    _ctx: &GlanceContext,
) -> Result<GradesSection, CanvasError> {
    Ok(GradesSection::default())
}

pub fn render(_section: &GradesSection) -> String {
    String::from("GRADES\n  (not implemented)\n")
}
