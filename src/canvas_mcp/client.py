from __future__ import annotations

import logging
import re
from collections.abc import AsyncIterator
from datetime import UTC, datetime
from email.utils import parsedate_to_datetime
from typing import Any, Self

import httpx

from .config import Settings, get_settings

logger = logging.getLogger(__name__)

_LINK_ENTRY_RE = re.compile(r"<([^>]+)>\s*((?:;\s*[^,<]+)*)")
_REL_RE = re.compile(r'rel\s*=\s*"?([^";,]+)"?', re.IGNORECASE)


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
    ) -> None:
        if settings is not None:
            base_url = settings.canvas_base_url
            api_token = settings.canvas_api_token
        elif base_url is None or api_token is None:
            resolved = get_settings()
            base_url = base_url or resolved.canvas_base_url
            api_token = api_token or resolved.canvas_api_token

        self.base_url = base_url.rstrip("/")
        self._api_token = api_token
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

    async def get(
        self,
        path: str,
        *,
        params: dict[str, Any] | None = None,
    ) -> Any:
        response = await self._request(path, params=params)
        return self._json(response)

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
            response = await self._request(url, params=current_params)
            data = self._json(response)
            if isinstance(data, list):
                for item in data:
                    yield item
            elif data is not None:
                yield data

            next_url = parse_next_link(response.headers.get("Link"))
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
