//! Announcements & unread counts section. OWNER: Worker C. Replace the stub bodies only.

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::GlanceContext;
use crate::client::CanvasClient;
use crate::error::CanvasError;

#[derive(Debug, Clone, Default, Serialize)]
pub struct AnnouncementItem {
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

pub async fn fetch(
    _client: &CanvasClient,
    _ctx: &GlanceContext,
) -> Result<NewsSection, CanvasError> {
    Ok(NewsSection::default())
}

pub fn render(_section: &NewsSection) -> String {
    String::from("NEWS\n  (not implemented)\n")
}
