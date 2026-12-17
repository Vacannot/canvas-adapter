import logging
from datetime import UTC, datetime, timedelta

from canvas_mcp.client import CanvasClient, CanvasError
from canvas_mcp.config import get_settings
from canvas_mcp.models import Course, Enrollment, Submission

logger = logging.getLogger(__name__)

DEFAULT_RECENT_FEEDBACK_DAYS = 14
DEFAULT_FEEDBACK_LIMIT = 15
MAX_COMMENT_LENGTH = 300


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


def _format_score(score: float | None, points_possible: float | None) -> str:
    if score is None:
        return "ungraded"
    if points_possible is None:
        return f"{score:g}"
    return f"{score:g} / {points_possible:g}"


def _truncate(text: str | None, max_len: int) -> str:
    if not text:
        return ""
    text = text.strip()
    if len(text) <= max_len:
        return text
    return text[: max_len - 1] + "…"


def _is_course_relevant(course: Course, now: datetime) -> bool:
    if course.concluded:
        return False
    return not (course.end_at and course.end_at < now)


def _course_label(course: Course) -> str:
    return course.course_code or course.name


async def _get_relevant_courses(client: CanvasClient, now: datetime) -> list[Course]:
    raw_courses = await client.list_courses(enrollment_state="active", include=["concluded"])
    courses = [Course.model_validate(c) for c in raw_courses]
    return [c for c in courses if _is_course_relevant(c, now)]


async def get_grades(course_id: int | None = None) -> str:
    """Show current grades across active, non-concluded courses."""
    settings = get_settings()
    now = datetime.now(UTC)
    async with CanvasClient(settings=settings) as client:
        enrollments_raw = await client.list_enrollments(
            types=["StudentEnrollment"], states=["active"]
        )
        courses = await _get_relevant_courses(client, now)
        course_map = {c.id: c for c in courses}

        if course_id is not None:
            if course_id not in course_map:
                return f"Course {course_id} not found or not active."
            course_map = {course_id: course_map[course_id]}

        lines: list[str] = ["GRADES", ""]
        found = False
        seen_courses: set[int] = set()
        for enrollment_raw in enrollments_raw:
            enrollment = Enrollment.model_validate(enrollment_raw)
            cid = enrollment.course_id
            if cid not in course_map:
                continue
            if cid in seen_courses:
                continue
            if enrollment.grades is None:
                continue
            g = enrollment.grades
            score = g.current_score
            grade = g.current_grade or g.final_grade
            # Only show if there's actual grade data (score or letter grade)
            if score is None and grade is None:
                continue
            course = course_map[cid]
            label = _course_label(course)
            if score is None:
                line = f"- {label}: ungraded"
            else:
                line = f"- {label}: {score:.1f}%"
            if grade:
                line += f" (Grade: {grade})"
            lines.append(line)
            seen_courses.add(cid)
            found = True

        if not found:
            return "No grades published yet."
        return "\n".join(lines)


async def get_recent_feedback(
    days: int = DEFAULT_RECENT_FEEDBACK_DAYS,
    course_id: int | None = None,
    limit: int = DEFAULT_FEEDBACK_LIMIT,
) -> str:
    """Show recently graded submissions with teacher comments."""
    settings = get_settings()
    now = datetime.now(UTC)
    graded_since = now - timedelta(days=days)
    async with CanvasClient(settings=settings) as client:
        courses = await _get_relevant_courses(client, now)
        if course_id is not None:
            courses = [c for c in courses if c.id == course_id]
            if not courses:
                return f"Course {course_id} not found or not active."

        all_feedback: list[tuple[Course, Submission]] = []
        for course in courses:
            try:
                raw_submissions = await client.list_my_submissions(
                    course.id, graded_since=graded_since
                )
            except CanvasError as e:
                logger.warning("Failed to fetch submissions for course %s: %s", course.id, e)
                continue
            for raw in raw_submissions:
                sub = Submission.model_validate(raw)
                if sub.graded_at is not None:
                    all_feedback.append((course, sub))

        if not all_feedback:
            return "No new feedback."

        all_feedback.sort(
            key=lambda x: _ensure_utc(x[1].graded_at) or datetime.min.replace(tzinfo=UTC),
            reverse=True,
        )
        all_feedback = all_feedback[:limit]

        lines = [f"RECENT FEEDBACK (last {days} days)", ""]
        for course, sub in all_feedback:
            assignment_name = (
                sub.assignment.name if sub.assignment else f"Assignment {sub.assignment_id}"
            )
            points = sub.assignment.points_possible if sub.assignment else None
            score_str = _format_score(sub.score, points)
            graded_str = _format_datetime(sub.graded_at)
            # Omit grade suffix when it equals just the score value (e.g., grade "1" for score "1 / 1")
            grade_str = ""
            if sub.grade:
                score_only = f"{sub.score:g}" if sub.score is not None else ""
                if sub.grade != score_only:
                    grade_str = f" ({sub.grade})"
            comment_str = ""
            if sub.submission_comments:
                latest = sub.submission_comments[-1]
                comment_str = f" — {_truncate(latest.comment, MAX_COMMENT_LENGTH)}"
            lines.append(
                f"- {_course_label(course)} | {assignment_name}: {score_str}{grade_str} (graded {graded_str}){comment_str}"
            )
        return "\n".join(lines)
