from functools import lru_cache
from urllib.parse import urlparse

from pydantic import field_validator
from pydantic_settings import BaseSettings, SettingsConfigDict


class Settings(BaseSettings):
    model_config = SettingsConfigDict(
        env_file=".env",
        env_file_encoding="utf-8",
        extra="ignore",
        case_sensitive=False,
    )

    canvas_base_url: str
    canvas_api_token: str
    canvas_cache_ttl_seconds: float = 300.0

    @field_validator("canvas_base_url")
    @classmethod
    def validate_base_url(cls, value: str) -> str:
        value = value.strip().rstrip("/")
        parsed = urlparse(value)
        if parsed.scheme not in {"http", "https"} or not parsed.netloc:
            raise ValueError("CANVAS_BASE_URL must be a valid http(s) URL")
        return value

    @field_validator("canvas_api_token")
    @classmethod
    def validate_api_token(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("CANVAS_API_TOKEN must not be empty")
        return value


@lru_cache
def get_settings() -> Settings:
    return Settings()
