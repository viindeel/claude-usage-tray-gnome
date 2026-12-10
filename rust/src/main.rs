//! claude-usage-tray: Claude Code usage indicator (5-hour and weekly windows)
//! for the GNOME top bar, via StatusNotifierItem (AppIndicator extension).

mod config;
mod icon;
mod local_estimate;
mod tray;
mod usage_api;

use chrono::{DateTime, Local, Utc};
use ksni::blocking::TrayMethods;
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
fn build_snapshot(
    client: &mut UsageClient,
    cfg: &Config,
    now: DateTime<Utc>,
    last: &mut LastOk,
) -> Snapshot {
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

fn render_api(u: &Usage, now: DateTime<Utc>, updated: DateTime<Utc>, error: Option<String>) -> Snapshot {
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

    Snapshot {
        lines,
        icon: icon::tray_icon(p5, pw),
    }
}

fn render_estimate(cfg: &Config, now: DateTime<Utc>, error: String) -> Snapshot {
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
        format!(
            "No API data ({error}): limits are approximate"
        ),
    ];

    Snapshot {
        lines,
        icon: icon::tray_icon(p5, pw),
    }
}

fn main() {
    let (refresh_tx, refresh_rx) = mpsc::channel::<()>();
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
        let snapshot = build_snapshot(&mut client, &cfg, Utc::now(), &mut last);
        if handle.update(move |t| t.apply(snapshot)).is_none() {
            break; // the tray service has stopped
        }
        // Sleep until the next refresh or until "Refresh now" is clicked.
        match refresh_rx.recv_timeout(cfg.refresh_interval()) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}
