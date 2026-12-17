import logging
import sys

from mcp.server import MCPServer

from canvas_mcp.config import get_settings
from canvas_mcp.tools.courses import list_active_courses

logging.basicConfig(
    level=logging.INFO,
    stream=sys.stderr,
    format="%(asctime)s %(levelname)s %(name)s: %(message)s",
)

mcp = MCPServer("canvas-mcp")
mcp.add_tool(list_active_courses)


def main() -> None:
    get_settings()
    mcp.run(transport="stdio")


if __name__ == "__main__":
    main()
