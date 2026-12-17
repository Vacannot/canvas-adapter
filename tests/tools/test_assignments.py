from datetime import UTC, datetime, timedelta

import httpx
import pytest
import respx

from canvas_mcp.config import get_settings
from canvas_mcp.tools.assignments import (
    get_assignment_details,
    get_missing_submissions,
    get_upcoming_assignments,
)

BASE_URL = "https://canvas.example.com"
TOKEN = "test-secret-token"


@pytest.fixture(autouse=True)
def canvas_env(monkeypatch):
    monkeypatch.setenv("CANVAS_BASE_URL", BASE_URL)
    monkeypatch.setenv("CANVAS_API_TOKEN", TOKEN)
    get_settings.cache_clear()
    yield
    get_settings.cache_clear()


def _iso(delta: timedelta) -> str:
    return (datetime.now(UTC) + delta).isoformat()


def _mock_courses(*courses: dict):
    return respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=list(courses))
    )


def _assignment(assignment_id: int, name: str, due_at: str | None = None, **extra) -> dict:
    payload = {"id": assignment_id, "name": name, "due_at": due_at, **extra}
    return payload


@respx.mock
async def test_upcoming_assignments_filters_and_sorts_across_courses():
    _mock_courses(
        {
            "id": 1,
            "name": "Biology 101",
            "course_code": "BIO101",
            "concluded": False,
            "end_at": None,
        },
        {
            "id": 2,
            "name": "History 201",
            "course_code": "HIS201",
            "concluded": False,
            "end_at": None,
        },
    )
    bio_route = respx.get(f"{BASE_URL}/api/v1/courses/1/assignments").mock(
        return_value=httpx.Response(
            200,
            json=[
                _assignment(11, "Far Future Essay", _iso(timedelta(days=30))),
                _assignment(12, "Lab Report", _iso(timedelta(days=2)), points_possible=50.0),
                _assignment(13, "Overdue Quiz", _iso(timedelta(days=-1))),
                _assignment(14, "No Due Date"),
            ],
        )
    )
    history_route = respx.get(f"{BASE_URL}/api/v1/courses/2/assignments").mock(
        return_value=httpx.Response(
            200,
            json=[
                _assignment(21, "Reading Response", _iso(timedelta(days=1)), points_possible=10.5),
                _assignment(22, "Past Essay", _iso(timedelta(days=-5))),
                _assignment(23, "No Due Date"),
            ],
        )
    )

    result = await get_upcoming_assignments(days=7)

    lines = result.splitlines()
    assert lines[0] == "Upcoming assignments (next 7 days):"
    assert len(lines) == 4
    assert "HIS201 | Reading Response (ID: 21)" in lines[2]
    assert "10.5 pts" in lines[2]
    assert "BIO101 | Lab Report (ID: 12)" in lines[3]
    assert "50 pts" in lines[3]
    assert "Far Future Essay" not in result
    assert "Overdue Quiz" not in result
    assert "No Due Date" not in result

    assert bio_route.call_count == 1
    assert history_route.call_count == 1
    for route in (bio_route, history_route):
        request = route.calls[0].request
        assert request.headers["Authorization"] == f"Bearer {TOKEN}"
        assert request.url.params["bucket"] == "upcoming"
        assert request.url.params["order_by"] == "due_at"


@respx.mock
async def test_upcoming_assignments_empty_window():
    _mock_courses({"id": 1, "name": "Biology 101"})
    respx.get(f"{BASE_URL}/api/v1/courses/1/assignments").mock(
        return_value=httpx.Response(
            200,
            json=[_assignment(11, "Far Future Essay", _iso(timedelta(days=30)))],
        )
    )

    result = await get_upcoming_assignments()

    assert result == "No upcoming assignments in the next 7 days."


@respx.mock
async def test_upcoming_assignments_no_active_courses():
    respx.get(f"{BASE_URL}/api/v1/courses").mock(return_value=httpx.Response(200, json=[]))

    result = await get_upcoming_assignments(days=3)

    assert result == "No upcoming assignments in the next 3 days."


@respx.mock
async def test_upcoming_assignments_filters_concluded_courses():
    """Test that concluded courses are filtered out."""
    _mock_courses(
        {
            "id": 1,
            "name": "Active Course",
            "course_code": "ACT101",
            "concluded": False,
            "end_at": None,
        },
        {
            "id": 2,
            "name": "Concluded Course",
            "course_code": "CON101",
            "concluded": True,
            "end_at": "2020-01-01T00:00:00Z",
        },
    )
    route = respx.get(f"{BASE_URL}/api/v1/courses/1/assignments").mock(
        return_value=httpx.Response(
            200,
            json=[
                _assignment(11, "Upcoming Lab", _iso(timedelta(days=2)), points_possible=50.0),
            ],
        )
    )

    result = await get_upcoming_assignments(days=7)

    # Should only query assignments for the active course
    assert route.call_count == 1
    assert "ACT101 | Upcoming Lab" in result
    assert "Concluded Course" not in result


@respx.mock
async def test_assignment_details_formats_fields_and_markdown_description():
    route = respx.get(f"{BASE_URL}/api/v1/courses/1/assignments/42").mock(
        return_value=httpx.Response(
            200,
            json={
                "id": 42,
                "name": "Lab Report",
                "due_at": "2026-12-20T23:59:00Z",
                "unlock_at": "2026-12-01T00:00:00Z",
                "lock_at": "2026-12-21T23:59:00Z",
                "points_possible": 100.0,
                "html_url": "https://canvas.example.com/courses/1/assignments/42",
                "published": True,
                "submission_types": ["online_text_entry", "online_upload"],
                "description": "<p>Write a <strong>report</strong> on osmosis.</p>",
            },
        )
    )

    result = await get_assignment_details(course_id=1, assignment_id=42)

    assert result.splitlines() == [
        "Lab Report (ID: 42)",
        "Course ID: 1",
        "Due: 2026-12-20 23:59 UTC",
        "Points: 100 pts",
        "Unlocks: 2026-12-01 00:00 UTC",
        "Locks: 2026-12-21 23:59 UTC",
        "Submission types: online_text_entry, online_upload",
        "Published: yes",
        "URL: https://canvas.example.com/courses/1/assignments/42",
        "",
        "Description:",
        "Write a **report** on osmosis.",
    ]
    assert route.call_count == 1
    assert route.calls[0].request.headers["Authorization"] == f"Bearer {TOKEN}"


@respx.mock
async def test_assignment_details_handles_missing_optional_fields():
    respx.get(f"{BASE_URL}/api/v1/courses/1/assignments/7").mock(
        return_value=httpx.Response(
            200,
            json={"id": 7, "name": "Ungraded Draft", "description": None},
        )
    )

    result = await get_assignment_details(course_id=1, assignment_id=7)

    assert result.splitlines() == [
        "Ungraded Draft (ID: 7)",
        "Course ID: 1",
        "Due: none",
        "Points: ungraded",
        "",
        "Description:",
        "(none)",
    ]


@respx.mock
async def test_missing_submissions_lists_only_past_due_unsubmitted():
    _mock_courses(
        {
            "id": 1,
            "name": "Biology 101",
            "course_code": "BIO101",
            "concluded": False,
            "end_at": None,
        }
    )
    route = respx.get(f"{BASE_URL}/api/v1/courses/1/assignments").mock(
        return_value=httpx.Response(
            200,
            json=[
                _assignment(11, "Lab Report", _iso(timedelta(days=-2)), points_possible=50.0),
                _assignment(12, "Future Quiz", _iso(timedelta(days=2))),
                _assignment(13, "Old Essay", _iso(timedelta(days=-8))),
                _assignment(14, "No Due Date"),
            ],
        )
    )

    result = await get_missing_submissions()

    lines = result.splitlines()
    assert lines[0] == "Missing submissions (past due, not submitted, last 60 days):"
    assert len(lines) == 4
    assert "BIO101 | Old Essay (ID: 13)" in lines[2]
    assert "BIO101 | Lab Report (ID: 11)" in lines[3]
    assert "Future Quiz" not in result
    assert "No Due Date" not in result
    request = route.calls[0].request
    assert request.url.params["bucket"] == "unsubmitted"
    assert request.url.params["order_by"] == "due_at"


@respx.mock
async def test_missing_submissions_empty():
    _mock_courses(
        {
            "id": 1,
            "name": "Biology 101",
            "course_code": "BIO101",
            "concluded": False,
            "end_at": None,
        }
    )
    respx.get(f"{BASE_URL}/api/v1/courses/1/assignments").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await get_missing_submissions()

    assert result == "No missing submissions found in the last 60 days."


@respx.mock
async def test_missing_submissions_filters_concluded_courses():
    """Test that concluded courses are filtered out."""
    _mock_courses(
        {
            "id": 1,
            "name": "Active Course",
            "course_code": "ACT101",
            "concluded": False,
            "end_at": None,
        },
        {
            "id": 2,
            "name": "Concluded Course",
            "course_code": "CON101",
            "concluded": True,
            "end_at": "2020-01-01T00:00:00Z",
        },
    )
    route = respx.get(f"{BASE_URL}/api/v1/courses/1/assignments").mock(
        return_value=httpx.Response(
            200,
            json=[
                _assignment(11, "Overdue Lab", _iso(timedelta(days=-5)), points_possible=50.0),
            ],
        )
    )

    result = await get_missing_submissions()

    # Should only query assignments for the active course
    assert route.call_count == 1
    assert "ACT101 | Overdue Lab" in result
    assert "Concluded Course" not in result


@respx.mock
async def test_missing_submissions_since_days_cutoff():
    """Test that since_days parameter filters out old assignments."""
    _mock_courses(
        {
            "id": 1,
            "name": "Biology 101",
            "course_code": "BIO101",
            "concluded": False,
            "end_at": None,
        }
    )
    respx.get(f"{BASE_URL}/api/v1/courses/1/assignments").mock(
        return_value=httpx.Response(
            200,
            json=[
                _assignment(11, "Recent Overdue", _iso(timedelta(days=-10)), points_possible=50.0),
                _assignment(12, "Old Overdue", _iso(timedelta(days=-70)), points_possible=50.0),
            ],
        )
    )

    # Default 60 days should include the recent one but not the old one
    result = await get_missing_submissions()

    assert "Recent Overdue" in result
    assert "Old Overdue" not in result

    # With since_days=5, even the recent one (10 days ago) should be excluded
    result = await get_missing_submissions(since_days=5)
    assert "Recent Overdue" not in result
    assert "No missing submissions found in the last 5 days" in result
