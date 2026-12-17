# Rust Canvas Overview — Implementation Plan

A lightweight terminal app that gives a fast, read-only overview of **what's coming up**
and **what is late / missing** across the user's active Canvas courses.

- Location: `rust-canvas-overview/` (new independent Cargo project, does not touch the Python MCP).
- Binary: `canvas-overview`
- Stack: Rust 2021, `tokio`, `reqwest` (rustls), `serde`/`serde_json`, `clap` (derive),
  `dotenvy`, `chrono`, `thiserror` (+ `anyhow` in `main`), `comfy-table`, `regex`, `tracing`.
- Auth: reuse the existing `CANVAS_BASE_URL` / `CANVAS_API_TOKEN` from the repo `.env`.
- Read-only: only `GET` requests. No write/submit/delete endpoints.

## Non-goals

- No GUI/TUI full-screen mode (plain CLI table + optional `--json`).
- No offline caching or database.
- No reimplementation of the MCP server; this is a standalone binary.

## Shared Contract (frozen up front — every agent codes against this)

Module layout inside `rust-canvas-overview/src/`:

```
main.rs      # wiring + runtime (Agent D final integration)
cli.rs       # clap args (Agent A)
config.rs    # env/.env loading (Agent A)
error.rs     # error types (Agent A)
models.rs    # Course/Assignment/Submission (Agent B, frozen here)
client.rs    # Canvas HTTP client + pagination (Agent B)
overview.rs  # aggregation logic (Agent C)
render.rs    # table / json output (Agent C)
lib.rs       # module exports (Agent A)
```

Frozen public API (signatures must not change without all agents agreeing):

```rust
// config.rs
pub struct Config { pub base_url: String, pub api_token: String }
pub fn load_config() -> Result<Config, ConfigError>;

// error.rs
#[derive(Debug, thiserror::Error)]
pub enum ConfigError { /* MissingVar, Empty, InvalidUrl */ }
#[derive(Debug, thiserror::Error)]
pub enum CanvasError {
    Auth { status: u16 },        // 401/403
    NotFound { status: u16 },    // 404
    RateLimited { retry_after: Option<u64> }, // 429
    Http(String),
    Decode(String),
}

// models.rs
pub struct Course { pub id: i64, pub name: String, pub course_code: Option<String> }
pub struct Submission {
    pub workflow_state: Option<String>,
    pub submitted_at: Option<chrono::DateTime<chrono::Utc>>,
    pub missing: bool,
    pub late: bool,
}
pub struct Assignment {
    pub id: i64,
    pub course_id: i64,
    pub name: String,
    pub due_at: Option<chrono::DateTime<chrono::Utc>>,
    pub points_possible: Option<f64>,
    pub html_url: Option<String>,
    pub submission: Option<Submission>,
}

// client.rs
pub enum AssignmentBucket { Upcoming, Unsubmitted, Overdue }
pub struct CanvasClient { /* private */ }
impl CanvasClient {
    pub fn new(config: &Config) -> Result<Self, CanvasError>;
    pub async fn list_active_courses(&self) -> Result<Vec<Course>, CanvasError>;
    pub async fn list_assignments(
        &self, course_id: i64, bucket: AssignmentBucket,
    ) -> Result<Vec<Assignment>, CanvasError>;
    // generic Link-header pagination used internally
}

// overview.rs
pub struct DueItem { pub course: Course, pub assignment: Assignment }
pub struct Overview { pub upcoming: Vec<DueItem>, pub late: Vec<DueItem> }
pub struct OverviewOptions { pub days: u32, pub now: chrono::DateTime<chrono::Utc> }
pub async fn build_overview(
    client: &CanvasClient, opts: &OverviewOptions,
) -> Result<Overview, CanvasError>;

// render.rs
pub fn render_table(overview: &Overview) -> String;
pub fn render_json(overview: &Overview) -> Result<String, serde_json::Error>;
```

Definitions:
- **Upcoming** = assignments from `bucket=upcoming` with `now <= due_at <= now + days`.
- **Late** = assignments from `bucket=unsubmitted` with `due_at < now`.
- `now` is injectable via `OverviewOptions.now` so aggregation tests are deterministic.
- Canvas quirks: `Authorization: Bearer <token>`, paginate via `Link` header `rel="next"`,
  send `include[]=submission`, `per_page=100`.

**Kickoff order (to enable true parallelism):** Agent A lands the scaffold + empty stubs first
(single small commit), then Agents B, C, D branch from it and work concurrently in separate
worktrees. Merge order: A → B → C → D.

---

## Section 1 — Agent A: Scaffold, Config, CLI & Errors

**Goal:** A compiling Cargo project with config/CLI/error foundations and the frozen module stubs.

**Files (owner):** `Cargo.toml`, `src/main.rs` (skeleton), `src/lib.rs`, `src/cli.rs`,
`src/config.rs`, `src/error.rs`, `.gitignore`, `.env.example`; create empty `models.rs`,
`client.rs`, `overview.rs`, `render.rs` stubs re-exported from `lib.rs`.

**Tasks:**
1. `cargo new --bin rust-canvas-overview`; set edition 2021, add all shared deps.
2. `config.rs`: `load_config()` reads `CANVAS_BASE_URL`, `CANVAS_API_TOKEN` from env, loading
   `.env` via `dotenvy` (walk up so repo-root `.env` is found). Trim values, validate URL scheme
   is `http(s)` and token is non-empty. Never log the token.
3. `cli.rs`: `clap` derive args — `--days <N>` (default 7), `--json` flag, `--late-only` and
   `--upcoming-only` flags. Parse into a simple `CliArgs` struct.
4. `error.rs`: define `ConfigError` and `CanvasError` exactly as in the shared contract.
5. `lib.rs`: `pub mod` exports for every module.
6. `main.rs`: minimal `#[tokio::main]` that loads config, parses CLI, prints a placeholder, exits 0.
7. `.gitignore`: `/target`, `.env`.

**Deliverables / done criteria:**
- `cargo build` and `cargo clippy -- -D warnings` clean.
- `cargo run -- --help` shows the documented flags.
- Missing env var produces a clear error, not a panic.
- All stub files exist and compile, so B/C/D can start.

**Does not touch:** HTTP logic, aggregation logic, tests, README.

---

## Section 2 — Agent B: Canvas API Client & Models

**Goal:** Async read-only Canvas client with auth, Link-header pagination, and clean 401/403/404/429
error handling, plus the `Course`/`Assignment`/`Submission` models.

**Files (owner):** `src/models.rs`, `src/client.rs` (and `src/error.rs` only if a variant must be
refined, coordinated with A).

**Tasks:**
1. `models.rs`: freezes the structs from the shared contract with `serde` derives;
   `#[serde(rename_all = "snake_case")]`; `course_id` defaults to `0` when absent (the caller
   fills it from the request); all fields optional-tolerant via `#[serde(default)]`.
2. `client.rs`:
   - `CanvasClient::new` builds a `reqwest::Client` with `Authorization: Bearer`, `Accept:
     application/json`, 30s timeout.
   - `list_active_courses()` → `GET /api/v1/courses?enrollment_state=active&per_page=100`.
   - `list_assignments(course_id, bucket)` →
     `GET /api/v1/courses/{id}/assignments?bucket=<...>&order_by=due_at&include[]=submission&per_page=100`.
     After decode, stamp `assignment.course_id = course_id`.
   - Generic `get_paginated<T: DeserializeOwned>(path, params)` that follows `Link` header
     `rel="next"` until exhausted (guard against repeated/looping next links).
   - Map status codes to `CanvasError`: 401/403 → `Auth`, 404 → `NotFound`, 429 →
     `RateLimited` (parse `Retry-After` seconds, if numeric), other non-2xx → `Http`,
     JSON failure → `Decode`. Never include the token in errors.
3. Keep `link` parsing in a small tested helper (`parse_next_link(&str) -> Option<String>`).

**Deliverables / done criteria:**
- `cargo build` + `cargo clippy -D warnings` clean.
- Client compiles and is usable by C without changes to the contract.
- `parse_next_link` handles multi-entry headers and quotes.

**Does not touch:** config, CLI, rendering, tests, README.

---

## Section 3 — Agent C: Overview Aggregation & Rendering

**Goal:** Turn fetched courses/assignments into a sorted, actionable overview and render it.

**Files (owner):** `src/overview.rs`, `src/render.rs`.

**Tasks:**
1. `build_overview(client, opts)`:
   - Fetch `list_active_courses()`.
   - For each course fetch `Upcoming` and `Unsubmitted` concurrently (bounded concurrency,
     e.g. `futures::stream::buffer_unordered(8)` or a `JoinSet`).
   - Build `upcoming`: `now <= due <= now + days`, sorted ascending by due date.
   - Build `late`: `due < now` from the unsubmitted bucket, sorted ascending by due date.
   - Skip courses/assignments with no relevant items; tolerate per-course failures by logging a
     warning and continuing (do not abort the whole run).
2. `render_table(overview)`:
   - Two clearly labelled sections: `UPCOMING (next N days)` and `LATE / MISSING`.
   - Columns: Course (short code), Assignment, Due (local-ish UTC `YYYY-MM-DD HH:MM`), Points.
   - Friendly empty states ("Nothing due — " / "No late assignments — ").
   - Use `comfy-table`; keep lines within ~120 chars.
3. `render_json(overview)`: stable JSON shape `{ "upcoming": [...], "late": [...] }` with
   `course`, `assignment`, `due_at` (RFC3339), `days_until_due` if useful.

**Deliverables / done criteria:**
- `cargo build` + clippy clean.
- `build_overview` compiles against the frozen `CanvasClient`/models contract.
- Empty overview renders the friendly empty state; JSON parses with `serde_json`.

**Does not touch:** network code, config, CLI parsing, integration tests, README.

---

## Section 4 — Agent D: Integration, Tests, CI & Docs

**Goal:** Wire modules into `main.rs`, prove it with offline tests, and document usage.

**Files (owner):** `src/main.rs` (final wiring), `tests/*`, `README.md`, optional
`.github/workflows/rust.yml`.

**Tasks:**
1. `main.rs`: load config → parse CLI → build client → build `OverviewOptions` (respecting
   `--days`) → `build_overview` → honor `--json` / `--late-only` / `--upcoming-only` → render →
   exit 0. Map errors to user-friendly stderr messages + non-zero exit; never print the token.
2. Integration tests (offline, no real token) using `wiremock` (or `mockito`) + `tokio`:
   - Auth header present exactly as `Bearer <token>`.
   - **Pagination:** server returns two pages via `Link: ...; rel="next"`, client yields all items.
   - **429:** returns `Retry-After` and maps to `RateLimited { retry_after: Some(_) }`.
   - **401/403/404** map to the right error variants.
   - **Aggregation:** `overview::build_overview` with `OverviewOptions.now` fixed; assert upcoming
     window filtering and late detection (due in past + unsubmitted).
   - **Render smoke test:** table contains section headers; JSON deserializes.
3. `README.md`: prerequisites, `.env` setup (reuse repo root), `cargo run -- --days 14`,
   `--json` example, and a note that it is read-only and needs a Canvas personal access token.
4. Optional CI: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`.

**Deliverables / done criteria:**
- `cargo fmt --check`, `cargo clippy -- -D warnings`, and `cargo test` all pass offline.
- `cargo run -- --days 7` produces the two-section table against the real API.
- README is accurate and contains no secrets.

**Depends on:** A (scaffold), B (client/models), C (overview/render). Starts test scaffolding and
fixtures early against the frozen contract.

---

## End-to-end verification

1. `cd rust-canvas-overview && cargo fmt --check`
2. `cargo clippy --all-targets -- -D warnings`
3. `cargo test` (offline, mocked)
4. `cargo run -- --days 14` and `cargo run -- --json` against the live `.env` token.

---
---

# Phase 2 — "At a glance" dashboard

Phase 1 above is **done** (committed `27a42d9`). Phase 2 adds everything else a student wants to see
at a glance, to both the Rust CLI (`canvas-overview`) and the Python MCP server (as LLM tools).

## What is "nice to have at a glance" — and where Canvas exposes it

All endpoints are read-only `GET`s, verified live against Chalmers Canvas on 2026-12-17.

| Info | Why it matters | Endpoint (student token) | Key fields |
| --- | --- | --- | --- |
| **Relevant courses only** | 18 "active" courses, 10 are concluded 2020–2021 courses that flood the late list | `GET /api/v1/courses?enrollment_state=active&include[]=term&include[]=concluded` | `concluded` (bool), `end_at`, `term.end_at` |
| **Upcoming assignments** (done) | What is due soon | `GET /api/v1/courses/:id/assignments?bucket=upcoming&include[]=submission` | `due_at`, `points_possible` |
| **Late / missing** (done, needs cleanup) | What I've missed | `bucket=unsubmitted` (existing) or `GET /api/v1/users/self/missing_submissions?filter[]=submittable` | `due_at`, `submission_types`, `submission.excused` |
| **Current grades** | Standing per course | `GET /api/v1/users/self/enrollments?type[]=StudentEnrollment&state[]=active` | `course_id`, `grades.current_score`, `grades.current_grade`, `grades.final_score` |
| **Recent feedback / newly graded** | 9 unread submission updates right now | `GET /api/v1/courses/:id/students/submissions?student_ids[]=self&include[]=assignment&include[]=submission_comments&graded_since=<iso>` | `score`, `grade`, `graded_at`, `assignment.name`, `assignment.points_possible`, `submission_comments[]` |
| **Recent announcements** | News from teachers | `GET /api/v1/announcements?context_codes[]=course_<id>&start_date=<iso>&end_date=<iso>` | `title`, `posted_at`, `message` (HTML), `author.display_name`, `context_code` |
| **Unread counts** | Inbox + activity badges | `GET /api/v1/conversations/unread_count`; `GET /api/v1/users/self/activity_stream/summary?only_active_courses=true` | `unread_count` (string!); `[{type, count, unread_count}]` |
| **Schedule (lectures, exams, events)** | What's on this week | `GET /api/v1/calendar_events?type=event&context_codes[]=course_<id>&start_date&end_date` | `title`, `start_at`, `end_at`, `all_day`, `location_name`, `context_code`, `html_url` |
| **Planner to-do with status** | Quizzes/discussions too, with submitted/graded/missing flags | `GET /api/v1/planner/items?start_date&end_date&context_codes[]=...` | `plannable_type`, `plannable.title`, `plannable_date`, `course_id`, `submissions` (object or `false`), `html_url` |

Quirks: `context_codes[]` max is 10 per calendar request (chunk the list); `conversations/unread_count`
returns `{"unread_count": "3"}` as a string; planner `submissions` is `false` for non-submittable
items; announcement `message` is HTML (strip it).

## Relevance rule (applies everywhere)

A course is **relevant** if `concluded != true` AND (`end_at` is null OR `end_at >= now`).
Late items additionally require `due_at >= now - late_since_days` (default 60) and exclude assignments
whose `submission_types` are only `none`/`on_paper`/`not_graded`, or whose submission is `excused`.

## Frozen contracts (already landed by the coordinator — code against these, don't change them)

**Rust** (`rust-canvas-overview/src/`):
- `CanvasClient::get_json<T>(path, params)` and `CanvasClient::get_paginated<T>(path, params)` are
  now `pub`. Params are `&[(&str, String)]`; repeat a tuple for array params (`context_codes[]`).
- `glance/mod.rs`: `GlanceContext { now, days_ahead, days_back, courses }` with
  `context_codes()`, `course_label(id)`, plus free fns `course_label(&Course)` and
  `course_id_from_context_code(&str)`.
- `glance/{grades,news,schedule}.rs`: each has its section structs, a stub
  `pub async fn fetch(client, ctx) -> Result<Section, CanvasError>` and `pub fn render(&Section) -> String`.
  Workers replace stub bodies; struct fields are frozen (adding private helpers/tests is fine).

**Python** (`src/canvas_mcp/client.py`, new methods on `CanvasClient`):
`list_enrollments`, `list_my_submissions(course_id, graded_since=)`, `list_missing_submissions`,
`list_calendar_events(context_codes, start_date, end_date, event_type=)`,
`list_planner_items(start_date, end_date, context_codes=)`, `get_unread_conversation_count`,
`get_activity_summary`.

## Rules for every worker

- Work only in your own Git worktree/branch; edit **only** the files you own (below).
- Offline tests only (`wiremock` for Rust, `respx` for Python). No real token, no `.env` needed.
- Before reporting done: Rust → `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
  in `rust-canvas-overview/`; Python → `uv run pytest && uv run ruff check . && uv run ruff format --check .`
  (if `uv` is missing, use `.venv/Scripts/pytest.exe` / `ruff.exe` or `python -m pytest`).
- Commit your work on your branch with a clear message. Do not push, do not merge.
- Never print or log the token. Never write to stdout from Python server/tool code.

---

## Worker A — Rust: course relevance & late-list cleanup

**Owns:** `src/models.rs`, `src/client.rs` (only `list_active_courses`/`list_assignments` + model
fields), `src/overview.rs`, `src/cli.rs`, `tests/overview_integration.rs`, `tests/client_integration.rs`.

1. `Course`: add `#[serde(default)] concluded: bool`, `end_at: Option<DateTime<Utc>>`.
   `Assignment`: add `#[serde(default)] submission_types: Vec<String>`. `Submission`: add `#[serde(default)] excused: bool`
   (all with `#[serde(default)]`, keep existing fields).
2. `list_active_courses` adds `include[]=term` and `include[]=concluded`. Add
   `pub fn is_relevant(course: &Course, now: DateTime<Utc>) -> bool` in `overview.rs` implementing
   the relevance rule, and `pub async fn relevant_courses(client, now) -> Result<Vec<Course>, CanvasError>`.
3. `build_overview` uses only relevant courses; `OverviewOptions` gains `late_since_days: u32`
   (update all constructors incl. `main.rs` with 60 — you may touch the one line in `main.rs`).
   Late filter per the relevance rule above.
4. `cli.rs`: `--late-since <DAYS>` (default 60), `--all-courses` (bypass the relevance filter — add
   `include_concluded: bool` to `OverviewOptions`).
5. Tests: concluded course skipped; `end_at` in the past skipped; late item older than cutoff dropped;
   `on_paper`-only and excused items dropped.

## Worker B — Rust: grades & recent feedback (`glance/grades.rs`)

**Owns:** `src/glance/grades.rs`, `tests/glance_grades.rs`.

1. `fetch`: (a) `GET /api/v1/users/self/enrollments` with `type[]=StudentEnrollment`, `state[]=active`,
   `per_page=100` → keep only enrollments whose `course_id` is in `ctx.courses`; map
   `grades.{current_score,current_grade,final_score}` to `CourseGrade` (course label via
   `ctx.course_label`). Sort by course label.
   (b) For each course (bounded concurrency, `buffer_unordered(6)`):
   `GET /api/v1/courses/{id}/students/submissions` with `student_ids[]=self`, `include[]=assignment`,
   `include[]=submission_comments`, `graded_since=<now - days_back, RFC3339>`, `per_page=100` →
   `RecentFeedback` for items with `graded_at` set; newest first; cap 15. A per-course failure logs
   `tracing::warn!` and is skipped (don't fail the section).
   Define private `Deserialize` structs for the raw JSON inside this file.
2. `render`: `GRADES` table (Course, Score %, Grade) with "No grades published yet." empty state, then
   `RECENT FEEDBACK (last N days)` table (Course, Assignment, Score "x / y", Graded, 💬 count) with
   "No new feedback." empty state. Use `comfy-table` `ASCII_FULL` like `render.rs`. Since `render` gets
   only the section, store nothing extra — print "RECENT FEEDBACK" without N.
3. Tests (wiremock + fixed `ctx.now`): enrollment grades mapped & filtered to ctx courses; feedback
   sorted newest-first with comment counts; one course 500 → section still Ok; render empty states.

## Worker C — Rust: announcements & unread counts (`glance/news.rs`)

**Owns:** `src/glance/news.rs`, `tests/glance_news.rs`.

1. `fetch`: (a) `GET /api/v1/announcements` with one `context_codes[]` tuple per relevant course,
   `start_date=now-days_back`, `end_date=now` (RFC3339), `per_page=100` → `AnnouncementItem`
   (course id from `context_code` via `course_id_from_context_code`, author from
   `author.display_name`, `excerpt` = HTML tags stripped with `regex`, entities `&amp; &lt; &gt; &quot; &#39; &nbsp;`
   decoded, whitespace collapsed, truncated to 160 chars with `…`). Newest first, cap 10.
   Skip the call entirely if `ctx.courses` is empty.
   (b) `GET /api/v1/conversations/unread_count` → `unread_inbox` (value may be a JSON string or
   number; failure → `None` + warn). (c) `GET /api/v1/users/self/activity_stream/summary` with
   `only_active_courses=true` → `ActivityCount { kind: type, unread: unread_count, total: count }`,
   drop entries with `total == 0`. Failure → empty vec + warn. Only (a) failing returns `Err`.
2. `render`: one line `INBOX: N unread · Announcements 3/15 unread · Submission 9/14 unread …`, then
   `ANNOUNCEMENTS` list: `YYYY-MM-DD  COURSE  Title — excerpt` (wrap-free, one per line), empty state
   "No new announcements.".
3. Tests: context codes sent as repeated params; HTML stripped/truncated; string `"3"` unread parsed;
   unread endpoint 500 → `None`; render shows counts and empty state.

## Worker D — Rust: calendar events & planner to-do (`glance/schedule.rs`)

**Owns:** `src/glance/schedule.rs`, `tests/glance_schedule.rs`.

1. `fetch`: (a) `GET /api/v1/calendar_events` with `type=event`, `start_date=now`,
   `end_date=now+days_ahead`, `per_page=100`, `context_codes[]` chunked **≤10 per request** →
   `ScheduleEvent` (course from `context_code`, `location_name` → location). Sort by `start_at`.
   (b) `GET /api/v1/planner/items` with `start_date=now`, `end_date=now+days_ahead`, `per_page=100`
   and `context_codes[]` for relevant courses → `TodoItem { title: plannable.title, kind: plannable_type,
   due_at: plannable_date, course_id, status: truthy keys of submissions object (empty when false) }`.
   Drop items whose status contains `submitted`, `graded` or `excused`. Sort by `due_at`.
   Per-request failures in (a) or (b) → warn + skip; return Err only if both fail.
2. `render`: `SCHEDULE (next N days)`-style list grouped by day `Mon 2026-12-21` then
   `  10:00–12:00  COURSE  Title @ Location` (all-day → `all day`); empty "No events scheduled.".
   Then `TO-DO` table (Course, Item, Type, Due, Status) with empty state "Nothing on your to-do list.".
3. Tests: 12 courses → 2 calendar requests; planner `submissions: false` handled; submitted item
   dropped; one failing endpoint still Ok; render grouping and empty states.

## Worker E — Python MCP: grades & feedback tools

**Owns:** new `src/canvas_mcp/tools/grades.py`, new `tests/tools/test_grades.py`, and **append-only**
additions to `src/canvas_mcp/models.py` (new classes at the end; don't edit existing ones).

1. Models: `Grades` (`current_score`, `current_grade`, `final_score`, `final_grade`), `Enrollment`
   (`course_id`, `type`, `enrollment_state`, `grades: Grades | None`), `SubmissionComment`
   (`author_name`, `comment` (cleaned), `created_at`), `Submission` (`assignment_id`, `score`, `grade`,
   `graded_at`, `submitted_at`, `late`, `missing`, `excused`, `workflow_state`, `assignment: Assignment | None`,
   `submission_comments: list[SubmissionComment]`).
2. Tools (async, return concise Markdown strings):
   - `get_grades(course_id: int | None = None)` — current score/grade per active course (names via
     `client.list_courses`), skipping concluded courses (`include[]=concluded`).
   - `get_recent_feedback(days: int = 14, course_id: int | None = None, limit: int = 15)` — newly graded
     submissions across relevant courses, newest first, with score `x / y` and the latest teacher comment
     (truncated to 300 chars).
3. Tests with `respx`: grades formatting, concluded course skipped, feedback sorting + comment
   truncation, empty states, a 404 course doesn't crash the tool.

## Worker F — Python MCP: schedule, to-do & news tools

**Owns:** new `src/canvas_mcp/tools/schedule.py`, new `tests/tools/test_schedule.py`, and
**append-only** additions to `src/canvas_mcp/models.py` (separate block from Worker E; name classes
`CalendarEvent`, `PlannerItem`, `ActivitySummaryItem`).

1. Tools (async, concise Markdown):
   - `get_schedule(days: int = 7, course_id: int | None = None)` — calendar events (chunk
     `context_codes` ≤10), grouped by day.
   - `get_todo(days: int = 7)` — planner items not yet submitted/graded/excused, with status flags.
   - `get_unread_counts()` — inbox unread + activity summary (drop zero-total types).
   Relevant courses = active and not `concluded` (`list_courses(..., **{"include[]": ["concluded"]})`).
2. Tests with `respx`: chunking (12 courses → 2 calendar requests), planner `submissions: false`,
   string unread count, empty states.

## Worker G — Integration (starts after A–F are merged into `master` by the coordinator)

**Owns:** Rust `src/main.rs`, `src/cli.rs` (new flags only), `src/render.rs`, `README.md`,
`tests/render_smoke.rs`; Python `server.py`, `tools/__init__.py`, new `tools/dashboard.py`,
`tests/conftest.py`, `tests/tools/test_courses.py`, `tests/tools/test_dashboard.py`, root `README.md`.

1. Rust: default command prints the full dashboard: header line (date, N relevant courses), NEWS
   counts line, UPCOMING, LATE, SCHEDULE/TO-DO, GRADES/FEEDBACK. Fetch sections concurrently with
   `tokio::join!`; a failing section prints `  (unavailable: <error>)` instead of aborting.
   `--sections upcoming,late,schedule,grades,news` (comma list) selects sections;
   `--days-back <N>` (default 14). `--json` emits `{ "upcoming", "late", "schedule", "grades", "news" }`.
   Keep `--late-only`/`--upcoming-only` working as aliases.
2. Python: register `get_grades`, `get_recent_feedback`, `get_schedule`, `get_todo`,
   `get_unread_counts`; add `get_dashboard(days: int = 7)` that calls the other tool functions
   concurrently and joins their outputs under headings. Add the missing `tests/conftest.py` (shared
   fixtures: settings env, respx router, sample course JSON) and `tests/tools/test_courses.py`.
3. Update both READMEs with the new sections/tools.

## Orchestration

- Model for all workers: **`openrouter/z-ai/glm-5.3:free`** via OpenCode (fast and good with tools; the
  OpenCode Zen `*-free` models hung on a smoke test).
- Wave 1 (parallel): A, B, C, D. Wave 2: E, F (start as wave-1 slots free up). Wave 3: G.
- Each worker gets its own child worktree + branch off `master`. The coordinator reviews, runs the
  checks, merges in order A → B/C/D → E/F → G, then does the live end-to-end run.

---
---

# Phase 3 — Local web dashboard (`canvas-overview serve`)

Phases 1–2 are **done**. Phase 3 adds a browser UI on top of the same data. It is a local
single-user tool: the Rust binary serves a static page plus a JSON API on `127.0.0.1` only. The
Canvas token never leaves the server process.

```
canvas-overview serve [--port 7878] [--no-open] [--refresh 300] [--cache-ttl 60]
                      [--days 7] [--days-back 14] [--late-since 60] [--all-courses]
```

## Frozen contracts (already landed by the coordinator)

- `src/dashboard.rs`: `DashboardOptions { days, days_back, late_since, all_courses, sections, now }`,
  `Dashboard { now, courses, parts }`, `build_dashboard(client, opts)`, `Dashboard::to_text()`,
  `Dashboard::to_json_value()`. The CLI (`main.rs`) is now a thin wrapper around these.
- `src/cli.rs`: `Command::Serve(ServeArgs { port, no_open, refresh, cache_ttl })`; dashboard
  flags are `global = true` so they also apply after `serve`.
- `src/web/mod.rs`: `ServeOptions { port, open_browser, refresh_secs, cache_ttl_secs, defaults,
  canvas_base_url }`, `app(client: Arc<CanvasClient>, opts) -> axum::Router`, `serve(client, opts)`.
- Assets live in `rust-canvas-overview/web/` (`index.html`, `style.css`, `app.js`) and are embedded
  into the binary with `include_str!`.

## HTTP API

| Route | Response |
| --- | --- |
| `GET /` | `web/index.html` (`text/html; charset=utf-8`) |
| `GET /assets/style.css`, `GET /assets/app.js` | embedded assets with correct content types |
| `GET /api/config` | `{"refresh_secs": 300, "canvas_base_url": "https://…", "version": "0.1.0", "defaults": {"days": 7, "days_back": 14, "late_since": 60, "all_courses": false, "sections": ["news","upcoming","late","schedule","grades"]}}` |
| `GET /api/dashboard` | Dashboard JSON (below). Query params, all optional, default from `ServeOptions.defaults`: `days`, `days_back`, `late_since` (u32), `all_courses` (`true`/`false`), `sections` (comma list), `fresh=1` (bypass the cache). |

Errors are JSON `{"error": "<message>"}`: invalid query → 400; course fetch failure → 502.
A failing *section* is not an HTTP error: it appears as `{"error": "..."}` under its key.

## Dashboard JSON (`/api/dashboard` and `canvas-overview --json`)

```jsonc
{
  "generated_at": "2026-12-17T21:49:46+00:00",
  "courses":  [{ "id": 41095, "name": "EMI084 Kretsanalys ht26", "label": "EMI084" }],
  "upcoming": [{ "course": "EMI084", "course_id": 41095, "assignment": "Lab 2", "assignment_id": 1,
                 "due_at": "RFC3339", "points_possible": 1.0, "html_url": "https://…", "days_until_due": 3 }],
  "late":     [ /* same item shape as upcoming */ ],
  "news":     { "announcements": [{ "course_id", "course", "title", "posted_at", "author", "excerpt", "html_url" }],
                "unread_inbox": 0, "activity": [{ "kind": "Announcement", "unread": 3, "total": 15 }] },
  "schedule": { "events": [{ "course_id", "course", "title", "start_at", "end_at", "all_day", "location", "html_url" }],
                "todo":   [{ "course_id", "course", "title", "kind", "due_at", "status": ["missing"], "html_url" }] },
  "grades":   { "grades": [{ "course_id", "course", "current_score", "current_grade", "final_score" }],
                "recent_feedback": [{ "course_id", "course", "assignment_id", "assignment", "score",
                                      "points_possible", "grade", "graded_at", "comment_count", "html_url" }] }
}
```
Any section key may instead be `{"error": "message"}`, and keys for unselected sections are absent.
Datetimes are RFC 3339 UTC strings or `null`.

## Worker H — Rust web server (`src/web/`)

**Owns:** `rust-canvas-overview/Cargo.toml` (+ `Cargo.lock`), `src/web/mod.rs` and any new
`src/web/*.rs`, new `tests/web_*.rs`, and a new "Web dashboard" section in
`rust-canvas-overview/README.md`. Must not edit `web/*` (Worker I) or other `src/` files.

1. `app()`: axum 0.8 router with the routes above. Embed assets via
   `include_str!("../../web/index.html")` etc. Set `Cache-Control: no-store` on API responses.
   On the HTML response set `Content-Security-Policy: default-src 'self'; img-src 'self' data:;
   style-src 'self'; script-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'`
   and `X-Content-Type-Options: nosniff` on everything.
2. DNS-rebinding guard: reject (403 JSON error) any request whose `Host` header is not
   `127.0.0.1:<port>` or `localhost:<port>` (tests construct `ServeOptions` with a known port).
3. `/api/dashboard`: parse/validate query params (400 on bad values or unknown section names; reuse
   `Section::parse_list`), build `DashboardOptions` with `now = Utc::now()`, call
   `build_dashboard`, return `to_json_value()`. In-memory cache keyed by the normalized options
   (excluding `now`) with `cache_ttl_secs` lifetime; `fresh=1` bypasses and refreshes it. Keep the
   cache behind a `tokio::sync::Mutex` and do not hold the lock across the Canvas fetch.
   Course-fetch failure → 502 `{"error"}`.
4. `serve()`: bind `127.0.0.1:<port>` (never `0.0.0.0`), print `Canvas overview running at
   http://127.0.0.1:<port>  (Ctrl+C to stop)`, open the browser with the `webbrowser` crate when
   `open_browser` (failure → `tracing::warn!`, keep serving), graceful shutdown on Ctrl+C. If the
   port is taken, return an error that names the port and suggests `--port`.
5. Tests (`tests/web_server.rs`, offline: wiremock for Canvas + `tower::ServiceExt::oneshot`):
   `/` returns HTML with the CSP header; assets have the right content types; `/api/config` shape;
   `/api/dashboard` returns all section keys from mocked Canvas data; `sections=late` returns only
   `late`; invalid `days=abc` → 400; unknown section → 400; bad `Host` → 403; a second request
   within the TTL does not hit Canvas again (wiremock `expect(1)`), `fresh=1` does.

## Worker I — Frontend (`rust-canvas-overview/web/`)

**Owns:** `web/index.html`, `web/style.css`, `web/app.js`, new `web/sample-dashboard.json`.
Must not edit any Rust file. Vanilla HTML/CSS/JS (ES module), **no build step, no dependencies,
no external requests** (no CDNs, web fonts or analytics). Must run in current Chrome, Edge,
Firefox and Safari.

1. **Layout:** a header (title, "Updated <relative time>", a Refresh button, and controls for
   look-ahead days 7/14/30 and look-back days 7/14/30), a summary strip of counts (late, due soon,
   unread announcements, unread submission feedback, inbox), then a responsive card grid:
   **Late / missing** (visually prominent), **Upcoming**, **Announcements**, **Grades**,
   **Recent feedback**, **Schedule & to-do**. Every card handles three states: data, empty (friendly
   message), and section error (`{"error"}` → short message in the card, rest of the page still works).
2. **Card markup** (per modern web guidance "card"): `<article class="card">` root, a heading, then
   content (`<ul>`, `<table>` or `<p>`), optional `<footer>`. Item titles are native links
   (`<a href target="_blank" rel="noopener noreferrer">`) to `html_url` when present. Make each card a size
   container (`container-type: inline-size`) and adapt its internals with `@container` rules, not
   viewport media queries. Grid: `repeat(auto-fit, minmax(min(100%, 22rem), 1fr))`.
3. **Announcements:** one `<details>` per item (non-exclusive; no headings inside `<summary>`);
   summary = date · course · title, content = excerpt + "Open in Canvas" link. Remove the default
   marker with `list-style: none` and draw a rotating chevron with `::before`; animate only under
   `prefers-reduced-motion: no-preference`.
4. **Theme** (per guidance "dark-mode"): `<meta name="color-scheme" content="light dark">` (already
   present), `:root { color-scheme: light dark; }`, colour tokens via `light-dark()` with a
   `@media (prefers-color-scheme: dark)` custom-property fallback. Meet WCAG AA contrast; never
   rely on colour alone (late items also get a text badge such as "Late", "Due in 2 days").
5. **Dates:** show local time with `Intl.DateTimeFormat` (the user's time zone, not UTC) and relative
   phrases with `Intl.RelativeTimeFormat` ("in 3 days", "2 hours ago"). Use `lang` from
   `navigator.language`.
6. **Data flow:** on load fetch `/api/config`, then `/api/dashboard?days=…&days_back=…`. Refresh
   button → `fresh=1`. Auto-refresh every `refresh_secs` (skip when `0`); pause while
   `document.hidden` and refresh on becoming visible if stale. On fetch failure keep the last data
   and show a non-blocking error banner with a Retry button. Show a loading state on first load
   (`aria-busy="true"` on the main region).
7. **Security:** build all DOM from data with `createElement`/`textContent` — **never** assign API
   strings to `innerHTML` (announcement titles/excerpts come from teachers). Only put `http(s)` URLs
   into `href`.
8. **Offline dev mode:** create `web/sample-dashboard.json` with **synthetic** data (made-up
   courses, teachers and assignments — no real data; this repo is public) covering every section,
   including one section as `{"error": "…"}`. When the page URL contains `?sample`, `app.js` loads
   `./sample-dashboard.json` instead of the API (and skips `/api/config`), so the UI can be
   developed with any static file server.
9. **Accessibility:** landmarks (`header`, `main`), one `h1`, card headings `h2`, visible
   `:focus-visible` styles, the summary counts readable as text, and `aria-live="polite"` on the
   "Updated …" status so refreshes are announced.

Checks before reporting: `node --check web/app.js`; `python -m json.tool web/sample-dashboard.json`;
manually confirm no `innerHTML` assignment uses API data (`grep -n innerHTML web/app.js`).

## Orchestration

- Worker H (Rust server): `openrouter/nvidia/nemotron-3-ultra-550b-a55b:free`.
- Worker I (frontend): `openrouter/z-ai/glm-5.3:free`.
- Both start in parallel from the Phase 3 contract commit; the coordinator merges H then I, then
  runs `canvas-overview serve` against the live account and reviews the page in a browser.
