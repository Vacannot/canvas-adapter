import time

import httpx
import pytest
import respx

from canvas_mcp.client import (
    _CACHE_MISS,
    CanvasAPIError,
    CanvasAuthError,
    CanvasClient,
    CanvasNotFoundError,
    CanvasRateLimitError,
    TTLCache,
    parse_next_link,
)
from canvas_mcp.config import Settings

BASE_URL = "https://canvas.example.com"
TOKEN = "test-secret-token"


@pytest.fixture
async def canvas_client():
    async with CanvasClient(base_url=BASE_URL, api_token=TOKEN) as client:
        yield client


@respx.mock
async def test_auth_header_and_params(canvas_client):
    route = respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1, "name": "Biology"}])
    )

    courses = await canvas_client.list_courses()

    assert courses == [{"id": 1, "name": "Biology"}]
    assert route.call_count == 1
    request = route.calls[0].request
    assert request.headers["Authorization"] == f"Bearer {TOKEN}"
    assert request.url.params["enrollment_state"] == "active"


@respx.mock
async def test_pagination_follows_link_header(canvas_client):
    next_url = f"{BASE_URL}/api/v1/courses?page=2"
    second = respx.get(next_url).mock(return_value=httpx.Response(200, json=[{"id": 2}]))
    first = respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1}],
            headers={
                "Link": (
                    f'<{BASE_URL}/api/v1/courses?page=1>; rel="current", '
                    f'<{next_url}>; rel="next", '
                    f'<{BASE_URL}/api/v1/courses?page=5>; rel="last"'
                )
            },
        )
    )

    courses = await canvas_client.get_paginated("/api/v1/courses")

    assert courses == [{"id": 1}, {"id": 2}]
    assert first.call_count == 1
    assert second.call_count == 1
    assert first.calls[0].request.headers["Authorization"] == f"Bearer {TOKEN}"
    assert second.calls[0].request.headers["Authorization"] == f"Bearer {TOKEN}"


@respx.mock
async def test_pagination_preserves_initial_params_and_handles_relative_links(
    canvas_client,
):
    second = respx.get(f"{BASE_URL}/api/v1/courses?page=2&per_page=2").mock(
        return_value=httpx.Response(200, json=[{"id": 2}])
    )
    first = respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1}],
            headers={"Link": '</api/v1/courses?page=2&per_page=2>; rel="next"'},
        )
    )

    courses = await canvas_client.get_paginated("/api/v1/courses", params={"per_page": 2})

    assert courses == [{"id": 1}, {"id": 2}]
    assert first.calls[0].request.url.params["per_page"] == "2"
    assert "page" not in first.calls[0].request.url.params
    assert second.calls[0].request.url.params["page"] == "2"
    assert second.calls[0].request.url.params["per_page"] == "2"


@respx.mock
async def test_pagination_stops_on_missing_link_header(canvas_client):
    route = respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[{"id": 1}])
    )

    courses = await canvas_client.get_paginated("/api/v1/courses")

    assert courses == [{"id": 1}]
    assert route.call_count == 1


@pytest.mark.parametrize("status", [401, 403])
@respx.mock
async def test_auth_errors(canvas_client, status):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(status, json={"errors": [{"message": "Invalid access token."}]})
    )

    with pytest.raises(CanvasAuthError) as exc_info:
        await canvas_client.list_courses()

    assert exc_info.value.status_code == status
    assert "Invalid access token." in str(exc_info.value)
    assert TOKEN not in str(exc_info.value)


@respx.mock
async def test_not_found_error(canvas_client):
    respx.get(f"{BASE_URL}/api/v1/courses/999").mock(
        return_value=httpx.Response(404, json={"errors": [{"message": "Not found"}]})
    )

    with pytest.raises(CanvasNotFoundError) as exc_info:
        await canvas_client.get("/api/v1/courses/999")

    assert exc_info.value.status_code == 404
    assert "Not found" in str(exc_info.value)


@respx.mock
async def test_rate_limit_error_exposes_retry_after(canvas_client):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            429,
            json={"errors": [{"message": "Rate limit exceeded"}]},
            headers={"Retry-After": "60"},
        )
    )

    with pytest.raises(CanvasRateLimitError) as exc_info:
        await canvas_client.list_courses()

    assert exc_info.value.status_code == 429
    assert exc_info.value.retry_after == 60.0
    assert "Rate limit exceeded" in str(exc_info.value)


@respx.mock
async def test_other_api_error(canvas_client):
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(500, text="Internal Server Error")
    )

    with pytest.raises(CanvasAPIError) as exc_info:
        await canvas_client.list_courses()

    assert exc_info.value.status_code == 500
    assert "Canvas API error 500" in str(exc_info.value)


@respx.mock
async def test_repeated_get_is_served_from_cache(canvas_client):
    route = respx.get(f"{BASE_URL}/api/v1/courses/1/assignments/2").mock(
        return_value=httpx.Response(200, json={"id": 2, "name": "Essay"})
    )

    first = await canvas_client.get_assignment(1, 2)
    second = await canvas_client.get_assignment(1, 2)

    assert first == second == {"id": 2, "name": "Essay"}
    assert route.call_count == 1


@respx.mock
async def test_cache_keys_distinguish_params(canvas_client):
    route = respx.get(f"{BASE_URL}/api/v1/courses").mock(
        side_effect=lambda request: httpx.Response(
            200, json={"enrollment_state": request.url.params.get("enrollment_state")}
        )
    )

    active = await canvas_client.get("/api/v1/courses", params={"enrollment_state": "active"})
    completed = await canvas_client.get("/api/v1/courses", params={"enrollment_state": "completed"})

    assert active == {"enrollment_state": "active"}
    assert completed == {"enrollment_state": "completed"}
    assert route.call_count == 2


@respx.mock
async def test_cache_can_be_disabled():
    async with CanvasClient(base_url=BASE_URL, api_token=TOKEN, cache_ttl=0) as client:
        route = respx.get(f"{BASE_URL}/api/v1/courses/1/assignments/2").mock(
            return_value=httpx.Response(200, json={"id": 2})
        )

        await client.get_assignment(1, 2)
        await client.get_assignment(1, 2)

        assert route.call_count == 2


@respx.mock
async def test_paginated_pages_are_cached(canvas_client):
    next_url = f"{BASE_URL}/api/v1/courses?page=2"
    second = respx.get(next_url).mock(return_value=httpx.Response(200, json=[{"id": 2}]))
    first = respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1}],
            headers={"Link": f'<{next_url}>; rel="next"'},
        )
    )

    assert await canvas_client.get_paginated("/api/v1/courses") == [{"id": 1}, {"id": 2}]
    assert await canvas_client.get_paginated("/api/v1/courses") == [{"id": 1}, {"id": 2}]

    assert first.call_count == 1
    assert second.call_count == 1


def test_ttl_cache_expires_and_caps_entries(monkeypatch):
    now = [1000.0]
    monkeypatch.setattr(time, "monotonic", lambda: now[0])

    cache = TTLCache(ttl=10, max_entries=2)
    cache.set("a", 1)
    assert cache.get("a") == 1

    now[0] += 11
    assert cache.get("a") is _CACHE_MISS

    now[0] = 1000.0
    cache.set("a", 1)
    cache.set("b", 2)
    cache.set("c", 3)
    assert cache.get("a") is _CACHE_MISS
    assert cache.get("b") == 2
    assert cache.get("c") == 3


def test_parse_next_link_variants():
    header = (
        '<https://canvas.example.com/api/v1/courses?page=1>; rel="current", '
        '<https://canvas.example.com/api/v1/courses?page=2>; rel="next", '
        '<https://canvas.example.com/api/v1/courses?page=3>; rel="last"'
    )
    assert parse_next_link(header) == "https://canvas.example.com/api/v1/courses?page=2"
    assert parse_next_link("<https://example.com/x>; rel=next") == ("https://example.com/x")
    assert parse_next_link('<https://example.com/x>; rel="prev"') is None
    assert parse_next_link(None) is None


def test_settings_loads_from_environment(monkeypatch):
    monkeypatch.setenv("CANVAS_BASE_URL", "https://canvas.example.com/")
    monkeypatch.setenv("CANVAS_API_TOKEN", "token-from-env")

    settings = Settings(_env_file=None)

    assert settings.canvas_base_url == "https://canvas.example.com"
    assert settings.canvas_api_token == "token-from-env"
