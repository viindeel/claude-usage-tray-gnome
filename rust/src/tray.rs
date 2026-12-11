//! Tray indicator (StatusNotifierItem) and formatting of the menu lines.

use crate::config;
use chrono::{DateTime, Local, Utc};
use ksni::menu::{MenuItem, StandardItem};
use ksni::{Icon, ToolTip, Tray};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

/// Content published on each refresh.
pub struct Snapshot {
    /// Usage window lines (disabled menu items).
    pub usage_lines: Vec<String>,
    /// Claude service status section (disabled menu items).
    pub status_lines: Vec<String>,
    pub icon: Icon,
}

pub struct UsageTray {
    usage_lines: Vec<String>,
    status_lines: Vec<String>,
    icon: Icon,
    /// Asks the main thread for an immediate refresh ("Refresh now").
    refresh_tx: Sender<()>,
}

impl UsageTray {
    pub fn new(refresh_tx: Sender<()>) -> Self {
        UsageTray {
            usage_lines: vec!["Loading…".into()],
            status_lines: vec!["Claude status: loading…".into()],
            icon: crate::icon::tray_icon(0.0, 0.0),
            refresh_tx,
        }
    }

    pub fn apply(&mut self, snapshot: Snapshot) {
        self.usage_lines = snapshot.usage_lines;
        self.status_lines = snapshot.status_lines;
        self.icon = snapshot.icon;
    }
}

fn info_item(text: &str) -> MenuItem<UsageTray> {
    MenuItem::Standard(StandardItem {
        label: text.to_string(),
        enabled: false,
        ..Default::default()
    })
}

/// Opens the config file with xdg-open without blocking the menu.
fn open_config() {
    let path = config::config_path();
    std::thread::spawn(move || {
        let _ = Command::new("xdg-open")
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

fn open_status_page() {
    const URL: &str = "https://status.claude.com";
    std::thread::spawn(move || {
        let _ = Command::new("xdg-open")
            .arg(URL)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

impl Tray for UsageTray {
    fn id(&self) -> String {
        "claude-usage-tray".into()
    }

    fn title(&self) -> String {
        "Claude usage".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![self.icon.clone()]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "Claude usage".into(),
            ..Default::default()
        }
    }

    /// Menu layout:
    /// usage lines · Refresh now · Edit limits · Claude status block · Open status page · Quit
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> =
            self.usage_lines.iter().map(|l| info_item(l)).collect();
        items.extend([
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "Refresh now".into(),
                activate: Box::new(|t: &mut UsageTray| {
                    let _ = t.refresh_tx.send(());
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "Edit limits".into(),
                activate: Box::new(|_: &mut UsageTray| open_config()),
                ..Default::default()
            }),
            MenuItem::Separator,
        ]);
        // Claude status (status.claude.com), at the bottom of the menu.
        items.extend(self.status_lines.iter().map(|l| info_item(l)));
        items.extend([
            MenuItem::Standard(StandardItem {
                label: "Open status.claude.com".into(),
                activate: Box::new(|_: &mut UsageTray| open_status_page()),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "Quit".into(),
                activate: Box::new(|_: &mut UsageTray| {
                    std::process::exit(0);
                }),
                ..Default::default()
            }),
        ]);
        items
    }
}

/// Short token format: "1.50M" or "300k".
pub fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1e6)
    } else {
        format!("{:.0}k", n as f64 / 1e3)
    }
}

/// Time until `t` as "2h 05m" or "1d 3h"; "—" if there is no date.
pub fn time_left(t: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let Some(t) = t else {
        return "—".into();
    };
    let minutes = ((t - now).num_seconds() / 60).max(0);
    if minutes >= 1440 {
        format!("{}d {}h", minutes / 1440, minutes % 1440 / 60)
    } else {
        format!("{}h {:02}m", minutes / 60, minutes % 60)
    }
}

/// Local reset time of the 5-hour window: "16:40".
pub fn reset_hhmm(t: Option<DateTime<Utc>>) -> String {
    t.map(|t| t.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_else(|| "—".into())
}

/// Local day and time of the weekly reset: "13/12 09:00".
pub fn reset_day_hhmm(t: Option<DateTime<Utc>>) -> String {
    t.map(|t| t.with_timezone(&Local).format("%d/%m %H:%M").to_string())
        .unwrap_or_else(|| "—".into())
}

/// Age of a data point: "less than 1 min ago", "7 min ago", "2h 10m ago".
pub fn age_text(then: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let minutes = (now - then).num_minutes().max(0);
    match minutes {
        0 => "less than 1 min ago".into(),
        1..=59 => format!("{minutes} min ago"),
        _ => format!("{}h {:02}m ago", minutes / 60, minutes % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    #[test]
    fn formats_tokens() {
        assert_eq!(fmt_tokens(1_500_000), "1.50M");
        assert_eq!(fmt_tokens(300_000), "300k");
        assert_eq!(fmt_tokens(0), "0k");
    }

    #[test]
    fn formats_time_left() {
        let now = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        assert_eq!(time_left(None, now), "—");
        assert_eq!(time_left(Some(now + Duration::minutes(125)), now), "2h 05m");
        assert_eq!(time_left(Some(now + Duration::hours(27)), now), "1d 3h");
        assert_eq!(time_left(Some(now - Duration::minutes(5)), now), "0h 00m");
    }

    #[test]
    fn formats_age() {
        let now = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        assert_eq!(age_text(now, now), "less than 1 min ago");
        assert_eq!(age_text(now - Duration::minutes(7), now), "7 min ago");
        assert_eq!(age_text(now - Duration::minutes(130), now), "2h 10m ago");
    }
}
