# Canvas MCP Server — Agent Guidelines

## Stack & Commands

- Package manager: `uv` (Python 3.12+)
- Run tests: `uv run pytest`
- Lint & format: `uv run ruff check . && uv run ruff format --check .`
- Run MCP Inspector: `uv run mcp dev src/canvas_mcp/server.py`

## Critical SDK Rules (2026)

- Use the official `mcp` Python SDK v2 (`mcp[cli]>=2.0`).
- Import `MCPServer` from `mcp.server` (`from mcp.server import MCPServer`).
- Do NOT use the removed v1 path `from mcp.server.fastmcp import FastMCP`.
- Never write to `stdout` in server/tool code (breaks stdio MCP transport); use `logging` to `stderr`.

## Architecture Rules

- **Read-only by default:** Only implement `GET` endpoints. Never add submission/delete/write tools unless explicitly requested.
- **Separation of concerns:** All HTTP calls live in `client.py`. MCP tools in `tools/` only call `CanvasClient` methods and return clean, concise strings/dicts for LLMs.
- **Canvas API quirks:**
  - Auth uses `Authorization: Bearer <CANVAS_API_TOKEN>` header.
  - Handle pagination via the HTTP `Link` header (`rel="next"`).
  - Canvas returns raw HTML in assignment descriptions and announcements—strip/convert it to clean Markdown in `models.py` to save LLM tokens.
- **Testing:** All unit tests must run offline using mocked HTTP responses (`respx` or `pytest-httpx`). Never require a real `CANVAS_API_TOKEN` in tests.
- **Security:** Never log or print `CANVAS_API_TOKEN`.

canvas-mcp/
├── AGENTS.md # Rules, commands, and SDK gotchas for all agents
├── pyproject.toml # uv project config (mcp, httpx, pydantic, pytest)
├── .env.example # CANVAS_BASE_URL and CANVAS_API_TOKEN template
├── src/
│ └── canvas_mcp/
│ ├── **init**.py
│ ├── config.py # Loads & validates env vars
│ ├── client.py # Async Canvas REST client (auth, Link-header pagination, retries)
│ ├── models.py # Pydantic schemas + HTML-to-Markdown cleaner
│ ├── server.py # Thin MCPServer entrypoint (registers tools)
│ └── tools/ # Split by domain for parallel worktrees
│ ├── **init**.py
│ ├── courses.py # list_courses, get_syllabus
│ ├── assignments.py # get_upcoming_assignments, get_assignment_details
│ ├── modules.py # list_modules, get_module_items
│ └── announcements.py
└── tests/
├── conftest.py # Shared mock Canvas JSON fixtures
├── test_client.py # Pagination, auth header, error handling
└── tools/ # Mirrors src/canvas_mcp/tools/
├── test_courses.py
└── test_assignments.py
