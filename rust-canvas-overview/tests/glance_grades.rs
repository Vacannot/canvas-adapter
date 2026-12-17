use canvas_overview::client::CanvasClient;
use canvas_overview::config::Config;
use canvas_overview::glance::grades::{fetch, render, CourseGrade, GradesSection, RecentFeedback};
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
    serde_json::from_value(json!({"id": id, "name": name, "course_code": code}))
        .expect("course should deserialize")
}

fn fixed_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 17, 12, 0, 0).unwrap()
}

fn make_ctx(courses: Vec<Course>) -> GlanceContext {
    GlanceContext {
        now: fixed_now(),
        days_ahead: 7,
        days_back: 14,
        courses,
    }
}

async fn mount_enrollments(server: &MockServer, body: Value) {
    Mock::given(method("GET"))
        .and(path("/api/v1/users/self/enrollments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(1)
        .mount(server)
        .await;
}

async fn mount_submissions(server: &MockServer, course_id: i64, status: u16, body: Value) {
    Mock::given(method("GET"))
        .and(path(format!(
            "/api/v1/courses/{course_id}/students/submissions"
        )))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn enrollment_grades_mapped_filtered_and_sorted() {
    let server = MockServer::start().await;
    mount_enrollments(
        &server,
        json!([
            {"course_id": 2, "grades": {"current_score": 70.0, "current_grade": "C", "final_score": 68.0}},
            {"course_id": 99, "grades": {"current_score": 10.0, "current_grade": "F", "final_score": 10.0}},
            {"course_id": 1, "grades": {"current_score": 85.5, "current_grade": "A", "final_score": 84.0}},
        ]),
    )
    .await;
    mount_submissions(&server, 1, 200, json!([])).await;
    mount_submissions(&server, 2, 200, json!([])).await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let ctx = make_ctx(vec![
        course(1, "Algorithms", "CS 101"),
        course(2, "Databases", "CS 102"),
    ]);
    let section = fetch(&client, &ctx).await.expect("fetch should succeed");

    assert_eq!(section.grades.len(), 2);
    assert_eq!(section.grades[0].course, "CS 101");
    assert_eq!(section.grades[0].current_score, Some(85.5));
    assert_eq!(section.grades[0].current_grade.as_deref(), Some("A"));
    assert_eq!(section.grades[0].final_score, Some(84.0));
    assert_eq!(section.grades[1].course, "CS 102");
    assert!(section.grades.iter().all(|g| g.course_id != 99));
    assert!(section.recent_feedback.is_empty());

    let requests = server.received_requests().await.expect("recorded");
    let enrollments_req = requests
        .iter()
        .find(|r| r.url.path().ends_with("/users/self/enrollments"))
        .expect("enrollments request recorded");
    let query = enrollments_req.url.query().unwrap_or_default();
    assert!(query.contains("type[]=StudentEnrollment"));
    assert!(query.contains("state[]=active"));
    assert!(query.contains("per_page=100"));
}

#[tokio::test]
async fn feedback_sorted_newest_first_with_comment_counts() {
    let server = MockServer::start().await;
    mount_enrollments(&server, json!([])).await;
    mount_submissions(
        &server,
        1,
        200,
        json!([
            {"assignment_id": 11, "score": 8.0, "graded_at": "2026-12-10T09:00:00Z",
             "submission_comments": [{"id": 1}, {"id": 2}],
             "assignment": {"id": 11, "name": "Lab 1", "points_possible": 10.0}},
            {"assignment_id": 12, "score": 9.0, "graded_at": "2026-12-16T15:30:00Z",
             "submission_comments": [],
             "assignment": {"id": 12, "name": "Lab 2", "points_possible": 10.0}},
            {"assignment_id": 13, "score": null, "graded_at": null,
             "submission_comments": [], "assignment": {"id": 13, "name": "Draft"}},
            {"assignment_id": 14, "score": 7.0, "graded_at": "2026-12-14T08:00:00Z",
             "submission_comments": [{"id": 3}],
             "assignment": {"id": 14, "name": "Lab 3", "points_possible": 10.0}},
        ]),
    )
    .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let ctx = make_ctx(vec![course(1, "Algorithms", "CS 101")]);
    let section = fetch(&client, &ctx).await.expect("fetch should succeed");

    assert!(section.grades.is_empty());
    assert_eq!(section.recent_feedback.len(), 3);
    assert_eq!(section.recent_feedback[0].assignment, "Lab 2");
    assert_eq!(section.recent_feedback[0].comment_count, 0);
    assert_eq!(section.recent_feedback[1].assignment, "Lab 3");
    assert_eq!(section.recent_feedback[1].comment_count, 1);
    assert_eq!(section.recent_feedback[2].assignment, "Lab 1");
    assert_eq!(section.recent_feedback[2].comment_count, 2);
    assert!(section
        .recent_feedback
        .iter()
        .all(|f| f.graded_at.is_some()));

    let requests = server.received_requests().await.expect("recorded");
    let submissions_req = requests
        .iter()
        .find(|r| r.url.path().ends_with("/students/submissions"))
        .expect("submissions request recorded");
    let query = submissions_req.url.query().unwrap_or_default();
    assert!(query.contains("student_ids[]=self"));
    assert!(query.contains("include[]=assignment"));
    assert!(query.contains("include[]=submission_comments"));
    assert!(query.contains("graded_since="));
}

#[tokio::test]
async fn feedback_capped_at_15_newest() {
    let server = MockServer::start().await;
    mount_enrollments(&server, json!([])).await;
    let items: Vec<Value> = (0..20)
        .map(|i| {
            json!({
                "assignment_id": 100 + i,
                "score": 1.0,
                "graded_at": format!("2026-12-{:02}T09:00:00Z", i + 1),
                "submission_comments": [],
                "assignment": {"id": 100 + i, "name": format!("A{i}"), "points_possible": 1.0},
            })
        })
        .collect();
    mount_submissions(&server, 1, 200, json!(items)).await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let ctx = make_ctx(vec![course(1, "Algorithms", "CS 101")]);
    let section = fetch(&client, &ctx).await.expect("fetch should succeed");

    assert_eq!(section.recent_feedback.len(), 15);
    assert_eq!(section.recent_feedback[0].assignment_id, 119);
    assert_eq!(section.recent_feedback[14].assignment_id, 105);
}

#[tokio::test]
async fn failing_course_is_skipped_but_section_ok() {
    let server = MockServer::start().await;
    mount_enrollments(&server, json!([])).await;
    mount_submissions(
        &server,
        1,
        200,
        json!([
            {"assignment_id": 11, "score": 8.0, "graded_at": "2026-12-16T10:00:00Z",
             "submission_comments": [],
             "assignment": {"id": 11, "name": "Lab 1", "points_possible": 10.0}},
        ]),
    )
    .await;
    mount_submissions(&server, 2, 500, json!({"error": "boom"})).await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let ctx = make_ctx(vec![
        course(1, "Algorithms", "CS 101"),
        course(2, "Databases", "CS 102"),
    ]);
    let section = fetch(&client, &ctx)
        .await
        .expect("section should still be Ok");

    assert_eq!(section.recent_feedback.len(), 1);
    assert_eq!(section.recent_feedback[0].course_id, 1);
    assert_eq!(section.recent_feedback[0].course, "CS 101");
}

#[tokio::test]
async fn duplicate_enrollments_deduped_and_gradeless_courses_last() {
    let server = MockServer::start().await;
    mount_enrollments(
        &server,
        json!([
            {"course_id": 3},
            {"course_id": 1, "grades": null},
            {"course_id": 2, "grades": {"current_score": 70.0, "current_grade": "C"}},
            {"course_id": 1, "grades": {"current_score": 90.0, "current_grade": "A"}},
            {"course_id": 3, "grades": null},
        ]),
    )
    .await;
    mount_submissions(&server, 1, 200, json!([])).await;
    mount_submissions(&server, 2, 200, json!([])).await;
    mount_submissions(&server, 3, 200, json!([])).await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let ctx = make_ctx(vec![
        course(1, "Algorithms", "CS 101"),
        course(2, "Databases", "CS 102"),
        course(3, "Networks", "CS 103"),
    ]);
    let section = fetch(&client, &ctx).await.expect("fetch should succeed");

    // One entry per course: the data-carrying duplicate wins for course 1.
    assert_eq!(section.grades.len(), 3);
    assert_eq!(section.grades[0].course, "CS 101");
    assert_eq!(section.grades[0].current_score, Some(90.0));
    assert_eq!(section.grades[1].course, "CS 102");
    // CS 103 has neither a score nor a grade, so it sorts last.
    assert_eq!(section.grades[2].course, "CS 103");
    assert_eq!(section.grades[2].current_score, None);
    assert_eq!(section.grades[2].current_grade, None);
}

#[test]
fn render_shows_empty_states() {
    let out = render(&GradesSection::default());
    assert!(out.contains("GRADES"));
    assert!(out.contains("No grades published yet."));
    assert!(out.contains("RECENT FEEDBACK"));
    assert!(out.contains("No new feedback."));
}

#[test]
fn render_shows_grades_and_feedback_tables() {
    let section = GradesSection {
        grades: vec![CourseGrade {
            course_id: 1,
            course: "CS 101".to_string(),
            current_score: Some(85.5),
            current_grade: Some("A".to_string()),
            final_score: Some(84.0),
        }],
        recent_feedback: vec![RecentFeedback {
            course_id: 1,
            course: "CS 101".to_string(),
            assignment_id: 11,
            assignment: "Lab 1".to_string(),
            score: Some(8.0),
            points_possible: Some(10.0),
            grade: Some("B".to_string()),
            graded_at: Some(fixed_now()),
            comment_count: 2,
            html_url: None,
        }],
    };
    let out = render(&section);
    assert!(out.contains("CS 101"));
    assert!(out.contains("85.5%"));
    assert!(out.contains("Lab 1"));
    assert!(out.contains("8 / 10"));
    assert!(out.contains("2026-12-17 12:00"));
    assert!(out.contains("💬"));
}
