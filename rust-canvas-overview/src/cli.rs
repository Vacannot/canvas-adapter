use clap::Parser;

#[derive(Debug, Clone, Parser)]
#[command(
    name = "canvas-overview",
    about = "Quick overview of upcoming and late Canvas assignments"
)]
pub struct CliArgs {
    /// Number of days to look ahead for upcoming assignments.
    #[arg(long, default_value_t = 7)]
    pub days: u32,

    /// Emit the overview as JSON instead of a table.
    #[arg(long)]
    pub json: bool,

    /// Show only late / missing assignments.
    #[arg(long)]
    pub late_only: bool,

    /// Show only upcoming assignments.
    #[arg(long)]
    pub upcoming_only: bool,

    /// Only show late assignments from the last N days.
    #[arg(long, default_value_t = 60)]
    pub late_since: u32,

    /// Include concluded / ended courses (bypass the relevance filter).
    #[arg(long)]
    pub all_courses: bool,
}
