//! Build the full dashboard (all selected sections) once, for both the CLI and the web server.
//!
//! FROZEN CONTRACT (PLAN.md Phase 3): `DashboardOptions`, `Dashboard`, `build_dashboard`,
//! `Dashboard::to_text`, `Dashboard::to_json_value`. The JSON shape is the one documented in
//! PLAN.md ("Dashboard JSON") and is what `GET /api/dashboard` returns.

use chrono::{DateTime, Utc};

use crate::cli::Section;
use crate::client::CanvasClient;
use crate::error::CanvasError;
use crate::glance::{self, GlanceContext};
use crate::models::Course;
use crate::overview::{build_overview_for_courses, relevant_courses, OverviewOptions};
use crate::render::{
    dashboard_json_value, due_item_json, render_dashboard, render_late, render_upcoming,
    SectionBody,
};

/// Inputs for one dashboard build.
#[derive(Debug, Clone)]
pub struct DashboardOptions {
    /// Look-ahead window (upcoming assignments, schedule, to-do).
    pub days: u32,
    /// Look-back window (announcements, newly graded feedback).
    pub days_back: u32,
    /// Late items older than this many days are dropped.
    pub late_since: u32,
    /// Bypass the relevance filter (include concluded / ended courses).
    pub all_courses: bool,
    /// Sections to build, in canonical order.
    pub sections: Vec<Section>,
    /// Injectable clock for deterministic tests.
    pub now: DateTime<Utc>,
}

/// A built dashboard: the courses it covered and one body per selected section.
pub struct Dashboard {
    pub now: DateTime<Utc>,
    pub courses: Vec<Course>,
    pub parts: Vec<(Section, SectionBody)>,
}

impl Dashboard {
    /// Plain-text rendering used by the CLI (header line + sections).
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "Canvas overview · {} · {} current courses\n\n",
            self.now.format("%Y-%m-%d"),
            self.courses.len()
        );
        text.push_str(&render_dashboard(&self.parts));
        text
    }

    /// JSON object `{generated_at, courses, <section keys>...}`; failing sections are `{"error": ...}`.
    pub fn to_json_value(&self) -> serde_json::Value {
        dashboard_json_value(self.now, &self.courses, &self.parts)
    }
}

/// Fetch courses once, then every selected section concurrently. Only the course
/// fetch can fail the whole build; a failing section becomes `SectionBody::Failed`.
pub async fn build_dashboard(
    client: &CanvasClient,
    opts: &DashboardOptions,
) -> Result<Dashboard, CanvasError> {
    let now = opts.now;
    let courses = if opts.all_courses {
        client.list_active_courses().await?
    } else {
        relevant_courses(client, now).await?
    };

    let ctx = GlanceContext {
        now,
        days_ahead: opts.days,
        days_back: opts.days_back,
        courses: courses.clone(),
    };
    let overview_opts = OverviewOptions {
        days: opts.days,
        late_since_days: opts.late_since,
        include_concluded: opts.all_courses,
        now,
    };

    let wants = |section: Section| opts.sections.contains(&section);
    let want_overview = wants(Section::Upcoming) || wants(Section::Late);

    let (overview_res, schedule_res, grades_res, news_res) = tokio::join!(
        async {
            if want_overview {
                Some(build_overview_for_courses(client, &courses, &overview_opts).await)
            } else {
                None
            }
        },
        async {
            if wants(Section::Schedule) {
                Some(glance::schedule::fetch(client, &ctx).await)
            } else {
                None
            }
        },
        async {
            if wants(Section::Grades) {
                Some(glance::grades::fetch(client, &ctx).await)
            } else {
                None
            }
        },
        async {
            if wants(Section::News) {
                Some(glance::news::fetch(client, &ctx).await)
            } else {
                None
            }
        },
    );

    let mut parts: Vec<(Section, SectionBody)> = Vec::new();

    if let Some(result) = news_res {
        parts.push((
            Section::News,
            section_body(result, glance::news::render, |news| {
                serde_json::to_value(news).unwrap_or_default()
            }),
        ));
    }

    if let Some(result) = overview_res {
        match result {
            Ok(overview) => {
                let items_json = |items: &[crate::overview::DueItem]| {
                    serde_json::Value::Array(
                        items.iter().map(|item| due_item_json(item, now)).collect(),
                    )
                };
                if wants(Section::Upcoming) {
                    parts.push((
                        Section::Upcoming,
                        SectionBody::Ok {
                            text: render_upcoming(&overview),
                            json: items_json(&overview.upcoming),
                        },
                    ));
                }
                if wants(Section::Late) {
                    parts.push((
                        Section::Late,
                        SectionBody::Ok {
                            text: render_late(&overview),
                            json: items_json(&overview.late),
                        },
                    ));
                }
            }
            Err(err) => {
                for section in [Section::Upcoming, Section::Late] {
                    if wants(section) {
                        parts.push((section, SectionBody::Failed(err.to_string())));
                    }
                }
            }
        }
    }

    if let Some(result) = schedule_res {
        parts.push((
            Section::Schedule,
            section_body(result, glance::schedule::render, |schedule| {
                serde_json::to_value(schedule).unwrap_or_default()
            }),
        ));
    }

    if let Some(result) = grades_res {
        parts.push((
            Section::Grades,
            section_body(result, glance::grades::render, |grades| {
                serde_json::to_value(grades).unwrap_or_default()
            }),
        ));
    }

    Ok(Dashboard {
        now,
        courses,
        parts,
    })
}

fn section_body<T>(
    result: Result<T, CanvasError>,
    render: impl Fn(&T) -> String,
    to_json: impl Fn(&T) -> serde_json::Value,
) -> SectionBody {
    match result {
        Ok(section) => SectionBody::Ok {
            text: render(&section),
            json: to_json(&section),
        },
        Err(err) => SectionBody::Failed(err.to_string()),
    }
}
