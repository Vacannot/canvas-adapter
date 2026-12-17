use canvas_overview::client::CanvasClient;
use canvas_overview::config::Config;
use canvas_overview::error::CanvasError;
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn test_config(server: &MockServer) -> Config {
    Config {
        base_url: server.uri(),
        api_token: "test-token".to_string(),
    }
}

#[tokio::test]
async fn requests_carry_bearer_authorization_header() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .and(header("authorization", "Bearer test-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": 1, "name": "Algorithms", "course_code": "CS 101"}
        ])))
        .expect(1)
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let courses = client
        .list_active_courses()
        .await
        .expect("request should succeed");

    assert_eq!(courses.len(), 1);
    assert_eq!(courses[0].name, "Algorithms");

    let requests = server
        .received_requests()
        .await
        .expect("wiremock records requests");
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0]
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok()),
        Some("Bearer test-token")
    );
}

#[tokio::test]
async fn list_active_courses_requests_term_and_concluded_includes() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .and(query_param("include[]", "term"))
        .and(query_param("include[]", "concluded"))
        .and(query_param("enrollment_state", "active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": 1, "name": "Algorithms", "concluded": true}
        ])))
        .expect(1)
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let courses = client
        .list_active_courses()
        .await
        .expect("request should succeed");

    assert_eq!(courses.len(), 1);
    assert!(courses[0].concluded);
}

#[tokio::test]
async fn follows_link_header_pagination_across_pages() {
    let server = MockServer::start().await;

    // Mount the specific page-2 mock first: wiremock gives earlier mocks
    // precedence over later, more generic ones.
    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": 2, "name": "Data Structures", "course_code": "CS 102"}
        ])))
        .expect(1)
        .mount(&server)
        .await;

    let next_url = format!("{}/api/v1/courses?page=2", server.uri());
    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Link", format!("<{next_url}>; rel=\"next\"").as_str())
                .set_body_json(json!([
                    {"id": 1, "name": "Algorithms", "course_code": "CS 101"}
                ])),
        )
        .expect(1)
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let courses = client
        .list_active_courses()
        .await
        .expect("paginated request should succeed");

    let ids: Vec<i64> = courses.iter().map(|course| course.id).collect();
    assert_eq!(ids, vec![1, 2]);
}

#[tokio::test]
async fn status_429_maps_to_rate_limited_with_retry_after() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "5")
                .set_body_string("slow down"),
        )
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let err = client
        .list_active_courses()
        .await
        .expect_err("429 should be an error");

    match err {
        CanvasError::RateLimited { retry_after } => assert_eq!(retry_after, Some(5)),
        other => panic!("expected RateLimited, got {other:?}"),
    }
}

#[tokio::test]
async fn status_401_maps_to_auth() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(401).set_body_string("unauthorized"))
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let err = client
        .list_active_courses()
        .await
        .expect_err("401 should be an error");

    match err {
        CanvasError::Auth { status } => assert_eq!(status, 401),
        other => panic!("expected Auth, got {other:?}"),
    }
}

#[tokio::test]
async fn status_403_maps_to_auth() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(403).set_body_string("forbidden"))
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let err = client
        .list_active_courses()
        .await
        .expect_err("403 should be an error");

    match err {
        CanvasError::Auth { status } => assert_eq!(status, 403),
        other => panic!("expected Auth, got {other:?}"),
    }
}

#[tokio::test]
async fn status_404_maps_to_not_found() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(404).set_body_string("not found"))
        .mount(&server)
        .await;

    let client = CanvasClient::new(&test_config(&server)).expect("client should build");
    let err = client
        .list_active_courses()
        .await
        .expect_err("404 should be an error");

    match err {
        CanvasError::NotFound { status } => assert_eq!(status, 404),
        other => panic!("expected NotFound, got {other:?}"),
    }
}
