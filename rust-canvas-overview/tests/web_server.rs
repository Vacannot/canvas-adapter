use canvas_overview::cli::Section;
use canvas_overview::client::CanvasClient;
use canvas_overview::config::Config;
use canvas_overview::dashboard::DashboardOptions;
use canvas_overview::web::{app, ServeOptions};
use chrono::Utc;
use serde_json::json;
use std::sync::Arc;
use tower::ServiceExt;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn test_config(server: &MockServer) -> Config {
    Config {
        base_url: server.uri(),
        api_token: "test-token".to_string(),
    }
}

fn test_serve_options(server: &MockServer) -> ServeOptions {
    ServeOptions {
        port: 7878,
        open_browser: false,
        refresh_secs: 300,
        cache_ttl_secs: 60,
        defaults: DashboardOptions {
            days: 7,
            days_back: 14,
            late_since: 60,
            all_courses: false,
            sections: vec![
                Section::News,
                Section::Upcoming,
                Section::Late,
                Section::Schedule,
                Section::Grades,
            ],
            now: Utc::now(),
        },
        canvas_base_url: server.uri().trim_end_matches('/').to_string(),
        chat: None,
    }
}

fn mock_courses() -> serde_json::Value {
    json!([
        {"id": 1, "name": "Course 1", "course_code": "C1", "concluded": false, "end_at": null},
        {"id": 2, "name": "Course 2", "course_code": "C2", "concluded": false, "end_at": null}
    ])
}

fn mock_assignments_upcoming() -> serde_json::Value {
    json!([
        {
            "id": 10,
            "name": "Assignment 1",
            "due_at": "2026-12-20T10:00:00Z",
            "points_possible": 10.0,
            "html_url": "https://canvas.example.edu/courses/1/assignments/10",
            "submission": null,
            "submission_types": ["online_upload"]
        }
    ])
}

fn mock_assignments_unsubmitted() -> serde_json::Value {
    json!([
        {
            "id": 20,
            "name": "Late Assignment",
            "due_at": "2026-12-10T10:00:00Z",
            "points_possible": 5.0,
            "html_url": "https://canvas.example.edu/courses/1/assignments/20",
            "submission": {"workflow_state": "unsubmitted", "missing": true, "late": true, "excused": false},
            "submission_types": ["online_upload"]
        }
    ])
}

fn mock_grades_enrollments() -> serde_json::Value {
    json!([
        {
            "course_id": 1,
            "grades": {"current_score": 85.5, "current_grade": "B", "final_score": null}
        },
        {
            "course_id": 2,
            "grades": {"current_score": 92.0, "current_grade": "A-", "final_score": 92.0}
        }
    ])
}

fn mock_grades_feedback() -> serde_json::Value {
    json!([
        {
            "assignment_id": 10,
            "score": 8.0,
            "grade": "B",
            "graded_at": "2026-12-15T10:00:00Z",
            "submission_comments": [{"id": 1}, {"id": 2}],
            "assignment": {"id": 10, "name": "Assignment 1", "points_possible": 10.0, "html_url": "https://canvas.example.edu/courses/1/assignments/10"}
        }
    ])
}

fn mock_announcements() -> serde_json::Value {
    json!([
        {
            "title": "Welcome!",
            "posted_at": "2026-12-15T10:00:00Z",
            "message": "<p>Hello <b>world</b>!</p>",
            "html_url": "https://canvas.example.edu/announcements/1",
            "context_code": "course_1",
            "author": {"display_name": "Teacher One"}
        }
    ])
}

fn mock_unread_count() -> serde_json::Value {
    json!({"unread_count": "3"})
}

fn mock_activity_summary() -> serde_json::Value {
    json!([
        {"type": "Announcement", "count": 5, "unread_count": 2},
        {"type": "Submission", "count": 10, "unread_count": 0}
    ])
}

fn mock_calendar_events() -> serde_json::Value {
    json!([
        {
            "title": "Lecture 1",
            "start_at": "2026-12-18T10:00:00Z",
            "end_at": "2026-12-18T12:00:00Z",
            "all_day": false,
            "location_name": "Room 101",
            "context_code": "course_1",
            "html_url": "https://canvas.example.edu/calendar_events/1"
        }
    ])
}

fn mock_planner_items() -> serde_json::Value {
    json!([
        {
            "plannable_type": "assignment",
            "plannable": {"title": "Planner Task"},
            "plannable_date": "2026-12-19T10:00:00Z",
            "course_id": 1,
            "context_code": "course_1",
            "submissions": {"missing": true},
            "html_url": "https://canvas.example.edu/planner/1"
        }
    ])
}

#[tokio::test]
async fn root_returns_html_with_csp_header() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("content-type").unwrap(),
        "text/html; charset=utf-8"
    );
    assert!(response.headers().contains_key("content-security-policy"));
    assert_eq!(
        response.headers().get("x-content-type-options").unwrap(),
        "nosniff"
    );
}

#[tokio::test]
async fn assets_have_correct_content_types() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    // Test style.css
    let router_clone = router.clone();
    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/assets/style.css")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("content-type").unwrap(),
        "text/css; charset=utf-8"
    );

    // Test sample-dashboard.json (synthetic data for `/?sample`)
    let sample = router_clone
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/assets/sample-dashboard.json")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sample.status(), 200);
    assert_eq!(
        sample.headers().get("content-type").unwrap(),
        "application/json"
    );

    // Test app.js
    let response = router_clone
        .oneshot(
            axum::http::Request::builder()
                .uri("/assets/app.js")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("content-type").unwrap(),
        "application/javascript; charset=utf-8"
    );
}

#[tokio::test]
async fn api_config_shape() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/config")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(json["refresh_secs"], 300);
    assert!(json["canvas_base_url"]
        .as_str()
        .unwrap()
        .starts_with("http"));
    assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(json["defaults"]["days"], 7);
    assert_eq!(json["defaults"]["days_back"], 14);
    assert_eq!(json["defaults"]["late_since"], 60);
    assert_eq!(json["defaults"]["all_courses"], false);
    assert_eq!(
        json["defaults"]["sections"],
        json!(["news", "upcoming", "late", "schedule", "grades"])
    );
}

#[tokio::test]
async fn api_dashboard_returns_all_sections() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock courses
    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    // Mock upcoming assignments
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_upcoming()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    // Mock unsubmitted assignments
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_unsubmitted()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    // Mock grades
    Mock::given(method("GET"))
        .and(path("/api/v1/users/self/enrollments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_grades_enrollments()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/students/submissions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_grades_feedback()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/students/submissions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    // Mock announcements
    Mock::given(method("GET"))
        .and(path("/api/v1/announcements"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_announcements()))
        .mount(&server)
        .await;

    // Mock unread count
    Mock::given(method("GET"))
        .and(path("/api/v1/conversations/unread_count"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_unread_count()))
        .mount(&server)
        .await;

    // Mock activity summary
    Mock::given(method("GET"))
        .and(path("/api/v1/users/self/activity_stream/summary"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_activity_summary()))
        .mount(&server)
        .await;

    // Mock calendar events
    Mock::given(method("GET"))
        .and(path("/api/v1/calendar_events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_calendar_events()))
        .mount(&server)
        .await;

    // Mock planner items
    Mock::given(method("GET"))
        .and(path("/api/v1/planner/items"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_planner_items()))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/dashboard")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

    // Check all section keys exist
    assert!(json.get("generated_at").is_some());
    assert!(json.get("courses").is_some());
    assert!(json.get("upcoming").is_some());
    assert!(json.get("late").is_some());
    assert!(json.get("news").is_some());
    assert!(json.get("schedule").is_some());
    assert!(json.get("grades").is_some());

    // Check courses array
    let courses = json["courses"].as_array().unwrap();
    assert_eq!(courses.len(), 2);

    // Check upcoming
    let upcoming = json["upcoming"].as_array().unwrap();
    assert_eq!(upcoming.len(), 1);
    assert_eq!(upcoming[0]["assignment"], "Assignment 1");

    // Check late
    let late = json["late"].as_array().unwrap();
    assert_eq!(late.len(), 1);
    assert_eq!(late[0]["assignment"], "Late Assignment");

    // Check news
    let news = &json["news"];
    assert!(news["announcements"].is_array());
    assert_eq!(news["unread_inbox"], 3);
    assert!(news["activity"].is_array());

    // Check schedule
    let schedule = &json["schedule"];
    assert!(schedule["events"].is_array());
    assert!(schedule["todo"].is_array());

    // Check grades
    let grades = &json["grades"];
    assert!(grades["grades"].is_array());
    assert!(grades["recent_feedback"].is_array());
}

#[tokio::test]
async fn api_dashboard_sections_filter() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_unsubmitted()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/dashboard?sections=late")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

    // Only late section should be present
    assert!(json.get("late").is_some());
    assert!(json.get("upcoming").is_none());
    assert!(json.get("news").is_none());
    assert!(json.get("schedule").is_none());
    assert!(json.get("grades").is_none());
}

#[tokio::test]
async fn api_dashboard_invalid_days_returns_400() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/dashboard?days=abc")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 400);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["error"].as_str().unwrap().contains("invalid"));
}

#[tokio::test]
async fn api_dashboard_unknown_section_returns_400() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/dashboard?sections=unknown")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 400);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["error"].as_str().unwrap().contains("unknown"));
}

#[tokio::test]
async fn invalid_host_header_returns_403() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/config")
                .header("Host", "evil.com:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 403);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["error"], "Invalid Host header");
}

#[tokio::test]
async fn cache_ttl_works() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock courses - expect only 1 call due to caching
    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .expect(1)
        .mount(&server)
        .await;

    // Mock upcoming assignments - expect only 1 call
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_upcoming()))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(1)
        .mount(&server)
        .await;

    // Mock unsubmitted assignments - expect only 1 call
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_unsubmitted()))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(1)
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    // First request
    let router_clone = router.clone();
    let response1 = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/dashboard")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response1.status(), 200);

    // Second request within TTL - should not hit Canvas again
    let response2 = router_clone
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/dashboard")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response2.status(), 200);

    // Verify both responses have the same data
    let body1 = axum::body::to_bytes(response1.into_body(), usize::MAX)
        .await
        .unwrap();
    let body2 = axum::body::to_bytes(response2.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(body1, body2);
}

#[tokio::test]
async fn fresh_bypasses_cache() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock courses - expect 2 calls (one for each request with fresh=1)
    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .expect(2)
        .mount(&server)
        .await;

    // Mock upcoming assignments
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_upcoming()))
        .expect(2)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(2)
        .mount(&server)
        .await;

    // Mock unsubmitted assignments
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_unsubmitted()))
        .expect(2)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(2)
        .mount(&server)
        .await;

    let opts = test_serve_options(&server);
    let router = app(Arc::new(client), opts);

    // First request
    let router_clone = router.clone();
    let response1 = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/dashboard?fresh=1")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response1.status(), 200);

    // Second request with fresh=1 - should hit Canvas again
    let response2 = router_clone
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/dashboard?fresh=1")
                .header("Host", "127.0.0.1:7878")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response2.status(), 200);
}
