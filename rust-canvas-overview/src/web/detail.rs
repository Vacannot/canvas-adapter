//! In-app detail views (PLAN.md Phase 4). OWNER: Worker J.
//!
//! FROZEN CONTRACT:
//! - `pub(crate) fn router() -> Router<AppState>` mounts:
//!   - `GET /api/assignment/{course_id}/{assignment_id}` -> `AssignmentDetail` JSON
//!   - `GET /api/announcement/{course_id}/{topic_id}`    -> `AnnouncementDetail` JSON
//!   - `GET /api/file/{file_id}` (optional `?inline=1`)  -> the file bytes, streamed
//! - `pub(crate) async fn assignment_detail(...)` and `announcement_detail(...)` return the
//!   same JSON values the routes serve; the chat backend (Worker K) calls them for context.
//! - Every route applies `super::check_host` first and answers errors as `{"error": "..."}`.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures::stream::TryStreamExt;
use reqwest::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use serde::Deserialize;
use serde_json::json;
use tracing::{error, warn};

use super::{api_error, check_host, AppState};
use crate::client::CanvasClient;
use crate::error::CanvasError;

/// Routes for the detail views. Merged into the main router by `web::app`.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/assignment/{course_id}/{assignment_id}",
            get(assignment_detail_handler),
        )
        .route(
            "/api/announcement/{course_id}/{topic_id}",
            get(announcement_detail_handler),
        )
        .route("/api/file/{file_id}", get(file_proxy_handler))
        .route("/api/page/{course_id}/{page_url}", get(page_detail_handler))
}

/// Path parameters for a course wiki page (`page_url` is Canvas's page slug).
#[derive(Debug, Deserialize)]
struct PagePath {
    course_id: i64,
    page_url: String,
}

/// Handler for a course wiki page.
async fn page_detail_handler(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(params): Path<PagePath>,
) -> Result<impl IntoResponse, (StatusCode, axum::Json<serde_json::Value>)> {
    check_host(&headers, &state)?;
    let value = page_detail(&state.client, params.course_id, &params.page_url)
        .await
        .map_err(|e| {
            error!(%e, "page detail error");
            canvas_failure(&e, "Page")
        })?;
    Ok(axum::Json(value))
}

/// A course wiki page: `{course_id, course, course_name, page_url, title, updated_at, body_html}`.
pub async fn page_detail(
    client: &CanvasClient,
    course_id: i64,
    page_url: &str,
) -> Result<serde_json::Value, CanvasError> {
    // Slugs are [A-Za-z0-9_-]; anything else would let the path escape the pages endpoint.
    if page_url.is_empty()
        || !page_url
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(CanvasError::NotFound { status: 404 });
    }
    let page_path = format!("/api/v1/courses/{course_id}/pages/{page_url}");
    let course_path = format!("/api/v1/courses/{course_id}");
    let (page, course) = tokio::join!(
        client.get_json::<serde_json::Value>(&page_path, &[]),
        client.get_json::<serde_json::Value>(&course_path, &[]),
    );
    let (page, course) = (page?, course?);
    let course_code = course
        .get("course_code")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let course_name = course.get("name").and_then(|v| v.as_str()).unwrap_or("");
    Ok(json!({
        "course_id": course_id,
        "course": if course_code.is_empty() { course_name } else { course_code },
        "course_name": course_name,
        "page_url": page_url,
        "title": page.get("title").and_then(|v| v.as_str()).unwrap_or(""),
        "updated_at": page.get("updated_at"),
        "body_html": page
            .get("body")
            .and_then(|v| v.as_str())
            .map(|s| sanitize_html(s, client.base_url()))
            .unwrap_or_default(),
    }))
}

/// Query parameter for the file proxy.
#[derive(Debug, Deserialize)]
struct FileProxyQuery {
    inline: Option<u8>,
}

/// Path parameters for assignment detail.
#[derive(Debug, Deserialize)]
struct AssignmentPath {
    course_id: i64,
    assignment_id: i64,
}

/// Path parameters for announcement detail.
#[derive(Debug, Deserialize)]
struct AnnouncementPath {
    course_id: i64,
    topic_id: i64,
}

/// Path parameters for file proxy.
#[derive(Debug, Deserialize)]
struct FilePath {
    file_id: i64,
}

/// Map a Canvas failure to the HTTP answer the page sees.
fn canvas_failure(err: &CanvasError, what: &str) -> super::ApiError {
    match err {
        CanvasError::NotFound { .. } => {
            api_error(StatusCode::NOT_FOUND, format!("{what} not found"))
        }
        CanvasError::Http(msg) if msg == FILE_TOO_LARGE => {
            api_error(StatusCode::PAYLOAD_TOO_LARGE, "File is larger than 50 MB")
        }
        _ => api_error(
            StatusCode::BAD_GATEWAY,
            format!("Failed to fetch {what} from Canvas"),
        ),
    }
}

const FILE_TOO_LARGE: &str = "file too large";

/// Handler for assignment detail.
async fn assignment_detail_handler(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(params): Path<AssignmentPath>,
) -> Result<impl IntoResponse, (StatusCode, axum::Json<serde_json::Value>)> {
    check_host(&headers, &state)?;
    let value = assignment_detail(&state.client, params.course_id, params.assignment_id)
        .await
        .map_err(|e| {
            error!(%e, "assignment detail error");
            canvas_failure(&e, "Assignment")
        })?;
    Ok(axum::Json(value))
}

/// Handler for announcement detail.
async fn announcement_detail_handler(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(params): Path<AnnouncementPath>,
) -> Result<impl IntoResponse, (StatusCode, axum::Json<serde_json::Value>)> {
    check_host(&headers, &state)?;
    let value = announcement_detail(&state.client, params.course_id, params.topic_id)
        .await
        .map_err(|e| {
            error!(%e, "announcement detail error");
            canvas_failure(&e, "Announcement")
        })?;
    Ok(axum::Json(value))
}

/// Handler for file proxy.
async fn file_proxy_handler(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(params): Path<FilePath>,
    Query(query): Query<FileProxyQuery>,
) -> Result<Response, (StatusCode, axum::Json<serde_json::Value>)> {
    check_host(&headers, &state)?;
    file_proxy(
        &state.client,
        params.file_id,
        query.inline.unwrap_or(0) == 1,
    )
    .await
    .map_err(|e| {
        error!(%e, "file proxy error");
        canvas_failure(&e, "File")
    })
}

/// Full detail for one assignment, shaped as PLAN.md Phase 4 "AssignmentDetail".
pub async fn assignment_detail(
    client: &CanvasClient,
    course_id: i64,
    assignment_id: i64,
) -> Result<serde_json::Value, CanvasError> {
    // Run three requests concurrently:
    // 1. GET /api/v1/courses/{c}/assignments/{a}?include[]=submission
    // 2. GET /api/v1/courses/{c}/assignments/{a}/submissions/self?include[]=submission_comments&include[]=rubric_assessment
    // 3. GET /api/v1/courses/{c}

    let course_path = format!("/api/v1/courses/{course_id}");
    let course_params: &[(&str, String)] = &[];
    let course_fut = client.get_json::<serde_json::Value>(&course_path, course_params);

    let assignment_path = format!("/api/v1/courses/{course_id}/assignments/{assignment_id}");
    let assignment_params = &[("include[]", "submission".to_string())];
    let assignment_fut = client.get_json::<serde_json::Value>(&assignment_path, assignment_params);

    let submission_path =
        format!("/api/v1/courses/{course_id}/assignments/{assignment_id}/submissions/self");
    let submission_params = &[
        ("include[]", "submission_comments".to_string()),
        ("include[]", "rubric_assessment".to_string()),
    ];
    let submission_fut = client.get_json::<serde_json::Value>(&submission_path, submission_params);

    let (course_res, assignment_res, submission_res) =
        tokio::join!(course_fut, assignment_fut, submission_fut);

    let course = course_res?;
    let assignment = assignment_res?;

    // Build course info
    let course_code = course
        .get("course_code")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let course_name = course.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let course_label = if !course_code.is_empty() {
        course_code
    } else {
        course_name
    };

    // Handle submission - 404 or error means null submission
    let submission = match submission_res {
        Ok(s) => Some(s),
        Err(CanvasError::NotFound { .. }) => None,
        Err(e) => {
            warn!(%e, "failed to fetch submission, treating as null");
            None
        }
    };

    // Sanitize description HTML
    let description_html = assignment
        .get("description")
        .and_then(|v| v.as_str())
        .map(|s| sanitize_html(s, client.base_url()))
        .unwrap_or_default();

    // Determine status
    let status = determine_assignment_status(&assignment, submission.as_ref());

    // Build submission detail if present
    let submission_detail = submission
        .as_ref()
        .and_then(|s| build_submission_detail(s, client.base_url()));

    // Build rubric
    let rubric = build_rubric(&assignment, submission.as_ref(), client.base_url());

    Ok(json!({
        "course_id": course_id,
        "course": course_label,
        "course_name": course_name,
        "assignment_id": assignment_id,
        "name": assignment.get("name").and_then(|v| v.as_str()).unwrap_or(""),
        "status": status,
        "due_at": assignment.get("due_at"),
        "unlock_at": assignment.get("unlock_at"),
        "lock_at": assignment.get("lock_at"),
        "points_possible": assignment.get("points_possible"),
        "grading_type": assignment.get("grading_type").and_then(|v| v.as_str()).unwrap_or("points"),
        "submission_types": assignment.get("submission_types").and_then(|v| v.as_array()).map(|arr| {
            arr.iter().filter_map(|v| v.as_str()).map(|s| s.to_string()).collect::<Vec<_>>()
        }).unwrap_or_default(),
        "allowed_extensions": assignment.get("allowed_extensions").and_then(|v| v.as_array()).map(|arr| {
            arr.iter().filter_map(|v| v.as_str()).map(|s| s.to_string()).collect::<Vec<_>>()
        }).unwrap_or_default(),
        "allowed_attempts": assignment.get("allowed_attempts").and_then(|v| v.as_i64()).unwrap_or(-1),
        "description_html": description_html,
        "submit_url": assignment.get("html_url"),
        "submission": submission_detail,
        "rubric": rubric,
    }))
}

/// Full detail for one announcement, shaped as PLAN.md Phase 4 "AnnouncementDetail".
pub async fn announcement_detail(
    client: &CanvasClient,
    course_id: i64,
    topic_id: i64,
) -> Result<serde_json::Value, CanvasError> {
    // GET /api/v1/courses/{c}/discussion_topics/{id}
    let topic_path = format!("/api/v1/courses/{course_id}/discussion_topics/{topic_id}");
    let course_path = format!("/api/v1/courses/{course_id}");
    let (topic, course) = tokio::join!(
        client.get_json::<serde_json::Value>(&topic_path, &[]),
        client.get_json::<serde_json::Value>(&course_path, &[]),
    );
    let (topic, course) = (topic?, course?);

    let course_code = course
        .get("course_code")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let course_name = course.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let course_label = if !course_code.is_empty() {
        course_code
    } else {
        course_name
    };

    // Sanitize message HTML
    let message_html = topic
        .get("message")
        .and_then(|v| v.as_str())
        .map(|s| sanitize_html(s, client.base_url()))
        .unwrap_or_default();

    // Build attachments
    let attachments = topic
        .get("attachments")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let id = a.get("id").and_then(|v| v.as_i64())?;
                    let display_name = a.get("display_name").and_then(|v| v.as_str())?.to_string();
                    let size = a.get("size").and_then(|v| v.as_i64()).unwrap_or(0);
                    let content_type = a
                        .get("content-type")
                        .or_else(|| a.get("content_type"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("application/octet-stream")
                        .to_string();
                    Some(json!({
                        "id": id,
                        "display_name": display_name,
                        "size": size,
                        "content_type": content_type,
                        "url": format!("/api/file/{}", id),
                    }))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(json!({
        "course_id": course_id,
        "course": course_label,
        "course_name": course_name,
        "id": topic_id,
        "title": topic.get("title").and_then(|v| v.as_str()).unwrap_or(""),
        "posted_at": topic.get("posted_at"),
        "author": topic.get("author").and_then(|v| v.get("display_name")).and_then(|v| v.as_str()).unwrap_or(""),
        "message_html": message_html,
        "attachments": attachments,
    }))
}

/// File proxy: GET /api/v1/files/{id} -> JSON with url, then stream the file.
pub async fn file_proxy(
    client: &CanvasClient,
    file_id: i64,
    inline: bool,
) -> Result<Response, CanvasError> {
    // First, get file metadata from Canvas
    let file_meta: serde_json::Value = client
        .get_json(&format!("/api/v1/files/{file_id}"), &[])
        .await?;

    let url = file_meta
        .get("url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| CanvasError::Decode("file metadata missing 'url'".to_string()))?;

    let display_name = file_meta
        .get("display_name")
        .and_then(|v| v.as_str())
        .unwrap_or("file");

    let content_type = file_meta
        .get("content-type")
        .or_else(|| file_meta.get("content_type"))
        .and_then(|v| v.as_str())
        .unwrap_or("application/octet-stream");

    let size = file_meta.get("size").and_then(|v| v.as_i64()).unwrap_or(0);

    // Refuse files over 50 MB
    if size > 50 * 1024 * 1024 {
        return Err(CanvasError::Http(FILE_TOO_LARGE.to_string()));
    }

    // Determine if we should send Authorization header
    let canvas_host = url::Url::parse(client.base_url())
        .ok()
        .and_then(|u| u.host_str().map(|s| s.to_string()));
    let file_host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|s| s.to_string()));

    let send_auth = canvas_host.as_deref() == file_host.as_deref();

    // Create a client for downloading the file (with or without auth)
    let download_client = if send_auth {
        client.http().clone()
    } else {
        reqwest::Client::new()
    };

    // Stream the file
    let response = download_client
        .get(url)
        .send()
        .await
        .map_err(|e| CanvasError::Http(e.to_string()))?;

    let status = response.status();
    if !status.is_success() {
        return Err(map_status(status, None));
    }

    // Extract content type header before moving response
    let content_type_header = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or(content_type)
        .to_string();

    // Determine if we can serve inline
    let can_inline = inline
        && matches!(
            content_type_header.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "application/pdf"
        );

    let disposition = content_disposition(
        if can_inline { "inline" } else { "attachment" },
        display_name,
    );

    // Stream the body
    let body_stream = response.bytes_stream().map_err(std::io::Error::other);
    let body = axum::body::Body::from_stream(body_stream);

    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, content_type_header)
        .header(CONTENT_DISPOSITION, disposition)
        .header("X-Content-Type-Options", "nosniff")
        .header("Content-Security-Policy", "sandbox; default-src 'none'")
        .body(body)
        .map_err(|e| CanvasError::Http(e.to_string()))?;

    // Add Cache-Control: no-store
    response
        .headers_mut()
        .insert("Cache-Control", HeaderValue::from_static("no-store"));

    Ok(response)
}

/// Sanitize Canvas HTML with ammonia and point Canvas file links at our file proxy.
///
/// Relative links are made absolute against the Canvas base URL, only `http`, `https` and
/// `mailto` survive, and every link opens in a new tab with `rel="noopener noreferrer"`.
pub fn sanitize_html(html: &str, canvas_base_url: &str) -> String {
    let mut builder = ammonia::Builder::default();
    builder
        .url_schemes(["http", "https", "mailto"].into_iter().collect())
        .link_rel(Some("noopener noreferrer"))
        .set_tag_attribute_value("a", "target", "_blank");
    if let Ok(base) = ammonia::Url::parse(&format!("{}/", canvas_base_url.trim_end_matches('/'))) {
        builder.url_relative(ammonia::UrlRelative::RewriteWithBase(base));
    } else {
        builder.url_relative(ammonia::UrlRelative::Deny);
    }
    let clean = builder.clean(html).to_string();
    rewrite_canvas_item_links(
        &rewrite_canvas_file_links(&clean, canvas_base_url),
        canvas_base_url,
    )
}

/// Rewrite links to Canvas assignments, discussion topics/announcements and wiki pages into
/// in-app routes (`#/assignment/C/A`, `#/announcement/C/T`, `#/page/C/slug`), so reading
/// course material never needs Canvas. The frontend drops `target` on `#/` links.
fn rewrite_canvas_item_links(html: &str, canvas_base_url: &str) -> String {
    use regex::Regex;

    let Some(origin) = url::Url::parse(canvas_base_url)
        .ok()
        .map(|u| u.origin().ascii_serialization())
    else {
        return html.to_string();
    };
    let pattern = format!(
        r#"href="{}/courses/(\d+)/(assignments|discussion_topics|announcements|pages)/([A-Za-z0-9_-]+)/?(?:[?#][^"]*)?""#,
        regex::escape(&origin)
    );
    let Ok(re) = Regex::new(&pattern) else {
        return html.to_string();
    };
    re.replace_all(html, |caps: &regex::Captures| {
        let (course, kind, id) = (&caps[1], &caps[2], &caps[3]);
        let numeric = id.chars().all(|c| c.is_ascii_digit());
        match kind {
            "assignments" if numeric => format!(r##"href="#/assignment/{course}/{id}""##),
            "discussion_topics" | "announcements" if numeric => {
                format!(r##"href="#/announcement/{course}/{id}""##)
            }
            "pages" => format!(r##"href="#/page/{course}/{id}""##),
            _ => caps[0].to_string(),
        }
    })
    .to_string()
}

/// Rewrite `href`/`src` values that point at a Canvas file (`/courses/N/files/M[/...]` or
/// `/files/M[/...]` on the Canvas host) to `/api/file/M?inline=1`.
fn rewrite_canvas_file_links(html: &str, canvas_base_url: &str) -> String {
    use regex::Regex;

    let Some(origin) = url::Url::parse(canvas_base_url)
        .ok()
        .map(|u| u.origin().ascii_serialization())
    else {
        return html.to_string();
    };
    let pattern = format!(
        r#"(href|src)="{}(?:/courses/\d+)?/files/(\d+)(?:/[^"?]*)?(?:\?[^"]*)?""#,
        regex::escape(&origin)
    );
    let Ok(re) = Regex::new(&pattern) else {
        return html.to_string();
    };
    re.replace_all(html, |caps: &regex::Captures| {
        // Always ask for inline display; `file_proxy` only honours it for PDFs and raster
        // images and downloads everything else.
        let attr = &caps[1];
        let file_id = &caps[2];
        format!(r#"{attr}="/api/file/{file_id}?inline=1""#)
    })
    .to_string()
}

/// `Content-Disposition` value with an ASCII fallback name and an RFC 5987 UTF-8 name, so
/// file names like "Läsanvisning.pdf" survive.
fn content_disposition(kind: &str, name: &str) -> String {
    let fallback: String = sanitize_filename(name)
        .chars()
        .map(|c| if c.is_ascii() { c } else { '_' })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("{kind}; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

/// Sanitize filename for Content-Disposition header.
fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '"' => '\'',
            '\\' | '/' | ':' | '*' | '?' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

/// Determine assignment status from assignment and submission data.
fn determine_assignment_status(
    assignment: &serde_json::Value,
    submission: Option<&serde_json::Value>,
) -> &'static str {
    // Check if excused
    if let Some(sub) = submission {
        if sub
            .get("excused")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return "excused";
        }
    }

    // Check if graded
    if let Some(sub) = submission {
        if sub.get("workflow_state").and_then(|v| v.as_str()) == Some("graded") {
            return "graded";
        }
        let has = |key: &str| sub.get(key).is_some_and(|v| !v.is_null());
        if has("score") || has("grade") {
            return "graded";
        }
    }

    // Check if submitted
    if let Some(sub) = submission {
        if matches!(
            sub.get("workflow_state").and_then(|v| v.as_str()),
            Some("submitted") | Some("pending_review")
        ) {
            return "submitted";
        }
    }

    // Check if missing
    let missing = submission
        .and_then(|s| s.get("missing"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let late = submission
        .and_then(|s| s.get("late"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Check due date
    let due_at = assignment
        .get("due_at")
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&chrono::Utc));

    let now = chrono::Utc::now();

    if missing {
        return "missing";
    }
    if let Some(due) = due_at {
        if due < now {
            if late || missing {
                return "missing";
            }
            return "late";
        }
        return "upcoming";
    }

    "no_due_date"
}

/// Build submission detail object.
fn build_submission_detail(
    submission: &serde_json::Value,
    _canvas_base_url: &str,
) -> Option<serde_json::Value> {
    let workflow_state = submission.get("workflow_state").and_then(|v| v.as_str());
    let submitted_at = submission.get("submitted_at").cloned();
    let graded_at = submission.get("graded_at").cloned();
    let late = submission
        .get("late")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let missing = submission
        .get("missing")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let excused = submission
        .get("excused")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let score = submission.get("score").cloned();
    let grade = submission
        .get("grade")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let attempt = submission
        .get("attempt")
        .and_then(|v| v.as_i64())
        .unwrap_or(1);

    // Build comments
    let comments = submission
        .get("submission_comments")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let author = c
                        .get("author_name")
                        .or_else(|| c.get("author").and_then(|a| a.get("name")))
                        .and_then(|v| v.as_str())?;
                    let comment = c.get("comment").and_then(|v| v.as_str())?;
                    let created_at = c.get("created_at").cloned();
                    Some(json!({
                        "author": author,
                        "created_at": created_at,
                        "comment": comment,
                    }))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    // Build attachments
    let attachments = submission
        .get("attachments")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let id = a.get("id").and_then(|v| v.as_i64())?;
                    let display_name = a.get("display_name").and_then(|v| v.as_str())?.to_string();
                    let size = a.get("size").and_then(|v| v.as_i64()).unwrap_or(0);
                    let content_type = a
                        .get("content-type")
                        .or_else(|| a.get("content_type"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("application/octet-stream")
                        .to_string();
                    Some(json!({
                        "id": id,
                        "display_name": display_name,
                        "size": size,
                        "content_type": content_type,
                        "url": format!("/api/file/{}", id),
                    }))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Some(json!({
        "workflow_state": workflow_state,
        "submitted_at": submitted_at,
        "graded_at": graded_at,
        "late": late,
        "missing": missing,
        "excused": excused,
        "score": score,
        "grade": grade,
        "attempt": attempt,
        "comments": comments,
        "attachments": attachments,
    }))
}

/// Build rubric array.
fn build_rubric(
    assignment: &serde_json::Value,
    submission: Option<&serde_json::Value>,
    _canvas_base_url: &str,
) -> Vec<serde_json::Value> {
    // Get rubric from assignment
    let rubric = assignment.get("rubric").and_then(|v| v.as_array());
    let rubric_assessment = submission
        .and_then(|s| s.get("rubric_assessment"))
        .and_then(|v| v.as_object());

    let mut result = Vec::new();

    if let Some(rubric) = rubric {
        for criterion in rubric {
            let id = criterion
                .get("id")
                .and_then(|v| v.as_str())
                .or_else(|| criterion.get("_id").and_then(|v| v.as_str()))
                .unwrap_or("");
            let description = criterion
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let long_description = criterion
                .get("long_description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let points = criterion
                .get("points")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);

            let ratings = criterion
                .get("ratings")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|r| {
                            let desc = r.get("description").and_then(|v| v.as_str())?;
                            let pts = r.get("points").and_then(|v| v.as_f64())?;
                            Some(json!({
                                "description": desc,
                                "points": pts,
                            }))
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();

            // Get assessment for this criterion
            let assessment =
                rubric_assessment.and_then(|ra| ra.get(id).or_else(|| ra.get(&format!("_{}", id))));

            let assessment_obj = assessment.map(|a| {
                json!({
                    "points": a.get("points").and_then(|v| v.as_f64()),
                    "comments": a.get("comments").and_then(|v| v.as_str()),
                })
            });

            result.push(json!({
                "id": id,
                "description": description,
                "long_description": long_description,
                "points": points,
                "ratings": ratings,
                "assessment": assessment_obj,
            }));
        }
    }

    result
}

/// Map reqwest status to CanvasError.
fn map_status(status: reqwest::StatusCode, retry_after: Option<u64>) -> CanvasError {
    let code = status.as_u16();
    match status {
        reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN => {
            CanvasError::Auth { status: code }
        }
        reqwest::StatusCode::NOT_FOUND => CanvasError::NotFound { status: code },
        reqwest::StatusCode::TOO_MANY_REQUESTS => CanvasError::RateLimited { retry_after },
        _ => CanvasError::Http(format!("unexpected HTTP status {code}")),
    }
}
