import asyncio
import logging

from canvas_mcp.tools.announcements import get_recent_announcements
from canvas_mcp.tools.assignments import (
    get_missing_submissions,
    get_upcoming_assignments,
)
from canvas_mcp.tools.grades import get_grades, get_recent_feedback
from canvas_mcp.tools.schedule import get_schedule, get_todo, get_unread_counts

logger = logging.getLogger(__name__)


async def get_dashboard(days: int = 7) -> str:
    """Generate a comprehensive dashboard combining all key Canvas information.

    Args:
        days: How many days ahead to look for schedule and to-do items (default 7).
    """
    sections = [
        ("Unread Counts", get_unread_counts()),
        ("Upcoming Assignments", get_upcoming_assignments(days=days)),
        ("Missing Submissions", get_missing_submissions()),
        ("Schedule", get_schedule(days=days)),
        ("To-Do", get_todo(days=days)),
        ("Grades", get_grades()),
        ("Recent Feedback", get_recent_feedback(days=days)),
        ("Recent Announcements", get_recent_announcements(days=days, compact=True)),
    ]

    results = await asyncio.gather(*[coro for _, coro in sections], return_exceptions=True)

    lines = []
    for (title, _), result in zip(sections, results):
        lines.append(f"## {title}")
        if isinstance(result, Exception):
            logger.warning("Dashboard section %s failed: %s", title, result)
            lines.append(f"_unavailable: {str(result)[:100]}_")
        else:
            lines.append(result)
        lines.append("")

    return "\n".join(lines).strip()
