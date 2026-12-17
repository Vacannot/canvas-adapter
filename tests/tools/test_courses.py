import httpx
import respx

from canvas_mcp.tools.courses import list_active_courses


@respx.mock
async def test_list_active_courses_formats_correctly(respx_mock):
    respx_mock.get("https://canvas.example.com/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "name": "Biology 101",
                    "course_code": "BIO101",
                    "workflow_state": "available",
                },
                {
                    "id": 2,
                    "name": "History 201",
                    "course_code": "HIS201",
                    "workflow_state": "available",
                },
            ],
        )
    )

    result = await list_active_courses()

    lines = result.splitlines()
    assert len(lines) == 2
    assert "Biology 101 (ID: 1) [BIO101] - available" in lines[0]
    assert "History 201 (ID: 2) [HIS201] - available" in lines[1]


@respx.mock
async def test_list_active_courses_empty(respx_mock):
    respx_mock.get("https://canvas.example.com/api/v1/courses").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await list_active_courses()

    assert result == "No active courses found."


@respx.mock
async def test_list_active_courses_without_course_code(respx_mock):
    respx_mock.get("https://canvas.example.com/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Math 101", "workflow_state": "available"}],
        )
    )

    result = await list_active_courses()

    assert "Math 101 (ID: 1)" in result
    assert "[" not in result  # no course_code


@respx.mock
async def test_list_active_courses_pagination(respx_mock):
    """Test that pagination is handled correctly."""
    page1 = httpx.Response(
        200,
        json=[{"id": 1, "name": "Course 1", "workflow_state": "available"}],
        headers={"Link": '<https://canvas.example.com/api/v1/courses?page=2>; rel="next"'},
    )
    page2 = httpx.Response(
        200,
        json=[{"id": 2, "name": "Course 2", "workflow_state": "available"}],
    )
    respx_mock.get("https://canvas.example.com/api/v1/courses").mock(side_effect=[page1, page2])

    result = await list_active_courses()

    assert "Course 1" in result
    assert "Course 2" in result
