use std::collections::HashSet;
use std::time::Duration;

use reqwest::header::{
    HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, LINK, RETRY_AFTER, USER_AGENT,
};
use reqwest::{Client, StatusCode};
use serde::de::DeserializeOwned;

use crate::config::Config;
use crate::error::CanvasError;
use crate::models::{Assignment, Course};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const USER_AGENT_VALUE: &str = "canvas-overview/0.1.0";

#[derive(Debug, Clone, Copy)]
pub enum AssignmentBucket {
    Upcoming,
    Unsubmitted,
    Overdue,
}

impl AssignmentBucket {
    pub fn as_str(self) -> &'static str {
        match self {
            AssignmentBucket::Upcoming => "upcoming",
            AssignmentBucket::Unsubmitted => "unsubmitted",
            AssignmentBucket::Overdue => "overdue",
        }
    }
}

pub struct CanvasClient {
    http: Client,
    base_url: String,
}

impl CanvasClient {
    pub fn new(config: &Config) -> Result<Self, CanvasError> {
        let mut headers = HeaderMap::new();
        let auth = HeaderValue::from_str(&format!("Bearer {}", config.api_token))
            .map_err(|_| CanvasError::Http("invalid authorization header".to_string()))?;
        headers.insert(AUTHORIZATION, auth);
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));

        let http = Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .default_headers(headers)
            .build()
            .map_err(|e| CanvasError::Http(e.to_string()))?;

        Ok(Self {
            http,
            base_url: config.base_url.trim_end_matches('/').to_string(),
        })
    }

    pub async fn list_active_courses(&self) -> Result<Vec<Course>, CanvasError> {
        let params = vec![
            ("enrollment_state", "active".to_string()),
            ("include[]", "term".to_string()),
            ("include[]", "concluded".to_string()),
            ("per_page", "100".to_string()),
        ];
        self.get_paginated("/api/v1/courses", &params).await
    }

    pub async fn list_assignments(
        &self,
        course_id: i64,
        bucket: AssignmentBucket,
    ) -> Result<Vec<Assignment>, CanvasError> {
        let path = format!("/api/v1/courses/{course_id}/assignments");
        let params = vec![
            ("bucket", bucket.as_str().to_string()),
            ("order_by", "due_at".to_string()),
            ("include[]", "submission".to_string()),
            ("per_page", "100".to_string()),
        ];
        let mut assignments: Vec<Assignment> = self.get_paginated(&path, &params).await?;
        for assignment in &mut assignments {
            assignment.course_id = course_id;
        }
        Ok(assignments)
    }

    fn build_url(&self, path: &str, params: &[(&str, String)]) -> String {
        let mut url = format!("{}{}", self.base_url, path);
        if !params.is_empty() {
            let query = params
                .iter()
                .map(|(k, v)| format!("{}={}", k, encode_query_value(v)))
                .collect::<Vec<_>>()
                .join("&");
            url.push('?');
            url.push_str(&query);
        }
        url
    }

    /// Send a GET request and map non-2xx statuses to `CanvasError`.
    async fn send(&self, url: &str) -> Result<reqwest::Response, CanvasError> {
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| CanvasError::Http(e.to_string()))?;

        let status = response.status();
        if !status.is_success() {
            let retry_after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(parse_retry_after);
            return Err(map_status(status, retry_after));
        }
        Ok(response)
    }

    /// GET a single (non-paginated) JSON resource, e.g. `/api/v1/conversations/unread_count`.
    /// `path` is relative to the base URL (starts with `/api/v1/...`).
    pub async fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<T, CanvasError> {
        let url = self.build_url(path, params);
        self.send(&url)
            .await?
            .json()
            .await
            .map_err(|e| CanvasError::Decode(e.to_string()))
    }

    /// GET a JSON array resource, following `Link: <...>; rel="next"` until exhausted.
    /// Repeated params (e.g. `context_codes[]`) are passed as repeated tuples.
    pub async fn get_paginated<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<Vec<T>, CanvasError> {
        let mut url = self.build_url(path, params);
        let mut items = Vec::new();
        let mut seen = HashSet::new();

        loop {
            if !seen.insert(url.clone()) {
                break;
            }

            let response = self.send(&url).await?;
            let next_link = response
                .headers()
                .get(LINK)
                .and_then(|value| value.to_str().ok())
                .and_then(parse_next_link);

            let page: Vec<T> = response
                .json()
                .await
                .map_err(|e| CanvasError::Decode(e.to_string()))?;
            items.extend(page);

            match next_link {
                Some(next) => url = next,
                None => break,
            }
        }

        Ok(items)
    }
}

impl CanvasClient {
    pub(crate) fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub(crate) fn base_url(&self) -> &str {
        &self.base_url
    }
}

fn encode_query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn parse_retry_after(value: &str) -> Option<u64> {
    value.trim().parse::<u64>().ok()
}

fn map_status(status: StatusCode, retry_after: Option<u64>) -> CanvasError {
    let code = status.as_u16();
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => CanvasError::Auth { status: code },
        StatusCode::NOT_FOUND => CanvasError::NotFound { status: code },
        StatusCode::TOO_MANY_REQUESTS => CanvasError::RateLimited { retry_after },
        _ => CanvasError::Http(format!("unexpected HTTP status {code}")),
    }
}

fn split_link_entries(header: &str) -> Vec<&str> {
    let mut entries = Vec::new();
    let mut start = 0;
    let mut in_angles = false;
    for (idx, ch) in header.char_indices() {
        match ch {
            '<' => in_angles = true,
            '>' => in_angles = false,
            ',' if !in_angles => {
                entries.push(&header[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    entries.push(&header[start..]);
    entries
}

pub fn parse_next_link(header: &str) -> Option<String> {
    for entry in split_link_entries(header) {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let mut parts = entry.split(';');
        let url_part = parts.next()?.trim();
        let url = url_part.strip_prefix('<')?.strip_suffix('>')?;
        let mut is_next = false;
        for part in parts {
            let part = part.trim();
            if let Some((key, value)) = part.split_once('=') {
                if key.trim().eq_ignore_ascii_case("rel") {
                    let value = value.trim().trim_matches('"');
                    if value
                        .split_whitespace()
                        .any(|rel| rel.eq_ignore_ascii_case("next"))
                    {
                        is_next = true;
                    }
                }
            }
        }
        if is_next {
            return Some(url.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_next_from_multi_entry_header() {
        let header = "<https://example.instructure.com/api/v1/courses?page=2>; rel=\"next\", <https://example.instructure.com/api/v1/courses?page=1>; rel=\"prev\"";
        assert_eq!(
            parse_next_link(header).as_deref(),
            Some("https://example.instructure.com/api/v1/courses?page=2")
        );
    }

    #[test]
    fn returns_none_when_no_next() {
        let header = "<https://example.instructure.com/api/v1/courses?page=1>; rel=\"prev\"";
        assert_eq!(parse_next_link(header), None);
        assert_eq!(parse_next_link(""), None);
    }
}
