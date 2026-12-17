//! Local web dashboard (`canvas-overview serve`). OWNER: Worker H. Replace the stub bodies.
//!
//! FROZEN CONTRACT (PLAN.md Phase 3):
//! - `ServeOptions` (fields below) and `pub async fn serve(client, opts) -> anyhow::Result<()>`.
//! - `pub fn app(client: Arc<CanvasClient>, opts: ServeOptions) -> axum::Router` builds the
//!   router without binding a socket, so tests can drive it with `tower::ServiceExt::oneshot`.
//! - Routes: `GET /` (web/index.html), `GET /assets/style.css`, `GET /assets/app.js`,
//!   `GET /api/config`, `GET /api/dashboard`. Assets are embedded with `include_str!`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Json},
    routing::get,
    Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio::time::Instant;
use tracing::{error, info, warn};

use crate::client::CanvasClient;
use crate::dashboard::{build_dashboard, DashboardOptions};

/// Everything the server needs besides the Canvas client.
#[derive(Debug, Clone)]
pub struct ServeOptions {
    /// Port on 127.0.0.1.
    pub port: u16,
    /// Open the default browser after the server starts listening.
    pub open_browser: bool,
    /// Auto-refresh interval reported to the page via `/api/config` (0 = off).
    pub refresh_secs: u64,
    /// Server-side cache lifetime for `/api/dashboard` results.
    pub cache_ttl_secs: u64,
    /// Defaults for `/api/dashboard` when query parameters are omitted (`now` is ignored;
    /// the server uses the current time for each build).
    pub defaults: DashboardOptions,
    /// Canvas base URL (e.g. `https://canvas.example.edu`), reported to the page for course links.
    pub canvas_base_url: String,
}

/// Cached dashboard entry.
#[derive(Clone)]
struct CacheEntry {
    value: serde_json::Value,
    expires: Instant,
}

/// Shared application state.
#[derive(Clone)]
struct AppState {
    client: Arc<CanvasClient>,
    opts: ServeOptions,
    cache: Arc<Mutex<HashMap<String, CacheEntry>>>,
}

#[derive(Debug, Deserialize)]
struct DashboardQuery {
    days: Option<String>,
    days_back: Option<String>,
    late_since: Option<String>,
    all_courses: Option<bool>,
    sections: Option<String>,
    fresh: Option<u8>,
}

#[derive(Debug, Serialize)]
struct ConfigResponse {
    refresh_secs: u64,
    canvas_base_url: String,
    version: &'static str,
    defaults: DefaultsResponse,
}

#[derive(Debug, Serialize)]
struct DefaultsResponse {
    days: u32,
    days_back: u32,
    late_since: u32,
    all_courses: bool,
    sections: Vec<String>,
}

fn validate_host_header(headers: &HeaderMap, port: u16) -> bool {
    if let Some(host) = headers.get("host").and_then(|h| h.to_str().ok()) {
        let expected1 = format!("127.0.0.1:{}", port);
        let expected2 = format!("localhost:{}", port);
        return host == expected1 || host == expected2;
    }
    false
}

fn build_cache_key(query: &DashboardQuery, defaults: &DashboardOptions) -> String {
    let parse_u32 = |_name: &str, value: Option<String>, default: u32| -> u32 {
        match value {
            Some(s) => s.parse().unwrap_or(default),
            None => default,
        }
    };

    let days = parse_u32("days", query.days.clone(), defaults.days);
    let days_back = parse_u32("days_back", query.days_back.clone(), defaults.days_back);
    let late_since = parse_u32("late_since", query.late_since.clone(), defaults.late_since);
    let all_courses = query.all_courses.unwrap_or(defaults.all_courses);
    let sections = query
        .sections
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "days={}&days_back={}&late_since={}&all_courses={}&sections={}",
        days, days_back, late_since, all_courses, sections
    )
}

fn build_dashboard_opts(
    query: &DashboardQuery,
    defaults: &DashboardOptions,
) -> Result<DashboardOptions, String> {
    let parse_u32 = |name: &str, value: Option<String>, default: u32| -> Result<u32, String> {
        match value {
            Some(s) => s
                .parse()
                .map_err(|_| format!("invalid {} value: {}", name, s)),
            None => Ok(default),
        }
    };

    let days = parse_u32("days", query.days.clone(), defaults.days)?;
    let days_back = parse_u32("days_back", query.days_back.clone(), defaults.days_back)?;
    let late_since = parse_u32("late_since", query.late_since.clone(), defaults.late_since)?;

    let sections = if let Some(spec) = &query.sections {
        crate::cli::Section::parse_list(spec)?
    } else {
        defaults.sections.clone()
    };

    Ok(DashboardOptions {
        days,
        days_back,
        late_since,
        all_courses: query.all_courses.unwrap_or(defaults.all_courses),
        sections,
        now: Utc::now(),
    })
}

async fn root() -> impl IntoResponse {
    let html = include_str!("../../web/index.html");
    let mut response = Html(html).into_response();
    let headers = response.headers_mut();
    headers.insert(
        "Content-Security-Policy",
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'",
        ),
    );
    headers.insert(
        "X-Content-Type-Options",
        HeaderValue::from_static("nosniff"),
    );
    response
}

/// Synthetic sample data for `/?sample` (offline UI development); contains no real data.
async fn serve_sample() -> impl IntoResponse {
    axum::response::Response::builder()
        .header("Content-Type", "application/json")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(include_str!("../../web/sample-dashboard.json").to_string())
        .unwrap()
}

async fn serve_style() -> impl IntoResponse {
    axum::response::Response::builder()
        .header("Content-Type", "text/css; charset=utf-8")
        .header("Cache-Control", "no-store")
        .header(
            "Content-Security-Policy",
            "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'",
        )
        .header("X-Content-Type-Options", "nosniff")
        .body(include_str!("../../web/style.css").to_string())
        .unwrap()
}

async fn serve_app_js() -> impl IntoResponse {
    axum::response::Response::builder()
        .header("Content-Type", "application/javascript; charset=utf-8")
        .header("Cache-Control", "no-store")
        .header(
            "Content-Security-Policy",
            "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'",
        )
        .header("X-Content-Type-Options", "nosniff")
        .body(include_str!("../../web/app.js").to_string())
        .unwrap()
}

async fn api_config(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<ConfigResponse>, (StatusCode, Json<serde_json::Value>)> {
    if !validate_host_header(&headers, state.opts.port) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Invalid Host header" })),
        ));
    }

    let defaults = &state.opts.defaults;
    Ok(Json(ConfigResponse {
        refresh_secs: state.opts.refresh_secs,
        canvas_base_url: state.opts.canvas_base_url.clone(),
        version: env!("CARGO_PKG_VERSION"),
        defaults: DefaultsResponse {
            days: defaults.days,
            days_back: defaults.days_back,
            late_since: defaults.late_since,
            all_courses: defaults.all_courses,
            sections: defaults
                .sections
                .iter()
                .map(|s| s.json_key().to_string())
                .collect(),
        },
    }))
}

async fn api_dashboard(
    headers: HeaderMap,
    State(state): State<AppState>,
    Query(query): Query<DashboardQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if !validate_host_header(&headers, state.opts.port) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Invalid Host header" })),
        ));
    }

    let fresh = query.fresh.unwrap_or(0) == 1;

    let dashboard_opts = match build_dashboard_opts(&query, &state.opts.defaults) {
        Ok(opts) => opts,
        Err(err) => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": err })),
            ));
        }
    };

    let cache_key = build_cache_key(&query, &state.opts.defaults);

    // Check cache first (unless fresh=1)
    if !fresh {
        let cache = state.cache.lock().await;
        if let Some(entry) = cache.get(&cache_key) {
            if entry.expires > Instant::now() {
                let mut response = Json(entry.value.clone()).into_response();
                response
                    .headers_mut()
                    .insert("Cache-Control", HeaderValue::from_static("no-store"));
                response.headers_mut().insert(
                    "X-Content-Type-Options",
                    HeaderValue::from_static("nosniff"),
                );
                return Ok(Json(entry.value.clone()));
            }
        }
    }

    // Build dashboard
    let dashboard = match build_dashboard(&state.client, &dashboard_opts).await {
        Ok(d) => d,
        Err(err) => {
            error!(%err, "failed to build dashboard");
            return Err((
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({ "error": "Failed to fetch courses from Canvas" })),
            ));
        }
    };

    let json_value = dashboard.to_json_value();

    // Update cache
    let ttl = state.opts.cache_ttl_secs;
    if ttl > 0 {
        let mut cache = state.cache.lock().await;
        cache.insert(
            cache_key,
            CacheEntry {
                value: json_value.clone(),
                expires: Instant::now() + Duration::from_secs(ttl),
            },
        );
    }

    let mut response = Json(json_value.clone()).into_response();
    response
        .headers_mut()
        .insert("Cache-Control", HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        "X-Content-Type-Options",
        HeaderValue::from_static("nosniff"),
    );
    Ok(Json(json_value))
}

/// Build the router (no socket). Stub until Worker H implements it.
pub fn app(client: Arc<CanvasClient>, opts: ServeOptions) -> Router {
    let state = AppState {
        client,
        opts: opts.clone(),
        cache: Arc::new(Mutex::new(HashMap::new())),
    };

    Router::new()
        .route("/", get(root))
        .route("/assets/style.css", get(serve_style))
        .route("/assets/app.js", get(serve_app_js))
        .route("/assets/sample-dashboard.json", get(serve_sample))
        .route("/api/config", get(api_config))
        .route("/api/dashboard", get(api_dashboard))
        .with_state(state)
}

/// Bind 127.0.0.1:<port>, optionally open the browser, and serve until Ctrl+C.
pub async fn serve(client: CanvasClient, opts: ServeOptions) -> anyhow::Result<()> {
    let app = app(Arc::new(client), opts.clone());
    let addr = SocketAddr::from(([127, 0, 0, 1], opts.port));

    let listener = tokio::net::TcpListener::bind(addr).await.map_err(|e| {
        anyhow::anyhow!(
            "could not listen on {addr}: {e} (is port {} already in use? try --port <other>)",
            opts.port
        )
    })?;

    // The user needs this URL; tracing defaults to `warn`, so print it directly.
    println!("Canvas overview running at http://{addr}  (Ctrl+C to stop)");

    if opts.open_browser {
        let url = format!("http://{}", addr);
        if let Err(e) = webbrowser::open(&url) {
            warn!("Failed to open browser: {}", e);
        }
    }

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|e| anyhow::anyhow!("server error: {}", e))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("Shutting down...");
}
