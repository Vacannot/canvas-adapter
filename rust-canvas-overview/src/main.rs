use anyhow::Context;
use canvas_overview::cli::{CliArgs, Command, Section};
use canvas_overview::client::CanvasClient;
use canvas_overview::config::load_config;
use canvas_overview::dashboard::{build_dashboard, DashboardOptions};
use canvas_overview::web::chat::ChatSettings;
use canvas_overview::web::{serve, ServeOptions};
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

    let opts = DashboardOptions {
        days: args.days,
        days_back: args.days_back,
        late_since: args.late_since,
        all_courses: args.all_courses,
        sections,
        now: Utc::now(),
    };

    if let Some(Command::Serve(serve_args)) = &args.command {
        let serve_opts = ServeOptions {
            port: serve_args.port,
            open_browser: !serve_args.no_open,
            refresh_secs: serve_args.refresh,
            cache_ttl_secs: serve_args.cache_ttl,
            defaults: DashboardOptions {
                sections: Section::ALL.to_vec(),
                ..opts
            },
            canvas_base_url: config.base_url.trim_end_matches('/').to_string(),
            // `load_config` already loaded `.env`, so the chat keys are visible here.
            chat: ChatSettings::from_env(),
        };
        return serve(client, serve_opts).await;
    }

    let dashboard = build_dashboard(&client, &opts)
        .await
        .context("failed to fetch courses")?;

    let output = if args.json {
        serde_json::to_string_pretty(&dashboard.to_json_value())
            .context("failed to serialize the dashboard as JSON")?
    } else {
        dashboard.to_text()
    };

    println!("{output}");
    Ok(())
}
