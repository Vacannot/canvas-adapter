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
