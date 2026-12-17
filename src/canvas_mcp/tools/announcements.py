import logging
from datetime import UTC, datetime, timedelta
from typing import Any

from canvas_mcp.client import CanvasClient
from canvas_mcp.config import get_settings
from canvas_mcp.models import Announcement

logger = logging.getLogger(__name__)

_EPOCH = datetime.min.replace(tzinfo=UTC)
_MAX_MESSAGE_CHARS = 600


def _format_date(value: datetime | None) -> str:
    if value is None:
        return "unknown date"
    if value.tzinfo is None:
        value = value.replace(tzinfo=UTC)
    return value.astimezone(UTC).strftime("%Y-%m-%d %H:%M UTC")


def _truncate(text: str, limit: int = _MAX_MESSAGE_CHARS) -> str:
    text = text.strip()
    if len(text) <= limit:
        return text
    return f"{text[:limit].rstrip()}…"


def _format_announcement(announcement: Announcement) -> str:
    parts = [f"- {announcement.title} ({_format_date(announcement.posted_at)})"]
    if announcement.context_code:
        parts[0] = f"{parts[0]} [{announcement.context_code}]"
    if announcement.author and announcement.author.display_name:
        parts.append(f"  By: {announcement.author.display_name}")
    if announcement.html_url:
        parts.append(f"  Link: {announcement.html_url}")
    message = _truncate(announcement.message or "")
    if message:
        indented = "\n".join(f"  {line}" for line in message.splitlines())
        parts.append(indented)
    return "\n".join(parts)


def _active_context_codes(courses: list[dict[str, Any]]) -> list[str]:
    codes: list[str] = []
    for course in courses:
        course_id = course.get("id")
        if isinstance(course_id, int):
            codes.append(f"course_{course_id}")
    return codes


async def get_recent_announcements(
    course_id: int | None = None,
    days: int = 14,
    limit: int = 10,
) -> str:
    """List recent Canvas announcements.

    Args:
        course_id: Restrict to a single course. Defaults to all active courses.
        days: Only include announcements posted within this many days.
        limit: Maximum number of announcements to return.
    """
    settings = get_settings()
    since = datetime.now(UTC) - timedelta(days=max(days, 0))

    async with CanvasClient(settings=settings) as client:
        if course_id is not None:
            context_codes = [f"course_{course_id}"]
        else:
            courses = await client.list_courses(enrollment_state="active")
            context_codes = _active_context_codes(courses)

        if not context_codes:
            return "No active courses found."

        raw_announcements = await client.list_announcements(
            context_codes=context_codes,
            start_date=since,
            active_only=True,
        )

    announcements = [Announcement.model_validate(item) for item in raw_announcements]
    if not announcements:
        return "No recent announcements found."

    announcements.sort(
        key=lambda item: item.posted_at or _EPOCH,
        reverse=True,
    )
    selected = announcements[: max(limit, 0)]
    return "\n".join(_format_announcement(item) for item in selected)
