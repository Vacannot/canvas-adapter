use anyhow::Context;
use canvas_overview::cli::CliArgs;
use canvas_overview::client::CanvasClient;
use canvas_overview::config::load_config;
use canvas_overview::overview::{build_overview, OverviewOptions};
use canvas_overview::render::{render_json, render_table};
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

    let config = load_config().context("failed to load configuration")?;
    let client = CanvasClient::new(&config)?;

    let opts = OverviewOptions {
        days: args.days,
        late_since_days: args.late_since,
        include_concluded: args.all_courses,
        now: Utc::now(),
    };
    let mut overview = build_overview(&client, &opts).await?;

    if args.late_only {
        overview.upcoming.clear();
    }
    if args.upcoming_only {
        overview.late.clear();
    }

    let output = if args.json {
        render_json(&overview).context("failed to serialize overview as JSON")?
    } else {
        render_table(&overview)
    };

    println!("{output}");
    Ok(())
}
