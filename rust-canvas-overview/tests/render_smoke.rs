use canvas_overview::models::{Assignment, Course, Submission};
use canvas_overview::overview::{DueItem, Overview};
use canvas_overview::render::{render_json, render_table};
use chrono::{DateTime, Utc};

fn sample_overview() -> Overview {
    let course = Course {
        id: 1,
        name: "Algorithms".to_string(),
        course_code: Some("CS 101".to_string()),
        concluded: false,
        end_at: None,
    };

    let upcoming_assignment = Assignment {
        id: 10,
        course_id: 1,
        name: "Problem Set 1".to_string(),
        due_at: Some(
            "2026-01-17T12:00:00Z"
                .parse::<DateTime<Utc>>()
                .expect("valid timestamp"),
        ),
        points_possible: Some(100.0),
        html_url: Some("https://example.test/courses/1/assignments/10".to_string()),
        submission: None,
        submission_types: Vec::new(),
    };

    let late_assignment = Assignment {
        id: 20,
        course_id: 1,
        name: "Late Essay".to_string(),
        due_at: Some(
            "2026-01-13T12:00:00Z"
                .parse::<DateTime<Utc>>()
                .expect("valid timestamp"),
        ),
        points_possible: Some(25.0),
        html_url: None,
        submission: Some(Submission {
            workflow_state: Some("unsubmitted".to_string()),
            submitted_at: None,
            missing: true,
            late: false,
            excused: false,
        }),
        submission_types: Vec::new(),
    };

    Overview {
        upcoming: vec![DueItem {
            course: course.clone(),
            assignment: upcoming_assignment,
        }],
        late: vec![DueItem {
            course,
            assignment: late_assignment,
        }],
        window_days: 7,
    }
}

#[test]
fn render_table_contains_both_section_headers() {
    let overview = sample_overview();
    let table = render_table(&overview);
    let upper = table.to_uppercase();

    assert!(upper.contains("UPCOMING"), "table was:\n{table}");
    assert!(upper.contains("LATE"), "table was:\n{table}");
    assert!(table.contains("Problem Set 1"), "table was:\n{table}");
    assert!(table.contains("Late Essay"), "table was:\n{table}");
}

#[test]
fn render_json_round_trips_through_serde_json() {
    let overview = sample_overview();
    let rendered = render_json(&overview).expect("overview should serialize");
    let parsed: serde_json::Value =
        serde_json::from_str(&rendered).expect("output should be valid JSON");

    let upcoming = parsed
        .get("upcoming")
        .and_then(|value| value.as_array())
        .expect("upcoming should be an array");
    let late = parsed
        .get("late")
        .and_then(|value| value.as_array())
        .expect("late should be an array");

    assert_eq!(upcoming.len(), 1);
    assert_eq!(late.len(), 1);
}
