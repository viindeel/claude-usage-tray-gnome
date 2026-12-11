//! Real percentages from the OAuth endpoint of Claude Code (undocumented).
//! The token is never printed or included in error messages.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const TIMEOUT: Duration = Duration::from_secs(10);
/// Wait after the first 429; each consecutive 429 doubles it up to the maximum.
const RATE_LIMIT_BASE: Duration = Duration::from_secs(300);
const RATE_LIMIT_MAX: Duration = Duration::from_secs(3600);
/// Do not retry the usage endpoint every refresh after 401/403 (token invalid/expired).
const AUTH_BACKOFF: Duration = Duration::from_secs(1800);

/// Wait after `consecutivos` consecutive HTTP 429s: 5, 10, 20, 40 and at most 60 minutes.
pub fn backoff_for(consecutivos: u32) -> Duration {
    let factor = 2u32.saturating_pow(consecutivos.saturating_sub(1).min(16));
    (RATE_LIMIT_BASE * factor).min(RATE_LIMIT_MAX)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window {
    /// Usage fraction (0.0 - 1.0; may exceed 1.0 if the server reports it that way).
    pub fraction: f64,
    pub resets_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Usage {
    pub five_hour: Window,
    pub seven_day: Window,
}

#[derive(Debug)]
pub enum ApiError {
    /// Token missing or unreadable (the message contains no sensitive data).
    Credentials,
    /// HTTP 401/403: token expired or invalid; user must sign in via Claude Code again.
    AuthInvalid,
    RateLimited,
    Backoff,
    Http(u16),
    Network,
    Parse,
}

impl ApiError {
    /// Short label, without sensitive data, for the "source" line of the menu.
    pub fn label(&self) -> String {
        match self {
            ApiError::Credentials => "no credentials".into(),
            ApiError::AuthInvalid => "token expired/invalid — open Claude Code".into(),
            ApiError::RateLimited => "HTTP 429".into(),
            ApiError::Backoff => "waiting after 429".into(),
            ApiError::Http(code) => format!("HTTP {code}"),
            ApiError::Network => "network".into(),
            ApiError::Parse => "invalid response".into(),
        }
    }
}

#[derive(Deserialize)]
struct RawUsage {
    five_hour: Option<RawWindow>,
    seven_day: Option<RawWindow>,
}

#[derive(Deserialize)]
struct RawWindow {
    utilization: Option<f64>,
    resets_at: Option<String>,
}

#[derive(Deserialize)]
struct Credentials {
    #[serde(rename = "claudeAiOauth")]
    oauth: Option<OAuth>,
}

#[derive(Deserialize)]
struct OAuth {
    #[serde(rename = "accessToken")]
    access_token: Option<String>,
}

/// Extracts claudeAiOauth.accessToken from the credentials JSON.
pub fn token_from_json(text: &str) -> Result<String, ApiError> {
    let creds: Credentials =
        serde_json::from_str(text).map_err(|_| ApiError::Credentials)?;
    creds
        .oauth
        .and_then(|o| o.access_token)
        .filter(|t| !t.is_empty())
        .ok_or(ApiError::Credentials)
}

fn read_token(path: &Path) -> Result<String, ApiError> {
    let text = fs::read_to_string(path).map_err(|_| ApiError::Credentials)?;
    token_from_json(&text)
}

fn to_window(raw: Option<RawWindow>) -> Result<Window, ApiError> {
    let raw = raw.unwrap_or(RawWindow { utilization: None, resets_at: None });
    let resets_at = match raw.resets_at.as_deref() {
        None | Some("") => None,
        Some(s) => Some(
            DateTime::parse_from_rfc3339(s)
                .map_err(|_| ApiError::Parse)?
                .with_timezone(&Utc),
        ),
    };
    Ok(Window {
        fraction: raw.utilization.unwrap_or(0.0) / 100.0,
        resets_at,
    })
}

/// Converts the JSON body of /api/oauth/usage into `Usage`.
pub fn parse_usage(body: &str) -> Result<Usage, ApiError> {
    let raw: RawUsage = serde_json::from_str(body).map_err(|_| ApiError::Parse)?;
    Ok(Usage {
        five_hour: to_window(raw.five_hour)?,
        seven_day: to_window(raw.seven_day)?,
    })
}

/// Client with exponential backoff after HTTP 429. Returns to normal with the first successful response.
#[derive(Default)]
pub struct UsageClient {
    backoff_until: Option<Instant>,
    consecutive_429: u32,
}

impl UsageClient {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fetch(&mut self) -> Result<Usage, ApiError> {
        if let Some(until) = self.backoff_until {
            if Instant::now() < until {
                return Err(ApiError::Backoff);
            }
            self.backoff_until = None;
        }
        let token = read_token(&crate::config::credentials_path())?;
        let response = ureq::get(USAGE_URL)
            .set("Authorization", &format!("Bearer {token}"))
            .set("anthropic-beta", "oauth-2025-04-20")
            .set("User-Agent", "claude-code/2.1.0")
            .set("Accept", "application/json")
            .timeout(TIMEOUT)
            .call();
        match response {
            Ok(resp) => {
                let body = resp.into_string().map_err(|_| ApiError::Network)?;
                let usage = parse_usage(&body)?;
                self.consecutive_429 = 0;
                Ok(usage)
            }
            Err(ureq::Error::Status(code, _)) if code == 401 || code == 403 => {
                self.backoff_until = Some(Instant::now() + AUTH_BACKOFF);
                Err(ApiError::AuthInvalid)
            }
            Err(ureq::Error::Status(429, resp)) => {
                self.consecutive_429 = self.consecutive_429.saturating_add(1);
                // If the server sends Retry-After (in seconds), it is honoured when it is longer.
                let wait = backoff_for(self.consecutive_429).max(
                    resp.header("Retry-After")
                        .and_then(|v| v.trim().parse::<u64>().ok())
                        .map(Duration::from_secs)
                        .unwrap_or(Duration::ZERO),
                );
                self.backoff_until = Some(Instant::now() + wait);
                Err(ApiError::RateLimited)
            }
            Err(ureq::Error::Status(code, _)) => Err(ApiError::Http(code)),
            Err(ureq::Error::Transport(_)) => Err(ApiError::Network),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_response_with_windows() {
        let body = r#"{
            "five_hour": {"utilization": 42.5, "resets_at": "2026-12-10T15:00:00.000000+00:00"},
            "seven_day": {"utilization": 10, "resets_at": null}
        }"#;
        let u = parse_usage(body).unwrap();
        assert!((u.five_hour.fraction - 0.425).abs() < 1e-9);
        assert!(u.five_hour.resets_at.is_some());
        assert!((u.seven_day.fraction - 0.10).abs() < 1e-9);
        assert_eq!(u.seven_day.resets_at, None);
    }

    #[test]
    fn missing_window_counts_as_zero() {
        let u = parse_usage("{}").unwrap();
        assert_eq!(u.five_hour.fraction, 0.0);
        assert_eq!(u.seven_day.resets_at, None);
    }

    #[test]
    fn invalid_date_is_a_parse_error() {
        let body = r#"{"five_hour": {"utilization": 1, "resets_at": "ayer"}}"#;
        assert!(matches!(parse_usage(body), Err(ApiError::Parse)));
    }

    #[test]
    fn extracts_token_from_credentials() {
        let t = token_from_json(r#"{"claudeAiOauth": {"accessToken": "test-token"}}"#).unwrap();
        assert_eq!(t, "test-token");
    }

    #[test]
    fn missing_token_is_an_error_without_revealing_content() {
        let err = token_from_json(r#"{"claudeAiOauth": {}}"#).unwrap_err();
        assert!(matches!(err, ApiError::Credentials));
        assert_eq!(err.label(), "no credentials");
    }

    #[test]
    fn backoff_doubles_and_is_capped() {
        assert_eq!(backoff_for(1), Duration::from_secs(300));
        assert_eq!(backoff_for(2), Duration::from_secs(600));
        assert_eq!(backoff_for(3), Duration::from_secs(1200));
        assert_eq!(backoff_for(4), Duration::from_secs(2400));
        assert_eq!(backoff_for(5), Duration::from_secs(3600));
        assert_eq!(backoff_for(50), Duration::from_secs(3600));
    }

    #[test]
    fn error_labels() {
        assert_eq!(ApiError::RateLimited.label(), "HTTP 429");
        assert_eq!(ApiError::Http(500).label(), "HTTP 500");
        assert_eq!(
            ApiError::AuthInvalid.label(),
            "token expired/invalid — open Claude Code"
        );
    }
}
