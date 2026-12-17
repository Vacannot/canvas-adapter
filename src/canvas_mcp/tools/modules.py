import logging

from canvas_mcp.client import CanvasClient
from canvas_mcp.config import get_settings
from canvas_mcp.models import Module, ModuleItem

logger = logging.getLogger(__name__)


def _format_item(item: ModuleItem) -> str:
    label = item.type.capitalize() if item.type else "Item"
    line = f"  - {label}: {item.title}"
    link = item.html_url or item.page_url
    if link:
        line = f"{line} ({link})"
    return line


def _format_module(module: Module) -> str:
    line = f"- {module.name} (ID: {module.id})"
    if module.state:
        line = f"{line} - {module.state}"
    lines = [line]
    if module.items:
        lines.extend(_format_item(item) for item in module.items)
    return "\n".join(lines)


async def list_course_modules(course_id: int, include_items: bool = True) -> str:
    """List the modules (and optionally their items) for a Canvas course.

    Args:
        course_id: The Canvas course ID.
        include_items: Include module items such as assignments and pages.
    """
    settings = get_settings()
    async with CanvasClient(settings=settings) as client:
        raw_modules = await client.get_course_modules(course_id, include_items=include_items)

    modules = [Module.model_validate(item) for item in raw_modules]
    if not modules:
        return f"No modules found for course {course_id}."

    modules.sort(key=lambda item: (item.position is None, item.position or 0))
    return "\n".join(_format_module(module) for module in modules)
