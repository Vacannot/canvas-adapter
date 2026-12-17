use chrono::{DateTime, Duration, Utc};
use futures::{stream, StreamExt};
use tracing::warn;

use crate::client::{AssignmentBucket, CanvasClient};
use crate::error::CanvasError;
use crate::models::{Assignment, Course};

#[derive(Debug, Clone)]
pub struct DueItem {
    pub course: Course,
    pub assignment: Assignment,
}

#[derive(Debug, Clone, Default)]
pub struct Overview {
    pub upcoming: Vec<DueItem>,
    pub late: Vec<DueItem>,
    pub window_days: u32,
}

#[derive(Debug, Clone)]
pub struct OverviewOptions {
    pub days: u32,
    pub late_since_days: u32,
    pub include_concluded: bool,
    pub now: DateTime<Utc>,
}

/// Assignment types that never require an online submission.
const NON_SUBMITTABLE_TYPES: [&str; 3] = ["none", "on_paper", "not_graded"];

/// A course is relevant if it is not concluded and has not yet ended.
pub fn is_relevant(course: &Course, now: DateTime<Utc>) -> bool {
    !course.concluded && course.end_at.is_none_or(|end_at| end_at >= now)
}

/// Fetch active courses and keep only the relevant ones.
pub async fn relevant_courses(
    client: &CanvasClient,
    now: DateTime<Utc>,
) -> Result<Vec<Course>, CanvasError> {
    let courses = client.list_active_courses().await?;
    Ok(courses
        .into_iter()
        .filter(|course| is_relevant(course, now))
        .collect())
}

/// An assignment can never be (usefully) late when it only accepts
/// `none` / `on_paper` / `not_graded` submission types.
fn is_submittable(assignment: &Assignment) -> bool {
    assignment.submission_types.is_empty()
        || assignment
            .submission_types
            .iter()
            .any(|kind| !NON_SUBMITTABLE_TYPES.contains(&kind.as_str()))
}

/// Late items must be within the look-back window and not excused.
fn is_actionably_late(assignment: &Assignment, opts: &OverviewOptions) -> bool {
    let Some(due) = assignment.due_at else {
        return false;
    };
    if due >= opts.now {
        return false;
    }
    let cutoff = opts.now - Duration::days(i64::from(opts.late_since_days));
    if due < cutoff {
        return false;
    }
    if assignment
        .submission
        .as_ref()
        .is_some_and(|submission| submission.excused)
    {
        return false;
    }
    is_submittable(assignment)
}

pub async fn build_overview(
    client: &CanvasClient,
    opts: &OverviewOptions,
) -> Result<Overview, CanvasError> {
    let courses = if opts.include_concluded {
        client.list_active_courses().await?
    } else {
        relevant_courses(client, opts.now).await?
    };
    build_overview_for_courses(client, &courses, opts).await
}

/// Build the upcoming / late overview from courses the caller already fetched,
/// so the dashboard can fetch courses once and share them with every section.
pub async fn build_overview_for_courses(
    client: &CanvasClient,
    courses: &[Course],
    opts: &OverviewOptions,
) -> Result<Overview, CanvasError> {
    let courses: Vec<Course> = courses.to_vec();
    let window_end = opts.now + Duration::days(i64::from(opts.days));

    type CourseBuckets = (Course, Option<Vec<Assignment>>, Option<Vec<Assignment>>);

    let results: Vec<CourseBuckets> = stream::iter(courses)
        .map(|course| async move {
            let (upcoming_res, unsubmitted_res) = tokio::join!(
                client.list_assignments(course.id, AssignmentBucket::Upcoming),
                client.list_assignments(course.id, AssignmentBucket::Unsubmitted),
            );

            let upcoming = match upcoming_res {
                Ok(items) => Some(items),
                Err(err) => {
                    warn!(
                        course_id = course.id,
                        course = %course.name,
                        error = %err,
                        "failed to fetch upcoming assignments for course"
                    );
                    None
                }
            };

            let unsubmitted = match unsubmitted_res {
                Ok(items) => Some(items),
                Err(err) => {
                    warn!(
                        course_id = course.id,
                        course = %course.name,
                        error = %err,
                        "failed to fetch unsubmitted assignments for course"
                    );
                    None
                }
            };

            (course, upcoming, unsubmitted)
        })
        .buffer_unordered(8)
        .collect()
        .await;

    let mut upcoming_items: Vec<DueItem> = Vec::new();
    let mut late_items: Vec<DueItem> = Vec::new();

    for (course, upcoming, unsubmitted) in results {
        if let Some(assignments) = upcoming {
            for assignment in assignments {
                let Some(due) = assignment.due_at else {
                    continue;
                };
                if due >= opts.now && due <= window_end {
                    upcoming_items.push(DueItem {
                        course: course.clone(),
                        assignment,
                    });
                }
            }
        }

        if let Some(assignments) = unsubmitted {
            for assignment in assignments {
                if is_actionably_late(&assignment, opts) {
                    late_items.push(DueItem {
                        course: course.clone(),
                        assignment,
                    });
                }
            }
        }
    }

    upcoming_items.sort_by_key(|item| item.assignment.due_at);
    late_items.sort_by_key(|item| item.assignment.due_at);

    Ok(Overview {
        upcoming: upcoming_items,
        late: late_items,
        window_days: opts.days,
    })
}
