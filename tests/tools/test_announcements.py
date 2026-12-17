import httpx
import pytest
import respx

from canvas_mcp.config import Settings
from canvas_mcp.tools import announcements
from canvas_mcp.tools.announcements import get_recent_announcements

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
    monkeypatch.setattr(announcements, "get_settings", _settings)


@respx.mock
async def test_recent_announcements_for_course_cleans_html_and_sorts(mock_settings):
    route = respx.get(f"{BASE_URL}/api/v1/announcements").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "title": "Older notice",
                    "message": "<p>Old</p>",
                    "posted_at": "2026-12-10T10:00:00Z",
                    "context_code": "course_42",
                    "html_url": "https://canvas.example.com/announcements/1",
                },
                {
                    "id": 2,
                    "title": "Fresh notice",
                    "message": "<p>Read <strong>chapter 1</strong></p>",
                    "posted_at": "2026-12-15T10:00:00Z",
                    "context_code": "course_42",
                    "html_url": "https://canvas.example.com/announcements/2",
                    "author": {"display_name": "Prof. Smith"},
                },
            ],
        )
    )

    result = await get_recent_announcements(course_id=42)

    assert route.call_count == 1
    request = route.calls[0].request
    assert request.headers["Authorization"] == f"Bearer {TOKEN}"
    assert request.url.params.get_list("context_codes[]") == ["course_42"]
    assert request.url.params["active_only"] == "true"
    assert "start_date" in request.url.params

    assert result.index("Fresh notice") < result.index("Older notice")
    assert "Read **chapter 1**" in result
    assert "<strong>" not in result
    assert "Prof. Smith" in result
    assert "course_42" in result
    assert "https://canvas.example.com/announcements/2" in result


@respx.mock
async def test_recent_announcements_across_active_courses(mock_settings):
    courses_route = respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {"id": 1, "name": "Biology"},
                {"id": 2, "name": "History"},
            ],
        )
    )
    announcements_route = respx.get(f"{BASE_URL}/api/v1/announcements").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 10,
                    "title": "Bio lab update",
                    "message": "<p>Bring goggles</p>",
                    "posted_at": "2026-12-16T08:00:00Z",
                    "context_code": "course_1",
                }
            ],
        )
    )

    result = await get_recent_announcements()

    assert courses_route.call_count == 1
    assert announcements_route.call_count == 1
    request = announcements_route.calls[0].request
    assert request.url.params.get_list("context_codes[]") == ["course_1", "course_2"]
    assert "Bio lab update" in result
    assert "Bring goggles" in result


@respx.mock
async def test_recent_announcements_applies_limit(mock_settings):
    payload = [
        {
            "id": index,
            "title": f"Announcement {index}",
            "message": f"<p>Body {index}</p>",
            "posted_at": f"2026-12-{10 + index:02d}T10:00:00Z",
        }
        for index in range(1, 4)
    ]
    respx.get(f"{BASE_URL}/api/v1/announcements").mock(
        return_value=httpx.Response(200, json=payload)
    )

    result = await get_recent_announcements(course_id=5, limit=2)

    assert "Announcement 3" in result
    assert "Announcement 2" in result
    assert "Announcement 1" not in result


@respx.mock
async def test_recent_announcements_empty(mock_settings):
    route = respx.get(f"{BASE_URL}/api/v1/announcements").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await get_recent_announcements(course_id=42)

    assert result == "No recent announcements found."
    assert route.call_count == 1


@respx.mock
async def test_recent_announcements_no_active_courses(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(return_value=httpx.Response(200, json=[]))
    announcements_route = respx.get(f"{BASE_URL}/api/v1/announcements").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await get_recent_announcements()

    assert result == "No active courses found."
    assert announcements_route.call_count == 0
