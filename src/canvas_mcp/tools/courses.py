import logging

from canvas_mcp.client import CanvasClient
from canvas_mcp.config import get_settings
from canvas_mcp.models import Course

logger = logging.getLogger(__name__)


def _format_course(course: Course) -> str:
    line = f"- {course.name} (ID: {course.id})"
    if course.course_code:
        line = f"{line} [{course.course_code}]"
    if course.workflow_state:
        line = f"{line} - {course.workflow_state}"
    return line


async def list_active_courses() -> str:
    """List the user's active Canvas courses."""
    settings = get_settings()
    async with CanvasClient(settings=settings) as client:
        raw_courses = await client.list_courses(enrollment_state="active")
    courses = [Course.model_validate(course) for course in raw_courses]
    if not courses:
        return "No active courses found."
    return "\n".join(_format_course(course) for course in courses)
