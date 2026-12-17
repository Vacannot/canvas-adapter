# canvas-overview

A small, read-only terminal CLI that shows an **at-a-glance dashboard** of your
active Canvas courses: announcements and unread counts, upcoming and late /
missing assignments, this week's schedule and to-do list, and current grades
with recent feedback.

## Prerequisites

- Rust toolchain (stable; `cargo` on your `PATH`)
- A Canvas personal access token
- The Canvas base URL for your institution

## Configuration

`canvas-overview` reuses the same environment variables as the Python MCP
server in the repo root, loaded from the repo-root `.env` file (or the process
environment):

```dotenv
CANVAS_BASE_URL=https://your-school.instructure.com
CANVAS_API_TOKEN=your-personal-access-token
```

Copy the repo-root `.env.example` to `.env` and fill in the values, or export
the two variables in your shell. `CANVAS_API_TOKEN` is only sent to the Canvas
API in the `Authorization` header and is never printed.

## Usage

Run from `rust-canvas-overview/`:

```sh
# Full dashboard (all sections)
cargo run

# Look 14 days ahead for upcoming work and schedule events
cargo run -- --days 14

# Look 30 days back for announcements and newly graded feedback
cargo run -- --days-back 30

# Only some sections (comma-separated: news,upcoming,late,schedule,grades)
cargo run -- --sections upcoming,late
cargo run -- --sections news,grades

# Only late / missing assignments (alias for --sections late)
cargo run -- --late-only

# Only upcoming assignments (alias for --sections upcoming)
cargo run -- --upcoming-only

# Only show late work from the last 30 days
cargo run -- --late-since 30

# Include concluded / ended courses too
cargo run -- --all-courses

# Machine-readable JSON output
cargo run -- --json
```

## Flags

| Flag | Default | Meaning |
| --- | --- | --- |
| `--days <N>` | 7 | Look-ahead window for upcoming assignments and schedule events |
| `--days-back <N>` | 14 | Look-back window for announcements and newly graded feedback |
| `--sections <LIST>` | all | Comma-separated subset of `news,upcoming,late,schedule,grades` |
| `--late-only` | off | Alias for `--sections late` |
| `--upcoming-only` | off | Alias for `--sections upcoming` |
| `--late-since <DAYS>` | 60 | Only show late assignments from the last N days |
| `--all-courses` | off | Include concluded / ended courses (bypass the relevance filter) |
| `--json` | off | Emit the dashboard as JSON instead of text |

## Dashboard output

The default command prints a header line and then the selected sections in a
fixed order — NEWS, UPCOMING, LATE / MISSING, SCHEDULE + TO-DO,
GRADES + RECENT FEEDBACK:

```
Canvas overview · 2026-12-17 · 3 current courses

NEWS
  INBOX: 3 unread · Announcement 2/15 unread · Submission 9/14 unread
  ANNOUNCEMENTS
  2026-12-16  CS 101  Lab 3 grades are in — If you have questions about your score, please check the FAQ first…

UPCOMING (next 7 days)
+---------+---------------+----------------+--------+
| Course | Assignment    | Due (UTC)      | Points |
+---------+---------------+----------------+--------+
| CS 101  | Problem Set 1 | 2026-12-21 12:00 | 100    |
+---------+---------------+----------------+--------+

LATE / MISSING
  No late assignments - you're all caught up.

SCHEDULE
Mon 2026-12-21
  10:00–12:00  CS 101  Lecture: Dynamic programming @ EL24

TO-DO
  Nothing on your to-do list.

GRADES
+---------+----------+-------+
| Course | Score %  | Grade |
+---------+----------+-------+
| CS 101  | 85.5%    | A     |
+---------+----------+-------+

RECENT FEEDBACK
+---------+----------+---------+----------------+----+
| Course | Assignment | Score  | Graded (UTC)   | 💬 |
+---------+----------+---------+----------------+----+
| CS 101  | Lab 1     | 8 / 10  | 2026-12-16 10:00 | 2  |
+---------+----------+---------+----------------+----+
```

A section whose Canvas endpoint fails is shown as

```
NEWS
  (unavailable: Canvas HTTP error)
```

instead of aborting the whole dashboard. Diagnostics and tracing logs are
written to stderr, so stdout stays clean for piping
(`cargo run -- --json > dashboard.json`).

## JSON output

`--json` emits one object with `generated_at`, `courses`, and one key per
**selected** section (`upcoming`, `late`, `schedule`, `grades`, `news`).
A failing section becomes `{"error": "<message>"}`. Upcoming and late items
use the established due-item shape:

```json
{
  "generated_at": "2026-12-17T12:00:00+00:00",
  "courses": [
    { "id": 1, "name": "Algorithms", "label": "CS 101" }
  ],
  "upcoming": [
    {
      "course": "CS 101",
      "course_id": 1,
      "assignment": "Problem Set 1",
      "assignment_id": 10,
      "due_at": "2026-12-21T12:00:00+00:00",
      "points_possible": 100.0,
      "days_until_due": 4
    }
  ],
  "late": [],
  "schedule": { "events": [], "todo": [] },
  "grades": { "grades": [], "recent_feedback": [] },
  "news": { "announcements": [], "unread_inbox": 3, "activity": [] }
}
```

## Read-only

This tool only issues `GET` requests to Canvas. It never submits, edits, or
deletes anything.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The test suite is fully offline and uses `wiremock`; no real token is needed.
