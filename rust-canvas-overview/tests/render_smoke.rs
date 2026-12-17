use canvas_overview::cli::{CliArgs, Section};
use canvas_overview::models::{Assignment, Course, Submission};
use canvas_overview::overview::{DueItem, Overview};
use canvas_overview::render::{
    render_dashboard, render_dashboard_json, render_json, render_table, SectionBody,
};
use chrono::{DateTime, TimeZone, Utc};
use clap::Parser;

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

#[test]
fn section_list_parses_dedupes_and_reorders_to_canonical_order() {
    let parsed = Section::parse_list("grades,news,grades, late").expect("valid list");
    assert_eq!(parsed, vec![Section::News, Section::Late, Section::Grades]);
    assert_eq!(Section::parse_list("news").unwrap(), vec![Section::News]);
    assert_eq!(
        Section::parse_list("upcoming,late,schedule,grades,news").unwrap(),
        Section::ALL.to_vec()
    );
}

#[test]
fn section_list_rejects_unknown_and_empty() {
    assert!(Section::parse_list("news,bogus").is_err());
    assert!(Section::parse_list("   ").is_err());
    let err = Section::parse_list("bogus").expect_err("unknown section");
    assert!(
        err.contains("bogus"),
        "error should name the bad section: {err}"
    );
}

#[test]
fn selected_sections_defaults_aliases_and_explicit_list() {
    let default_args = CliArgs::parse_from(["canvas-overview"]);
    assert_eq!(
        default_args.selected_sections().unwrap(),
        Section::ALL.to_vec()
    );

    let late_args = CliArgs::parse_from(["canvas-overview", "--late-only"]);
    assert_eq!(late_args.selected_sections().unwrap(), vec![Section::Late]);

    let upcoming_args = CliArgs::parse_from(["canvas-overview", "--upcoming-only"]);
    assert_eq!(
        upcoming_args.selected_sections().unwrap(),
        vec![Section::Upcoming]
    );

    let subset_args = CliArgs::parse_from(["canvas-overview", "--sections", "grades,news"]);
    assert_eq!(
        subset_args.selected_sections().unwrap(),
        vec![Section::News, Section::Grades]
    );
}

#[test]
fn render_dashboard_shows_unavailable_for_failed_section() {
    let parts = vec![
        (
            Section::News,
            SectionBody::Failed("Canvas HTTP error".to_string()),
        ),
        (
            Section::Upcoming,
            SectionBody::Ok {
                text: "UPCOMING (next 7 days)\n  Nothing due in the next 7 days.\n".to_string(),
                json: serde_json::json!([]),
            },
        ),
    ];
    let out = render_dashboard(&parts);
    assert!(
        out.contains("NEWS\n  (unavailable: Canvas HTTP error)"),
        "was:\n{out}"
    );
    assert!(out.contains("UPCOMING (next 7 days)"), "was:\n{out}");
    assert!(out.split("NEWS").count() >= 2);
}

#[test]
fn dashboard_json_has_stable_shape_with_selected_and_failed_sections() {
    let now = Utc.with_ymd_and_hms(2026, 12, 17, 12, 0, 0).unwrap();
    let courses = vec![Course {
        id: 1,
        name: "Algorithms".to_string(),
        course_code: Some("CS 101".to_string()),
        concluded: false,
        end_at: None,
    }];
    let overview = sample_overview();
    let parts = vec![
        (
            Section::News,
            SectionBody::Failed("Canvas HTTP error".to_string()),
        ),
        (
            Section::Upcoming,
            SectionBody::Ok {
                text: String::new(),
                json: serde_json::json!(overview
                    .upcoming
                    .iter()
                    .map(|item| canvas_overview::render::due_item_json(item, now))
                    .collect::<Vec<_>>()),
            },
        ),
    ];

    let rendered =
        render_dashboard_json(now, &courses, &parts).expect("dashboard should serialize");
    let parsed: serde_json::Value =
        serde_json::from_str(&rendered).expect("output should be valid JSON");

    assert_eq!(parsed["generated_at"], "2026-12-17T12:00:00+00:00");
    assert_eq!(parsed["courses"][0]["id"], 1);
    assert_eq!(parsed["courses"][0]["label"], "CS 101");
    assert_eq!(parsed["news"]["error"], "Canvas HTTP error");
    let upcoming = parsed["upcoming"].as_array().expect("upcoming array");
    assert_eq!(upcoming.len(), 1);
    assert_eq!(upcoming[0]["assignment"], "Problem Set 1");
    assert_eq!(upcoming[0]["course_id"], 1);
    // Unselected sections are absent.
    assert!(parsed.get("late").is_none());
    assert!(parsed.get("schedule").is_none());
    assert!(parsed.get("grades").is_none());
}
