import logging
import sys

from mcp.server import MCPServer

from canvas_mcp.config import get_settings
from canvas_mcp.tools.announcements import get_recent_announcements
from canvas_mcp.tools.assignments import (
    get_assignment_details,
    get_missing_submissions,
    get_upcoming_assignments,
)
from canvas_mcp.tools.courses import list_active_courses
from canvas_mcp.tools.dashboard import get_dashboard
from canvas_mcp.tools.grades import get_grades, get_recent_feedback
from canvas_mcp.tools.modules import list_course_modules
from canvas_mcp.tools.schedule import get_schedule, get_todo, get_unread_counts

logging.basicConfig(
    level=logging.INFO,
    stream=sys.stderr,
    format="%(asctime)s %(levelname)s %(name)s: %(message)s",
)

mcp = MCPServer("canvas-mcp")
mcp.add_tool(list_active_courses)
mcp.add_tool(get_upcoming_assignments)
mcp.add_tool(get_assignment_details)
mcp.add_tool(get_missing_submissions)
mcp.add_tool(get_recent_announcements)
mcp.add_tool(list_course_modules)
mcp.add_tool(get_grades)
mcp.add_tool(get_recent_feedback)
mcp.add_tool(get_schedule)
mcp.add_tool(get_todo)
mcp.add_tool(get_unread_counts)
mcp.add_tool(get_dashboard)


def main() -> None:
    get_settings()
    mcp.run(transport="stdio")


if __name__ == "__main__":
    main()
