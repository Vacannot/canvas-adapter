use clap::{Args, Parser, Subcommand};

/// Dashboard sections, in canonical display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    News,
    Upcoming,
    Late,
    Schedule,
    Grades,
}

impl Section {
    pub const ALL: [Section; 5] = [
        Section::News,
        Section::Upcoming,
        Section::Late,
        Section::Schedule,
        Section::Grades,
    ];

    /// Human-readable heading shown when the section fails.
    pub fn title(self) -> &'static str {
        match self {
            Section::News => "NEWS",
            Section::Upcoming => "UPCOMING",
            Section::Late => "LATE / MISSING",
            Section::Schedule => "SCHEDULE + TO-DO",
            Section::Grades => "GRADES + RECENT FEEDBACK",
        }
    }

    /// Key of the section in the `--json` output.
    pub fn json_key(self) -> &'static str {
        match self {
            Section::News => "news",
            Section::Upcoming => "upcoming",
            Section::Late => "late",
            Section::Schedule => "schedule",
            Section::Grades => "grades",
        }
    }

    fn from_name(name: &str) -> Option<Section> {
        match name.to_ascii_lowercase().as_str() {
            "news" => Some(Section::News),
            "upcoming" => Some(Section::Upcoming),
            "late" => Some(Section::Late),
            "schedule" => Some(Section::Schedule),
            "grades" => Some(Section::Grades),
            _ => None,
        }
    }

    /// Parse a comma-separated section list, deduplicated and in canonical order.
    pub fn parse_list(spec: &str) -> Result<Vec<Section>, String> {
        let mut found: Vec<Section> = Vec::new();
        for token in spec.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            match Section::from_name(token) {
                Some(section) if !found.contains(&section) => found.push(section),
                Some(_) => {}
                None => {
                    return Err(format!(
                        "unknown section '{token}' (expected one of: news, upcoming, late, schedule, grades)"
                    ));
                }
            }
        }
        if found.is_empty() {
            return Err("no sections selected".to_string());
        }
        found.sort();
        Ok(found)
    }
}

#[derive(Debug, Clone, Parser)]
#[command(
    name = "canvas-overview",
    about = "At-a-glance dashboard for your active Canvas courses"
)]
pub struct CliArgs {
    /// Number of days to look ahead for upcoming assignments and schedule events.
    #[arg(long, global = true, default_value_t = 7)]
    pub days: u32,

    /// Look-back window in days for recent announcements and newly graded feedback.
    #[arg(long, global = true, default_value_t = 14)]
    pub days_back: u32,

    /// Emit the dashboard as JSON instead of text.
    #[arg(long)]
    pub json: bool,

    /// Show only late / missing assignments (alias for --sections late).
    #[arg(long, conflicts_with = "upcoming_only")]
    pub late_only: bool,

    /// Show only upcoming assignments (alias for --sections upcoming).
    #[arg(long)]
    pub upcoming_only: bool,

    /// Only show late assignments from the last N days.
    #[arg(long, global = true, default_value_t = 60)]
    pub late_since: u32,

    /// Include concluded / ended courses (bypass the relevance filter).
    #[arg(long, global = true)]
    pub all_courses: bool,

    /// Comma-separated subset of: news,upcoming,late,schedule,grades (default: all).
    #[arg(
        long,
        value_name = "LIST",
        conflicts_with_all = ["late_only", "upcoming_only"]
    )]
    pub sections: Option<String>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Command {
    /// Start a local web dashboard (http://127.0.0.1:<port>) and open it in the browser.
    Serve(ServeArgs),
}

/// Options for `canvas-overview serve`. FROZEN CONTRACT (PLAN.md Phase 3).
#[derive(Debug, Clone, Args)]
pub struct ServeArgs {
    /// Port to listen on (always bound to 127.0.0.1 only).
    #[arg(long, default_value_t = 7878)]
    pub port: u16,

    /// Do not open the dashboard in the default browser.
    #[arg(long)]
    pub no_open: bool,

    /// How often the page refreshes its data, in seconds (0 disables auto-refresh).
    #[arg(long, default_value_t = 300)]
    pub refresh: u64,

    /// How long fetched Canvas data is reused by the server, in seconds.
    #[arg(long, default_value_t = 60)]
    pub cache_ttl: u64,
}

impl CliArgs {
    /// Resolve the selected sections: explicit `--sections` wins, then the
    /// `--late-only` / `--upcoming-only` aliases, then all sections.
    pub fn selected_sections(&self) -> Result<Vec<Section>, String> {
        if let Some(spec) = &self.sections {
            Section::parse_list(spec)
        } else if self.late_only {
            Ok(vec![Section::Late])
        } else if self.upcoming_only {
            Ok(vec![Section::Upcoming])
        } else {
            Ok(Section::ALL.to_vec())
        }
    }
}
