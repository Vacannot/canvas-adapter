from __future__ import annotations

import logging
import re
import time
from collections import OrderedDict
from collections.abc import AsyncIterator
from dataclasses import dataclass
from datetime import UTC, datetime
from email.utils import parsedate_to_datetime
from typing import Any, Self

import httpx

from .config import Settings, get_settings

logger = logging.getLogger(__name__)

_LINK_ENTRY_RE = re.compile(r"<([^>]+)>\s*((?:;\s*[^,<]+)*)")
_REL_RE = re.compile(r'rel\s*=\s*"?([^";,]+)"?', re.IGNORECASE)

DEFAULT_CACHE_TTL = 300.0
DEFAULT_CACHE_MAX_ENTRIES = 512
_CACHE_MISS = object()


@dataclass
class _CacheEntry:
    value: Any
    expires_at: float


class TTLCache:
    """Small in-memory TTL cache with an LRU cap for cache entries."""

    def __init__(self, ttl: float = DEFAULT_CACHE_TTL, max_entries: int = 512) -> None:
        self.ttl = ttl
        self.max_entries = max_entries
        self._store: OrderedDict[Any, _CacheEntry] = OrderedDict()

    @property
    def enabled(self) -> bool:
        return self.ttl > 0 and self.max_entries > 0

    def get(self, key: Any) -> Any:
        if not self.enabled:
            return _CACHE_MISS
        entry = self._store.get(key)
        if entry is None:
            return _CACHE_MISS
        if entry.expires_at <= time.monotonic():
            del self._store[key]
            return _CACHE_MISS
        self._store.move_to_end(key)
        return entry.value

    def set(self, key: Any, value: Any) -> None:
        if not self.enabled:
            return
        self._store[key] = _CacheEntry(value, time.monotonic() + self.ttl)
        self._store.move_to_end(key)
        while len(self._store) > self.max_entries:
            self._store.popitem(last=False)

    def clear(self) -> None:
        self._store.clear()


def _freeze(value: Any) -> Any:
    if isinstance(value, dict):
        return tuple(sorted((str(k), _freeze(v)) for k, v in value.items()))
    if isinstance(value, (list, tuple, set)):
        return tuple(_freeze(v) for v in value)
    return value


def _cache_key(url: str, params: dict[str, Any] | None) -> tuple[Any, ...]:
    if not params:
        return (url,)
    return (url, _freeze(params))


def parse_next_link(link_header: str | None) -> str | None:
    if not link_header:
        return None
    for match in _LINK_ENTRY_RE.finditer(link_header):
        url, params = match.groups()
        rel = _REL_RE.search(params)
        if rel and "next" in rel.group(1).split():
            return url
    return None


def _parse_retry_after(value: str | None) -> float | None:
    if not value:
        return None
    try:
        return max(0.0, float(value))
    except ValueError:
        pass
    try:
        retry_at = parsedate_to_datetime(value)
    except (TypeError, ValueError):
        return None
    if retry_at.tzinfo is None:
        retry_at = retry_at.replace(tzinfo=UTC)
    return max(0.0, (retry_at - datetime.now(UTC)).total_seconds())


class CanvasError(Exception):
    def __init__(self, message: str, *, status_code: int | None = None) -> None:
        super().__init__(message)
        self.status_code = status_code


class CanvasAuthError(CanvasError):
    pass


class CanvasNotFoundError(CanvasError):
    pass


class CanvasRateLimitError(CanvasError):
    def __init__(
        self,
        message: str,
        *,
        status_code: int = 429,
        retry_after: float | None = None,
    ) -> None:
        super().__init__(message, status_code=status_code)
        self.retry_after = retry_after


class CanvasAPIError(CanvasError):
    pass


class CanvasClient:
    def __init__(
        self,
        base_url: str | None = None,
        api_token: str | None = None,
        *,
        settings: Settings | None = None,
        timeout: float = 30.0,
        transport: httpx.AsyncBaseTransport | None = None,
        cache_ttl: float | None = None,
        cache_max_entries: int = DEFAULT_CACHE_MAX_ENTRIES,
    ) -> None:
        if settings is not None:
            base_url = settings.canvas_base_url
            api_token = settings.canvas_api_token
            if cache_ttl is None:
                cache_ttl = settings.canvas_cache_ttl_seconds
        elif base_url is None or api_token is None:
            resolved = get_settings()
            base_url = base_url or resolved.canvas_base_url
            api_token = api_token or resolved.canvas_api_token
            if cache_ttl is None:
                cache_ttl = resolved.canvas_cache_ttl_seconds
        if cache_ttl is None:
            cache_ttl = DEFAULT_CACHE_TTL

        self.base_url = base_url.rstrip("/")
        self._api_token = api_token
        self._cache = TTLCache(cache_ttl, cache_max_entries)
        self._client = httpx.AsyncClient(
            base_url=self.base_url,
            headers={
                "Authorization": f"Bearer {self._api_token}",
                "Accept": "application/json",
            },
            timeout=timeout,
            transport=transport,
        )

    async def __aenter__(self) -> Self:
        return self

    async def __aexit__(self, *exc: object) -> None:
        await self.aclose()

    async def aclose(self) -> None:
        await self._client.aclose()

    async def _request(
        self,
        url: str,
        *,
        params: dict[str, Any] | None = None,
    ) -> httpx.Response:
        try:
            response = await self._client.get(url, params=params)
        except httpx.HTTPError as exc:
            raise CanvasError(f"Request to Canvas failed: {exc}") from exc

        self._raise_for_status(response)
        return response

    def _raise_for_status(self, response: httpx.Response) -> None:
        status = response.status_code
        if status < 400:
            return

        detail = self._error_detail(response)
        message = f"Canvas API error {status}"
        if detail:
            message = f"{message}: {detail}"

        if status in (401, 403):
            raise CanvasAuthError(message, status_code=status)
        if status == 404:
            raise CanvasNotFoundError(message, status_code=status)
        if status == 429:
            raise CanvasRateLimitError(
                message,
                status_code=status,
                retry_after=_parse_retry_after(response.headers.get("Retry-After")),
            )
        raise CanvasAPIError(message, status_code=status)

    @staticmethod
    def _error_detail(response: httpx.Response) -> str:
        try:
            payload = response.json()
        except ValueError:
            return ""

        if not isinstance(payload, dict):
            return ""
        errors = payload.get("errors")
        if isinstance(errors, list) and errors:
            first = errors[0]
            if isinstance(first, dict):
                detail = first.get("message")
                if isinstance(detail, str):
                    return detail
            elif isinstance(first, str):
                return first
        detail = payload.get("message")
        if isinstance(detail, str):
            return detail
        return ""

    @staticmethod
    def _json(response: httpx.Response) -> Any:
        try:
            return response.json()
        except ValueError as exc:
            raise CanvasError("Canvas API returned invalid JSON") from exc

    async def _get_page(
        self,
        url: str,
        *,
        params: dict[str, Any] | None = None,
    ) -> tuple[Any, str | None]:
        key = _cache_key(url, params)
        cached = self._cache.get(key)
        if cached is not _CACHE_MISS:
            return cached

        response = await self._request(url, params=params)
        data = self._json(response)
        page = (data, parse_next_link(response.headers.get("Link")))
        self._cache.set(key, page)
        return page

    async def get(
        self,
        path: str,
        *,
        params: dict[str, Any] | None = None,
    ) -> Any:
        data, _ = await self._get_page(path, params=params)
        return data

    async def iter_paginated(
        self,
        path: str,
        *,
        params: dict[str, Any] | None = None,
    ) -> AsyncIterator[Any]:
        url: str = path
        current_params = params
        seen: set[str] = set()

        while url:
            data, next_url = await self._get_page(url, params=current_params)
            if isinstance(data, list):
                for item in data:
                    yield item
            elif data is not None:
                yield data

            if not next_url:
                break
            if next_url in seen:
                logger.warning("Stopping Canvas pagination: repeated next link")
                break
            seen.add(next_url)
            url = next_url
            current_params = None

    async def get_paginated(
        self,
        path: str,
        *,
        params: dict[str, Any] | None = None,
    ) -> list[Any]:
        return [item async for item in self.iter_paginated(path, params=params)]

    async def list_courses(
        self,
        *,
        enrollment_state: str | None = "active",
        **params: Any,
    ) -> list[dict[str, Any]]:
        query = dict(params)
        if enrollment_state:
            query["enrollment_state"] = enrollment_state
        results = await self.get_paginated("/api/v1/courses", params=query)
        return [item for item in results if isinstance(item, dict)]

    async def list_announcements(
        self,
        *,
        context_codes: list[str],
        start_date: datetime | None = None,
        end_date: datetime | None = None,
        active_only: bool = False,
        per_page: int | None = None,
    ) -> list[dict[str, Any]]:
        query: dict[str, Any] = {"context_codes[]": context_codes}
        if start_date is not None:
            query["start_date"] = start_date.isoformat()
        if end_date is not None:
            query["end_date"] = end_date.isoformat()
        if active_only:
            query["active_only"] = "true"
        if per_page is not None:
            query["per_page"] = per_page
        results = await self.get_paginated("/api/v1/announcements", params=query)
        return [item for item in results if isinstance(item, dict)]

    async def get_course_modules(
        self,
        course_id: int,
        *,
        include_items: bool = True,
    ) -> list[dict[str, Any]]:
        params: dict[str, Any] = {}
        if include_items:
            params["include[]"] = ["items"]
        results = await self.get_paginated(
            f"/api/v1/courses/{course_id}/modules",
            params=params or None,
        )
        return [item for item in results if isinstance(item, dict)]

    async def list_assignments(
        self,
        course_id: int,
        *,
        bucket: str | None = None,
        order_by: str | None = None,
        **params: Any,
    ) -> list[dict[str, Any]]:
        query = dict(params)
        if bucket:
            query["bucket"] = bucket
        if order_by:
            query["order_by"] = order_by
        results = await self.get_paginated(
            f"/api/v1/courses/{course_id}/assignments", params=query or None
        )
        return [item for item in results if isinstance(item, dict)]

    async def get_assignment(self, course_id: int, assignment_id: int) -> dict[str, Any]:
        data = await self.get(f"/api/v1/courses/{course_id}/assignments/{assignment_id}")
        if not isinstance(data, dict):
            raise CanvasError("Canvas API returned an unexpected assignment payload")
        return data

    # --- Phase 2 "at a glance" endpoints (frozen contract, see PLAN.md) ---

    async def list_enrollments(
        self,
        *,
        types: list[str] | None = None,
        states: list[str] | None = None,
    ) -> list[dict[str, Any]]:
        """GET /api/v1/users/self/enrollments — includes `grades` for student enrollments."""
        query: dict[str, Any] = {
            "type[]": types or ["StudentEnrollment"],
            "state[]": states or ["active"],
            "per_page": 100,
        }
        results = await self.get_paginated("/api/v1/users/self/enrollments", params=query)
        return [item for item in results if isinstance(item, dict)]

    async def list_my_submissions(
        self,
        course_id: int,
        *,
        graded_since: datetime | None = None,
        include: list[str] | None = None,
    ) -> list[dict[str, Any]]:
        """GET /api/v1/courses/:id/students/submissions for the current user."""
        query: dict[str, Any] = {
            "student_ids[]": ["self"],
            "include[]": include or ["assignment", "submission_comments"],
            "per_page": 100,
        }
        if graded_since is not None:
            query["graded_since"] = graded_since.isoformat()
        results = await self.get_paginated(
            f"/api/v1/courses/{course_id}/students/submissions", params=query
        )
        return [item for item in results if isinstance(item, dict)]

    async def list_missing_submissions(
        self, *, course_ids: list[int] | None = None
    ) -> list[dict[str, Any]]:
        """GET /api/v1/users/self/missing_submissions — Canvas' own missing list."""
        query: dict[str, Any] = {"filter[]": ["submittable"], "per_page": 100}
        if course_ids:
            query["course_ids[]"] = [str(cid) for cid in course_ids]
        results = await self.get_paginated("/api/v1/users/self/missing_submissions", params=query)
        return [item for item in results if isinstance(item, dict)]

    async def list_calendar_events(
        self,
        *,
        context_codes: list[str],
        start_date: datetime,
        end_date: datetime,
        event_type: str = "event",
    ) -> list[dict[str, Any]]:
        """GET /api/v1/calendar_events (`event_type` is "event" or "assignment")."""
        query: dict[str, Any] = {
            "type": event_type,
            "context_codes[]": context_codes,
            "start_date": start_date.isoformat(),
            "end_date": end_date.isoformat(),
            "per_page": 100,
        }
        results = await self.get_paginated("/api/v1/calendar_events", params=query)
        return [item for item in results if isinstance(item, dict)]

    async def list_planner_items(
        self,
        *,
        start_date: datetime,
        end_date: datetime,
        context_codes: list[str] | None = None,
    ) -> list[dict[str, Any]]:
        """GET /api/v1/planner/items — to-dos with per-item submission status."""
        query: dict[str, Any] = {
            "start_date": start_date.isoformat(),
            "end_date": end_date.isoformat(),
            "per_page": 100,
        }
        if context_codes:
            query["context_codes[]"] = context_codes
        results = await self.get_paginated("/api/v1/planner/items", params=query)
        return [item for item in results if isinstance(item, dict)]

    async def get_unread_conversation_count(self) -> int:
        """GET /api/v1/conversations/unread_count -> int."""
        data = await self.get("/api/v1/conversations/unread_count")
        if isinstance(data, dict):
            try:
                return int(data.get("unread_count", 0))
            except (TypeError, ValueError):
                return 0
        return 0

    async def get_activity_summary(self) -> list[dict[str, Any]]:
        """GET /api/v1/users/self/activity_stream/summary -> [{type, unread_count, count}]."""
        data = await self.get(
            "/api/v1/users/self/activity_stream/summary",
            params={"only_active_courses": "true"},
        )
        if not isinstance(data, list):
            return []
        return [item for item in data if isinstance(item, dict)]
