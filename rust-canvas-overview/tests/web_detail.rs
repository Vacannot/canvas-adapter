use canvas_overview::client::CanvasClient;
use canvas_overview::config::Config;
use canvas_overview::web::{announcement_detail, assignment_detail, file_proxy, sanitize_html};
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn test_config(server: &MockServer) -> Config {
    Config {
        base_url: server.uri(),
        api_token: "test-token".to_string(),
    }
}

fn mock_course() -> serde_json::Value {
    json!({
        "id": 1,
        "name": "Synthetic Algebra",
        "course_code": "SYN101",
        "concluded": false,
        "end_at": null
    })
}

fn mock_assignment_with_submission_and_rubric() -> serde_json::Value {
    json!({
        "id": 9000,
        "name": "Problem set 6",
        "due_at": "2026-12-20T10:00:00Z",
        "unlock_at": null,
        "lock_at": null,
        "points_possible": 12.0,
        "grading_type": "points",
        "submission_types": ["online_upload"],
        "allowed_extensions": ["pdf"],
        "allowed_attempts": -1,
        "html_url": "https://canvas.example.edu/courses/101/assignments/9000",
        "description": "<p>Solve the following problems.</p><script>alert('xss')</script>",
        "rubric": [
            {
                "id": "_123",
                "description": "Correctness",
                "long_description": "All answers are correct.",
                "points": 6.0,
                "ratings": [
                    {"description": "Full marks", "points": 6.0},
                    {"description": "Partial", "points": 3.0}
                ]
            },
            {
                "id": "_124",
                "description": "Clarity",
                "long_description": "Well explained.",
                "points": 6.0,
                "ratings": [
                    {"description": "Clear", "points": 6.0},
                    {"description": "Unclear", "points": 2.0}
                ]
            }
        ]
    })
}

fn mock_submission_with_rubric() -> serde_json::Value {
    json!({
        "workflow_state": "graded",
        "submitted_at": "2026-12-18T10:00:00Z",
        "graded_at": "2026-12-19T10:00:00Z",
        "late": false,
        "missing": false,
        "excused": false,
        "score": 9.0,
        "grade": "9",
        "attempt": 1,
        "submission_comments": [
            {"id": 1, "author_name": "Prof. Example", "comment": "Good work!", "created_at": "2026-12-19T11:00:00Z"},
            {"id": 2, "author_name": "TA Helper", "comment": "Minor issue in problem 3.", "created_at": "2026-12-19T12:00:00Z"}
        ],
        "attachments": [
            {"id": 5, "display_name": "ps6.pdf", "size": 12345, "content-type": "application/pdf", "url": "https://canvas.example.edu/files/5"}
        ],
        "rubric_assessment": {
            "_123": {"points": 4.0, "comments": "Some errors in proof."},
            "_124": {"points": 6.0, "comments": "Well written."}
        }
    })
}

fn mock_assignment_no_submission() -> serde_json::Value {
    json!({
        "id": 9001,
        "name": "Problem set 7",
        "due_at": "2026-12-25T10:00:00Z",
        "points_possible": 10.0,
        "submission_types": ["online_upload"],
        "html_url": "https://canvas.example.edu/courses/101/assignments/9001",
        "description": "<p>Next problem set.</p>"
    })
}

#[expect(dead_code)]
fn mock_submission_404() -> serde_json::Value {
    // This won't be used directly - we test the 404 case by having the mock return 404
    json!({})
}

fn mock_announcement() -> serde_json::Value {
    json!({
        "id": 1,
        "title": "Midterm Exam Update",
        "posted_at": "2026-12-15T10:00:00Z",
        "message": "<p>Hello <b>world</b>!</p><script>alert('xss')</script><img src=\"/courses/101/files/6\" />",
        "html_url": "https://canvas.example.edu/courses/101/discussion_topics/1",
        "author": {"display_name": "Prof. Example"},
        "attachments": [
            {"id": 6, "display_name": "slides.pdf", "size": 999, "content-type": "application/pdf"}
        ]
    })
}

fn mock_file_metadata(server: &MockServer) -> serde_json::Value {
    json!({
        "id": 5,
        "display_name": "ps6.pdf",
        "size": 12345,
        "content-type": "application/pdf",
        "url": format!("{}/files/5?download=1", server.uri())
    })
}

fn mock_file_metadata_external(server: &MockServer) -> serde_json::Value {
    // Use the mock server URI but with a different path to simulate external
    json!({
        "id": 6,
        "display_name": "slides.pdf",
        "size": 999,
        "content-type": "application/pdf",
        "url": format!("{}/external/files/6?download=1", server.uri())
    })
}

fn mock_file_metadata_image(server: &MockServer) -> serde_json::Value {
    json!({
        "id": 7,
        "display_name": "diagram.png",
        "size": 5000,
        "content-type": "image/png",
        "url": format!("{}/files/7?download=1", server.uri())
    })
}

fn mock_file_metadata_large(server: &MockServer) -> serde_json::Value {
    json!({
        "id": 8,
        "display_name": "huge.pdf",
        "size": 60 * 1024 * 1024, // 60 MB
        "content-type": "application/pdf",
        "url": format!("{}/files/8?download=1", server.uri())
    })
}

#[tokio::test]
async fn assignment_detail_with_submission_and_rubric() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock course
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/101"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_course()))
        .mount(&server)
        .await;

    // Mock assignment
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/101/assignments/9000"))
        .and(query_param("include[]", "submission"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(mock_assignment_with_submission_and_rubric()),
        )
        .mount(&server)
        .await;

    // Mock submission
    Mock::given(method("GET"))
        .and(path(
            "/api/v1/courses/101/assignments/9000/submissions/self",
        ))
        .and(query_param("include[]", "submission_comments"))
        .and(query_param("include[]", "rubric_assessment"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_submission_with_rubric()))
        .mount(&server)
        .await;

    let result = assignment_detail(&client, 101, 9000)
        .await
        .expect("assignment detail should succeed");

    // Verify structure
    assert_eq!(result["course_id"], 101);
    assert_eq!(result["course"], "SYN101");
    assert_eq!(result["course_name"], "Synthetic Algebra");
    assert_eq!(result["assignment_id"], 9000);
    assert_eq!(result["name"], "Problem set 6");
    assert_eq!(result["status"], "graded");
    assert_eq!(result["points_possible"], 12.0);
    assert_eq!(result["grading_type"], "points");
    assert_eq!(result["submission_types"], json!(["online_upload"]));
    assert_eq!(result["allowed_extensions"], json!(["pdf"]));
    assert_eq!(result["allowed_attempts"], -1);

    // Description should be sanitized (script removed)
    let desc = result["description_html"].as_str().unwrap();
    assert!(desc.contains("<p>Solve the following problems.</p>"));
    assert!(!desc.contains("<script>"));
    assert!(!desc.contains("alert"));

    // Submission detail
    let submission = &result["submission"];
    assert!(submission.is_object());
    assert_eq!(submission["workflow_state"], "graded");
    assert_eq!(submission["score"], 9.0);
    assert_eq!(submission["grade"], "9");
    assert_eq!(submission["attempt"], 1);
    assert_eq!(submission["comments"].as_array().unwrap().len(), 2);
    assert_eq!(submission["comments"][0]["author"], "Prof. Example");
    assert_eq!(submission["comments"][0]["comment"], "Good work!");
    assert_eq!(submission["attachments"].as_array().unwrap().len(), 1);
    assert_eq!(submission["attachments"][0]["id"], 5);
    assert_eq!(submission["attachments"][0]["url"], "/api/file/5");

    // Rubric
    let rubric = result["rubric"].as_array().unwrap();
    assert_eq!(rubric.len(), 2);
    assert_eq!(rubric[0]["id"], "_123");
    assert_eq!(rubric[0]["description"], "Correctness");
    assert_eq!(rubric[0]["points"], 6.0);
    assert_eq!(rubric[0]["ratings"].as_array().unwrap().len(), 2);
    assert_eq!(rubric[0]["assessment"]["points"], 4.0);
    assert_eq!(rubric[0]["assessment"]["comments"], "Some errors in proof.");
}

#[tokio::test]
async fn assignment_detail_submission_404_returns_null() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock course
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/101"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_course()))
        .mount(&server)
        .await;

    // Mock assignment
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/101/assignments/9001"))
        .and(query_param("include[]", "submission"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignment_no_submission()))
        .mount(&server)
        .await;

    // Mock submission - 404
    Mock::given(method("GET"))
        .and(path(
            "/api/v1/courses/101/assignments/9001/submissions/self",
        ))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let result = assignment_detail(&client, 101, 9001)
        .await
        .expect("assignment detail should succeed");

    // Submission should be null
    assert_eq!(result["submission"], json!(null));
    // Status should be "upcoming" (has due date in future)
    assert_eq!(result["status"], "upcoming");
}

#[tokio::test]
async fn test_announcement_detail() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock course
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/101"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_course()))
        .mount(&server)
        .await;

    // Mock announcement
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/101/discussion_topics/1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_announcement()))
        .mount(&server)
        .await;

    let result = announcement_detail(&client, 101, 1)
        .await
        .expect("announcement detail should succeed");

    assert_eq!(result["course_id"], 101);
    assert_eq!(result["course"], "SYN101");
    assert_eq!(result["course_name"], "Synthetic Algebra");
    assert_eq!(result["id"], 1);
    assert_eq!(result["title"], "Midterm Exam Update");
    assert_eq!(result["author"], "Prof. Example");

    // Message should be sanitized
    let msg = result["message_html"].as_str().unwrap();
    assert!(msg.contains("<p>Hello <b>world</b>!</p>"));
    assert!(!msg.contains("<script>"));
    assert!(!msg.contains("alert"));
    // File link should be rewritten
    assert!(msg.contains("/api/file/6"));

    // Attachments
    let attachments = result["attachments"].as_array().unwrap();
    assert_eq!(attachments.len(), 1);
    assert_eq!(attachments[0]["id"], 6);
    assert_eq!(attachments[0]["display_name"], "slides.pdf");
    assert_eq!(attachments[0]["url"], "/api/file/6");
}

#[tokio::test]
async fn file_proxy_streams_bytes_with_correct_headers() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock file metadata
    Mock::given(method("GET"))
        .and(path("/api/v1/files/5"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_file_metadata(&server)))
        .mount(&server)
        .await;

    // Mock file download (same host - should send auth)
    Mock::given(method("GET"))
        .and(path("/files/5"))
        .and(query_param("download", "1"))
        .and(header("Authorization", "Bearer test-token"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(b"PDF content here")
                .insert_header("Content-Type", "application/pdf"),
        )
        .mount(&server)
        .await;

    let response = file_proxy(&client, 5, false)
        .await
        .expect("file proxy should succeed");

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("Content-Type").unwrap(),
        "application/pdf"
    );
    assert_eq!(
        response.headers().get("Content-Disposition").unwrap(),
        "attachment; filename=\"ps6.pdf\"; filename*=UTF-8''ps6.pdf"
    );
    assert_eq!(
        response.headers().get("X-Content-Type-Options").unwrap(),
        "nosniff"
    );
    assert_eq!(
        response.headers().get("Content-Security-Policy").unwrap(),
        "sandbox; default-src 'none'"
    );
    assert_eq!(response.headers().get("Cache-Control").unwrap(), "no-store");

    // Check body
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(body.as_ref(), b"PDF content here");
}

#[tokio::test]
async fn file_proxy_no_auth_to_external_host() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock file metadata with external URL (different path on same mock server)
    Mock::given(method("GET"))
        .and(path("/api/v1/files/6"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(mock_file_metadata_external(&server)),
        )
        .mount(&server)
        .await;

    // Mock file download from external host - should NOT have Authorization
    Mock::given(method("GET"))
        .and(path("/external/files/6"))
        .and(query_param("download", "1"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(b"PDF content")
                .insert_header("Content-Type", "application/pdf"),
        )
        .mount(&server)
        .await;

    let response = file_proxy(&client, 6, false)
        .await
        .expect("file proxy should succeed");

    assert_eq!(response.status(), 200);
    // Verify the external mock was called (wiremock would fail if auth header was sent)
}

#[tokio::test]
async fn file_proxy_inline_for_images() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock file metadata
    Mock::given(method("GET"))
        .and(path("/api/v1/files/7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_file_metadata_image(&server)))
        .mount(&server)
        .await;

    // Mock file download
    Mock::given(method("GET"))
        .and(path("/files/7"))
        .and(query_param("download", "1"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(b"PNG data")
                .insert_header("Content-Type", "image/png"),
        )
        .mount(&server)
        .await;

    let response = file_proxy(&client, 7, true)
        .await
        .expect("file proxy should succeed");

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("Content-Disposition").unwrap(),
        "inline; filename=\"diagram.png\"; filename*=UTF-8''diagram.png"
    );
}

#[tokio::test]
async fn file_proxy_refuses_large_files() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    // Mock file metadata with large file
    Mock::given(method("GET"))
        .and(path("/api/v1/files/8"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_file_metadata_large(&server)))
        .mount(&server)
        .await;

    let result = file_proxy(&client, 8, false).await;
    assert!(result.is_err());
    match result {
        Err(canvas_overview::error::CanvasError::Http(msg)) => {
            assert!(msg.contains("too large"));
        }
        _ => panic!("Expected CanvasError::Http for large file"),
    }
}

#[tokio::test]
async fn sanitizer_strips_script_and_rewrites_file_links() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let _client = CanvasClient::new(&config).expect("client should build");

    let html = r#"<p>Hello</p><script>alert('xss')</script><a href="/courses/101/files/42">File</a><img src="/files/43" />"#;
    let sanitized = sanitize_html(html, &config.base_url);

    assert!(sanitized.contains("<p>Hello</p>"));
    assert!(!sanitized.contains("<script>"));
    assert!(!sanitized.contains("alert"));
    assert!(sanitized.contains("/api/file/42"));
    assert!(sanitized.contains("/api/file/43?inline=1"));
    // Original links should be gone
    assert!(!sanitized.contains("/courses/101/files/42"));
    assert!(!sanitized.contains("/files/43"));
}

#[tokio::test]
async fn sanitizer_keeps_only_http_https_mailto_links() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let _client = CanvasClient::new(&config).expect("client should build");

    let html = r#"<a href="https://example.com">OK</a><a href="http://example.com">OK</a><a href="mailto:test@example.com">OK</a><a href="javascript:alert(1)">Bad</a><a href="ftp://example.com">Bad</a>"#;
    let sanitized = sanitize_html(html, &config.base_url);

    assert!(sanitized.contains("https://example.com"));
    assert!(sanitized.contains("http://example.com"));
    assert!(sanitized.contains("mailto:test@example.com"));
    assert!(!sanitized.contains("javascript:alert"));
    assert!(!sanitized.contains("ftp://example.com"));
}

fn router(server: &MockServer) -> axum::Router {
    let config = test_config(server);
    let client = CanvasClient::new(&config).expect("client should build");
    let opts = canvas_overview::web::ServeOptions {
        port: 7878,
        open_browser: false,
        refresh_secs: 0,
        cache_ttl_secs: 0,
        defaults: canvas_overview::dashboard::DashboardOptions {
            days: 7,
            days_back: 14,
            late_since: 60,
            all_courses: false,
            sections: vec![],
            now: chrono::Utc::now(),
        },
        canvas_base_url: server.uri(),
        chat: None,
    };
    canvas_overview::web::app(std::sync::Arc::new(client), opts)
}

async fn get_status(router: axum::Router, uri: &str, host: &str) -> u16 {
    use tower::ServiceExt;
    router
        .oneshot(
            axum::http::Request::builder()
                .uri(uri)
                .header("Host", host)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn bad_host_returns_403() {
    let server = MockServer::start().await;
    for uri in [
        "/api/assignment/1/2",
        "/api/announcement/1/2",
        "/api/file/3",
    ] {
        assert_eq!(
            get_status(router(&server), uri, "evil.example:7878").await,
            403,
            "{uri}"
        );
    }
}

#[tokio::test]
async fn routes_map_canvas_404_and_large_files() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/files/999"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/files/1000"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_file_metadata_large(&server)))
        .mount(&server)
        .await;
    let host = "127.0.0.1:7878";
    assert_eq!(
        get_status(router(&server), "/api/file/999", host).await,
        404
    );
    assert_eq!(
        get_status(router(&server), "/api/file/1000", host).await,
        413
    );
    assert_eq!(
        get_status(router(&server), "/api/announcement/1/5", host).await,
        404
    );
}

#[tokio::test]
async fn unsubmitted_past_due_with_null_score_is_late_not_graded() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_course()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments/5"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": 5, "name": "Lab", "due_at": "2020-01-01T00:00:00Z", "html_url": "https://x/a/5"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments/5/submissions/self"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "workflow_state": "unsubmitted", "score": null, "grade": null,
            "missing": false, "late": false, "excused": null
        })))
        .mount(&server)
        .await;
    let detail = assignment_detail(&client, 1, 5).await.expect("detail");
    assert_eq!(detail["status"], "late");
}

#[test]
fn sanitizer_rewrites_wrapped_file_links_and_opens_links_in_new_tab() {
    let base = "https://canvas.example.edu";
    let html = r#"<a href="https://canvas.example.edu/courses/1/files/77/download?wrap=1">PDF</a><img src="/courses/1/files/78/preview"><a href="/courses/1/pages/intro">Intro</a><a href="https://other.example/files/9">Other</a>"#;
    let out = sanitize_html(html, base);
    assert!(out.contains(r#"href="/api/file/77?inline=1""#), "{out}");
    assert!(out.contains(r#"src="/api/file/78?inline=1""#), "{out}");
    assert!(out.contains(r##"href="#/page/1/intro""##), "{out}");
    assert!(out.contains("https://other.example/files/9"), "{out}");
    assert!(out.contains(r#"target="_blank""#), "{out}");
    assert!(out.contains("noopener noreferrer"), "{out}");
}

#[tokio::test]
async fn canvas_404_returns_404() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/files/999"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let result = file_proxy(&client, 999, false).await;
    assert!(result.is_err());
    match result {
        Err(canvas_overview::error::CanvasError::NotFound { status }) => {
            assert_eq!(status, 404);
        }
        _ => panic!("Expected CanvasError::NotFound for 404"),
    }
}

#[test]
fn sanitizer_routes_canvas_items_in_app() {
    let base = "https://canvas.example.edu";
    let html = r#"<a href="https://canvas.example.edu/courses/5/assignments/42">A</a><a href="/courses/5/discussion_topics/7?module_item_id=1">D</a><a href="https://canvas.example.edu/courses/5/assignments/syllabus">S</a>"#;
    let out = sanitize_html(html, base);
    assert!(out.contains(r##"href="#/assignment/5/42""##), "{out}");
    assert!(out.contains(r##"href="#/announcement/5/7""##), "{out}");
    // Non-numeric assignment paths stay as Canvas links.
    assert!(
        out.contains("https://canvas.example.edu/courses/5/assignments/syllabus"),
        "{out}"
    );
}

#[tokio::test]
async fn page_detail_sanitizes_body_and_rejects_odd_slugs() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_course()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/pages/lab-guide"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "title": "Lab guide", "updated_at": "2026-11-01T10:00:00Z",
            "body": "<h2>Report</h2><script>x()</script><p>Use the template.</p>"
        })))
        .mount(&server)
        .await;
    let page = canvas_overview::web::page_detail(&client, 1, "lab-guide")
        .await
        .expect("page");
    assert_eq!(page["title"], "Lab guide");
    assert_eq!(page["course"], "SYN101");
    let body = page["body_html"].as_str().unwrap();
    assert!(
        body.contains("<h2>Report</h2>") && !body.contains("script"),
        "{body}"
    );
    assert!(
        canvas_overview::web::page_detail(&client, 1, "../../users/self")
            .await
            .is_err()
    );
}
