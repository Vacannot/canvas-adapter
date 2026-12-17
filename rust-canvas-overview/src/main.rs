use anyhow::Context;
use canvas_overview::cli::{CliArgs, Section};
use canvas_overview::client::CanvasClient;
use canvas_overview::config::load_config;
use canvas_overview::glance::{self, GlanceContext};
use canvas_overview::overview::{build_overview_for_courses, relevant_courses, OverviewOptions};
use canvas_overview::render::{
    due_item_json, render_dashboard, render_dashboard_json, render_late, render_upcoming,
    SectionBody,
};
use chrono::Utc;
use clap::Parser;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    init_tracing();

    if let Err(err) = run().await {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

async fn run() -> anyhow::Result<()> {
    let args = CliArgs::parse();
    let sections = args
        .selected_sections()
        .map_err(|err| anyhow::anyhow!("invalid --sections value: {err}"))?;

    let config = load_config().context("failed to load configuration")?;
    let client = CanvasClient::new(&config)?;

    let now = Utc::now();
    let courses = if args.all_courses {
        client.list_active_courses().await
    } else {
        relevant_courses(&client, now).await
    }
    .context("failed to fetch courses")?;

    let ctx = GlanceContext {
        now,
        days_ahead: args.days,
        days_back: args.days_back,
        courses: courses.clone(),
    };
    let opts = OverviewOptions {
        days: args.days,
        late_since_days: args.late_since,
        include_concluded: args.all_courses,
        now,
    };

    let wants = |section: Section| sections.contains(&section);
    let want_overview = wants(Section::Upcoming) || wants(Section::Late);

    let (overview_res, schedule_res, grades_res, news_res) = tokio::join!(
        async {
            if want_overview {
                Some(build_overview_for_courses(&client, &courses, &opts).await)
            } else {
                None
            }
        },
        async {
            if wants(Section::Schedule) {
                Some(glance::schedule::fetch(&client, &ctx).await)
            } else {
                None
            }
        },
        async {
            if wants(Section::Grades) {
                Some(glance::grades::fetch(&client, &ctx).await)
            } else {
                None
            }
        },
        async {
            if wants(Section::News) {
                Some(glance::news::fetch(&client, &ctx).await)
            } else {
                None
            }
        },
    );

    let mut parts: Vec<(Section, SectionBody)> = Vec::new();

    if wants(Section::News) {
        match news_res {
            Some(Ok(news)) => parts.push((
                Section::News,
                SectionBody::Ok {
                    text: glance::news::render(&news),
                    json: serde_json::to_value(&news).unwrap_or_default(),
                },
            )),
            Some(Err(err)) => parts.push((Section::News, SectionBody::Failed(err.to_string()))),
            None => unreachable!("news section selected but not fetched"),
        }
    }

    if want_overview {
        match overview_res {
            Some(Ok(overview)) => {
                if wants(Section::Upcoming) {
                    parts.push((
                        Section::Upcoming,
                        SectionBody::Ok {
                            text: render_upcoming(&overview),
                            json: serde_json::Value::Array(
                                overview
                                    .upcoming
                                    .iter()
                                    .map(|item| due_item_json(item, now))
                                    .collect(),
                            ),
                        },
                    ));
                }
                if wants(Section::Late) {
                    parts.push((
                        Section::Late,
                        SectionBody::Ok {
                            text: render_late(&overview),
                            json: serde_json::Value::Array(
                                overview
                                    .late
                                    .iter()
                                    .map(|item| due_item_json(item, now))
                                    .collect(),
                            ),
                        },
                    ));
                }
            }
            Some(Err(err)) => {
                if wants(Section::Upcoming) {
                    parts.push((Section::Upcoming, SectionBody::Failed(err.to_string())));
                }
                if wants(Section::Late) {
                    parts.push((Section::Late, SectionBody::Failed(err.to_string())));
                }
            }
            None => unreachable!("overview sections selected but not fetched"),
        }
    }

    if wants(Section::Schedule) {
        match schedule_res {
            Some(Ok(schedule)) => parts.push((
                Section::Schedule,
                SectionBody::Ok {
                    text: glance::schedule::render(&schedule),
                    json: serde_json::to_value(&schedule).unwrap_or_default(),
                },
            )),
            Some(Err(err)) => parts.push((Section::Schedule, SectionBody::Failed(err.to_string()))),
            None => unreachable!("schedule section selected but not fetched"),
        }
    }

    if wants(Section::Grades) {
        match grades_res {
            Some(Ok(grades)) => parts.push((
                Section::Grades,
                SectionBody::Ok {
                    text: glance::grades::render(&grades),
                    json: serde_json::to_value(&grades).unwrap_or_default(),
                },
            )),
            Some(Err(err)) => parts.push((Section::Grades, SectionBody::Failed(err.to_string()))),
            None => unreachable!("grades section selected but not fetched"),
        }
    }

    let output = if args.json {
        render_dashboard_json(now, &courses, &parts)
            .context("failed to serialize the dashboard as JSON")?
    } else {
        let mut text = format!(
            "Canvas overview · {} · {} current courses\n\n",
            now.format("%Y-%m-%d"),
            courses.len()
        );
        text.push_str(&render_dashboard(&parts));
        text
    };

    println!("{output}");
    Ok(())
}
