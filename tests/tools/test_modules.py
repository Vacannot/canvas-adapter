import httpx
import pytest
import respx

from canvas_mcp.config import Settings
from canvas_mcp.tools import modules
from canvas_mcp.tools.modules import list_course_modules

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
    monkeypatch.setattr(modules, "get_settings", _settings)


@respx.mock
async def test_list_course_modules_with_items(mock_settings):
    route = respx.get(f"{BASE_URL}/api/v1/courses/7/modules").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 20,
                    "name": "Week 2",
                    "position": 2,
                    "state": "unlocked",
                    "items": [
                        {
                            "id": 201,
                            "title": "Reading Quiz",
                            "type": "Quiz",
                            "html_url": "https://canvas.example.com/quizzes/201",
                        }
                    ],
                },
                {
                    "id": 10,
                    "name": "Week 1",
                    "position": 1,
                    "state": "completed",
                    "items": [
                        {
                            "id": 101,
                            "title": "Intro Page",
                            "type": "Page",
                            "page_url": "intro-page",
                        },
                        {
                            "id": 102,
                            "title": "Lab 1",
                            "type": "Assignment",
                            "html_url": "https://canvas.example.com/assignments/102",
                        },
                    ],
                },
            ],
        )
    )

    result = await list_course_modules(7)

    assert route.call_count == 1
    request = route.calls[0].request
    assert request.headers["Authorization"] == f"Bearer {TOKEN}"
    assert request.url.params.get_list("include[]") == ["items"]

    assert result.index("Week 1") < result.index("Week 2")
    assert "Week 1 (ID: 10) - completed" in result
    assert "Week 2 (ID: 20) - unlocked" in result
    assert "Page: Intro Page" in result
    assert "Assignment: Lab 1" in result
    assert "https://canvas.example.com/assignments/102" in result
    assert "Quiz: Reading Quiz" in result


@respx.mock
async def test_list_course_modules_without_items(mock_settings):
    route = respx.get(f"{BASE_URL}/api/v1/courses/7/modules").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 10, "name": "Week 1", "position": 1}],
        )
    )

    result = await list_course_modules(7, include_items=False)

    request = route.calls[0].request
    assert "include[]" not in request.url.params
    assert "Week 1 (ID: 10)" in result
    assert "  - " not in result


@respx.mock
async def test_list_course_modules_empty(mock_settings):
    respx.get(f"{BASE_URL}/api/v1/courses/7/modules").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await list_course_modules(7)

    assert result == "No modules found for course 7."
