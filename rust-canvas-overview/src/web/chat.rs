//! Integrated chat (PLAN.md Phase 4). OWNER: Worker K. Replace the stub bodies.
//!
//! FROZEN CONTRACT:
//! - `ChatSettings` / `ChatProvider` (fields below) and `ChatSettings::from_env()`.
//! - `pub(crate) fn router() -> Router<AppState>` mounts:
//!   - `GET  /api/chat/config` -> `{"enabled": bool, "provider": "anthropic"|"openrouter"|null, "model": string|null}`
//!   - `POST /api/chat`        -> `text/event-stream` with `delta` / `done` / `error` events
//! - API keys never leave the server: not in responses, logs, `Debug` output or errors.

use axum::{
    routing::{get, post},
    Router,
};

use super::AppState;

/// Which upstream API the chat talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatProvider {
    /// Anthropic Messages API (`POST {base_url}/v1/messages`).
    Anthropic,
    /// OpenRouter OpenAI-style API (`POST {base_url}/api/v1/chat/completions`).
    OpenRouter,
}

impl ChatProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            ChatProvider::Anthropic => "anthropic",
            ChatProvider::OpenRouter => "openrouter",
        }
    }
}

/// Chat configuration. `None` in `ServeOptions::chat` means chat is disabled.
#[derive(Clone)]
pub struct ChatSettings {
    pub provider: ChatProvider,
    pub model: String,
    /// Secret. Never serialize, log or include in error messages.
    pub api_key: String,
    /// Upstream origin without trailing slash, e.g. `https://api.anthropic.com` or
    /// `https://openrouter.ai`. Tests point this at a wiremock server.
    pub base_url: String,
}

impl std::fmt::Debug for ChatSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatSettings")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("api_key", &"<redacted>")
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl ChatSettings {
    /// Read chat settings from the environment (after `.env` was loaded). Returns `None` when
    /// no provider key is configured. See PLAN.md Phase 4 "Chat configuration".
    pub fn from_env() -> Option<ChatSettings> {
        None
    }
}

/// Routes for the chat. Merged into the main router by `web::app`.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/chat/config", get(super::not_implemented))
        .route("/api/chat", post(super::not_implemented))
}
