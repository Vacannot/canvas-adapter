import httpx
import respx

from canvas_mcp.tools.dashboard import get_dashboard


@respx.mock
async def test_get_dashboard_all_sections_present_in_order(respx_mock):
    """Test that all dashboard sections are present in the correct order."""
    # Mock courses (called multiple times)
    respx_mock.get("https://canvas.example.com/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "name": "Biology 101",
                    "course_code": "BIO101",
                    "concluded": False,
                    "end_at": None,
                },
                {
                    "id": 2,
                    "name": "History 201",
                    "course_code": "HIS201",
                    "concluded": False,
                    "end_at": None,
                },
            ],
        )
    )

    # Mock unread counts
    respx_mock.get("https://canvas.example.com/api/v1/conversations/unread_count").mock(
        return_value=httpx.Response(200, json={"unread_count": "3"})
    )
    respx_mock.get("https://canvas.example.com/api/v1/users/self/activity_stream/summary").mock(
        return_value=httpx.Response(
            200,
            json=[
                {"type": "Announcement", "count": 15, "unread_count": "3"},
                {"type": "Submission", "count": 14, "unread_count": 9},
            ],
        )
    )

    # Mock upcoming assignments (bucket=upcoming)
    respx_mock.get(
        "https://canvas.example.com/api/v1/courses/1/assignments", params={"bucket": "upcoming"}
    ).mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 101,
                    "name": "Lab Report",
                    "due_at": "2026-12-22T23:59:00Z",
                    "points_possible": 100.0,
                }
            ],
        )
    )
    respx_mock.get(
        "https://canvas.example.com/api/v1/courses/2/assignments", params={"bucket": "upcoming"}
    ).mock(return_value=httpx.Response(200, json=[]))

    # Mock missing submissions (bucket=unsubmitted)
    respx_mock.get(
        "https://canvas.example.com/api/v1/courses/1/assignments", params={"bucket": "unsubmitted"}
    ).mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 102,
                    "name": "Old Homework",
                    "due_at": "2026-12-10T23:59:00Z",
                    "points_possible": 50.0,
                }
            ],
        )
    )
    respx_mock.get(
        "https://canvas.example.com/api/v1/courses/2/assignments", params={"bucket": "unsubmitted"}
    ).mock(return_value=httpx.Response(200, json=[]))

    # Mock calendar events
    respx_mock.get("https://canvas.example.com/api/v1/calendar_events").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "title": "Lecture",
                    "start_at": "2026-12-21T10:00:00Z",
                    "end_at": "2026-12-21T12:00:00Z",
                    "all_day": False,
                    "location_name": "Room 101",
                    "context_code": "course_1",
                }
            ],
        )
    )

    # Mock planner items
    respx_mock.get("https://canvas.example.com/api/v1/planner/items").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "plannable_type": "assignment",
                    "plannable": {"title": "Reading Assignment"},
                    "plannable_date": "2026-12-22T23:59:00Z",
                    "course_id": 1,
                    "submissions": {"submitted": False, "graded": False, "excused": False},
                }
            ],
        )
    )

    # Mock enrollments (grades)
    respx_mock.get("https://canvas.example.com/api/v1/users/self/enrollments").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1001,
                    "course_id": 1,
                    "type": "StudentEnrollment",
                    "enrollment_state": "active",
                    "grades": {"current_score": 92.5, "current_grade": "A"},
                }
            ],
        )
    )

    # Mock recent feedback
    respx_mock.get("https://canvas.example.com/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "assignment_id": 101,
                    "course_id": 1,
                    "graded_at": "2026-12-18T10:00:00Z",
                    "score": 95.0,
                    "grade": "A",
                    "submission_comments": [
                        {
                            "author_name": "Prof. Smith",
                            "comment": "Great work!",
                            "created_at": "2026-12-18T10:00:00Z",
                        }
                    ],
                    "assignment": {
                        "id": 101,
                        "name": "Lab Report",
                        "points_possible": 100.0,
                    },
                }
            ],
        )
    )
    respx_mock.get("https://canvas.example.com/api/v1/courses/2/students/submissions").mock(
        return_value=httpx.Response(200, json=[])
    )

    # Mock recent announcements
    respx_mock.get("https://canvas.example.com/api/v1/announcements").mock(
        return_value=httpx.Response(
            200,
            json=[
                {
                    "id": 1,
                    "title": "Welcome",
                    "message": "Welcome to class!",
                    "posted_at": "2026-12-15T09:00:00Z",
                    "context_code": "course_1",
                    "author": {"display_name": "Prof. Smith"},
                }
            ],
        )
    )

    result = await get_dashboard(days=7)

    lines = result.splitlines()

    # Check all sections present in order
    section_headers = [
        "## Unread Counts",
        "## Upcoming Assignments",
        "## Missing Submissions",
        "## Schedule",
        "## To-Do",
        "## Grades",
        "## Recent Feedback",
        "## Recent Announcements",
    ]

    for header in section_headers:
        assert header in lines, f"Missing section: {header}"

    # Verify order
    indices = [lines.index(h) for h in section_headers]
    assert indices == sorted(indices), "Sections not in correct order"

    # Verify content
    assert "INBOX: 3 unread" in result
    assert "Announcement 3/15 unread" in result
    assert "Submission 9/14 unread" in result
    assert "Lab Report" in result
    assert "Old Homework" in result
    assert "Lecture" in result
    assert "Reading Assignment" in result
    assert "BIO101: 92.5%" in result
    assert "Great work!" in result
    assert "Welcome" in result


@respx.mock
async def test_get_dashboard_section_failure_shows_unavailable(respx_mock):
    """Test that a failing section shows '_unavailable: <error>_' but others still work."""
    # Mock courses (called multiple times)
    respx_mock.get("https://canvas.example.com/api/v1/courses").mock(
        return_value=httpx.Response(
            200,
            json=[{"id": 1, "name": "Biology 101", "concluded": False, "end_at": None}],
        )
    )

    # Mock unread counts (success)
    respx_mock.get("https://canvas.example.com/api/v1/conversations/unread_count").mock(
        return_value=httpx.Response(200, json={"unread_count": "0"})
    )
    respx_mock.get("https://canvas.example.com/api/v1/users/self/activity_stream/summary").mock(
        return_value=httpx.Response(200, json=[])
    )

    # Mock upcoming assignments (FAIL - 500 error) - this is for bucket=upcoming
    respx_mock.get(
        "https://canvas.example.com/api/v1/courses/1/assignments", params={"bucket": "upcoming"}
    ).mock(
        return_value=httpx.Response(500, json={"errors": [{"message": "Internal Server Error"}]})
    )

    # Mock missing submissions (success) - this is for bucket=unsubmitted
    respx_mock.get(
        "https://canvas.example.com/api/v1/courses/1/assignments", params={"bucket": "unsubmitted"}
    ).mock(return_value=httpx.Response(200, json=[]))

    # Mock calendar events (success)
    respx_mock.get("https://canvas.example.com/api/v1/calendar_events").mock(
        return_value=httpx.Response(200, json=[])
    )

    # Mock planner items (success)
    respx_mock.get("https://canvas.example.com/api/v1/planner/items").mock(
        return_value=httpx.Response(200, json=[])
    )

    # Mock enrollments (success)
    respx_mock.get("https://canvas.example.com/api/v1/users/self/enrollments").mock(
        return_value=httpx.Response(200, json=[])
    )

    # Mock recent feedback (success)
    respx_mock.get("https://canvas.example.com/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(200, json=[])
    )

    # Mock recent announcements (success)
    respx_mock.get("https://canvas.example.com/api/v1/announcements").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await get_dashboard(days=7)

    # Check that the failing section shows unavailable
    assert "## Upcoming Assignments" in result
    assert "_unavailable:" in result
    assert "Internal Server Error" in result

    # Check that other sections still work
    assert "## Unread Counts" in result
    assert "INBOX: 0 unread" in result
    assert "## Missing Submissions" in result
    assert "No missing submissions found" in result
    assert "## Schedule" in result
    assert "No events scheduled" in result
    assert "## To-Do" in result
    assert "Nothing on your to-do list" in result
    assert "## Grades" in result
    assert "No grades published yet" in result
    assert "## Recent Feedback" in result
    assert "No new feedback" in result
    assert "## Recent Announcements" in result
    assert "No recent announcements found" in result


@respx.mock
async def test_get_dashboard_default_days(respx_mock):
    """Test that default days parameter works."""
    respx_mock.get("https://canvas.example.com/api/v1/courses").mock(
        return_value=httpx.Response(
            200, json=[{"id": 1, "name": "Biology 101", "concluded": False, "end_at": None}]
        )
    )
    respx_mock.get("https://canvas.example.com/api/v1/conversations/unread_count").mock(
        return_value=httpx.Response(200, json={"unread_count": "0"})
    )
    respx_mock.get("https://canvas.example.com/api/v1/users/self/activity_stream/summary").mock(
        return_value=httpx.Response(200, json=[])
    )
    # Assignments calls (upcoming + missing) - differentiate by bucket param
    respx_mock.get(
        "https://canvas.example.com/api/v1/courses/1/assignments", params={"bucket": "upcoming"}
    ).mock(return_value=httpx.Response(200, json=[]))
    respx_mock.get(
        "https://canvas.example.com/api/v1/courses/1/assignments", params={"bucket": "unsubmitted"}
    ).mock(return_value=httpx.Response(200, json=[]))
    # Calendar events
    respx_mock.get("https://canvas.example.com/api/v1/calendar_events").mock(
        return_value=httpx.Response(200, json=[])
    )
    # Planner items
    respx_mock.get("https://canvas.example.com/api/v1/planner/items").mock(
        return_value=httpx.Response(200, json=[])
    )
    # Enrollments
    respx_mock.get("https://canvas.example.com/api/v1/users/self/enrollments").mock(
        return_value=httpx.Response(200, json=[])
    )
    # Feedback
    respx_mock.get("https://canvas.example.com/api/v1/courses/1/students/submissions").mock(
        return_value=httpx.Response(200, json=[])
    )
    # Announcements
    respx_mock.get("https://canvas.example.com/api/v1/announcements").mock(
        return_value=httpx.Response(200, json=[])
    )

    result = await get_dashboard()  # default days=7

    assert "No upcoming assignments in the next 7 days" in result
    assert "No events scheduled in the next 7 days" in result
    assert "Nothing on your to-do list for the next 7 days" in result
