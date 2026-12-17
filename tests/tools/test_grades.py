from datetime import UTC, datetime, timedelta

import httpx
import pytest
import respx

from canvas_mcp.config import get_settings
from canvas_mcp.tools.grades import (
    get_grades,
    get_recent_feedback,
)

BASE_URL = "https://canvas.example.com"
TOKEN = "test-secret-token"


@pytest.fixture(autouse=True)
def canvas_env(monkeypatch):
    monkeypatch.setenv("CANVAS_BASE_URL", BASE_URL)
    monkeypatch.setenv("CANVAS_API_TOKEN", TOKEN)
    get_settings.cache_clear()
    yield
    get_settings.cache_clear()


def _iso(delta: timedelta) -> str:
    return (datetime.now(UTC) + delta).isoformat()


def _enrollment(
    course_id: int, current_score: float | None = None, current_grade: str | None = None, **extra
) -> dict:
    payload = {
        "id": 1000 + course_id,
        "course_id": course_id,
        "type": "StudentEnrollment",
        "enrollment_state": "active",
        "grades": {},
        **extra,
    }
    if current_score is not None:
        payload["grades"]["current_score"] = current_score
    if current_grade is not None:
        payload["grades"]["current_grade"] = current_grade
    return payload


def _submission(
    assignment_id: int,
    course_id: int,
    graded_at: str | None = None,
    score: float | None = None,
    grade: str | None = None,
    submission_comments: list[dict] | None = None,
    **extra,
) -> dict:
    return {
        "assignment_id": assignment_id,
        "course_id": course_id,
        "graded_at": graded_at,
        "score": score,
        "grade": grade,
        "submission_comments": submission_comments or [],
        **extra,
    }


def _assignment(
    assignment_id: int, name: str, points_possible: float | None = None, **extra
) -> dict:
    return {
        "id": assignment_id,
        "name": name,
        "points_possible": points_possible,
        **extra,
    }


@respx.mock
async def test_get_grades_formats_correctly_and_skips_concluded():
    respx.get(f"{BASE_URL}/api/v1/users/self/enrollments").mock(
        return_value=httpx.Response(
            200,
            json=[
                _enrollment(1, current_score=92.5, current_grade="A"),
                _enrollment(2, current_score=78.0, current_grade="C"),
                _enrollment(3, current_score=55.0),
            ],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "name": "Biology 101",
                    "concluded": False,
                    "end_at": _iso(timedelta(days=30)),
                },
                {
                    "id": 2,
                    "name": "History 201",
                    "concluded": True,
                    "end_at": _iso(timedelta(days=-10)),
                },
                {"id": 3, "name": "Chemistry 301", "concluded": False, "end_at": None},
            ],
        )
    )

    result = await get_grades()

    lines = result.splitlines()
    assert lines[0] == "GRADES"
    assert lines[1] == ""
    assert "Biology 101: 92.5% (Grade: A)" in lines[2]
    assert "Chemistry 301: 55.0%" in lines[3]
    assert "History 201" not in result  # concluded
    assert len(lines) == 4


@respx.mock
async def test_get_grades_filters_by_course_id():
    respx.get(f"{BASE_URL}/api/v1/users/self/enrollments").mock(
        return_value=httpx.Response(
            200,
            json=[_enrollment(1, current_score=88.0), _enrollment(2, current_score=77.0)],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {"id": 1, "name": "Biology 101", "concluded": False, "end_at": None},
                {"id": 2, "name": "History 201", "concluded": False, "end_at": None},
            ],
        )
    )

    result = await get_grades(course_id=1)

    assert "Biology 101: 88.0%" in result
    assert "History 201" not in result


@respx.mock
async def test_get_grades_course_not_found():
    respx.get(f"{BASE_URL}/api/v1/users/self/enrollments").mock(
        return_value=httpx.Response(200, json=[_enrollment(1, current_score=90.0)])
    )
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Biology 101", "concluded": False, "end_at": None}],
        )
    )

    result = await get_grades(course_id=999)

    assert result == "Course 999 not found or not active."


@respx.mock
async def test_get_grades_empty():
    respx.get(f"{BASE_URL}/api/v1/users/self/enrollments").mock(
        return_value=httpx.Response(200, json=[_enrollment(1)])
    )
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Biology 101", "concluded": False, "end_at": None}],
        )
    )

    result = await get_grades()

    assert "No grades published yet." == result or "ungraded" in result


@respx.mock
async def test_get_recent_feedback_sorts_newest_first_with_comment_truncation():
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "name": "Biology 101",
                    "concluded": False,
                    "end_at": _iso(timedelta(days=30)),
                },
                {
                    "id": 2,
                    "name": "History 201",
                    "concluded": False,
                    "end_at": _iso(timedelta(days=30)),
                },
            ],
        )
    )
    bio_route = respx.get(f"{BASE_URL}/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(
            200,
            json=[
                _submission(
                    101,
                    1,
                    graded_at=_iso(timedelta(days=-2)),
                    score=95.0,
                    grade="A",
                    submission_comments=[
                        {
                            "author_name": "Prof. Smith",
                            "comment": "Excellent work on this lab report. The analysis was thorough and well-written.",
                            "created_at": _iso(timedelta(days=-2)),
                        }
                    ],
                    assignment=_assignment(101, "Lab Report", points_possible=100.0),
                ),
                _submission(
                    102,
                    1,
                    graded_at=_iso(timedelta(days=-5)),
                    score=80.0,
                    submission_comments=[],
                    assignment=_assignment(102, "Quiz", points_possible=50.0),
                ),
            ],
        )
    )
    hist_route = respx.get(f"{BASE_URL}/api/v1/courses/2/students/submissions").mock(
        return_value=httpx.Response(
            200,
            json=[
                _submission(
                    201,
                    2,
                    graded_at=_iso(timedelta(days=-1)),
                    score=88.0,
                    grade="B+",
                    submission_comments=[
                        {
                            "author_name": "Dr. Jones",
                            "comment": "Good essay, but the conclusion needs more evidence.",
                            "created_at": _iso(timedelta(days=-1)),
                        }
                    ],
                    assignment=_assignment(201, "Essay", points_possible=100.0),
                ),
            ],
        )
    )

    result = await get_recent_feedback(days=7, limit=10)

    lines = result.splitlines()
    assert lines[0] == "RECENT FEEDBACK (last 7 days)"
    assert lines[1] == ""
    # History (graded -1 day) should come before Biology (graded -2 days)
    assert "History 201" in lines[2]
    assert "88 / 100" in lines[2]  # score format
    assert "B+" in lines[2]
    assert "Good essay" in lines[2]
    # Biology first submission
    assert "Biology 101" in lines[3]
    assert "95 / 100" in lines[3]
    assert "Excellent work" in lines[3]
    # Biology second submission (no comments)
    assert "80 / 50" in lines[4]
    assert bio_route.call_count == 1
    assert hist_route.call_count == 1


@respx.mock
async def test_get_recent_feedback_comment_truncation():
    long_comment = "A" * 400
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Biology 101", "concluded": False, "end_at": None}],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(
            200,
            json=[
                _submission(
                    101,
                    1,
                    graded_at=_iso(timedelta(days=-1)),
                    score=90.0,
                    submission_comments=[
                        {
                            "author_name": "Prof.",
                            "comment": long_comment,
                            "created_at": _iso(timedelta(days=-1)),
                        }
                    ],
                )
            ],
        )
    )

    result = await get_recent_feedback(days=7, limit=5)

    assert "A" * 299 + "…" in result
    assert len([line for line in result.splitlines() if "A" * 299 in line]) == 1


@respx.mock
async def test_get_recent_feedback_empty():
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Biology 101", "concluded": False, "end_at": None}],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await get_recent_feedback(days=14)

    assert result == "No new feedback."


@respx.mock
async def test_get_recent_feedback_course_404_skipped():
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {"id": 1, "name": "Biology 101", "concluded": False, "end_at": None},
                {"id": 2, "name": "History 201", "concluded": False, "end_at": None},
            ],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(404, json={"errors": [{"message": "Not found"}]})
    )
    respx.get(f"{BASE_URL}/api/v1/courses/2/students/submissions").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await get_recent_feedback(days=7)

    assert result == "No new feedback."


@respx.mock
async def test_get_recent_feedback_filters_by_course_id():
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {"id": 1, "name": "Biology 101", "concluded": False, "end_at": None},
                {"id": 2, "name": "History 201", "concluded": False, "end_at": None},
            ],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(
            200,
            json=[_submission(101, 1, graded_at=_iso(timedelta(days=-1)), score=90.0)],
        )
    )

    result = await get_recent_feedback(days=7, course_id=1)

    assert "Biology 101" in result
    assert "History 201" not in result


@respx.mock
async def test_get_grades_deduplicates_by_course_id():
    """Two enrollments for same course should produce only one line."""
    respx.get(f"{BASE_URL}/api/v1/users/self/enrollments").mock(
        return_value=httpx.Response(
            200,
            json=[
                _enrollment(1, current_score=100.0),
                _enrollment(1, current_score=95.0),  # duplicate course_id
            ],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Electrical Engineering", "concluded": False, "end_at": None}],
        )
    )

    result = await get_grades()

    lines = result.splitlines()
    assert lines[0] == "GRADES"
    assert lines[1] == ""
    # Should only have one line for the course
    assert len(lines) == 3
    assert "Electrical Engineering: 100.0%" in lines[2]


@respx.mock
async def test_get_grades_uses_course_code_label():
    """When course_code is present, use it as the label."""
    respx.get(f"{BASE_URL}/api/v1/users/self/enrollments").mock(
        return_value=httpx.Response(
            200,
            json=[_enrollment(1, current_score=85.0)],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "name": "Very Long Course Name That Exceeds One Hundred Characters And Should Not Be Used As Label",
                    "course_code": "CS101",
                    "concluded": False,
                    "end_at": None,
                }
            ],
        )
    )

    result = await get_grades()

    assert "CS101: 85.0%" in result
    assert "Very Long Course Name" not in result


@respx.mock
async def test_get_recent_feedback_uses_course_code_label():
    """get_recent_feedback should also use course_code when present."""
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "name": "Very Long Course Name That Exceeds One Hundred Characters",
                    "course_code": "EE201",
                    "concluded": False,
                    "end_at": _iso(timedelta(days=30)),
                }
            ],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(
            200,
            json=[
                _submission(
                    101,
                    1,
                    graded_at=_iso(timedelta(days=-1)),
                    score=90.0,
                    grade="A",
                    assignment=_assignment(101, "Lab", points_possible=100.0),
                )
            ],
        )
    )

    result = await get_recent_feedback(days=7)

    assert "EE201 | Lab" in result
    assert "Very Long Course Name" not in result


@respx.mock
async def test_get_recent_feedback_omits_redundant_grade():
    """When grade equals formatted score (e.g., '1 / 1 (1)'), omit the grade suffix."""
    respx.get(f"{BASE_URL}/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Test Course", "concluded": False, "end_at": None}],
        )
    )
    respx.get(f"{BASE_URL}/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(
            200,
            json=[
                _submission(
                    101,
                    1,
                    graded_at=_iso(timedelta(days=-1)),
                    score=1.0,
                    grade="1",  # same as formatted score "1 / 1"
                    assignment=_assignment(101, "Quiz", points_possible=1.0),
                ),
                _submission(
                    102,
                    1,
                    graded_at=_iso(timedelta(days=-2)),
                    score=95.0,
                    grade="A",  # letter grade should be shown
                    assignment=_assignment(102, "Essay", points_possible=100.0),
                ),
                _submission(
                    103,
                    1,
                    graded_at=_iso(timedelta(days=-3)),
                    score=1.0,
                    grade="complete",  # pass/fail should be shown
                    assignment=_assignment(103, "HW", points_possible=1.0),
                ),
            ],
        )
    )

    result = await get_recent_feedback(days=7)

    lines = result.splitlines()
    # First submission: grade "1" equals score "1 / 1" -> omit
    assert "1 / 1 (graded" in lines[2]
    assert "(1)" not in lines[2]  # no redundant grade
    # Second submission: letter grade "A" differs -> keep
    assert "95 / 100 (A)" in lines[3]
    # Third submission: "complete" differs from "1 / 1" -> keep
    assert "1 / 1 (complete)" in lines[4]
