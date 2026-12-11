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

/// One limit as the server reports it (session, weekly, per model…).
#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    /// Server identifier, e.g. "session", "weekly_all", "weekly_opus".
    pub kind: String,
    /// Optional extra qualifier from the server (for example a model name).
    pub scope: Option<String>,
    /// Percentage used (0 - 100, may exceed 100).
    pub percent: f64,
    /// "normal", "warning" or "critical".
    pub severity: String,
    pub resets_at: Option<DateTime<Utc>>,
}

/// This week's usage of one product, as a share of the weekly limit.
#[derive(Debug, Clone, PartialEq)]
pub struct BreakdownRow {
    pub name: String,
    pub percent_of_limit: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub five_hour: Window,
    pub seven_day: Window,
    /// Every limit the server reports, in server order. Built from the windows above
    /// (and the per-model ones) when the server sends no `limits` list.
    pub limits: Vec<Limit>,
    /// This week's usage split by product (Claude Code, Chats, Cowork…).
    pub breakdown: Vec<BreakdownRow>,
    /// Extra usage spent this period, when extra usage is enabled: "$3.20".
    pub extra_spend: Option<String>,
}

impl Usage {
    /// Fraction for the "5h" bar of the icon.
    pub fn session_fraction(&self) -> f64 {
        self.limit("session").map(|l| l.percent / 100.0).unwrap_or(self.five_hour.fraction)
    }

    /// Fraction for the "7d" bar of the icon.
    pub fn weekly_fraction(&self) -> f64 {
        self.limit("weekly_all").map(|l| l.percent / 100.0).unwrap_or(self.seven_day.fraction)
    }

    fn limit(&self, kind: &str) -> Option<&Limit> {
        self.limits.iter().find(|l| l.kind == kind)
    }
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
    #[serde(default)]
    seven_day_opus: Option<RawWindow>,
    #[serde(default)]
    seven_day_sonnet: Option<RawWindow>,
    /// The newer fields are parsed leniently: if their shape changes, they are ignored
    /// instead of breaking the whole response.
    #[serde(default)]
    limits: Option<serde_json::Value>,
    #[serde(default)]
    seven_day_breakdown: Option<serde_json::Value>,
    #[serde(default)]
    spend: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawWindow {
    utilization: Option<f64>,
    #[serde(default)]
    utilization_precise: Option<f64>,
    resets_at: Option<String>,
}

#[derive(Deserialize)]
struct RawLimit {
    kind: Option<String>,
    scope: Option<serde_json::Value>,
    percent: Option<f64>,
    percent_precise: Option<f64>,
    severity: Option<String>,
    resets_at: Option<String>,
}

#[derive(Deserialize)]
struct RawBreakdown {
    rows: Option<Vec<RawBreakdownRow>>,
}

#[derive(Deserialize)]
struct RawBreakdownRow {
    key: Option<String>,
    display_name: Option<String>,
    percent_of_limit: Option<f64>,
}

#[derive(Deserialize)]
struct RawSpend {
    enabled: Option<bool>,
    used: Option<RawMoney>,
}

#[derive(Deserialize)]
struct RawMoney {
    amount_minor: Option<i64>,
    currency: Option<String>,
    exponent: Option<u32>,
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
    let raw = raw.unwrap_or(RawWindow {
        utilization: None,
        utilization_precise: None,
        resets_at: None,
    });
    let resets_at = match raw.resets_at.as_deref() {
        None | Some("") => None,
        Some(s) => Some(
            DateTime::parse_from_rfc3339(s)
                .map_err(|_| ApiError::Parse)?
                .with_timezone(&Utc),
        ),
    };
    Ok(Window {
        fraction: raw.utilization_precise.or(raw.utilization).unwrap_or(0.0) / 100.0,
        resets_at,
    })
}

/// Lenient date parsing for the newer fields: a bad date becomes `None`.
fn parse_date_lenient(s: Option<&str>) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s?).ok().map(|d| d.with_timezone(&Utc))
}

fn scope_text(v: Option<serde_json::Value>) -> Option<String> {
    match v? {
        serde_json::Value::String(s) if !s.is_empty() => Some(s),
        serde_json::Value::Object(m) => ["display_name", "name"]
            .iter()
            .find_map(|k| m.get(*k).and_then(|v| v.as_str()).map(str::to_string)),
        _ => None,
    }
}

fn parse_limits(v: Option<serde_json::Value>) -> Vec<Limit> {
    let Some(raw) = v.and_then(|v| serde_json::from_value::<Vec<RawLimit>>(v).ok()) else {
        return Vec::new();
    };
    raw.into_iter()
        .filter_map(|l| {
            Some(Limit {
                kind: l.kind?,
                scope: scope_text(l.scope),
                percent: l.percent_precise.or(l.percent)?,
                severity: l.severity.unwrap_or_else(|| "normal".into()),
                resets_at: parse_date_lenient(l.resets_at.as_deref()),
            })
        })
        .collect()
}

fn parse_breakdown(v: Option<serde_json::Value>) -> Vec<BreakdownRow> {
    let Some(raw) = v.and_then(|v| serde_json::from_value::<RawBreakdown>(v).ok()) else {
        return Vec::new();
    };
    raw.rows
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            Some(BreakdownRow {
                name: r.display_name.or(r.key)?,
                percent_of_limit: r.percent_of_limit?,
            })
        })
        .collect()
}

fn parse_spend(v: Option<serde_json::Value>) -> Option<String> {
    let spend = serde_json::from_value::<RawSpend>(v?).ok()?;
    if spend.enabled != Some(true) {
        return None;
    }
    let used = spend.used?;
    let exponent = used.exponent.unwrap_or(2);
    let amount = used.amount_minor? as f64 / 10f64.powi(exponent as i32);
    let currency = used.currency.unwrap_or_else(|| "USD".into());
    Some(if currency == "USD" {
        format!("${amount:.2}")
    } else {
        format!("{amount:.2} {currency}")
    })
}

/// When the server sends no `limits` list, build one from the window fields.
pub(crate) fn limits_from_windows(five: &Window, week: &Window, opus: Option<Window>, sonnet: Option<Window>) -> Vec<Limit> {
    let severity = |f: f64| {
        let s = if f >= 0.9 { "critical" } else if f >= 0.75 { "warning" } else { "normal" };
        s.to_string()
    };
    let mut out = vec![
        Limit { kind: "session".into(), scope: None, percent: five.fraction * 100.0, severity: severity(five.fraction), resets_at: five.resets_at },
        Limit { kind: "weekly_all".into(), scope: None, percent: week.fraction * 100.0, severity: severity(week.fraction), resets_at: week.resets_at },
    ];
    for (kind, w) in [("weekly_opus", opus), ("weekly_sonnet", sonnet)] {
        if let Some(w) = w {
            out.push(Limit { kind: kind.into(), scope: None, percent: w.fraction * 100.0, severity: severity(w.fraction), resets_at: w.resets_at });
        }
    }
    out
}

/// Converts the JSON body of /api/oauth/usage into `Usage`.
pub fn parse_usage(body: &str) -> Result<Usage, ApiError> {
    let raw: RawUsage = serde_json::from_str(body).map_err(|_| ApiError::Parse)?;
    let five_hour = to_window(raw.five_hour)?;
    let seven_day = to_window(raw.seven_day)?;
    let opus = raw.seven_day_opus.map(|w| to_window(Some(w))).transpose().ok().flatten();
    let sonnet = raw.seven_day_sonnet.map(|w| to_window(Some(w))).transpose().ok().flatten();

    let mut limits = parse_limits(raw.limits);
    if limits.is_empty() {
        limits = limits_from_windows(&five_hour, &seven_day, opus, sonnet);
    }
    Ok(Usage {
        five_hour,
        seven_day,
        limits,
        breakdown: parse_breakdown(raw.seven_day_breakdown),
        extra_spend: parse_spend(raw.spend),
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

    const USAGE_FIXTURE: &str = include_str!("../tests/fixtures/usage.json");

    #[test]
    fn parses_limits_breakdown_and_spend() {
        let u = parse_usage(USAGE_FIXTURE).unwrap();
        assert_eq!(u.limits.len(), 3);
        assert_eq!(u.limits[0].kind, "session");
        assert_eq!(u.limits[0].severity, "warning");
        assert!((u.limits[0].percent - 77.4).abs() < 1e-9);
        assert_eq!(u.limits[2].kind, "weekly_sonnet");
        assert!(u.limits[0].resets_at.is_some());
        assert!((u.session_fraction() - 0.774).abs() < 1e-9);
        assert!((u.weekly_fraction() - 0.512).abs() < 1e-9);
        assert_eq!(u.breakdown.len(), 4);
        assert_eq!(u.breakdown[0].name, "Claude Code");
        assert_eq!(u.breakdown[0].percent_of_limit, 30.0);
        assert_eq!(u.extra_spend.as_deref(), Some("$3.20"));
    }

    #[test]
    fn builds_limits_from_windows_when_list_is_missing() {
        let body = r#"{
            "five_hour": {"utilization": 92, "resets_at": null},
            "seven_day": {"utilization": 10, "resets_at": null},
            "seven_day_opus": {"utilization": 80, "resets_at": null},
            "seven_day_sonnet": null
        }"#;
        let u = parse_usage(body).unwrap();
        let kinds: Vec<&str> = u.limits.iter().map(|l| l.kind.as_str()).collect();
        assert_eq!(kinds, ["session", "weekly_all", "weekly_opus"]);
        assert_eq!(u.limits[0].severity, "critical");
        assert_eq!(u.limits[2].severity, "warning");
        assert!(u.breakdown.is_empty());
        assert_eq!(u.extra_spend, None);
    }

    #[test]
    fn unexpected_shape_of_new_fields_is_ignored() {
        let body = r#"{"five_hour": {"utilization": 5}, "limits": "oops", "seven_day_breakdown": 3, "spend": []}"#;
        let u = parse_usage(body).unwrap();
        assert_eq!(u.limits[0].kind, "session");
        assert!(u.breakdown.is_empty());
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
