//! claude-usage-tray: Claude Code usage indicator (5-hour and weekly windows)
//! for the GNOME top bar, via StatusNotifierItem (AppIndicator extension).

mod config;
mod icon;
mod local_estimate;
mod service_status;
mod tray;
mod usage_api;

use chrono::{DateTime, Local, Utc};
use ksni::blocking::TrayMethods;
use service_status::{menu_lines, spawn_poller, SharedStatus, ServiceStatusSnapshot};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{self, RecvTimeoutError};

use config::Config;
use tray::{age_text, fmt_tokens, reset_day_hhmm, reset_hhmm, time_left, Snapshot, UsageTray};
use usage_api::{Limit, Usage, UsageClient};

/// Last real data from the API and when it was fetched. While it exists, it is shown instead
/// of an estimate when the API fails (for example, with HTTP 429).
type LastOk = Option<(Usage, DateTime<Utc>)>;

/// Gathers the API data and prepares the menu and icon.
///
/// Order of preference:
/// 1. Current API data.
/// 2. If the API fails, the last real data fetched (marked with its age).
/// 3. Only if there has never been real data, an estimate from the local logs.
fn build_usage_snapshot(
    client: &mut UsageClient,
    cfg: &Config,
    now: DateTime<Utc>,
    last: &mut LastOk,
) -> (Vec<String>, f64, f64) {
    match client.fetch() {
        Ok(u) => {
            let rendered = render_api(&u, now, now, None);
            *last = Some((u, now));
            rendered
        }
        Err(e) => match last.as_ref() {
            Some((u, when)) => render_api(u, now, *when, Some(e.label())),
            None => render_estimate(cfg, now, e.label()),
        },
    }
}

/// Colour dot for the server's severity of a limit.
fn severity_dot(severity: &str) -> &'static str {
    match severity {
        "critical" => "🔴",
        "warning" => "🟡",
        _ => "🟢",
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Human label for a limit kind: "session" → "Current session (5h)",
/// "weekly_all" → "Weekly · all models", "weekly_opus" → "Weekly · Opus".
fn limit_label(l: &Limit) -> String {
    let base = match l.kind.as_str() {
        "session" => "Current session (5h)".to_string(),
        "weekly_all" => "Weekly · all models".to_string(),
        k => match k.strip_prefix("weekly_") {
            Some(rest) => format!("Weekly · {}", capitalize(&rest.replace('_', " "))),
            None => capitalize(&k.replace('_', " ")),
        },
    };
    match &l.scope {
        Some(scope) if !base.to_lowercase().contains(&scope.to_lowercase()) => {
            format!("{base} ({scope})")
        }
        _ => base,
    }
}

/// Reset time in local time: "19:30" today, "tomorrow 10:00", or "13/12 09:00".
fn reset_text(t: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let Some(at) = t else { return reset_hhmm(None) };
    let (day, today) = (at.with_timezone(&Local).date_naive(), now.with_timezone(&Local).date_naive());
    if day == today {
        reset_hhmm(t)
    } else if Some(day) == today.succ_opt() {
        format!("tomorrow {}", reset_hhmm(t))
    } else {
        reset_day_hhmm(t)
    }
}

fn render_api(
    u: &Usage,
    now: DateTime<Utc>,
    updated: DateTime<Utc>,
    error: Option<String>,
) -> (Vec<String>, f64, f64) {
    let p5 = u.session_fraction();
    let pw = u.weekly_fraction();

    let estado = match error {
        None => format!("Updated {}", Local::now().format("%H:%M:%S")),
        Some(err) => format!(
            "Last real data: {} (API: {err})",
            age_text(updated, now)
        ),
    };

    let limits = if u.limits.is_empty() {
        usage_api::limits_from_windows(&u.five_hour, &u.seven_day, None, None)
    } else {
        u.limits.clone()
    };

    let mut lines: Vec<String> = limits
        .iter()
        .map(|l| {
            format!(
                "{} {}: {:.0}% · resets {} (in {})",
                severity_dot(&l.severity),
                limit_label(l),
                l.percent,
                reset_text(l.resets_at, now),
                time_left(l.resets_at, now)
            )
        })
        .collect();

    let mut rows: Vec<_> = u.breakdown.iter().filter(|r| r.percent_of_limit > 0.0).collect();
    rows.sort_by(|a, b| b.percent_of_limit.total_cmp(&a.percent_of_limit));
    if !rows.is_empty() {
        lines.push("This week by product (share of weekly limit):".into());
        for r in rows {
            lines.push(format!("    {}: {:.0}%", r.name, r.percent_of_limit));
        }
    }

    if let Some(spent) = &u.extra_spend {
        lines.push(format!("Extra usage: {spent} spent"));
    }

    lines.push(estado);
    (lines, p5, pw)
}

fn render_estimate(cfg: &Config, now: DateTime<Utc>, error: String) -> (Vec<String>, f64, f64) {
    let est = local_estimate::compute_from_disk(now, cfg.count_cache_reads);
    let p5 = est.tokens_5h as f64 / cfg.limit_5h_tokens.max(1) as f64;
    let pw = est.tokens_week as f64 / cfg.limit_week_tokens.max(1) as f64;

    let lines = vec![
        format!(
            "5h session: {:.0}% (estimated: {} / {}) · resets in {}",
            p5 * 100.0,
            fmt_tokens(est.tokens_5h),
            fmt_tokens(cfg.limit_5h_tokens),
            time_left(est.reset_5h, now)
        ),
        format!(
            "Week: {:.0}% (estimated: {} / {}) · resets in {}",
            pw * 100.0,
            fmt_tokens(est.tokens_week),
            fmt_tokens(cfg.limit_week_tokens),
            time_left(est.reset_week, now)
        ),
        format!("No API data ({error}): limits are approximate"),
    ];

    (lines, p5, pw)
}

fn full_snapshot(
    client: &mut UsageClient,
    cfg: &Config,
    now: DateTime<Utc>,
    last: &mut LastOk,
    status: &ServiceStatusSnapshot,
) -> Snapshot {
    let (usage_lines, p5, pw) = build_usage_snapshot(client, cfg, now, last);
    let status_lines = menu_lines(status, now);
    Snapshot {
        usage_lines,
        status_lines,
        icon: icon::tray_icon(p5, pw),
    }
}

fn main() {
    let (refresh_tx, refresh_rx) = mpsc::channel::<()>();
    let status_shared: SharedStatus = Arc::new(Mutex::new(ServiceStatusSnapshot::default()));
    spawn_poller(Arc::clone(&status_shared), refresh_tx.clone());

    let handle = match UsageTray::new(refresh_tx).spawn() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("claude-usage-tray: could not register the tray icon: {e}");
            std::process::exit(1);
        }
    };

    let mut client = UsageClient::new();
    let mut last: LastOk = None;
    loop {
        let cfg = config::load_or_create(&config::config_path());
        let now = Utc::now();
        let status = status_shared.lock().unwrap().clone();
        let snapshot = full_snapshot(&mut client, &cfg, now, &mut last, &status);
        if handle.update(move |t| t.apply(snapshot)).is_none() {
            break; // the tray service has stopped
        }
        // Sleep until the next refresh or until "Refresh now" / status poll wakes us.
        match refresh_rx.recv_timeout(cfg.refresh_interval()) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use usage_api::{ApiError, Window};

    #[test]
    fn auth_invalid_label_is_actionable() {
        assert_eq!(
            ApiError::AuthInvalid.label(),
            "token expired/invalid — open Claude Code"
        );
    }

    #[test]
    fn render_api_includes_windows() {
        let now = Utc::now();
        let u = Usage {
            five_hour: Window {
                fraction: 0.5,
                resets_at: None,
            },
            seven_day: Window {
                fraction: 0.1,
                resets_at: None,
            },
            limits: vec![],
            breakdown: vec![],
            extra_spend: None,
        };
        let (lines, p5, _) = render_api(&u, now, now, None);
        assert!(lines[0].contains("Current session (5h): 50%"));
        assert!(lines[1].contains("Weekly · all models: 10%"));
        assert_eq!(p5, 0.5);
    }

    #[test]
    fn render_api_shows_limits_breakdown_and_spend() {
        let now = Utc::now();
        let u = usage_api::parse_usage(include_str!("../tests/fixtures/usage.json")).unwrap();
        let (lines, p5, pw) = render_api(&u, now, now, None);
        assert!(lines[0].starts_with("🟡 Current session (5h): 77%"), "{}", lines[0]);
        assert!(lines[1].starts_with("🟢 Weekly · all models: 51%"), "{}", lines[1]);
        assert!(lines[2].starts_with("🟢 Weekly · Sonnet: 12%"), "{}", lines[2]);
        assert!(lines.contains(&"    Claude Code: 30%".to_string()));
        assert!(!lines.iter().any(|l| l.contains("Other")), "rows at 0% are hidden");
        assert!(lines.contains(&"Extra usage: $3.20 spent".to_string()));
        assert!((p5 - 0.774).abs() < 1e-9 && (pw - 0.512).abs() < 1e-9);
    }

    #[test]
    fn reset_text_says_today_or_tomorrow() {
        let now = Local::now().date_naive().and_hms_opt(12, 0, 0).unwrap()
            .and_local_timezone(Local).single().unwrap().with_timezone(&Utc);
        let in_2h = now + chrono::Duration::hours(2);
        assert_eq!(reset_text(Some(in_2h), now), reset_hhmm(Some(in_2h)));
        let tomorrow = now + chrono::Duration::hours(22);
        assert!(reset_text(Some(tomorrow), now).starts_with("tomorrow "));
        let later = now + chrono::Duration::days(3);
        assert_eq!(reset_text(Some(later), now), reset_day_hhmm(Some(later)));
        assert_eq!(reset_text(None, now), "—");
    }

    #[test]
    fn labels_for_limit_kinds() {
        let l = |kind: &str, scope: Option<&str>| Limit {
            kind: kind.into(),
            scope: scope.map(str::to_string),
            percent: 0.0,
            severity: "normal".into(),
            resets_at: None,
        };
        assert_eq!(limit_label(&l("weekly_opus", None)), "Weekly · Opus");
        assert_eq!(limit_label(&l("weekly_oauth_apps", None)), "Weekly · Oauth apps");
        assert_eq!(limit_label(&l("weekly_sonnet", Some("Sonnet"))), "Weekly · Sonnet");
        assert_eq!(limit_label(&l("monthly", Some("Claude Code"))), "Monthly (Claude Code)");
    }
}