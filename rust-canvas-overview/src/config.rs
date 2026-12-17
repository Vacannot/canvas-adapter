use crate::error::ConfigError;

#[derive(Debug, Clone)]
pub struct Config {
    pub base_url: String,
    pub api_token: String,
}

pub fn load_config() -> Result<Config, ConfigError> {
    // Load `.env` from the current directory or its ancestors. Existing real
    // environment variables take precedence, so a missing file is not fatal.
    let _ = dotenvy::dotenv();

    let base_url = read_var("CANVAS_BASE_URL")?;
    let api_token = read_var("CANVAS_API_TOKEN")?;

    validate_base_url(&base_url)?;

    Ok(Config {
        base_url: base_url.trim_end_matches('/').to_string(),
        api_token,
    })
}

fn read_var(name: &str) -> Result<String, ConfigError> {
    match std::env::var(name) {
        Ok(value) => {
            let trimmed = value.trim().to_string();
            if trimmed.is_empty() {
                Err(ConfigError::MissingVar(name.to_string()))
            } else {
                Ok(trimmed)
            }
        }
        Err(_) => Err(ConfigError::MissingVar(name.to_string())),
    }
}

fn validate_base_url(base_url: &str) -> Result<(), ConfigError> {
    let url = reqwest::Url::parse(base_url)
        .map_err(|e| ConfigError::Invalid(format!("CANVAS_BASE_URL is not a valid URL: {e}")))?;

    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(ConfigError::Invalid(format!(
            "CANVAS_BASE_URL must use http or https (got '{scheme}')"
        )));
    }

    match url.host_str() {
        Some(host) if !host.is_empty() => Ok(()),
        _ => Err(ConfigError::Invalid(
            "CANVAS_BASE_URL must include a host".to_string(),
        )),
    }
}
