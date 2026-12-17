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
    pub now: DateTime<Utc>,
}

pub async fn build_overview(
    client: &CanvasClient,
    opts: &OverviewOptions,
) -> Result<Overview, CanvasError> {
    let courses = client.list_active_courses().await?;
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
                let Some(due) = assignment.due_at else {
                    continue;
                };
                if due < opts.now {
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
