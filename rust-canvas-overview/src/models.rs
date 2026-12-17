use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};

/// Canvas sends `null` for some boolean flags (e.g. `submission.excused`); treat it as `false`.
fn null_as_false<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(Option::<bool>::deserialize(deserializer)?.unwrap_or(false))
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Course {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub course_code: Option<String>,
    #[serde(default, deserialize_with = "null_as_false")]
    pub concluded: bool,
    #[serde(default)]
    pub end_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Submission {
    #[serde(default)]
    pub workflow_state: Option<String>,
    #[serde(default)]
    pub submitted_at: Option<DateTime<Utc>>,
    #[serde(default, deserialize_with = "null_as_false")]
    pub missing: bool,
    #[serde(default, deserialize_with = "null_as_false")]
    pub late: bool,
    #[serde(default, deserialize_with = "null_as_false")]
    pub excused: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Assignment {
    pub id: i64,
    #[serde(default)]
    pub course_id: i64,
    pub name: String,
    #[serde(default)]
    pub due_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub points_possible: Option<f64>,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub submission: Option<Submission>,
    #[serde(default)]
    pub submission_types: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_boolean_flags_deserialize_as_false() {
        let assignment: Assignment = serde_json::from_value(serde_json::json!({
            "id": 1,
            "name": "Lab 1",
            "submission": {
                "workflow_state": "unsubmitted",
                "submitted_at": null,
                "missing": null,
                "late": null,
                "excused": null
            }
        }))
        .expect("null flags must not fail decoding");
        let submission = assignment.submission.expect("submission");
        assert!(!submission.excused && !submission.missing && !submission.late);

        let course: Course =
            serde_json::from_value(serde_json::json!({"id": 2, "name": "X", "concluded": null}))
                .expect("null concluded must not fail decoding");
        assert!(!course.concluded);
    }
}
