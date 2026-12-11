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

/// Most open incidents / maintenances listed in the menu.
const MAX_NOTICES: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentStatus {
    pub name: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServiceStatusSnapshot {
    pub overall: String,
    /// Statuspage indicator for the whole page: none, minor, major, critical, maintenance.
    pub overall_indicator: String,
    /// Top-level components, in the order of status.claude.com.
    pub components: Vec<ComponentStatus>,
    /// Names of unresolved incidents.
    pub incidents: Vec<String>,
    /// Names of maintenances in progress.
    pub maintenances: Vec<String>,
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
            overall_indicator: String::new(),
            components: Vec::new(),
            incidents: Vec::new(),
            maintenances: Vec::new(),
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
    scheduled_maintenances: Option<Vec<SummaryIncident>>,
}

#[derive(Deserialize)]
struct SummaryStatus {
    indicator: Option<String>,
    description: Option<String>,
}

#[derive(Deserialize)]
struct SummaryComponent {
    name: String,
    status: String,
    /// Set for components nested inside a group; the menu shows only top-level ones.
    #[serde(default)]
    group_id: Option<String>,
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

/// Unicode indicator for the overall Statuspage indicator.
pub fn overall_indicator(indicator: &str) -> &'static str {
    match indicator {
        "none" => "🟢",
        "minor" => "🟡",
        "major" => "🟠",
        "critical" => "🔴",
        "maintenance" => "🔵",
        _ => "⚪",
    }
}

/// "Claude API (api.anthropic.com)" → "Claude API".
fn short_name(name: &str) -> &str {
    match name.find(" (") {
        Some(i) if name.ends_with(')') => &name[..i],
        _ => name,
    }
}

/// Truncates to `max` characters (not bytes), adding "…".
fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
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

/// Parsed summary.json: what the status page shows at the top.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub overall: String,
    pub overall_indicator: String,
    pub components: Vec<ComponentStatus>,
    pub incidents: Vec<String>,
    pub maintenances: Vec<String>,
}

pub fn parse_summary(body: &str) -> Result<Summary, FetchError> {
    let root: SummaryRoot = serde_json::from_str(body).map_err(|_| FetchError::Parse)?;
    let (overall, overall_indicator) = match root.status {
        Some(s) => (
            s.description.unwrap_or_else(|| "Unknown".into()),
            s.indicator.unwrap_or_default(),
        ),
        None => ("Unknown".into(), String::new()),
    };

    // Top-level components only (groups included, with their aggregated status),
    // in the same order as status.claude.com.
    let components = root
        .components
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c.group_id.is_none())
        .map(|c| ComponentStatus { name: c.name, status: c.status })
        .collect();

    let incidents = root
        .incidents
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !matches!(i.status.as_deref(), Some("resolved") | Some("postmortem")))
        .map(|i| i.name)
        .collect();

    let maintenances = root
        .scheduled_maintenances
        .unwrap_or_default()
        .into_iter()
        .filter(|m| matches!(m.status.as_deref(), Some("in_progress") | Some("verifying")))
        .map(|m| m.name)
        .collect();

    Ok(Summary { overall, overall_indicator, components, incidents, maintenances })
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
        .set("User-Agent", "claude-usage-tray/2.2.0 (status poll)")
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
    let parsed = parse_summary(summary)?;
    let (claude_code_uptime_30d, api_uptime_30d) = match availability {
        Some(body) => parse_availability(body).unwrap_or((None, None)),
        None => (None, None),
    };
    Ok(ServiceStatusSnapshot {
        overall: parsed.overall,
        overall_indicator: parsed.overall_indicator,
        components: parsed.components,
        incidents: parsed.incidents,
        maintenances: parsed.maintenances,
        claude_code_uptime_30d,
        api_uptime_30d,
        checked_at: Some(checked_at),
        stale: false,
        fetch_error: None,
    })
}

/// Lines of the "Claude status" block at the bottom of the menu.
pub fn menu_lines(snap: &ServiceStatusSnapshot, now: DateTime<Utc>) -> Vec<String> {
    let mut lines = vec![format!(
        "{} Claude status: {}",
        overall_indicator(&snap.overall_indicator),
        snap.overall
    )];

    for c in &snap.components {
        lines.push(format!(
            "    {} {} — {}",
            status_indicator(&c.status),
            short_name(&c.name),
            status_label(&c.status)
        ));
    }

    for title in snap.incidents.iter().take(MAX_NOTICES) {
        lines.push(format!("    ⚠ Incident: {}", truncate_chars(title, 72)));
    }
    for title in snap.maintenances.iter().take(MAX_NOTICES) {
        lines.push(format!("    🔧 Maintenance: {}", truncate_chars(title, 72)));
    }

    if let Some(p) = snap.claude_code_uptime_30d {
        lines.push(format!("    Claude Code 30-day success: {p:.2}%"));
    }
    if let Some(p) = snap.api_uptime_30d {
        lines.push(format!("    Claude API 30-day success: {p:.2}%"));
    }

    // age_text already ends in "ago".
    match (snap.checked_at, snap.fetch_error.as_ref()) {
        (None, Some(err)) => lines.push(format!("    Status unavailable ({err})")),
        (None, None) => lines.push("    Status unavailable".into()),
        (Some(at), None) => lines.push(format!("    Checked {}", crate::tray::age_text(at, now))),
        (Some(at), Some(err)) => lines.push(format!(
            "    Last check: {} ({err})",
            crate::tray::age_text(at, now)
        )),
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
        let s = parse_summary(SUMMARY_FIXTURE).unwrap();
        assert_eq!(s.overall, "Partial System Outage");
        let names: Vec<&str> = s.components.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"Claude Code"));
        assert!(names.contains(&"Claude on Cloud Platforms"), "groups are shown");
        let code = s.components.iter().find(|c| c.name == "Claude Code").unwrap();
        assert_eq!(code.status, "degraded_performance");
        assert_eq!(s.incidents, vec!["Elevated errors in Claude Code".to_string()]);
    }

    #[test]
    fn nested_components_and_maintenance() {
        let body = r#"{
            "status": {"indicator": "maintenance", "description": "Service Under Maintenance"},
            "components": [
                {"name": "Claude on Cloud Platforms", "status": "operational", "group": true, "group_id": null},
                {"name": "Claude Platform on AWS", "status": "operational", "group": false, "group_id": "g1"},
                {"name": "Claude Console (platform.claude.com)", "status": "under_maintenance", "group": false, "group_id": null}
            ],
            "incidents": [{"name": "Old one", "status": "resolved"}],
            "scheduled_maintenances": [
                {"name": "Database upgrade", "status": "in_progress"},
                {"name": "Later work", "status": "scheduled"}
            ]
        }"#;
        let s = parse_summary(body).unwrap();
        assert_eq!(s.components.len(), 2, "nested components are hidden");
        assert!(s.incidents.is_empty());
        assert_eq!(s.maintenances, vec!["Database upgrade".to_string()]);
        let snap = build_snapshot(body, None, Utc::now()).unwrap();
        let lines = menu_lines(&snap, Utc::now());
        assert_eq!(lines[0], "🔵 Claude status: Service Under Maintenance");
        assert!(lines.contains(&"    🔵 Claude Console — maintenance".to_string()));
        assert!(lines.contains(&"    🔧 Maintenance: Database upgrade".to_string()));
    }

    #[test]
    fn long_incident_titles_are_cut_on_characters() {
        let title = "Elevated errors — ".repeat(10);
        let cut = truncate_chars(&title, 72);
        assert_eq!(cut.chars().count(), 72);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn last_check_does_not_repeat_ago() {
        let now = Utc::now();
        let snap = ServiceStatusSnapshot {
            checked_at: Some(now - chrono::Duration::minutes(7)),
            stale: true,
            fetch_error: Some("network".into()),
            ..ServiceStatusSnapshot::default()
        };
        let last = menu_lines(&snap, now).pop().unwrap();
        assert_eq!(last, "    Last check: 7 min ago (network)");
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
        assert!(!snap.incidents.is_empty());
    }
}