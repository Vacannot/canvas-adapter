use canvas_overview::client::CanvasClient;
use canvas_overview::config::Config;
use canvas_overview::error::CanvasError;
use canvas_overview::glance::schedule::{fetch, render, ScheduleEvent, ScheduleSection, TodoItem};
use canvas_overview::glance::GlanceContext;
use canvas_overview::models::Course;
use chrono::{TimeZone, Utc};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn course(id: i64, name: &str, code: &str) -> Course {
    serde_json::from_value(json!({"id": id, "name": name, "course_code": code}))
        .expect("course should deserialize")
}

fn context(courses: Vec<Course>) -> GlanceContext {
    GlanceContext {
        now: Utc.with_ymd_and_hms(2026, 12, 17, 8, 0, 0).unwrap(),
        days_ahead: 7,
        days_back: 14,
        courses,
    }
}

fn test_config(server: &MockServer) -> Config {
    Config {
        base_url: server.uri(),
        api_token: "test-token".to_string(),
    }
}

fn calendar_event_json(
    title: &str,
    context_code: &str,
    start: &str,
    end: Option<&str>,
    all_day: bool,
    location: Option<&str>,
) -> serde_json::Value {
    json!({
        "title": title,
        "start_at": start,
        "end_at": end,
        "all_day": all_day,
        "location_name": location,
        "context_code": context_code,
        "html_url": "https://canvas.example.com/events/1"
    })
}

fn planner_item_json(
    title: &str,
    kind: &str,
    plannable_date: &str,
    course_id: i64,
    submissions: serde_json::Value,
) -> serde_json::Value {
    json!({
        "plannable_type": kind,
        "plannable": {"title": title},
        "plannable_date": plannable_date,
        "course_id": course_id,
        "submissions": submissions,
        "html_url": "https://canvas.example.com/planner/1"
    })
}

#[tokio::test]
async fn chunks_context_codes_beyond_ten_into_multiple_calendar_requests() {
    let server = MockServer::start().await;
    let courses: Vec<Course> = (1..=12)
        .map(|i| course(i, &format!("Course {i}"), &format!("C{i}")))
        .collect();

    Mock::given(method("GET"))
        .and(path("/api/v1/calendar_events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/planner/items"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(1)
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = fetch(&client, &context(courses))
        .await
        .expect("fetch should succeed");

    assert!(section.events.is_empty());
    assert!(section.todo.is_empty());

    let requests = server.received_requests().await.expect("recorded");
    let calendar: Vec<_> = requests
        .iter()
        .filter(|r| r.url.path() == "/api/v1/calendar_events")
        .collect();
    assert_eq!(calendar.len(), 2);
    for request in calendar {
        let query = request.url.query().unwrap_or_default();
        let count = query.matches("context_codes[]").count();
        assert!(
            count > 0 && count <= 10,
            "expected <= 10 context codes per request, got {count} in {query}"
        );
    }
    let planner: Vec<_> = requests
        .iter()
        .filter(|r| r.url.path() == "/api/v1/planner/items")
        .collect();
    assert_eq!(planner.len(), 1);
    assert_eq!(
        planner[0]
            .url
            .query()
            .unwrap_or_default()
            .matches("context_codes[]")
            .count(),
        12
    );
}

#[tokio::test]
async fn fetches_events_and_todo_with_status_filtering_and_sorting() {
    let server = MockServer::start().await;
    let courses = vec![
        course(1, "Algorithms", "TDA123"),
        course(2, "Databases", "TDA456"),
    ];

    Mock::given(method("GET"))
        .and(path("/api/v1/calendar_events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            calendar_event_json(
                "Workshop",
                "course_1",
                "2026-12-21T10:00:00Z",
                Some("2026-12-21T12:00:00Z"),
                false,
                Some("SB-HS")
            ),
            calendar_event_json("Exam", "course_2", "2026-12-20T08:00:00Z", None, true, None)
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/planner/items"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            planner_item_json(
                "Late homework",
                "assignment",
                "2026-12-18T23:00:00Z",
                2,
                json!({"submitted": true})
            ),
            planner_item_json("Quiz 1", "quiz", "2026-12-22T23:59:00Z", 1, json!(false)),
            planner_item_json(
                "Graded lab",
                "assignment",
                "2026-12-19T23:00:00Z",
                1,
                json!({"graded": true, "has_feedback": true})
            ),
            planner_item_json(
                "Excused essay",
                "discussion_topic",
                "2026-12-20T23:00:00Z",
                2,
                json!({"excused": true})
            ),
            planner_item_json(
                "Reading",
                "planner_note",
                "2026-12-23T12:00:00Z",
                2,
                json!({"missing": true, "late": false})
            )
        ])))
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = fetch(&client, &context(courses))
        .await
        .expect("fetch should succeed");

    // Events sorted ascending by start_at, with course labels and location.
    assert_eq!(section.events.len(), 2);
    assert_eq!(section.events[0].title, "Exam");
    assert!(section.events[0].all_day);
    assert_eq!(section.events[1].title, "Workshop");
    assert_eq!(section.events[1].course, "TDA123");
    assert_eq!(section.events[1].course_id, Some(1));
    assert_eq!(section.events[1].location.as_deref(), Some("SB-HS"));

    // submitted/graded/excused dropped; `submissions: false` kept with empty status.
    assert_eq!(section.todo.len(), 2);
    assert_eq!(section.todo[0].title, "Quiz 1");
    assert_eq!(section.todo[0].status, Vec::<String>::new());
    assert_eq!(section.todo[0].course, "TDA123");
    assert_eq!(section.todo[1].title, "Reading");
    assert_eq!(section.todo[1].status, vec!["missing".to_string()]);
}

#[tokio::test]
async fn one_failing_endpoint_still_ok_but_both_failing_is_err() {
    // Calendar fails, planner ok.
    let server = MockServer::start().await;
    let courses = vec![course(1, "Algorithms", "TDA123")];
    Mock::given(method("GET"))
        .and(path("/api/v1/calendar_events"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/planner/items"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!([planner_item_json(
                "Quiz 1",
                "quiz",
                "2026-12-22T23:59:00Z",
                1,
                json!(false)
            )])),
        )
        .mount(&server)
        .await;
    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = fetch(&client, &context(courses.clone()))
        .await
        .expect("one failing endpoint should still be Ok");
    assert!(section.events.is_empty());
    assert_eq!(section.todo.len(), 1);

    // Planner fails, calendar ok.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/calendar_events"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!([calendar_event_json(
                "Lecture",
                "course_1",
                "2026-12-21T10:00:00Z",
                Some("2026-12-21T12:00:00Z"),
                false,
                None
            )])),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/planner/items"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = fetch(&client, &context(courses.clone()))
        .await
        .expect("one failing endpoint should still be Ok");
    assert_eq!(section.events.len(), 1);
    assert!(section.todo.is_empty());

    // Both fail -> Err.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/calendar_events"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/planner/items"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let err = fetch(&client, &context(courses.clone()))
        .await
        .expect_err("both endpoints failing should be Err");
    assert!(matches!(err, CanvasError::Http(_)));
}

#[tokio::test]
async fn empty_course_list_makes_no_requests() {
    let server = MockServer::start().await;
    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let section = fetch(&client, &context(Vec::new()))
        .await
        .expect("empty context should be Ok");
    assert!(section.events.is_empty());
    assert!(section.todo.is_empty());
    assert!(
        server
            .received_requests()
            .await
            .expect("recorded")
            .is_empty(),
        "no HTTP requests should be made"
    );
}

#[test]
fn render_groups_events_by_day_with_times_and_location() {
    let mut section = ScheduleSection {
        events: vec![
            ScheduleEvent {
                course_id: Some(2),
                course: "TDA456".to_string(),
                title: "Exam".to_string(),
                start_at: Some(Utc.with_ymd_and_hms(2026, 12, 20, 8, 0, 0).unwrap()),
                end_at: None,
                all_day: true,
                location: None,
                html_url: None,
            },
            ScheduleEvent {
                course_id: Some(1),
                course: "TDA123".to_string(),
                title: "Workshop".to_string(),
                start_at: Some(Utc.with_ymd_and_hms(2026, 12, 21, 10, 0, 0).unwrap()),
                end_at: Some(Utc.with_ymd_and_hms(2026, 12, 21, 12, 0, 0).unwrap()),
                all_day: false,
                location: Some("SB-HS".to_string()),
                html_url: None,
            },
        ],
        todo: Vec::new(),
    };
    section
        .events
        .sort_by_key(|e| (e.start_at.is_none(), e.start_at));

    let out = render(&section);
    assert!(out.contains("SCHEDULE"), "missing header: {out}");
    assert!(out.contains("Sun 2026-12-20"), "missing day header: {out}");
    assert!(out.contains("Mon 2026-12-21"), "missing day header: {out}");
    assert!(out.contains("all day  TDA456  Exam"), "{out}");
    assert!(
        out.contains("10:00\u{2013}12:00  TDA123  Workshop @ SB-HS"),
        "{out}"
    );
    assert!(out.contains("TO-DO"), "{out}");
    assert!(out.contains("Nothing on your to-do list."), "{out}");
}

#[test]
fn render_todo_table_with_columns_and_status() {
    let section = ScheduleSection {
        events: Vec::new(),
        todo: vec![TodoItem {
            course_id: Some(1),
            course: "TDA123".to_string(),
            title: "Quiz 1".to_string(),
            kind: "quiz".to_string(),
            due_at: Some(Utc.with_ymd_and_hms(2026, 12, 22, 23, 59, 0).unwrap()),
            status: vec!["missing".to_string()],
            html_url: None,
        }],
    };

    let out = render(&section);
    assert!(out.contains("No events scheduled."), "{out}");
    assert!(out.contains("Course"), "{out}");
    assert!(out.contains("Item"), "{out}");
    assert!(out.contains("Type"), "{out}");
    assert!(out.contains("Due"), "{out}");
    assert!(out.contains("Status"), "{out}");
    assert!(out.contains("Quiz 1"), "{out}");
    assert!(out.contains("missing"), "{out}");
    assert!(out.contains("2026-12-22 23:59"), "{out}");
}
