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

    @property
    def is_active(self) -> bool:
        if self.enrollment_state:
            return self.enrollment_state == "active"
        return self.workflow_state == "available"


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
