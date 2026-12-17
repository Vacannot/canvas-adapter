import logging
from datetime import datetime

from canvas_mcp.client import CanvasClient
from canvas_mcp.models import Course

logger = logging.getLogger(__name__)


def _is_course_relevant(course: Course, now: datetime) -> bool:
    """Check if a course is relevant (not concluded and not ended)."""
    if course.concluded:
        return False
    return not (course.end_at and course.end_at < now)


def _course_label(course: Course) -> str:
    """Get a short label for a course (course_code or name)."""
    return course.course_code or course.name


async def get_relevant_courses(client: CanvasClient, now: datetime) -> list[Course]:
    """Get all relevant (active, non-concluded, not ended) courses."""
    raw_courses = await client.list_courses(enrollment_state="active", include=["concluded"])
    courses = [Course.model_validate(c) for c in raw_courses]
    return [c for c in courses if _is_course_relevant(c, now)]
