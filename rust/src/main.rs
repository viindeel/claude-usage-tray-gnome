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
use usage_api::{Usage, UsageClient};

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
            *last = Some((u, now));
            render_api(&u, now, now, None)
        }
        Err(e) => match *last {
            Some((u, when)) => render_api(&u, now, when, Some(e.label())),
            None => render_estimate(cfg, now, e.label()),
        },
    }
}

fn render_api(
    u: &Usage,
    now: DateTime<Utc>,
    updated: DateTime<Utc>,
    error: Option<String>,
) -> (Vec<String>, f64, f64) {
    let p5 = u.five_hour.fraction;
    let pw = u.seven_day.fraction;

    let estado = match error {
        None => format!("Updated {}", Local::now().format("%H:%M:%S")),
        Some(err) => format!(
            "Last real data: {} (API: {err})",
            age_text(updated, now)
        ),
    };

    let lines = vec![
        format!(
            "5h session: {:.0}% · resets {} (in {})",
            p5 * 100.0,
            reset_hhmm(u.five_hour.resets_at),
            time_left(u.five_hour.resets_at, now)
        ),
        format!(
            "Week: {:.0}% · resets {} (in {})",
            pw * 100.0,
            reset_day_hhmm(u.seven_day.resets_at),
            time_left(u.seven_day.resets_at, now)
        ),
        estado,
    ];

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
        };
        let (lines, _, _) = render_api(&u, now, now, None);
        assert!(lines[0].contains("5h session: 50%"));
    }
}