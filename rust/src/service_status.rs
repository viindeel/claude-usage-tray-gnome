//! Public Claude service status (status.claude.com + availability metrics).
//! No authentication; short timeouts; safe to call from a background thread.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const SUMMARY_URL: &str = "https://status.claude.com/api/v2/summary.json";
const AVAILABILITY_URL: &str = "https://assets.claude.ai/statuspage/availability.json";
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
pub const SUMMARY_POLL: Duration = Duration::from_secs(300);
pub const AVAILABILITY_POLL: Duration = Duration::from_secs(3600);

/// Names of top-level Statuspage components we show in the menu.
pub const WATCHED_COMPONENTS: &[&str] = &[
    "Claude Code",
    "Claude API (api.anthropic.com)",
    "claude.ai",
];

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentStatus {
    pub name: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServiceStatusSnapshot {
    pub overall: String,
    pub components: Vec<ComponentStatus>,
    pub first_incident_title: Option<String>,
    pub claude_code_uptime_30d: Option<f64>,
    pub api_uptime_30d: Option<f64>,
    pub checked_at: Option<DateTime<Utc>>,
    pub stale: bool,
    pub fetch_error: Option<String>,
}

impl Default for ServiceStatusSnapshot {
    fn default() -> Self {
        ServiceStatusSnapshot {
            overall: "Unknown".into(),
            components: Vec::new(),
            first_incident_title: None,
            claude_code_uptime_30d: None,
            api_uptime_30d: None,
            checked_at: None,
            stale: false,
            fetch_error: Some("not checked yet".into()),
        }
    }
}

#[derive(Debug)]
pub(crate) enum FetchError {
    Network,
    Http(u16),
    Parse,
}

impl FetchError {
    fn label(&self) -> String {
        match self {
            FetchError::Network => "network".into(),
            FetchError::Http(c) => format!("HTTP {c}"),
            FetchError::Parse => "invalid response".into(),
        }
    }
}

#[derive(Deserialize)]
struct SummaryRoot {
    status: Option<SummaryStatus>,
    components: Option<Vec<SummaryComponent>>,
    incidents: Option<Vec<SummaryIncident>>,
}

#[derive(Deserialize)]
struct SummaryStatus {
    description: Option<String>,
}

#[derive(Deserialize)]
struct SummaryComponent {
    name: String,
    status: String,
    #[serde(default)]
    group: bool,
}

#[derive(Deserialize)]
struct SummaryIncident {
    name: String,
    status: Option<String>,
}

#[derive(Deserialize)]
struct AvailabilityRoot {
    groups: Option<Vec<AvailabilityGroup>>,
}

#[derive(Deserialize)]
struct AvailabilityGroup {
    name: Option<String>,
    components: Option<Vec<AvailabilityComponent>>,
}

#[derive(Deserialize)]
struct AvailabilityComponent {
    uptime_30d: Option<f64>,
}

/// Unicode indicator for a Statuspage component status string.
pub fn status_indicator(status: &str) -> &'static str {
    match status {
        "operational" => "🟢",
        "degraded_performance" => "🟡",
        "partial_outage" => "🟠",
        "major_outage" => "🔴",
        "under_maintenance" => "🔵",
        _ => "⚪",
    }
}

/// Short human label for a component status.
pub fn status_label(status: &str) -> &str {
    match status {
        "operational" => "operational",
        "degraded_performance" => "degraded",
        "partial_outage" => "partial outage",
        "major_outage" => "major outage",
        "under_maintenance" => "maintenance",
        other => other,
    }
}

pub fn parse_summary(body: &str) -> Result<(String, Vec<ComponentStatus>, Option<String>), FetchError> {
    let root: SummaryRoot = serde_json::from_str(body).map_err(|_| FetchError::Parse)?;
    let overall = root
        .status
        .and_then(|s| s.description)
        .unwrap_or_else(|| "Unknown".into());

    let all = root.components.unwrap_or_default();
    let mut components = Vec::new();
    for wanted in WATCHED_COMPONENTS {
        if let Some(c) = all.iter().find(|c| !c.group && c.name == *wanted) {
            components.push(ComponentStatus {
                name: c.name.clone(),
                status: c.status.clone(),
            });
        }
    }

    let incident = root.incidents.unwrap_or_default().into_iter().find(|i| {
        !matches!(
            i.status.as_deref(),
            Some("resolved") | Some("postmortem")
        )
    }).map(|i| i.name);

    Ok((overall, components, incident))
}

pub fn parse_availability(body: &str) -> Result<(Option<f64>, Option<f64>), FetchError> {
    let root: AvailabilityRoot = serde_json::from_str(body).map_err(|_| FetchError::Parse)?;
    let code = group_min_uptime_30d(&root, "Claude Code");
    let api = group_min_uptime_30d(&root, "Claude API (api.anthropic.com)");
    Ok((code, api))
}

fn group_min_uptime_30d(root: &AvailabilityRoot, group_name: &str) -> Option<f64> {
    let groups = root.groups.as_ref()?;
    let group = groups.iter().find(|g| g.name.as_deref() == Some(group_name))?;
    let mut min: Option<f64> = None;
    for comp in group.components.as_ref()? {
        if let Some(u) = comp.uptime_30d {
            min = Some(min.map(|m| m.min(u)).unwrap_or(u));
        }
    }
    min
}

fn fetch_url(url: &str) -> Result<String, FetchError> {
    let response = ureq::get(url)
        .set("Accept", "application/json")
        .set("User-Agent", "claude-usage-tray/2.1.0 (status poll)")
        .timeout(FETCH_TIMEOUT)
        .call();
    match response {
        Ok(resp) => resp.into_string().map_err(|_| FetchError::Network),
        Err(ureq::Error::Status(code, _)) => Err(FetchError::Http(code)),
        Err(ureq::Error::Transport(_)) => Err(FetchError::Network),
    }
}

/// Merges summary parse result and optional availability uptimes into a snapshot.
pub fn build_snapshot(
    summary: &str,
    availability: Option<&str>,
    checked_at: DateTime<Utc>,
) -> Result<ServiceStatusSnapshot, FetchError> {
    let (overall, components, first_incident_title) = parse_summary(summary)?;
    let (claude_code_uptime_30d, api_uptime_30d) = match availability {
        Some(body) => parse_availability(body).unwrap_or((None, None)),
        None => (None, None),
    };
    Ok(ServiceStatusSnapshot {
        overall,
        components,
        first_incident_title,
        claude_code_uptime_30d,
        api_uptime_30d,
        checked_at: Some(checked_at),
        stale: false,
        fetch_error: None,
    })
}

pub fn menu_lines(snap: &ServiceStatusSnapshot, now: DateTime<Utc>) -> Vec<String> {
    let mut lines = vec![format!("Overall: {}", snap.overall)];

    for c in &snap.components {
        let short = match c.name.as_str() {
            "Claude API (api.anthropic.com)" => "Claude API",
            other => other,
        };
        lines.push(format!(
            "  {} {} — {}",
            status_indicator(&c.status),
            short,
            status_label(&c.status)
        ));
    }

    if let Some(title) = &snap.first_incident_title {
        let t = if title.len() > 72 {
            format!("{}…", &title[..69])
        } else {
            title.clone()
        };
        lines.push(format!("  Incident: {t}"));
    }

    if let Some(p) = snap.claude_code_uptime_30d {
        lines.push(format!("  Claude Code 30d success: {p:.2}%"));
    }
    if let Some(p) = snap.api_uptime_30d {
        lines.push(format!("  Claude API 30d success: {p:.2}%"));
    }

    match (snap.checked_at, snap.fetch_error.as_ref()) {
        (None, Some(err)) => lines.push(format!("  Status unavailable ({err})")),
        (None, None) => lines.push("  Status unavailable".into()),
        (Some(at), Some(err)) if snap.stale => {
            lines.push(format!(
                "  Last check: {} ago ({err})",
                crate::tray::age_text(at, now)
            ));
        }
        (Some(at), None) => {
            lines.push(format!("  Checked {}", crate::tray::age_text(at, now)));
        }
        (Some(at), Some(err)) => {
            lines.push(format!(
                "  Last check: {} ago ({err})",
                crate::tray::age_text(at, now)
            ));
        }
    }

    lines
}

pub type SharedStatus = Arc<Mutex<ServiceStatusSnapshot>>;

pub fn spawn_poller(shared: SharedStatus, wake_tray: std::sync::mpsc::Sender<()>) {
    thread::spawn(move || {
        let mut avail_due = Instant::now();
        loop {
            let now_utc = Utc::now();
            let summary_result = fetch_url(SUMMARY_URL);
            let avail_body = if Instant::now() >= avail_due {
                avail_due = Instant::now() + AVAILABILITY_POLL;
                fetch_url(AVAILABILITY_URL).ok()
            } else {
                None
            };

            match summary_result {
                Ok(summary_body) => {
                    let avail_ref = avail_body.as_deref();
                    match build_snapshot(&summary_body, avail_ref, now_utc) {
                        Ok(mut snap) => {
                            if avail_ref.is_none() {
                                let prev = shared.lock().unwrap();
                                snap.claude_code_uptime_30d = snap
                                    .claude_code_uptime_30d
                                    .or(prev.claude_code_uptime_30d);
                                snap.api_uptime_30d =
                                    snap.api_uptime_30d.or(prev.api_uptime_30d);
                            }
                            *shared.lock().unwrap() = snap;
                        }
                        Err(e) => mark_stale(&shared, &e.label()),
                    }
                }
                Err(e) => mark_stale(&shared, &e.label()),
            }

            let _ = wake_tray.send(());
            thread::sleep(SUMMARY_POLL);
        }
    });
}

fn mark_stale(shared: &SharedStatus, err: &str) {
    let mut guard = shared.lock().unwrap();
    if guard.checked_at.is_some() {
        guard.stale = true;
        guard.fetch_error = Some(err.to_string());
    } else {
        *guard = ServiceStatusSnapshot {
            fetch_error: Some(err.to_string()),
            ..ServiceStatusSnapshot::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMMARY_FIXTURE: &str = include_str!("../tests/fixtures/summary.json");
    const AVAIL_FIXTURE: &str = include_str!("../tests/fixtures/availability_min.json");

    #[test]
    fn parses_summary_components_and_incident() {
        let (overall, components, incident) = parse_summary(SUMMARY_FIXTURE).unwrap();
        assert_eq!(overall, "Partial System Outage");
        assert_eq!(components.len(), 3);
        assert_eq!(components[0].name, "Claude Code");
        assert_eq!(components[0].status, "degraded_performance");
        assert_eq!(incident.as_deref(), Some("Elevated errors in Claude Code"));
    }

    #[test]
    fn parses_availability_uptime() {
        let (code, api) = parse_availability(AVAIL_FIXTURE).unwrap();
        assert_eq!(code, Some(99.96));
        assert_eq!(api, Some(99.95));
    }

    #[test]
    fn indicators_for_known_statuses() {
        assert_eq!(status_indicator("operational"), "🟢");
        assert_eq!(status_indicator("major_outage"), "🔴");
    }

    #[test]
    fn build_snapshot_merges_sources() {
        let now = Utc::now();
        let snap = build_snapshot(SUMMARY_FIXTURE, Some(AVAIL_FIXTURE), now).unwrap();
        assert_eq!(snap.claude_code_uptime_30d, Some(99.96));
        assert!(snap.first_incident_title.is_some());
    }
}