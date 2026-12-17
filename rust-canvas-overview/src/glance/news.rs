//! Announcements & unread counts section. OWNER: Worker C.

use std::cmp::Reverse;
use std::sync::OnceLock;

use chrono::{DateTime, Duration, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{course_id_from_context_code, GlanceContext};
use crate::client::CanvasClient;
use crate::error::CanvasError;

const MAX_ANNOUNCEMENTS: usize = 10;
const EXCERPT_MAX_CHARS: usize = 160;

#[derive(Debug, Clone, Default, Serialize)]
pub struct AnnouncementItem {
    /// Canvas discussion-topic id (announcements are discussion topics); `0` if Canvas omitted it.
    pub id: i64,
    pub course_id: i64,
    pub course: String,
    pub title: String,
    pub posted_at: Option<DateTime<Utc>>,
    pub author: Option<String>,
    /// Plain-text excerpt (HTML stripped, whitespace collapsed, <= 160 chars).
    pub excerpt: String,
    pub html_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ActivityCount {
    /// Canvas activity type, e.g. "Announcement", "Submission", "DiscussionTopic", "Conversation".
    pub kind: String,
    pub unread: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct NewsSection {
    pub announcements: Vec<AnnouncementItem>,
    /// `None` when the unread-count endpoint failed.
    pub unread_inbox: Option<u64>,
    pub activity: Vec<ActivityCount>,
}

#[derive(Debug, Deserialize)]
struct RawAnnouncement {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    posted_at: Option<DateTime<Utc>>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    context_code: Option<String>,
    #[serde(default)]
    author: Option<RawAuthor>,
}

#[derive(Debug, Deserialize)]
struct RawAuthor {
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawUnreadCount {
    #[serde(default)]
    unread_count: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct RawActivitySummaryItem {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    count: serde_json::Value,
    #[serde(default)]
    unread_count: serde_json::Value,
}

/// Canvas may send counts as JSON numbers or (for conversations) strings.
fn json_value_as_u64(value: &serde_json::Value) -> Option<u64> {
    match value {
        serde_json::Value::Number(number) => number.as_u64(),
        serde_json::Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

pub async fn fetch(client: &CanvasClient, ctx: &GlanceContext) -> Result<NewsSection, CanvasError> {
    let (announcements, unread_inbox, activity) = tokio::join!(
        fetch_announcements(client, ctx),
        fetch_unread_inbox(client),
        fetch_activity_summary(client),
    );

    Ok(NewsSection {
        announcements: announcements?,
        unread_inbox,
        activity,
    })
}

async fn fetch_announcements(
    client: &CanvasClient,
    ctx: &GlanceContext,
) -> Result<Vec<AnnouncementItem>, CanvasError> {
    if ctx.courses.is_empty() {
        return Ok(Vec::new());
    }

    let mut params: Vec<(&str, String)> = vec![
        (
            "start_date",
            (ctx.now - Duration::days(ctx.days_back as i64)).to_rfc3339(),
        ),
        ("end_date", ctx.now.to_rfc3339()),
        ("per_page", "100".to_string()),
    ];
    for code in ctx.context_codes() {
        params.push(("context_codes[]", code));
    }

    let raw: Vec<RawAnnouncement> = client
        .get_paginated("/api/v1/announcements", &params)
        .await?;

    let mut items: Vec<AnnouncementItem> = raw
        .into_iter()
        .map(|announcement| {
            let course_id = announcement
                .context_code
                .as_deref()
                .and_then(course_id_from_context_code)
                .unwrap_or(0);
            AnnouncementItem {
                id: announcement.id,
                course_id,
                course: ctx.course_label(course_id),
                title: announcement.title,
                posted_at: announcement.posted_at,
                author: announcement.author.and_then(|author| author.display_name),
                excerpt: announcement
                    .message
                    .as_deref()
                    .map(|message| truncate(&clean_html(message), EXCERPT_MAX_CHARS))
                    .unwrap_or_default(),
                html_url: announcement.html_url,
            }
        })
        .collect();

    // Newest first; entries without a date sort last.
    items.sort_by_key(|item| Reverse(item.posted_at));
    items.truncate(MAX_ANNOUNCEMENTS);
    Ok(items)
}

async fn fetch_unread_inbox(client: &CanvasClient) -> Option<u64> {
    let result: Result<RawUnreadCount, CanvasError> = client
        .get_json("/api/v1/conversations/unread_count", &[])
        .await;
    match result {
        Ok(response) => {
            let count = json_value_as_u64(&response.unread_count);
            if count.is_none() {
                tracing::warn!("unread_count response had non-numeric value");
            }
            count
        }
        Err(err) => {
            tracing::warn!("unread inbox count unavailable: {err}");
            None
        }
    }
}

async fn fetch_activity_summary(client: &CanvasClient) -> Vec<ActivityCount> {
    let params = vec![("only_active_courses", "true".to_string())];
    let result: Result<Vec<RawActivitySummaryItem>, CanvasError> = client
        .get_paginated("/api/v1/users/self/activity_stream/summary", &params)
        .await;
    match result {
        Ok(items) => items
            .into_iter()
            .filter_map(|item| {
                let total = json_value_as_u64(&item.count)?;
                if total == 0 {
                    return None;
                }
                Some(ActivityCount {
                    kind: item.kind,
                    unread: json_value_as_u64(&item.unread_count).unwrap_or(0),
                    total,
                })
            })
            .collect(),
        Err(err) => {
            tracing::warn!("activity stream summary unavailable: {err}");
            Vec::new()
        }
    }
}

fn strip_tags(text: &str) -> String {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"(?s)<[^>]*>").expect("valid regex"));
    tag_re.replace_all(text, "").into_owned()
}

/// Entity names are assembled at runtime (ampersand + name) so the source
/// never contains literal entity sequences.
const DECODED_ENTITIES: [(&str, &str); 6] = [
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("#39", "'"),
    ("nbsp", " "),
    ("amp", "&"),
];

fn decode_entities(text: &str) -> String {
    let mut out = text.to_string();
    for (name, replacement) in DECODED_ENTITIES {
        let entity = format!("&{name};");
        out = out.replace(&entity, replacement);
    }
    out
}

fn clean_html(message: &str) -> String {
    decode_entities(&strip_tags(message))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    while out.ends_with(char::is_whitespace) {
        out.pop();
    }
    out.push('…');
    out
}

pub fn render(section: &NewsSection) -> String {
    let mut out = String::from("NEWS\n");

    let inbox_part = match section.unread_inbox {
        Some(count) => format!("INBOX: {count} unread"),
        None => "INBOX: unavailable".to_string(),
    };
    let mut parts = vec![inbox_part];
    parts.extend(
        section
            .activity
            .iter()
            .map(|entry| format!("{} {}/{} unread", entry.kind, entry.unread, entry.total)),
    );
    out.push_str(&format!("  {}\n", parts.join(" · ")));

    out.push_str("  ANNOUNCEMENTS\n");
    if section.announcements.is_empty() {
        out.push_str("  No new announcements.\n");
    } else {
        for announcement in &section.announcements {
            let date = announcement
                .posted_at
                .map(|posted| posted.format("%Y-%m-%d").to_string())
                .unwrap_or_else(|| "-".to_string());
            if announcement.excerpt.is_empty() {
                out.push_str(&format!(
                    "  {date}  {}  {}\n",
                    announcement.course, announcement.title
                ));
            } else {
                out.push_str(&format!(
                    "  {date}  {}  {} — {}\n",
                    announcement.course, announcement.title, announcement.excerpt
                ));
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(name: &str) -> String {
        format!("&{name};")
    }

    #[test]
    fn clean_html_strips_tags_decodes_entities_and_collapses_whitespace() {
        let message = format!(
            "<p>Hello {} welcome</p>\n<div>to   <b>the</b>{}course</div>",
            entity("amp"),
            entity("nbsp")
        );
        let cleaned = clean_html(&message);
        assert_eq!(cleaned, "Hello & welcome to the course");
    }

    #[test]
    fn truncate_keeps_short_text_and_appends_ellipsis() {
        assert_eq!(truncate("short", 160), "short");
        let long = "x".repeat(200);
        let truncated = truncate(&long, 160);
        assert_eq!(truncated.chars().count(), 161);
        assert!(truncated.ends_with('…'));
    }

    #[test]
    fn json_value_as_u64_handles_numbers_and_strings() {
        assert_eq!(json_value_as_u64(&serde_json::json!(3)), Some(3));
        assert_eq!(json_value_as_u64(&serde_json::json!("3")), Some(3));
        assert_eq!(json_value_as_u64(&serde_json::json!(null)), None);
        assert_eq!(json_value_as_u64(&serde_json::json!("abc")), None);
    }
}
