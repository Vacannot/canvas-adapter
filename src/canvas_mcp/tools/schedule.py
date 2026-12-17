import logging
from datetime import UTC, datetime, timedelta
from typing import Any

from canvas_mcp.client import CanvasAPIError, CanvasClient
from canvas_mcp.config import get_settings
from canvas_mcp.models import ActivitySummaryItem, CalendarEvent, PlannerItem

logger = logging.getLogger(__name__)

_EPOCH = datetime.min.replace(tzinfo=UTC)
_MAX_EVENTS = 50
_MAX_TODO_ITEMS = 50
_MAX_DAYS_BACK = 14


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


def _day_group_key(value: datetime) -> str:
    if value.tzinfo is None:
        value = value.replace(tzinfo=UTC)
    return value.astimezone(UTC).strftime("%a %Y-%m-%d")


def _truncate(text: str, limit: int = 120) -> str:
    text = text.strip()
    if len(text) <= limit:
        return text
    return f"{text[:limit].rstrip()}…"


def _extract_course_id_from_context_code(context_code: str | None) -> int | None:
    if not context_code or not context_code.startswith("course_"):
        return None
    try:
        return int(context_code.split("_", 1)[1])
    except (ValueError, IndexError):
        return None


def _is_relevant_course(course: dict[str, Any], now: datetime) -> bool:
    concluded = course.get("concluded", False)
    end_at_str = course.get("end_at")
    end_at = None
    if end_at_str:
        try:
            end_at = datetime.fromisoformat(end_at_str)
        except ValueError:
            pass
    if concluded:
        return False
    return not (end_at and end_at < now)


async def _get_relevant_context_codes(client: CanvasClient, now: datetime) -> list[str]:
    courses = await client.list_courses(enrollment_state="active", **{"include[]": ["concluded"]})
    relevant_courses = [c for c in courses if _is_relevant_course(c, now)]
    return [f"course_{c['id']}" for c in relevant_courses if isinstance(c.get("id"), int)]


def _format_calendar_event(event: CalendarEvent, course_name: str) -> str:
    parts = []
    if event.all_day:
        time_str = "all day"
    elif event.start_at and event.end_at:
        start_fmt = event.start_at.astimezone(UTC).strftime("%H:%M")
        end_fmt = event.end_at.astimezone(UTC).strftime("%H:%M")
        time_str = f"{start_fmt}–{end_fmt} UTC"
    elif event.start_at:
        time_str = event.start_at.astimezone(UTC).strftime("%H:%M UTC")
    else:
        time_str = "no time"

    location = f" @ {event.location_name}" if event.location_name else ""
    parts.append(f"  {time_str}  {course_name}  {event.title}{location}")
    return "\n".join(parts)


def _format_todo_item(item: PlannerItem, course_name: str) -> str:
    status_parts = []
    if isinstance(item.submissions, dict):
        if item.submissions.get("submitted"):
            status_parts.append("submitted")
        if item.submissions.get("graded"):
            status_parts.append("graded")
        if item.submissions.get("excused"):
            status_parts.append("excused")
        if item.submissions.get("missing"):
            status_parts.append("missing")
        if item.submissions.get("late"):
            status_parts.append("late")
    elif item.submissions is False:
        status_parts.append("non-submittable")

    status_str = f" [{', '.join(status_parts)}]" if status_parts else ""
    title = (
        item.plannable.get("title", "Untitled") if isinstance(item.plannable, dict) else "Untitled"
    )
    due_str = _format_date_short(item.plannable_date) if item.plannable_date else "no due date"

    return f"  {course_name} | {title} ({item.plannable_type}) | Due: {due_str}{status_str}"


async def get_schedule(
    days: int = 7,
    course_id: int | None = None,
) -> str:
    """List upcoming calendar events (lectures, exams, events).

    Args:
        days: How many days ahead to look (default 7).
        course_id: Restrict to a single course. Defaults to all relevant active courses.
    """
    settings = get_settings()
    now = datetime.now(UTC)
    end_date = now + timedelta(days=max(days, 0))

    async with CanvasClient(settings=settings) as client:
        if course_id is not None:
            context_codes = [f"course_{course_id}"]
        else:
            context_codes = await _get_relevant_context_codes(client, now)

        if not context_codes:
            return "No relevant courses found."

        # Chunk context_codes to max 10 per request (Canvas limit)
        all_events: list[CalendarEvent] = []
        for i in range(0, len(context_codes), 10):
            chunk = context_codes[i : i + 10]
            raw_events = await client.list_calendar_events(
                context_codes=chunk,
                start_date=now,
                end_date=end_date,
                event_type="event",
            )
            for item in raw_events:
                if isinstance(item, dict):
                    all_events.append(CalendarEvent.model_validate(item))

    if not all_events:
        return f"No events scheduled in the next {days} days."

    # Sort by start_at
    all_events.sort(key=lambda e: e.start_at or _EPOCH)

    # Group by day
    day_groups: dict[str, list[CalendarEvent]] = {}
    for event in all_events[:_MAX_EVENTS]:
        if event.start_at:
            key = _day_group_key(event.start_at)
        else:
            key = "Unknown date"
        day_groups.setdefault(key, []).append(event)

    # Build course name lookup
    course_names: dict[int, str] = {}
    if course_id is None:
        async with CanvasClient(settings=settings) as client:
            courses = await client.list_courses(enrollment_state="active")
            for c in courses:
                cid = c.get("id")
                if isinstance(cid, int):
                    course_names[cid] = c.get("name", f"Course {cid}")

    lines = [f"Schedule (next {days} days):"]
    for day_key in sorted(day_groups.keys()):
        lines.append(f"\n{day_key}:")
        for event in day_groups[day_key]:
            course_id_from_ctx = _extract_course_id_from_context_code(event.context_code)
            course_name = course_names.get(
                course_id_from_ctx, f"Course {course_id_from_ctx or '?'}"
            )
            lines.append(_format_calendar_event(event, course_name))

    return "\n".join(lines)


async def get_todo(
    days: int = 7,
) -> str:
    """List planner to-do items (assignments, quizzes, discussions) not yet submitted/graded/excused.

    Args:
        days: How many days ahead to look (default 7).
    """
    settings = get_settings()
    now = datetime.now(UTC)
    end_date = now + timedelta(days=max(days, 0))

    async with CanvasClient(settings=settings) as client:
        context_codes = await _get_relevant_context_codes(client, now)
        if not context_codes:
            return "No relevant courses found."

        raw_items = await client.list_planner_items(
            start_date=now,
            end_date=end_date,
            context_codes=context_codes,
        )

    todo_items: list[PlannerItem] = []
    for item in raw_items:
        if isinstance(item, dict):
            todo_items.append(PlannerItem.model_validate(item))

    # Filter out submitted/graded/excused items
    filtered: list[PlannerItem] = []
    for item in todo_items:
        if isinstance(item.submissions, dict) and (
            item.submissions.get("submitted")
            or item.submissions.get("graded")
            or item.submissions.get("excused")
        ):
            continue
        filtered.append(item)

    if not filtered:
        return f"Nothing on your to-do list for the next {days} days."

    # Sort by plannable_date
    filtered.sort(key=lambda i: i.plannable_date or _EPOCH)

    # Build course name lookup
    course_names: dict[int, str] = {}
    async with CanvasClient(settings=settings) as client:
        courses = await client.list_courses(enrollment_state="active")
        for c in courses:
            cid = c.get("id")
            if isinstance(cid, int):
                course_names[cid] = c.get("name", f"Course {cid}")

    lines = [f"To-Do (next {days} days):"]
    for item in filtered[:_MAX_TODO_ITEMS]:
        course_name = course_names.get(item.course_id or 0, f"Course {item.course_id or '?'}")
        lines.append(_format_todo_item(item, course_name))

    return "\n".join(lines)


async def get_unread_counts() -> str:
    """Get unread conversation count and activity stream summary."""
    settings = get_settings()

    async with CanvasClient(settings=settings) as client:
        inbox_count = await client.get_unread_conversation_count()
        try:
            activity_summary_raw = await client.get_activity_summary()
        except CanvasAPIError:
            activity_summary_raw = []

    activity_items: list[ActivitySummaryItem] = []
    for item in activity_summary_raw:
        if isinstance(item, dict):
            activity_items.append(ActivitySummaryItem.model_validate(item))

    # Filter out zero-total types
    activity_items = [item for item in activity_items if (item.count or 0) > 0]

    lines = []
    if inbox_count > 0:
        lines.append(f"INBOX: {inbox_count} unread")
    else:
        lines.append("INBOX: 0 unread")

    if activity_items:
        parts = []
        for item in activity_items:
            unread = item.unread_count
            if isinstance(unread, str):
                try:
                    unread = int(unread)
                except ValueError:
                    unread = 0
            elif unread is None:
                unread = 0
            if unread > 0:
                parts.append(f"{item.type} {unread}/{item.count} unread")
        if parts:
            lines.append(" · ".join(parts))

    return "\n".join(lines)
