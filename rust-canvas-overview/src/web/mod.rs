//! Local web dashboard (`canvas-overview serve`). OWNER: Worker H. Replace the stub bodies.
//!
//! FROZEN CONTRACT (PLAN.md Phase 3):
//! - `ServeOptions` (fields below) and `pub async fn serve(client, opts) -> anyhow::Result<()>`.
//! - `pub fn app(client: Arc<CanvasClient>, opts: ServeOptions) -> axum::Router` builds the
//!   router without binding a socket, so tests can drive it with `tower::ServiceExt::oneshot`.
//! - Routes: `GET /` (web/index.html), `GET /assets/style.css`, `GET /assets/app.js`,
//!   `GET /api/config`, `GET /api/dashboard`. Assets are embedded with `include_str!`.

use std::sync::Arc;

use crate::client::CanvasClient;
use crate::dashboard::DashboardOptions;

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

/// Build the router (no socket). Stub until Worker H implements it.
pub fn app(_client: Arc<CanvasClient>, _opts: ServeOptions) -> axum::Router {
    axum::Router::new()
}

/// Bind 127.0.0.1:<port>, optionally open the browser, and serve until Ctrl+C.
pub async fn serve(_client: CanvasClient, _opts: ServeOptions) -> anyhow::Result<()> {
    anyhow::bail!("the web dashboard is not implemented yet")
}
