use canvas_overview::client::CanvasClient;
use canvas_overview::config::Config;
use canvas_overview::dashboard::DashboardOptions;
use canvas_overview::web::chat::{ChatProvider, ChatSettings};
use canvas_overview::web::{app, ServeOptions};
use chrono::Utc;
use serde_json::json;
use std::sync::Arc;
use tower::ServiceExt;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn test_config(server: &MockServer) -> Config {
    Config {
        base_url: server.uri(),
        api_token: "test-token".to_string(),
    }
}

fn test_serve_options(server: &MockServer, chat: Option<ChatSettings>) -> ServeOptions {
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
                canvas_overview::cli::Section::News,
                canvas_overview::cli::Section::Upcoming,
                canvas_overview::cli::Section::Late,
                canvas_overview::cli::Section::Schedule,
                canvas_overview::cli::Section::Grades,
            ],
            now: Utc::now(),
        },
        canvas_base_url: server.uri().trim_end_matches('/').to_string(),
        chat,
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

#[tokio::test]
async fn chat_settings_from_vars_anthropic_only() {
    let vars = |k: &str| match k {
        "ANTHROPIC_API_KEY" => Some("sk-ant-test".to_string()),
        _ => None,
    };
    let settings = ChatSettings::from_vars(vars).expect("should create settings");
    assert_eq!(settings.provider, ChatProvider::Anthropic);
    assert_eq!(settings.model, "claude-opus-5-5");
    assert_eq!(settings.api_key, "sk-ant-test");
    assert_eq!(settings.base_url, "https://api.anthropic.com");
}

#[tokio::test]
async fn chat_settings_from_vars_openrouter_only() {
    let vars = |k: &str| match k {
        "OPENROUTER_API_KEY" => Some("sk-or-test".to_string()),
        _ => None,
    };
    let settings = ChatSettings::from_vars(vars).expect("should create settings");
    assert_eq!(settings.provider, ChatProvider::OpenRouter);
    assert_eq!(settings.model, "nvidia/nemotron-3-ultra-550b-a55b:free");
    assert_eq!(settings.api_key, "sk-or-test");
    assert_eq!(settings.base_url, "https://openrouter.ai");
}

#[tokio::test]
async fn chat_settings_from_vars_provider_override() {
    let vars = |k: &str| match k {
        "ANTHROPIC_API_KEY" => Some("sk-ant-test".to_string()),
        "OPENROUTER_API_KEY" => Some("sk-or-test".to_string()),
        "CHAT_PROVIDER" => Some("openrouter".to_string()),
        _ => None,
    };
    let settings = ChatSettings::from_vars(vars).expect("should create settings");
    assert_eq!(settings.provider, ChatProvider::OpenRouter);
    assert_eq!(settings.api_key, "sk-or-test");
}

#[tokio::test]
async fn chat_settings_from_vars_custom_model_and_base_url() {
    let vars = |k: &str| match k {
        "ANTHROPIC_API_KEY" => Some("sk-ant-test".to_string()),
        "CHAT_MODEL" => Some("custom-model".to_string()),
        "CHAT_BASE_URL" => Some("https://custom.anthropic.com".to_string()),
        _ => None,
    };
    let settings = ChatSettings::from_vars(vars).expect("should create settings");
    assert_eq!(settings.model, "custom-model");
    assert_eq!(settings.base_url, "https://custom.anthropic.com");
}

#[tokio::test]
async fn chat_settings_from_vars_missing_key_warns() {
    let vars = |k: &str| match k {
        "CHAT_PROVIDER" => Some("anthropic".to_string()),
        _ => None,
    };
    let settings = ChatSettings::from_vars(vars);
    assert!(settings.is_none());
}

#[tokio::test]
async fn chat_settings_from_vars_empty_values_ignored() {
    let vars = |k: &str| match k {
        "ANTHROPIC_API_KEY" => Some("   ".to_string()),
        _ => None,
    };
    let settings = ChatSettings::from_vars(vars);
    assert!(settings.is_none());
}

#[tokio::test]
async fn chat_settings_debug_redacts_key() {
    let settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "test-model".to_string(),
        api_key: "secret-key".to_string(),
        base_url: "https://api.anthropic.com".to_string(),
    };
    let debug_str = format!("{:?}", settings);
    assert!(debug_str.contains("<redacted>"));
    assert!(!debug_str.contains("secret-key"));
}

#[tokio::test]
async fn chat_config_endpoint_disabled() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server, None);
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat/config")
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

    assert_eq!(json["enabled"], false);
    assert!(json["provider"].is_null());
    assert!(json["model"].is_null());
}

#[tokio::test]
async fn chat_config_endpoint_enabled() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: "https://api.anthropic.com".to_string(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat/config")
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

    assert_eq!(json["enabled"], true);
    assert_eq!(json["provider"], "anthropic");
    assert_eq!(json["model"], "claude-opus-5-5");
}

#[tokio::test]
async fn chat_handler_rejects_invalid_origin() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: "https://api.anthropic.com".to_string(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "https://evil.com")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [{"role": "user", "content": "Hello"}],
                        "context": {"view": "dashboard"}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 403);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["error"], "Invalid Origin header");
}

#[tokio::test]
async fn chat_handler_rejects_missing_origin() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: "https://api.anthropic.com".to_string(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [{"role": "user", "content": "Hello"}],
                        "context": {"view": "dashboard"}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 403);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["error"], "Origin header required");
}

#[tokio::test]
async fn chat_handler_rejects_invalid_content_type() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: "https://api.anthropic.com".to_string(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "text/plain")
                .body(axum::body::Body::from("hello"))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 415);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    // axum's ExtractJson returns a 415 with a text error, not JSON
    let body_str = String::from_utf8_lossy(&body);
    assert!(body_str.contains("Content-Type") || body_str.contains("content-type"));
}

#[tokio::test]
async fn chat_handler_rejects_when_disabled() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let opts = test_serve_options(&server, None);
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [{"role": "user", "content": "Hello"}],
                        "context": {"view": "dashboard"}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 503);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["error"], "Chat is not configured");
}

#[tokio::test]
async fn chat_handler_validates_message_count() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: "https://api.anthropic.com".to_string(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    // Too many messages (41)
    let messages: Vec<_> = (0..41)
        .map(|i| json!({"role": if i % 2 == 0 { "user" } else { "assistant" }, "content": "x"}))
        .collect();
    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": messages,
                        "context": {"view": "dashboard"}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 400);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["error"].as_str().unwrap().contains("Message count"));
}

#[tokio::test]
async fn chat_handler_validates_message_length() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: "https://api.anthropic.com".to_string(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    // Message too long (8001 chars)
    let long_content = "x".repeat(8001);
    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [{"role": "user", "content": long_content}],
                        "context": {"view": "dashboard"}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 400);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["error"]
        .as_str()
        .unwrap()
        .contains("exceeds 8000 characters"));
}

#[tokio::test]
async fn chat_handler_validates_alternating_roles() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: "https://api.anthropic.com".to_string(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    // Two user messages in a row
    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [
                            {"role": "user", "content": "Hello"},
                            {"role": "user", "content": "World"}
                        ],
                        "context": {"view": "dashboard"}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 400);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["error"].as_str().unwrap().contains("must have role"));
}

#[tokio::test]
async fn chat_handler_validates_last_message_user() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: "https://api.anthropic.com".to_string(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    // Last message from assistant
    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [
                            {"role": "user", "content": "Hello"},
                            {"role": "assistant", "content": "Hi there"}
                        ],
                        "context": {"view": "dashboard"}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 400);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["error"], "Last message must be from user");
}

#[tokio::test]
async fn chat_anthropic_happy_path() {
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
        .and(wiremock::matchers::query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_upcoming()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(wiremock::matchers::query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(wiremock::matchers::query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_unsubmitted()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(wiremock::matchers::query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    // Mock Anthropic upstream
    let anthropic_mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "sk-ant-test"))
        .and(header("anthropic-version", "2026-10-21"))
        .respond_with(ResponseTemplate::new(200)
            .set_body_string("event: message_start\ndata: {\"type\":\"message_start\"}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\" world\"}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n"))
        .mount(&anthropic_mock)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: anthropic_mock.uri(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [{"role": "user", "content": "What is most urgent?"}],
                        "context": {"view": "dashboard"},
                        "days": 7,
                        "days_back": 14
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("content-type").unwrap(),
        "text/event-stream"
    );
}

#[tokio::test]
async fn chat_openrouter_happy_path() {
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
        .and(wiremock::matchers::query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_upcoming()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(wiremock::matchers::query_param("bucket", "upcoming"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/1/assignments"))
        .and(wiremock::matchers::query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_assignments_unsubmitted()))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v1/courses/2/assignments"))
        .and(wiremock::matchers::query_param("bucket", "unsubmitted"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    // Mock OpenRouter upstream
    let openrouter_mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/chat/completions"))
        .and(header("Authorization", "Bearer sk-or-test"))
        .respond_with(ResponseTemplate::new(200)
            .set_body_string("data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\" world\"}}]}\n\ndata: {\"choices\":[{\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"))
        .mount(&openrouter_mock)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::OpenRouter,
        model: "nvidia/nemotron-3-ultra-550b-a55b:free".to_string(),
        api_key: "sk-or-test".to_string(),
        base_url: openrouter_mock.uri(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [{"role": "user", "content": "What is most urgent?"}],
                        "context": {"view": "dashboard"},
                        "days": 7,
                        "days_back": 14
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers().get("content-type").unwrap(),
        "text/event-stream"
    );
}

#[tokio::test]
async fn chat_anthropic_refusal() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    // Mock Anthropic upstream with refusal
    let anthropic_mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "sk-ant-test"))
        .respond_with(ResponseTemplate::new(200)
            .set_body_string("event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"refusal\"}}\n\n"))
        .mount(&anthropic_mock)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: anthropic_mock.uri(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [{"role": "user", "content": "What is most urgent?"}],
                        "context": {"view": "dashboard"}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
}

#[tokio::test]
async fn chat_upstream_500() {
    let server = MockServer::start().await;
    let config = test_config(&server);
    let client = CanvasClient::new(&config).expect("client should build");

    Mock::given(method("GET"))
        .and(path("/api/v1/courses"))
        .respond_with(ResponseTemplate::new(200).set_body_json(mock_courses()))
        .mount(&server)
        .await;

    // Mock Anthropic upstream with 500
    let anthropic_mock = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&anthropic_mock)
        .await;

    let chat_settings = ChatSettings {
        provider: ChatProvider::Anthropic,
        model: "claude-opus-5-5".to_string(),
        api_key: "sk-ant-test".to_string(),
        base_url: anthropic_mock.uri(),
    };
    let opts = test_serve_options(&server, Some(chat_settings));
    let router = app(Arc::new(client), opts);

    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/chat")
                .method("POST")
                .header("Host", "127.0.0.1:7878")
                .header("Origin", "http://127.0.0.1:7878")
                .header("Content-Type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "messages": [{"role": "user", "content": "What is most urgent?"}],
                        "context": {"view": "dashboard"}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    // The error is sent as an SSE event, not as HTTP error
}
