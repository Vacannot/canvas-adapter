import logging
import re
from datetime import UTC, datetime, timedelta

from canvas_mcp.client import CanvasClient
from canvas_mcp.config import get_settings
from canvas_mcp.models import Announcement, Course
from canvas_mcp.tools._courses import _course_label, get_relevant_courses

logger = logging.getLogger(__name__)

_EPOCH = datetime.min.replace(tzinfo=UTC)
_MAX_MESSAGE_CHARS = 600
_COMPACT_MESSAGE_CHARS = 160


def _format_date(value: datetime | None) -> str:
    if value is None:
        return "unknown date"
    if value.tzinfo is None:
        value = value.replace(tzinfo=UTC)
    return value.astimezone(UTC).strftime("%Y-%m-%d %H:%M UTC")


def _format_date_short(value: datetime | None) -> str:
    if value is None:
        return "unknown date"
    if value.tzinfo is None:
        value = value.replace(tzinfo=UTC)
    return value.astimezone(UTC).strftime("%Y-%m-%d")


_IMAGE_RE = re.compile(r"!\[[^\]]*\]\([^)]*\)")
_HEADING_RE = re.compile(r"^\s*#+\s*", re.MULTILINE)


def _one_line(markdown: str) -> str:
    """Flatten Markdown to a single line: drop images and heading marks, collapse whitespace."""
    text = _HEADING_RE.sub("", _IMAGE_RE.sub("", markdown))
    return " ".join(text.split())


def _truncate(text: str, limit: int = _MAX_MESSAGE_CHARS) -> str:
    text = text.strip()
    if len(text) <= limit:
        return text
    return f"{text[:limit].rstrip()}…"


def _format_announcement(
    announcement: Announcement, course: Course | None, compact: bool = False
) -> str:
    """Format an announcement for display.

    Args:
        announcement: The announcement to format.
        course: The course this announcement belongs to (for labeling).
        compact: If True, return a single line with date, course code, title, and excerpt.
    """
    if compact:
        # Compact format: one line per announcement
        date_str = _format_date_short(announcement.posted_at)
        course_label = _course_label(course) if course else (announcement.context_code or "Unknown")
        title = announcement.title or "Untitled"
        message = _truncate(_one_line(announcement.message or ""), _COMPACT_MESSAGE_CHARS)
        return f"- {date_str} | {course_label} | {title}: {message}"
    else:
        # Full format
        parts = [f"- {announcement.title} ({_format_date(announcement.posted_at)})"]
        if course:
            parts[0] = f"{parts[0]} [{_course_label(course)}]"
        elif announcement.context_code:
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


async def get_recent_announcements(
    course_id: int | None = None,
    days: int = 14,
    limit: int = 10,
    compact: bool = False,
) -> str:
    """List recent Canvas announcements.

    Args:
        course_id: Restrict to a single course. Defaults to all relevant active courses.
        days: Only include announcements posted within this many days.
        limit: Maximum number of announcements to return.
        compact: If True, print one line per announcement (date, course code, title, first 160 chars).
    """
    settings = get_settings()
    since = datetime.now(UTC) - timedelta(days=max(days, 0))

    async with CanvasClient(settings=settings) as client:
        if course_id is not None:
            context_codes = [f"course_{course_id}"]
            courses = []
        else:
            courses = await get_relevant_courses(client, datetime.now(UTC))
            context_codes = [f"course_{c.id}" for c in courses]

        if not context_codes:
            return "No relevant courses found."

        raw_announcements = await client.list_announcements(
            context_codes=context_codes,
            start_date=since,
            active_only=True,
        )

    announcements = [Announcement.model_validate(item) for item in raw_announcements]
    if not announcements:
        return "No recent announcements found."

    # Build course lookup for labeling
    course_map = {c.id: c for c in courses}

    announcements.sort(
        key=lambda item: item.posted_at or _EPOCH,
        reverse=True,
    )
    selected = announcements[: max(limit, 0)]

    # Find course for each announcement
    formatted = []
    for ann in selected:
        course = None
        if ann.context_code and ann.context_code.startswith("course_"):
            try:
                cid = int(ann.context_code.split("_", 1)[1])
                course = course_map.get(cid)
            except (ValueError, IndexError):
                pass
        formatted.append(_format_announcement(ann, course, compact))

    return "\n".join(formatted)
