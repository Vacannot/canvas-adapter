use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing environment variable: {0}")]
    MissingVar(String),
    #[error("invalid configuration: {0}")]
    Invalid(String),
}

#[derive(Debug, Error)]
pub enum CanvasError {
    #[error("Canvas authentication failed (HTTP {status})")]
    Auth { status: u16 },
    #[error("Canvas resource not found (HTTP {status})")]
    NotFound { status: u16 },
    #[error("Canvas rate limited (retry after: {retry_after:?}s)")]
    RateLimited { retry_after: Option<u64> },
    #[error("Canvas HTTP error: {0}")]
    Http(String),
    #[error("Canvas response decode error: {0}")]
    Decode(String),
}
