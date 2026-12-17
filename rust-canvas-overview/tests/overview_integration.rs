use canvas_overview::client::CanvasClient;
use canvas_overview::config::Config;
use canvas_overview::overview::{build_overview, is_relevant, OverviewOptions};
use chrono::{DateTime, Utc};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixed_now() -> DateTime<Utc> {
    "2026-01-15T12:00:00Z"
        .parse::<DateTime<Utc>>()
        .expect("valid RFC3339 timestamp")
}

fn base_opts() -> OverviewOptions {
    OverviewOptions {
        days: 7,
        late_since_days: 60,
        include_concluded: false,
        now: fixed_now(),
    }
}

fn test_config(server: &MockServer) -> Config {
    Config {
        base_url: server.uri(),
        api_token: "test-token".to_string(),
    }
}

#[tokio::test]
async fn build_overview_filters_upcoming_window_and_detects_late() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": 1, "name": "Algorithms", "course_code": "CS 101"}
        ])))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "id": 10,
                "name": "Due in two days",
                "due_at": "2026-01-17T12:00:00Z",
                "points_possible": 100.0
            },
            {
                "id": 11,
                "name": "Due outside the window",
                "due_at": "2026-01-30T12:00:00Z",
                "points_possible": 50.0
            },
            {
                "id": 12,
                "name": "Already in the past",
                "due_at": "2026-01-10T12:00:00Z",
                "points_possible": 10.0
            }
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "id": 20,
                "name": "Late essay",
                "due_at": "2026-01-13T12:00:00Z",
                "points_possible": 25.0,
                "submission": {"workflow_state": "unsubmitted", "missing": true}
            },
            {
                "id": 21,
                "name": "Unsubmitted but not yet due",
                "due_at": "2026-01-20T12:00:00Z",
                "points_possible": 25.0,
                "submission": {"workflow_state": "unsubmitted", "missing": true}
            }
        ])))
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let opts = base_opts();

    let overview = build_overview(&client, &opts)
        .await
        .expect("overview should build");

    let upcoming_ids: Vec<i64> = overview
        .upcoming
        .iter()
        .map(|item| item.assignment.id)
        .collect();
    assert_eq!(upcoming_ids, vec![10]);

    let late_ids: Vec<i64> = overview
        .late
        .iter()
        .map(|item| item.assignment.id)
        .collect();
    assert_eq!(late_ids, vec![20]);

    assert_eq!(overview.upcoming[0].course.id, 1);
    assert_eq!(overview.late[0].course.id, 1);
}

#[test]
fn is_relevant_filters_concluded_and_ended_courses() {
    let now = fixed_now();

    let active = json!({"id": 1, "name": "Active"});
    let course: canvas_overview::models::Course =
        serde_json::from_value(active).expect("course should parse");
    assert!(is_relevant(&course, now));

    let concluded: canvas_overview::models::Course = serde_json::from_value(json!({
        "id": 2, "name": "Concluded", "concluded": true
    }))
    .expect("course should parse");
    assert!(!is_relevant(&concluded, now));

    let ended: canvas_overview::models::Course = serde_json::from_value(json!({
        "id": 3, "name": "Ended", "end_at": "2026-01-01T00:00:00Z"
    }))
    .expect("course should parse");
    assert!(!is_relevant(&ended, now));

    let future_end: canvas_overview::models::Course = serde_json::from_value(json!({
        "id": 4, "name": "Future end", "end_at": "2026-06-01T00:00:00Z"
    }))
    .expect("course should parse");
    assert!(is_relevant(&future_end, now));
}

async fn mount_assignments(
    server: &MockServer,
    course_id: i64,
    bucket: &'static str,
    body: serde_json::Value,
) {
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/courses/{course_id}/assignments")))
        .and(query_param("bucket", bucket))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn build_overview_skips_concluded_and_ended_courses() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": 1, "name": "Active", "concluded": false},
            {"id": 2, "name": "Concluded", "concluded": true},
            {"id": 3, "name": "Ended", "end_at": "2026-01-01T00:00:00Z"}
        ])))
        .expect(1)
        .mount(&server)
        .await;

    mount_assignments(
        &server,
        1,
        "upcoming",
        json!([
            {"id": 10, "name": "Soon", "due_at": "2026-01-16T12:00:00Z"}
        ]),
    )
    .await;
    mount_assignments(&server, 1, "unsubmitted", json!([])).await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let overview = build_overview(&client, &base_opts())
        .await
        .expect("overview should build");

    assert_eq!(overview.upcoming.len(), 1);
    assert_eq!(overview.upcoming[0].course.id, 1);
    assert!(overview.late.is_empty());
}

#[tokio::test]
async fn all_courses_bypasses_relevance_filter() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": 2, "name": "Concluded", "concluded": true}
        ])))
        .expect(1)
        .mount(&server)
        .await;

    mount_assignments(
        &server,
        2,
        "upcoming",
        json!([
            {"id": 10, "name": "Soon", "due_at": "2026-01-16T12:00:00Z"}
        ]),
    )
    .await;
    mount_assignments(&server, 2, "unsubmitted", json!([])).await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let mut opts = base_opts();
    opts.include_concluded = true;

    let overview = build_overview(&client, &opts)
        .await
        .expect("overview should build");

    assert_eq!(overview.upcoming.len(), 1);
    assert_eq!(overview.upcoming[0].course.id, 2);
}

#[tokio::test]
async fn late_list_drops_old_on_paper_and_excused_items() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": 1, "name": "Algorithms"}
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "id": 20,
                "name": "Recently late",
                "due_at": "2026-01-13T12:00:00Z",
                "submission_types": ["online_text_entry"]
            },
            {
                "id": 21,
                "name": "Too old (before cutoff)",
                "due_at": "2025-10-01T12:00:00Z",
                "submission_types": ["online_text_entry"]
            },
            {
                "id": 22,
                "name": "On paper only",
                "due_at": "2026-01-13T12:00:00Z",
                "submission_types": ["on_paper"]
            },
            {
                "id": 23,
                "name": "Excused",
                "due_at": "2026-01-13T12:00:00Z",
                "submission_types": ["online_upload"],
                "submission": {"excused": true}
            },
            {
                "id": 24,
                "name": "Mixed types still kept",
                "due_at": "2026-01-14T12:00:00Z",
                "submission_types": ["online_upload", "none"]
            }
        ])))
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let opts = base_opts();

    let overview = build_overview(&client, &opts)
        .await
        .expect("overview should build");

    let late_ids: Vec<i64> = overview
        .late
        .iter()
        .map(|item| item.assignment.id)
        .collect();
    assert_eq!(late_ids, vec![20, 24]);
}

#[tokio::test]
async fn late_since_days_widens_the_cutoff() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": 1, "name": "Algorithms"}
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "id": 30,
                "name": "Old but within 90 days",
                "due_at": "2025-11-01T12:00:00Z",
                "submission_types": ["online_text_entry"]
            }
        ])))
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let mut opts = base_opts();
    opts.late_since_days = 90;

    let overview = build_overview(&client, &opts)
        .await
        .expect("overview should build");

    let late_ids: Vec<i64> = overview
        .late
        .iter()
        .map(|item| item.assignment.id)
        .collect();
    assert_eq!(late_ids, vec![30]);
}
