//! In-app detail views (PLAN.md Phase 4). OWNER: Worker J. Replace the stub bodies.
//!
//! FROZEN CONTRACT:
//! - `pub(crate) fn router() -> Router<AppState>` mounts:
//!   - `GET /api/assignment/{course_id}/{assignment_id}` -> `AssignmentDetail` JSON
//!   - `GET /api/announcement/{course_id}/{topic_id}`    -> `AnnouncementDetail` JSON
//!   - `GET /api/file/{file_id}` (optional `?inline=1`)  -> the file bytes, streamed
//! - `pub(crate) async fn assignment_detail(...)` and `announcement_detail(...)` return the
//!   same JSON values the routes serve; the chat backend (Worker K) calls them for context.
//! - Every route applies `super::check_host` first and answers errors as `{"error": "..."}`.

use axum::{routing::get, Router};

use super::AppState;
use crate::client::CanvasClient;
use crate::error::CanvasError;

/// Routes for the detail views. Merged into the main router by `web::app`.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/assignment/{course_id}/{assignment_id}",
            get(super::not_implemented),
        )
        .route(
            "/api/announcement/{course_id}/{topic_id}",
            get(super::not_implemented),
        )
        .route("/api/file/{file_id}", get(super::not_implemented))
}

#[allow(dead_code)] // used by the chat backend (Worker K)
/// Full detail for one assignment, shaped as PLAN.md Phase 4 "AssignmentDetail".
pub(crate) async fn assignment_detail(
    _client: &CanvasClient,
    _course_id: i64,
    _assignment_id: i64,
) -> Result<serde_json::Value, CanvasError> {
    Err(CanvasError::Http(
        "assignment detail not implemented".to_string(),
    ))
}

#[allow(dead_code)] // used by the chat backend (Worker K)
/// Full detail for one announcement, shaped as PLAN.md Phase 4 "AnnouncementDetail".
pub(crate) async fn announcement_detail(
    _client: &CanvasClient,
    _course_id: i64,
    _topic_id: i64,
) -> Result<serde_json::Value, CanvasError> {
    Err(CanvasError::Http(
        "announcement detail not implemented".to_string(),
    ))
}
