use canvas_overview::client::CanvasClient;
use canvas_overview::config::Config;
use canvas_overview::glance::news::{self, ActivityCount, AnnouncementItem, NewsSection};
use canvas_overview::glance::GlanceContext;
use canvas_overview::models::Course;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn test_config(server: &MockServer) -> Config {
    Config {
        base_url: server.uri(),
        api_token: "test-token".to_string(),
    }
}

fn course(id: i64, name: &str, code: &str) -> Course {
    serde_json::from_value(json!({
        "id": id,
        "name": name,
        "course_code": code,
    }))
    .expect("valid course JSON")
}

fn fixed_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 17, 12, 0, 0).unwrap()
}

fn ctx(courses: Vec<Course>) -> GlanceContext {
    GlanceContext {
        now: fixed_now(),
        days_ahead: 7,
        days_back: 14,
        courses,
    }
}

/// Build a literal HTML entity without spelling one out in the source
/// (keeps tooling from unescaping it before it reaches the file).
fn entity(name: &str) -> String {
    format!("&{name};")
}

async fn mount_announcements(server: &MockServer, body: Value) {
    Mock::given(method("GET"))
        .and(path("/api/v1/announcements"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(1)
        .mount(server)
        .await;
}

async fn mount_inbox(server: &MockServer, body: Value) {
    Mock::given(method("GET"))
        .and(path("/api/v1/conversations/unread_count"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(1)
        .mount(server)
        .await;
}

async fn mount_activity(server: &MockServer, body: Value) {
    Mock::given(method("GET"))
        .and(path("/api/v1/users/self/activity_stream/summary"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn fetch_sends_repeated_context_codes_and_parses_section() {
    let server = MockServer::start().await;
    let courses = vec![
        course(1, "Algorithms", "TDA555"),
        course(2, "Databases", "TDA356"),
    ];

    let message = format!("<p>Hello {} welcome</p>", entity("amp"));
    mount_announcements(
        &server,
        json!([{
            "title": "Welcome",
            "posted_at": "2026-12-10T09:00:00Z",
            "message": message,
            "context_code": "course_1",
            "author": {"display_name": "Prof X"},
            "html_url": "https://canvas.example.com/courses/1/discussion_topics/10",
        }]),
    )
    .await;
    mount_inbox(&server, json!({"unread_count": "3"})).await;
    mount_activity(
        &server,
        json!([
            {"type": "Announcement", "count": 15, "unread_count": 3},
            {"type": "Submission", "count": 14, "unread_count": 9},
            {"type": "Conversation", "count": 0, "unread_count": 0},
        ]),
    )
    .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = news::fetch(&client, &ctx(courses))
        .await
        .expect("fetch should succeed");

    assert_eq!(section.unread_inbox, Some(3));
    assert_eq!(section.activity.len(), 2);
    assert_eq!(section.activity[0].kind, "Announcement");
    assert_eq!(
        (section.activity[0].unread, section.activity[0].total),
        (3, 15)
    );
    assert_eq!(section.activity[1].kind, "Submission");

    assert_eq!(section.announcements.len(), 1);
    let announcement = &section.announcements[0];
    assert_eq!(announcement.course_id, 1);
    assert_eq!(announcement.course, "TDA555");
    assert_eq!(announcement.title, "Welcome");
    assert_eq!(announcement.author.as_deref(), Some("Prof X"));
    assert_eq!(announcement.excerpt, "Hello & welcome");

    let requests = server
        .received_requests()
        .await
        .expect("wiremock records requests");
    let announcements_request = requests
        .iter()
        .find(|request| request.url.path() == "/api/v1/announcements")
        .expect("announcements request was sent");
    let query = announcements_request.url.query().unwrap_or_default();
    assert!(query.contains("context_codes[]=course_1&context_codes[]=course_2"));
    assert!(query.contains("per_page=100"));
    assert!(query.contains("start_date="));
    assert!(query.contains("end_date="));
}

#[tokio::test]
async fn strips_html_decodes_entities_and_truncates_long_messages() {
    let server = MockServer::start().await;
    let courses = vec![course(1, "Algorithms", "TDA555")];

    let long_message = format!("<p>A{} Word {} tail</p>", entity("amp"), "x".repeat(200));
    mount_announcements(
        &server,
        json!([
            {
                "title": "Old news",
                "posted_at": "2026-12-01T08:00:00Z",
                "message": long_message,
                "context_code": "course_1",
            },
            {
                "title": "Fresh",
                "posted_at": "2026-12-16T10:00:00Z",
                "message": "<p>Hi</p>",
                "context_code": "course_1",
            },
        ]),
    )
    .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = news::fetch(&client, &ctx(courses))
        .await
        .expect("fetch should succeed");

    assert_eq!(section.announcements.len(), 2);
    // Newest first.
    assert_eq!(section.announcements[0].title, "Fresh");
    assert_eq!(section.announcements[0].excerpt, "Hi");

    let old = &section.announcements[1];
    assert_eq!(old.title, "Old news");
    assert!(old.excerpt.starts_with("A& Word"));
    assert!(!old.excerpt.contains('<'));
    assert_eq!(old.excerpt.chars().count(), 161);
    assert!(old.excerpt.ends_with('…'));
}

#[tokio::test]
async fn caps_announcements_at_ten_newest_first() {
    let server = MockServer::start().await;
    let courses = vec![course(1, "Algorithms", "TDA555")];

    let items: Vec<Value> = (1..=12)
        .map(|day| {
            json!({
                "title": format!("Announcement {day}"),
                "posted_at": format!("2026-12-{day:02}T08:00:00Z"),
                "message": "<p>body</p>",
                "context_code": "course_1",
            })
        })
        .collect();
    mount_announcements(&server, Value::Array(items)).await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = news::fetch(&client, &ctx(courses))
        .await
        .expect("fetch should succeed");

    assert_eq!(section.announcements.len(), 10);
    assert_eq!(section.announcements[0].title, "Announcement 12");
    assert_eq!(section.announcements[9].title, "Announcement 3");
}

#[tokio::test]
async fn unread_inbox_endpoint_failure_yields_none() {
    let server = MockServer::start().await;
    let courses = vec![course(1, "Algorithms", "TDA555")];

    mount_announcements(&server, json!([])).await;
    Mock::given(method("GET"))
        .and(path("/api/v1/conversations/unread_count"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .expect(1)
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = news::fetch(&client, &ctx(courses))
        .await
        .expect("fetch should still succeed");

    assert_eq!(section.unread_inbox, None);
    assert!(section.announcements.is_empty());
    assert!(section.activity.is_empty());
}

#[tokio::test]
async fn activity_summary_failure_yields_empty_vec() {
    let server = MockServer::start().await;
    let courses = vec![course(1, "Algorithms", "TDA555")];

    mount_announcements(&server, json!([])).await;
    mount_inbox(&server, json!({"unread_count": 7})).await;
    Mock::given(method("GET"))
        .and(path("/api/v1/users/self/activity_stream/summary"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .expect(1)
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = news::fetch(&client, &ctx(courses))
        .await
        .expect("fetch should still succeed");

    assert_eq!(section.unread_inbox, Some(7));
    assert!(section.activity.is_empty());
}

#[tokio::test]
async fn announcements_endpoint_failure_returns_error() {
    let server = MockServer::start().await;
    let courses = vec![course(1, "Algorithms", "TDA555")];

    Mock::given(method("GET"))
        .and(path("/api/v1/announcements"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .expect(1)
        .mount(&server)
        .await;
    mount_inbox(&server, json!({"unread_count": 2})).await;
    mount_activity(&server, json!([])).await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let result = news::fetch(&client, &ctx(courses)).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn skips_announcements_call_when_no_courses() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/announcements"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(0)
        .mount(&server)
        .await;
    mount_inbox(&server, json!({"unread_count": 4})).await;
    mount_activity(&server, json!([])).await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = news::fetch(&client, &ctx(Vec::new()))
        .await
        .expect("fetch should succeed");

    assert!(section.announcements.is_empty());
    assert_eq!(section.unread_inbox, Some(4));
}

#[test]
fn render_shows_counts_and_announcements_empty_state() {
    let section = NewsSection {
        announcements: Vec::new(),
        unread_inbox: Some(3),
        activity: vec![
            ActivityCount {
                kind: "Announcement".to_string(),
                unread: 3,
                total: 15,
            },
            ActivityCount {
                kind: "Submission".to_string(),
                unread: 9,
                total: 14,
            },
        ],
    };

    let out = news::render(&section);
    assert!(out.contains("INBOX: 3 unread"));
    assert!(out.contains("Announcement 3/15 unread"));
    assert!(out.contains("Submission 9/14 unread"));
    assert!(out.contains("No new announcements."));
}

#[test]
fn render_lists_announcements() {
    let section = NewsSection {
        announcements: vec![AnnouncementItem {
            id: 7,
            course_id: 1,
            course: "TDA555".to_string(),
            title: "Welcome".to_string(),
            posted_at: Some(Utc.with_ymd_and_hms(2026, 12, 10, 9, 0, 0).unwrap()),
            author: Some("Prof X".to_string()),
            excerpt: "Hello & welcome".to_string(),
            html_url: None,
        }],
        unread_inbox: None,
        activity: Vec::new(),
    };

    let out = news::render(&section);
    assert!(out.contains("2026-12-10  TDA555  Welcome — Hello & welcome"));
    assert!(out.contains("INBOX: unavailable"));
}
