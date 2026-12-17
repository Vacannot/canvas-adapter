use canvas_overview::client::CanvasClient;
use canvas_overview::config::Config;
use canvas_overview::overview::{build_overview, OverviewOptions};
use chrono::{DateTime, Utc};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixed_now() -> DateTime<Utc> {
    "2026-01-15T12:00:00Z"
        .parse::<DateTime<Utc>>()
        .expect("valid RFC3339 timestamp")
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

    let config = Config {
        base_url: server.uri(),
        api_token: "test-token".to_string(),
    };
    let client = CanvasClient::new(&config).expect("client should build");
    let opts = OverviewOptions {
        days: 7,
        now: fixed_now(),
    };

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
