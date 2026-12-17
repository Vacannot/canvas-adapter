from datetime import UTC, datetime, timedelta

import pytest
import respx

from canvas_mcp.config import get_settings

BASE_URL = "https://canvas.example.com"
TOKEN = "test-secret-token"


@pytest.fixture(autouse=True)
def canvas_env(monkeypatch):
    """Set up Canvas environment variables and clear settings cache."""
    monkeypatch.setenv("CANVAS_BASE_URL", BASE_URL)
    monkeypatch.setenv("CANVAS_API_TOKEN", TOKEN)
    get_settings.cache_clear()
    yield
    get_settings.cache_clear()


@pytest.fixture
def respx_mock():
    """Provide a respx router for mocking HTTP requests."""
    with respx.mock(assert_all_called=False) as router:
        yield router


def _iso(delta: timedelta) -> str:
    """Generate an ISO format datetime string relative to now."""
    return (datetime.now(UTC) + delta).isoformat()


def _course(
    course_id: int,
    name: str,
    concluded: bool = False,
    end_at: str | None = None,
    course_code: str | None = None,
    **extra,
) -> dict:
    """Create a course JSON fixture."""
    return {
        "id": course_id,
        "name": name,
        "course_code": course_code,
        "concluded": concluded,
        "end_at": end_at,
        **extra,
    }


def _enrollment(
    course_id: int,
    current_score: float | None = None,
    current_grade: str | None = None,
    final_score: float | None = None,
    final_grade: str | None = None,
    **extra,
) -> dict:
    """Create an enrollment JSON fixture with grades."""
    payload = {
        "id": 1000 + course_id,
        "course_id": course_id,
        "type": "StudentEnrollment",
        "enrollment_state": "active",
        "grades": {},
        **extra,
    }
    if current_score is not None:
        payload["grades"]["current_score"] = current_score
    if current_grade is not None:
        payload["grades"]["current_grade"] = current_grade
    if final_score is not None:
        payload["grades"]["final_score"] = final_score
    if final_grade is not None:
        payload["grades"]["final_grade"] = final_grade
    return payload


def _assignment(
    assignment_id: int,
    name: str,
    due_at: str | None = None,
    points_possible: float | None = None,
    **extra,
) -> dict:
    """Create an assignment JSON fixture."""
    return {
        "id": assignment_id,
        "name": name,
        "due_at": due_at,
        "points_possible": points_possible,
        **extra,
    }


def _submission(
    assignment_id: int,
    course_id: int,
    graded_at: str | None = None,
    score: float | None = None,
    grade: str | None = None,
    submission_comments: list[dict] | None = None,
    **extra,
) -> dict:
    """Create a submission JSON fixture."""
    return {
        "assignment_id": assignment_id,
        "course_id": course_id,
        "graded_at": graded_at,
        "score": score,
        "grade": grade,
        "submission_comments": submission_comments or [],
        **extra,
    }


def _announcement(
    announcement_id: int,
    title: str,
    posted_at: str,
    context_code: str,
    message: str | None = None,
    author_name: str | None = None,
    **extra,
) -> dict:
    """Create an announcement JSON fixture."""
    return {
        "id": announcement_id,
        "title": title,
        "message": message,
        "posted_at": posted_at,
        "context_code": context_code,
        "author": {"display_name": author_name} if author_name else None,
        **extra,
    }


def _calendar_event(
    event_id: int,
    title: str,
    start_at: str,
    context_code: str,
    end_at: str | None = None,
    all_day: bool = False,
    location_name: str | None = None,
    **extra,
) -> dict:
    """Create a calendar event JSON fixture."""
    return {
        "id": event_id,
        "title": title,
        "start_at": start_at,
        "end_at": end_at,
        "all_day": all_day,
        "location_name": location_name,
        "context_code": context_code,
        **extra,
    }


def _planner_item(
    item_id: int,
    plannable_type: str,
    title: str,
    plannable_date: str | None = None,
    submissions: dict | bool = False,
    course_id: int = 42,
    **extra,
) -> dict:
    """Create a planner item JSON fixture."""
    return {
        "id": item_id,
        "plannable_type": plannable_type,
        "plannable": {"title": title} if title else None,
        "plannable_date": plannable_date,
        "course_id": course_id,
        "submissions": submissions,
        **extra,
    }


def _activity_summary_item(
    type_: str,
    count: int,
    unread_count: int | str | None = None,
) -> dict:
    """Create an activity summary item JSON fixture."""
    return {
        "type": type_,
        "count": count,
        "unread_count": unread_count,
    }
