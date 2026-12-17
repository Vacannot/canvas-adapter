# canvas-overview

A small, read-only terminal CLI that shows what is **coming up** and what is
**late / missing** across your active Canvas courses.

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
# Upcoming assignments in the next 7 days (default) plus late / missing work
cargo run

# Look 14 days ahead
cargo run -- --days 14

# Machine-readable JSON output
cargo run -- --json

# Only late / missing assignments
cargo run -- --late-only

# Only upcoming assignments
cargo run -- --upcoming-only
```

The default table output has two sections, `UPCOMING` and `LATE / MISSING`.
Diagnostics and tracing logs are written to stderr, so stdout stays clean for
piping (`cargo run -- --json > overview.json`).

## JSON output

`--json` emits an object with `upcoming` and `late` arrays of due items:

```json
{
  "upcoming": [
    {
      "course": "CS 101",
      "course_id": 1,
      "assignment": "Problem Set 1",
      "assignment_id": 10,
      "due_at": "2026-01-17T12:00:00+00:00",
      "points_possible": 100.0,
      "days_until_due": 2
    }
  ],
  "late": []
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
