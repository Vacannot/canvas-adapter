import logging
from datetime import UTC, datetime, timedelta

from canvas_mcp.client import CanvasClient
from canvas_mcp.config import get_settings
from canvas_mcp.models import Assignment, Course
from canvas_mcp.tools._courses import _course_label, get_relevant_courses

logger = logging.getLogger(__name__)

DEFAULT_UPCOMING_DAYS = 7
DEFAULT_MISSING_SINCE_DAYS = 60


def _ensure_utc(value: datetime | None) -> datetime | None:
    if value is None:
        return None
    if value.tzinfo is None:
        return value.replace(tzinfo=UTC)
    return value.astimezone(UTC)


def _format_datetime(value: datetime | None) -> str:
    moment = _ensure_utc(value)
    if moment is None:
        return "none"
    return moment.strftime("%Y-%m-%d %H:%M UTC")


def _format_points(value: float | None) -> str:
    if value is None:
        return "ungraded"
    return f"{value:g} pts"


def _due_sort_key(entry: tuple[Course, Assignment]) -> datetime:
    return _ensure_utc(entry[1].due_at) or datetime.max.replace(tzinfo=UTC)


async def _collect_assignments(
    bucket: str, now: datetime | None = None
) -> list[tuple[Course, Assignment]]:
    """Collect assignments from relevant courses only."""
    if now is None:
        now = datetime.now(UTC)
    settings = get_settings()
    entries: list[tuple[Course, Assignment]] = []
    async with CanvasClient(settings=settings) as client:
        courses = await get_relevant_courses(client, now)
        for course in courses:
            raw_assignments = await client.list_assignments(
                course.id, bucket=bucket, order_by="due_at"
            )
            for raw_assignment in raw_assignments:
                entries.append((course, Assignment.model_validate(raw_assignment)))
    return entries


def _format_entry(course: Course, assignment: Assignment) -> str:
    return (
        f"- {_course_label(course)} | {assignment.name} (ID: {assignment.id}) "
        f"- {_format_datetime(assignment.due_at)} - {_format_points(assignment.points_possible)}"
    )


async def get_upcoming_assignments(days: int = DEFAULT_UPCOMING_DAYS) -> str:
    """List assignments due within the next N days across relevant active courses."""
    now = datetime.now(UTC)
    horizon = now + timedelta(days=days)

    entries = [
        (course, assignment)
        for course, assignment in await _collect_assignments("upcoming", now)
        if (due := _ensure_utc(assignment.due_at)) is not None and now <= due <= horizon
    ]
    if not entries:
        return f"No upcoming assignments in the next {days} days."

    entries.sort(key=_due_sort_key)
    lines = [f"Upcoming assignments (next {days} days):", ""]
    lines.extend(_format_entry(course, assignment) for course, assignment in entries)
    return "\n".join(lines)


async def get_assignment_details(course_id: int, assignment_id: int) -> str:
    """Show the full details of a single assignment."""
    settings = get_settings()
    async with CanvasClient(settings=settings) as client:
        raw_assignment = await client.get_assignment(course_id, assignment_id)
    assignment = Assignment.model_validate(raw_assignment)

    lines = [
        f"{assignment.name} (ID: {assignment.id})",
        f"Course ID: {course_id}",
        f"Due: {_format_datetime(assignment.due_at)}",
        f"Points: {_format_points(assignment.points_possible)}",
    ]
    if assignment.unlock_at is not None:
        lines.append(f"Unlocks: {_format_datetime(assignment.unlock_at)}")
    if assignment.lock_at is not None:
        lines.append(f"Locks: {_format_datetime(assignment.lock_at)}")
    if assignment.submission_types:
        lines.append(f"Submission types: {', '.join(assignment.submission_types)}")
    if assignment.published is not None:
        lines.append(f"Published: {'yes' if assignment.published else 'no'}")
    if assignment.html_url:
        lines.append(f"URL: {assignment.html_url}")

    description = (assignment.description or "").strip()
    lines.extend(["", "Description:", description or "(none)"])
    return "\n".join(lines)


async def get_missing_submissions(since_days: int = DEFAULT_MISSING_SINCE_DAYS) -> str:
    """List past-due assignments that have not been submitted.

    Args:
        since_days: Only include assignments due within the last N days (default 60).
    """
    now = datetime.now(UTC)
    cutoff = now - timedelta(days=since_days)
    entries = [
        (course, assignment)
        for course, assignment in await _collect_assignments("unsubmitted", now)
        if (due := _ensure_utc(assignment.due_at)) is not None and cutoff <= due < now
    ]
    if not entries:
        return f"No missing submissions found in the last {since_days} days."

    entries.sort(key=_due_sort_key)
    lines = [f"Missing submissions (past due, not submitted, last {since_days} days):", ""]
    lines.extend(_format_entry(course, assignment) for course, assignment in entries)
    return "\n".join(lines)
