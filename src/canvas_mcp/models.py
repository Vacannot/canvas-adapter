from datetime import datetime
from typing import Any

from markdownify import markdownify
from pydantic import BaseModel, ConfigDict, Field, field_validator


def html_to_markdown(html: str | None) -> str:
    if not html or not html.strip():
        return ""
    markdown = markdownify(
        html,
        heading_style="ATX",
        bullets="-",
        strip=["script", "style"],
    )
    lines = [line.rstrip() for line in markdown.splitlines()]
    cleaned = "\n".join(lines)
    while "\n\n\n" in cleaned:
        cleaned = cleaned.replace("\n\n\n", "\n\n")
    return cleaned.strip()


class Course(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: int
    name: str
    course_code: str | None = None
    workflow_state: str | None = None
    enrollment_state: str | None = None
    html_url: str | None = None
    start_at: datetime | None = None
    end_at: datetime | None = None
    concluded: bool | None = None

    @property
    def is_active(self) -> bool:
        if self.enrollment_state:
            return self.enrollment_state == "active"
        return self.workflow_state == "available"


class AnnouncementAuthor(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: int | None = None
    display_name: str | None = None


class Announcement(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: int
    title: str
    message: str | None = None
    posted_at: datetime | None = None
    html_url: str | None = None
    context_code: str | None = None
    course_id: int | None = None
    author: AnnouncementAuthor | None = None
    read_state: str | None = None

    @field_validator("message", mode="before")
    @classmethod
    def clean_message(cls, value: Any) -> str | None:
        if value is None:
            return None
        return html_to_markdown(str(value))


class ModuleItem(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: int
    title: str
    type: str | None = None
    html_url: str | None = None
    page_url: str | None = None
    content_id: int | None = None
    url: str | None = None


class Module(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: int
    name: str
    position: int | None = None
    state: str | None = None
    unlock_at: datetime | None = None
    items: list[ModuleItem] = Field(default_factory=list)


class Assignment(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: int
    course_id: int | None = None
    name: str
    description: str | None = None
    due_at: datetime | None = None
    unlock_at: datetime | None = None
    lock_at: datetime | None = None
    points_possible: float | None = None
    html_url: str | None = None
    published: bool | None = None
    submission_types: list[str] = Field(default_factory=list)

    @field_validator("description", mode="before")
    @classmethod
    def clean_description(cls, value: Any) -> str | None:
        if value is None:
            return None
        return html_to_markdown(str(value))


# Phase 2 "at a glance" models (Worker F)
class CalendarEvent(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: int
    title: str
    start_at: datetime | None = None
    end_at: datetime | None = None
    all_day: bool = False
    location_name: str | None = None
    context_code: str | None = None
    html_url: str | None = None


class PlannerItem(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: int
    plannable_type: str
    plannable: dict[str, Any] | None = None
    plannable_date: datetime | None = None
    course_id: int | None = None
    html_url: str | None = None
    submissions: dict[str, Any] | bool = False


class ActivitySummaryItem(BaseModel):
    model_config = ConfigDict(extra="ignore")

    type: str
    count: int
    unread_count: int | str | None = None


# --- Phase 2: Grades & Feedback models (Worker E) ---


class Grades(BaseModel):
    model_config = ConfigDict(extra="ignore")

    current_score: float | None = None
    current_grade: str | None = None
    final_score: float | None = None
    final_grade: str | None = None


class Enrollment(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: int | None = None
    course_id: int
    type: str
    enrollment_state: str
    grades: Grades | None = None


class SubmissionComment(BaseModel):
    model_config = ConfigDict(extra="ignore")

    author_name: str | None = None
    comment: str | None = None
    created_at: datetime | None = None

    @field_validator("comment", mode="before")
    @classmethod
    def clean_comment(cls, value: Any) -> str | None:
        if value is None:
            return None
        return html_to_markdown(str(value))


class Submission(BaseModel):
    model_config = ConfigDict(extra="ignore")

    assignment_id: int
    course_id: int | None = None
    score: float | None = None
    grade: str | None = None
    graded_at: datetime | None = None
    submitted_at: datetime | None = None
    late: bool | None = None
    missing: bool | None = None
    excused: bool | None = None
    workflow_state: str | None = None
    assignment: Assignment | None = None
    submission_comments: list[SubmissionComment] = Field(default_factory=list)
