//! Grades & recent feedback section. OWNER: Worker B. Replace the stub bodies only.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use comfy_table::presets::ASCII_FULL;
use comfy_table::{Cell, ContentArrangement, Table};
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::GlanceContext;
use crate::client::CanvasClient;
use crate::error::CanvasError;

const FEEDBACK_LIMIT: usize = 15;
const FEEDBACK_CONCURRENCY: usize = 6;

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

#[derive(Debug, Default, Deserialize)]
struct RawGrades {
    #[serde(default)]
    current_score: Option<f64>,
    #[serde(default)]
    current_grade: Option<String>,
    #[serde(default)]
    final_score: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct RawEnrollment {
    #[serde(default)]
    course_id: i64,
    #[serde(default)]
    grades: Option<RawGrades>,
}

#[derive(Debug, Default, Deserialize)]
struct RawAssignment {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    points_possible: Option<f64>,
    #[serde(default)]
    html_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawSubmission {
    #[serde(default)]
    assignment_id: i64,
    #[serde(default)]
    score: Option<f64>,
    #[serde(default)]
    grade: Option<String>,
    #[serde(default)]
    graded_at: Option<DateTime<Utc>>,
    #[serde(default)]
    submission_comments: Vec<serde::de::IgnoredAny>,
    #[serde(default)]
    assignment: Option<RawAssignment>,
}

pub async fn fetch(
    client: &CanvasClient,
    ctx: &GlanceContext,
) -> Result<GradesSection, CanvasError> {
    let grades = fetch_grades(client, ctx).await?;
    let recent_feedback = fetch_recent_feedback(client, ctx).await;
    Ok(GradesSection {
        grades,
        recent_feedback,
    })
}

async fn fetch_grades(
    client: &CanvasClient,
    ctx: &GlanceContext,
) -> Result<Vec<CourseGrade>, CanvasError> {
    let params = [
        ("type[]", "StudentEnrollment".to_string()),
        ("state[]", "active".to_string()),
        ("per_page", "100".to_string()),
    ];
    let enrollments: Vec<RawEnrollment> = client
        .get_paginated("/api/v1/users/self/enrollments", &params)
        .await?;

    let known: HashSet<i64> = ctx.courses.iter().map(|course| course.id).collect();
    let mut grades: Vec<CourseGrade> = Vec::new();
    for enrollment in enrollments {
        if !known.contains(&enrollment.course_id) {
            continue;
        }
        let raw = enrollment.grades.unwrap_or_default();
        let candidate = CourseGrade {
            course_id: enrollment.course_id,
            course: ctx.course_label(enrollment.course_id),
            current_score: raw.current_score,
            current_grade: raw.current_grade,
            final_score: raw.final_score,
        };
        // A student can have several enrollments in one course; keep the
        // entry that actually carries a score or grade.
        match grades
            .iter_mut()
            .find(|grade| grade.course_id == candidate.course_id)
        {
            None => grades.push(candidate),
            Some(existing) => {
                if !has_grade_data(existing) && has_grade_data(&candidate) {
                    *existing = candidate;
                }
            }
        }
    }
    // Courses with neither a score nor a grade sort after the ones that have them.
    grades.sort_by_key(|grade| (!has_grade_data(grade), grade.course.to_lowercase()));
    Ok(grades)
}

fn has_grade_data(grade: &CourseGrade) -> bool {
    grade.current_score.is_some() || grade.current_grade.is_some()
}

async fn fetch_recent_feedback(client: &CanvasClient, ctx: &GlanceContext) -> Vec<RecentFeedback> {
    if ctx.courses.is_empty() {
        return Vec::new();
    }
    let graded_since = (ctx.now - Duration::days(ctx.days_back.into())).to_rfc3339();

    let per_course: Vec<(i64, Result<Vec<RawSubmission>, CanvasError>)> =
        stream::iter(ctx.courses.iter())
            .map(|course| {
                let path = format!("/api/v1/courses/{}/students/submissions", course.id);
                let params = vec![
                    ("student_ids[]", "self".to_string()),
                    ("include[]", "assignment".to_string()),
                    ("include[]", "submission_comments".to_string()),
                    ("graded_since", graded_since.clone()),
                    ("per_page", "100".to_string()),
                ];
                async move {
                    let result = client.get_paginated::<RawSubmission>(&path, &params).await;
                    (course.id, result)
                }
            })
            .buffer_unordered(FEEDBACK_CONCURRENCY)
            .collect()
            .await;

    let mut feedback: Vec<RecentFeedback> = Vec::new();
    for (course_id, result) in per_course {
        match result {
            Ok(submissions) => {
                for submission in submissions {
                    let Some(graded_at) = submission.graded_at else {
                        continue;
                    };
                    let assignment = submission.assignment.as_ref();
                    let assignment_id = assignment
                        .map(|a| a.id)
                        .filter(|id| *id != 0)
                        .unwrap_or(submission.assignment_id);
                    feedback.push(RecentFeedback {
                        course_id,
                        course: ctx.course_label(course_id),
                        assignment_id,
                        assignment: assignment
                            .and_then(|a| a.name.clone())
                            .filter(|name| !name.is_empty())
                            .unwrap_or_else(|| format!("assignment {assignment_id}")),
                        score: submission.score,
                        points_possible: assignment.and_then(|a| a.points_possible),
                        grade: submission.grade,
                        graded_at: Some(graded_at),
                        comment_count: submission.submission_comments.len(),
                        html_url: assignment.and_then(|a| a.html_url.clone()),
                    });
                }
            }
            Err(error) => {
                warn!(course_id, error = %error, "feedback fetch failed; skipping course");
            }
        }
    }

    feedback.sort_by_key(|item| std::cmp::Reverse(item.graded_at));
    feedback.truncate(FEEDBACK_LIMIT);
    feedback
}

fn format_number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

fn format_percent(score: Option<f64>) -> String {
    match score {
        Some(value) => format!("{}%", format_number(value)),
        None => "-".to_string(),
    }
}

fn format_fraction(score: Option<f64>, points: Option<f64>) -> String {
    match (score, points) {
        (Some(s), Some(p)) => format!("{} / {}", format_number(s), format_number(p)),
        (Some(s), None) => format_number(s),
        (None, _) => "-".to_string(),
    }
}

fn format_datetime(dt: DateTime<Utc>) -> String {
    dt.format("%Y-%m-%d %H:%M").to_string()
}

pub fn render(section: &GradesSection) -> String {
    let mut out = String::from("GRADES\n");

    if section.grades.is_empty() {
        out.push_str("  No grades published yet.\n");
    } else {
        let mut table = Table::new();
        table
            .load_preset(ASCII_FULL)
            .set_content_arrangement(ContentArrangement::Dynamic)
            .set_header(vec!["Course", "Score %", "Grade"]);
        for grade in &section.grades {
            table.add_row(vec![
                Cell::new(&grade.course),
                Cell::new(format_percent(grade.current_score)),
                Cell::new(
                    grade
                        .current_grade
                        .clone()
                        .unwrap_or_else(|| "-".to_string()),
                ),
            ]);
        }
        out.push_str(&table.to_string());
        out.push('\n');
    }

    out.push('\n');
    out.push_str("RECENT FEEDBACK\n");

    if section.recent_feedback.is_empty() {
        out.push_str("  No new feedback.\n");
    } else {
        let mut table = Table::new();
        table
            .load_preset(ASCII_FULL)
            .set_content_arrangement(ContentArrangement::Dynamic)
            .set_header(vec!["Course", "Assignment", "Score", "Graded (UTC)", "💬"]);
        for item in &section.recent_feedback {
            table.add_row(vec![
                Cell::new(&item.course),
                Cell::new(&item.assignment),
                Cell::new(format_fraction(item.score, item.points_possible)),
                Cell::new(
                    item.graded_at
                        .map(format_datetime)
                        .unwrap_or_else(|| "-".to_string()),
                ),
                Cell::new(item.comment_count.to_string()),
            ]);
        }
        out.push_str(&table.to_string());
        out.push('\n');
    }

    out
}
