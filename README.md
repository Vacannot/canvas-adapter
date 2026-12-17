# Canvas MCP Server

A Model Context Protocol (MCP) server for Canvas LMS, providing read-only tools for LLMs to access course information, assignments, grades, schedules, and more.

## Setup

1. Create a `.env` file with your Canvas credentials:
   ```bash
   cp .env.example .env
   # Edit .env with your CANVAS_BASE_URL and CANVAS_API_TOKEN
   ```

2. Install dependencies:
   ```bash
   uv sync
   ```

3. Run the server:
   ```bash
   uv run mcp dev src/canvas_mcp/server.py
   ```

## Available Tools

### Course Tools

| Tool | Arguments | Returns |
|------|-----------|---------|
| `list_active_courses` | None | List of active courses with names, IDs, course codes, and workflow states |
| `get_syllabus` | `course_id: int` | Syllabus content for a specific course |

### Assignment Tools

| Tool | Arguments | Returns |
|------|-----------|---------|
| `get_upcoming_assignments` | `days: int = 7` | Assignments due within the next N days across active courses |
| `get_assignment_details` | `course_id: int, assignment_id: int` | Full details of a single assignment (description, due dates, submission types, etc.) |
| `get_missing_submissions` | None | Past-due assignments that have not been submitted |

### Grade & Feedback Tools

| Tool | Arguments | Returns |
|------|-----------|---------|
| `get_grades` | `course_id: int \| None = None` | Current scores and letter grades per active, non-concluded course |
| `get_recent_feedback` | `days: int = 14, course_id: int \| None = None, limit: int = 15` | Recently graded submissions with scores, grades, and teacher comments |

### Schedule & To-Do Tools

| Tool | Arguments | Returns |
|------|-----------|---------|
| `get_schedule` | `days: int = 7, course_id: int \| None = None` | Calendar events (lectures, exams) grouped by day |
| `get_todo` | `days: int = 7` | Planner to-do items (assignments, quizzes, discussions) not yet submitted/graded/excused |
| `get_unread_counts` | None | Unread conversation count and activity stream summary (announcements, submissions, discussions) |

### Announcement Tools

| Tool | Arguments | Returns |
|------|-----------|---------|
| `get_recent_announcements` | `course_id: int \| None = None, days: int = 14, limit: int = 10` | Recent Canvas announcements with titles, authors, and excerpts |

### Module Tools

| Tool | Arguments | Returns |
|------|-----------|---------|
| `list_course_modules` | `course_id: int` | Course modules with their items (pages, assignments, files, etc.) |

### Dashboard Tool

| Tool | Arguments | Returns |
|------|-----------|---------|
| `get_dashboard` | `days: int = 7` | Comprehensive dashboard combining all key Canvas information: unread counts, upcoming assignments, missing submissions, schedule, to-do, grades, recent feedback, and recent announcements. Each section shows "_unavailable: <error>_" if it fails, allowing other sections to still display. |

## Tool Details

### `list_active_courses`
Lists all active Canvas courses for the authenticated user.

**Example output:**
```
- Biology 101 (ID: 1) [BIO101] - available
- History 201 (ID: 2) [HIS201] - available
```

### `get_upcoming_assignments`
Shows assignments due within the specified number of days (default 7) across all active courses.

**Arguments:**
- `days` (int, optional): Number of days to look ahead (default: 7)

**Example output:**
```
Upcoming assignments (next 7 days):

- Biology 101 | Lab Report (ID: 101) - 2026-12-22 23:59 UTC - 100 pts
- History 201 | Essay (ID: 201) - 2026-12-24 23:59 UTC - 50 pts
```

### `get_assignment_details`
Shows complete details for a specific assignment.

**Arguments:**
- `course_id` (int): The Canvas course ID
- `assignment_id` (int): The Canvas assignment ID

### `get_missing_submissions`
Lists past-due assignments that have not been submitted across all active courses.

### `get_grades`
Shows current grades (score percentage and letter grade) for all active, non-concluded courses. Optionally filter by course ID.

**Arguments:**
- `course_id` (int, optional): Restrict to a specific course

**Example output:**
```
GRADES

- BIO101: 92.5% (Grade: A)
- HIS201: 78.0% (Grade: C)
```

### `get_recent_feedback`
Shows recently graded submissions with teacher comments, newest first.

**Arguments:**
- `days` (int, optional): Look back this many days (default: 14)
- `course_id` (int, optional): Restrict to a specific course
- `limit` (int, optional): Maximum number of feedback items (default: 15)

**Example output:**
```
RECENT FEEDBACK (last 7 days)

- BIO101 | Lab Report: 95 / 100 (A) (graded 2026-12-18 10:00 UTC) — Great work!
- HIS201 | Essay: 88 / 100 (B+) (graded 2026-12-19 14:00 UTC) — Good essay, but...
```

### `get_schedule`
Lists upcoming calendar events (lectures, exams, events) grouped by day.

**Arguments:**
- `days` (int, optional): How many days ahead to look (default: 7)
- `course_id` (int, optional): Restrict to a single course

**Example output:**
```
Schedule (next 7 days):

Mon 2026-12-21:
  10:00–12:00 UTC  BIO101  Lecture @ Room 101
Tue 2026-12-22:
  14:00–16:00 UTC  HIS201  Seminar @ Room 202
```

### `get_todo`
Lists planner to-do items (assignments, quizzes, discussions) that are not yet submitted, graded, or excused.

**Arguments:**
- `days` (int, optional): How many days ahead to look (default: 7)

**Example output:**
```
To-Do (next 7 days):

  BIO101 | Reading Assignment (assignment) | Due: 2026-12-22 [missing, late]
  HIS201 | Quiz 3 (quiz) | Due: 2026-12-23
```

### `get_unread_counts`
Shows unread conversation count and activity stream summary.

**Example output:**
```
INBOX: 3 unread
Announcement 3/15 unread · Submission 9/14 unread
```

### `get_recent_announcements`
Lists recent Canvas announcements with titles, authors, and message excerpts.

**Arguments:**
- `course_id` (int, optional): Restrict to a specific course
- `days` (int, optional): Only include announcements from the last N days (default: 14)
- `limit` (int, optional): Maximum number of announcements (default: 10)

### `list_course_modules`
Lists all modules and their items for a specific course.

**Arguments:**
- `course_id` (int): The Canvas course ID

### `get_dashboard`
Generates a comprehensive "at a glance" dashboard combining all key information. Runs all other tools concurrently and joins their outputs under section headings. If any section fails, it shows "_unavailable: <error>_" instead of failing the entire dashboard.

**Arguments:**
- `days` (int, optional): How many days ahead/back to look for schedule, to-do, assignments, and feedback (default: 7)

**Example output:**
```
## Unread Counts
INBOX: 3 unread
Announcement 3/15 unread · Submission 9/14 unread

## Upcoming Assignments
Upcoming assignments (next 7 days):

- BIO101 | Lab Report (ID: 101) - 2026-12-22 23:59 UTC - 100 pts

## Missing Submissions
Missing submissions (past due, not submitted):

- HIS201 | Old Homework (ID: 202) - 2026-12-10 23:59 UTC - 50 pts

## Schedule
Schedule (next 7 days):

Mon 2026-12-21:
  10:00–12:00 UTC  BIO101  Lecture @ Room 101

## To-Do
To-Do (next 7 days):

  BIO101 | Reading Assignment (assignment) | Due: 2026-12-22

## Grades
GRADES

- BIO101: 92.5% (Grade: A)

## Recent Feedback
RECENT FEEDBACK (last 7 days)

- BIO101 | Lab Report: 95 / 100 (A) (graded 2026-12-18 10:00 UTC) — Great work!

## Recent Announcements
- Welcome (2026-12-15 09:00 UTC) [course_1]
  By: Prof. Smith
  Welcome to class!
```

## Development

### Running Tests
```bash
uv run pytest
```

### Linting & Formatting
```bash
uv run ruff check .
uv run ruff format --check .
```

### Running the MCP Inspector
```bash
uv run mcp dev src/canvas_mcp/server.py
```

## Security

- Never log or print the `CANVAS_API_TOKEN`
- All tools are read-only (GET endpoints only)
- No submission, deletion, or write operations

## License

MIT
