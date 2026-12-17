import httpx
import pytest
import respx

from canvas_mcp.config import Settings
from canvas_mcp.tools import schedule
from canvas_mcp.tools.schedule import get_schedule, get_todo, get_unread_counts

BASE_URL = "https://canvas.example.com"
TOKEN = "test-secret-token"


def _settings() -> Settings:
    return Settings(
        _env_file=None,
        canvas_base_url=BASE_URL,
        canvas_api_token=TOKEN,
    )


@pytest.fixture
def mock_settings(monkeypatch):
    monkeypatch.setattr(schedule, "get_settings", _settings)


def _event(event_id: int, title: str, start_at: str, end_at: str | None = None, **extra) -> dict:
    return {
        "id": event_id,
        "title": title,
        "start_at": start_at,
        "end_at": end_at,
        "all_day": False,
        "location_name": "Room 101",
        "context_code": "course_42",
        "html_url": f"https://canvas.example.com/calendar_events/{event_id}",
        **extra,
    }


def _planner_item(
    item_id: int,
    plannable_type: str,
    title: str,
    plannable_date: str | None = None,
    submissions: dict | bool = False,
    **extra,
) -> dict:
    return {
        "id": item_id,
        "plannable_type": plannable_type,
        "plannable": {"title": title} if title else None,
        "plannable_date": plannable_date,
        "course_id": 42,
        "html_url": f"https://canvas.example.com/planner/{item_id}",
        "submissions": submissions,
        **extra,
    }


@respx.mock
async def test_get_schedule_single_course_chunks_context_codes(mock_settings):
    # 12 courses -> should make 2 calendar requests (10 + 2)
    courses = [{"id": i, "name": f"Course {i}"} for i in range(1, 13)]
    courses_route = respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=courses)
    )
    # Mock the calendar events call - should be called twice with chunks of 10 and 2
    cal_route = respx.get(f"{BASE_URL}/api/v1/calendar_events").mock(
        side_effect=[
            httpx.Response(
                200, json=[_event(1, "Lecture 1", "2026-12-20T10:00:00Z", "2026-12-20T12:00:00Z")]
            ),
            httpx.Response(
                200, json=[_event(2, "Lecture 2", "2026-12-21T10:00:00Z", "2026-12-21T12:00:00Z")]
            ),
        ]
    )

    result = await get_schedule(days=7)

    # courses is called twice: once for context_codes, once for course names
    assert courses_route.call_count == 2
    assert cal_route.call_count == 2
    # Check first call has 10 context_codes
    req1 = cal_route.calls[0].request
    assert len(req1.url.params.get_list("context_codes[]")) == 10
    # Check second call has 2 context_codes
    req2 = cal_route.calls[1].request
    assert len(req2.url.params.get_list("context_codes[]")) == 2
    assert "Lecture 1" in result
    assert "Lecture 2" in result


@respx.mock
async def test_get_schedule_filters_concluded_courses(mock_settings):
    courses = [
        {"id": 1, "name": "Active Course", "concluded": False, "end_at": None},
        {"id": 2, "name": "Concluded Course", "concluded": True, "end_at": "2026-06-01T00:00:00Z"},
        {"id": 3, "name": "Ended Course", "concluded": False, "end_at": "2026-06-01T00:00:00Z"},
    ]
    respx.get(f"{BASE_URL}/api/v1/courses").mock(return_value=httpx.Response(200, json=courses))
    respx.get(f"{BASE_URL}/api/v1/calendar_events").mock(
        return_value=httpx.Response(
            200,
            json=[
                _event(
                    1,
                    "Active Lecture",
                    "2026-12-20T10:00:00Z",
                    "2026-12-20T12:00:00Z",
                    context_code="course_1",
                )
            ],
        )
    )

    result = await get_schedule(days=7)

    # Should only include the active course
    req = respx.calls[1].request
    assert req.url.params.get_list("context_codes[]") == ["course_1"]
    assert "Active Lecture" in result
    assert "Active Course" in result


@respx.mock
async def test_get_schedule_groups_by_day(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1, "name": "Course A"}])
    )
    events = [
        _event(1, "Monday Morning", "2026-12-21T08:00:00Z", "2026-12-21T10:00:00Z"),
        _event(2, "Monday Afternoon", "2026-12-21T13:00:00Z", "2026-12-21T15:00:00Z"),
        _event(3, "Tuesday", "2026-12-22T10:00:00Z", "2026-12-22T12:00:00Z"),
    ]
    respx.get(f"{BASE_URL}/api/v1/calendar_events").mock(
        return_value=httpx.Response(200, json=events)
    )

    result = await get_schedule(days=7)

    lines = result.splitlines()
    assert lines[0] == "Schedule (next 7 days):"
    # Check grouping
    assert "Mon 2026-12-21:" in result
    assert "Tue 2026-12-22:" in result
    assert "Monday Morning" in result
    assert "Monday Afternoon" in result
    assert "Tuesday" in result


@respx.mock
async def test_get_schedule_all_day_event(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1, "name": "Course A"}])
    )
    respx.get(f"{BASE_URL}/api/v1/calendar_events").mock(
        return_value=httpx.Response(
            200, json=[_event(1, "Exam Day", "2026-12-20T00:00:00Z", all_day=True)]
        )
    )

    result = await get_schedule(days=7)

    assert "all day" in result
    assert "Exam Day" in result


@respx.mock
async def test_get_schedule_empty(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1, "name": "Course A"}])
    )
    respx.get(f"{BASE_URL}/api/v1/calendar_events").mock(return_value=httpx.Response(200, json=[]))

    result = await get_schedule(days=7)

    assert result == "No events scheduled in the next 7 days."


@respx.mock
async def test_get_schedule_no_relevant_courses(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Ended", "concluded": True, "end_at": "2026-01-01T00:00:00Z"}],
        )
    )

    result = await get_schedule(days=7)

    assert result == "No relevant courses found."


@respx.mock
async def test_get_todo_filters_submitted_graded_excused(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1, "name": "Course A"}])
    )
    items = [
        _planner_item(
            1,
            "assignment",
            "Keep This",
            "2026-12-20T23:59:00Z",
            submissions={"submitted": False, "graded": False, "excused": False},
        ),
        _planner_item(
            2, "assignment", "Submitted", "2026-12-21T23:59:00Z", submissions={"submitted": True}
        ),
        _planner_item(
            3, "assignment", "Graded", "2026-12-22T23:59:00Z", submissions={"graded": True}
        ),
        _planner_item(
            4, "assignment", "Excused", "2026-12-23T23:59:00Z", submissions={"excused": True}
        ),
        _planner_item(
            5, "discussion", "Non-submittable", "2026-12-24T23:59:00Z", submissions=False
        ),
    ]
    respx.get(f"{BASE_URL}/api/v1/planner/items").mock(return_value=httpx.Response(200, json=items))

    result = await get_todo(days=7)

    assert "Keep This" in result
    assert "Submitted" not in result
    assert "Graded" not in result
    assert "Excused" not in result
    # Non-submittable items should still appear (they don't have submitted/graded/excused flags)
    assert "Non-submittable" in result
    assert "non-submittable" in result.lower()


@respx.mock
async def test_get_todo_sorts_by_due_date(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1, "name": "Course A"}])
    )
    items = [
        _planner_item(1, "assignment", "Later", "2026-12-25T23:59:00Z"),
        _planner_item(2, "assignment", "Sooner", "2026-12-20T23:59:00Z"),
        _planner_item(3, "assignment", "Middle", "2026-12-22T23:59:00Z"),
    ]
    respx.get(f"{BASE_URL}/api/v1/planner/items").mock(return_value=httpx.Response(200, json=items))

    result = await get_todo(days=10)

    # Check order: Sooner, Middle, Later
    assert result.index("Sooner") < result.index("Middle") < result.index("Later")


@respx.mock
async def test_get_todo_empty(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1, "name": "Course A"}])
    )
    respx.get(f"{BASE_URL}/api/v1/planner/items").mock(return_value=httpx.Response(200, json=[]))

    result = await get_todo(days=7)

    assert result == "Nothing on your to-do list for the next 7 days."


@respx.mock
async def test_get_todo_no_relevant_courses(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Ended", "concluded": True, "end_at": "2026-01-01T00:00:00Z"}],
        )
    )

    result = await get_todo(days=7)

    assert result == "No relevant courses found."


@respx.mock
async def test_get_unread_counts_basic(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/conversations/unread_count").mock(
        return_value=httpx.Response(200, json={"unread_count": "3"})
    )
    respx.get(f"{BASE_URL}/api/v1/users/self/activity_stream/summary").mock(
        return_value=httpx.Response(
            200,
            json=[
                {"type": "Announcement", "count": 15, "unread_count": "3"},
                {"type": "Conversation", "count": 10, "unread_count": "0"},
                {"type": "Submission", "count": 14, "unread_count": 9},
                {"type": "Discussion", "count": 0, "unread_count": "0"},
            ],
        ),
    )

    result = await get_unread_counts()

    assert "INBOX: 3 unread" in result
    assert "Announcement 3/15 unread" in result
    assert "Conversation 0/10 unread" not in result  # filtered out
    assert "Submission 9/14 unread" in result
    assert "Discussion" not in result  # zero total filtered out


@respx.mock
async def test_get_unread_counts_zero_inbox(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/conversations/unread_count").mock(
        return_value=httpx.Response(200, json={"unread_count": 0})
    )
    respx.get(f"{BASE_URL}/api/v1/users/self/activity_stream/summary").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await get_unread_counts()

    assert result == "INBOX: 0 unread"


@respx.mock
async def test_get_unread_counts_string_unread_count(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/conversations/unread_count").mock(
        return_value=httpx.Response(200, json={"unread_count": "5"})
    )
    respx.get(f"{BASE_URL}/api/v1/users/self/activity_stream/summary").mock(
        return_value=httpx.Response(
            200,
            json=[{"type": "Announcement", "count": 20, "unread_count": "5"}],
        ),
    )

    result = await get_unread_counts()

    assert "INBOX: 5 unread" in result
    assert "Announcement 5/20 unread" in result


@respx.mock
async def test_get_unread_counts_activity_endpoint_fails(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/conversations/unread_count").mock(
        return_value=httpx.Response(200, json={"unread_count": 2})
    )
    respx.get(f"{BASE_URL}/api/v1/users/self/activity_stream/summary").mock(
        return_value=httpx.Response(500, json={"errors": [{"message": "Internal Server Error"}]})
    )

    result = await get_unread_counts()

    assert "INBOX: 2 unread" in result
    # Activity section should be empty (only inbox shown)


@respx.mock
async def test_get_schedule_specific_course(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/calendar_events").mock(
        return_value=httpx.Response(
            200, json=[_event(1, "Course 42 Event", "2026-12-20T10:00:00Z", "2026-12-20T12:00:00Z")]
        )
    )

    result = await get_schedule(days=7, course_id=42)

    req = respx.calls[0].request
    assert req.url.params.get_list("context_codes[]") == ["course_42"]
    assert "Course 42 Event" in result


@respx.mock
async def test_get_schedule_handles_missing_location(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1, "name": "Course A"}])
    )
    respx.get(f"{BASE_URL}/api/v1/calendar_events").mock(
        return_value=httpx.Response(
            200, json=[_event(1, "No Location", "2026-12-20T10:00:00Z", location_name=None)]
        )
    )

    result = await get_schedule(days=7)

    assert "No Location" in result
    assert "@ None" not in result
    assert "@" not in result or "Room 101" not in result


@respx.mock
async def test_get_todo_status_flags_display(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1, "name": "Course A"}])
    )
    items = [
        _planner_item(
            1,
            "assignment",
            "Missing & Late",
            "2026-12-20T23:59:00Z",
            submissions={
                "missing": True,
                "late": True,
                "submitted": False,
                "graded": False,
                "excused": False,
            },
        ),
        _planner_item(
            2, "quiz", "Just Missing", "2026-12-21T23:59:00Z", submissions={"missing": True}
        ),
    ]
    respx.get(f"{BASE_URL}/api/v1/planner/items").mock(return_value=httpx.Response(200, json=items))

    result = await get_todo(days=7)

    assert "missing, late" in result.lower()
    assert "missing" in result.lower()
