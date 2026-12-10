//! Local token estimate from ~/.claude/projects/**/*.jsonl.
//! Only used as a fallback when the usage endpoint does not respond.

use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Duration of a Claude Code billing block.
pub const BLOCK_HOURS: i64 = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub ts: DateTime<Utc>,
    pub tokens: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    pub tokens_5h: u64,
    pub reset_5h: Option<DateTime<Utc>>,
    pub tokens_week: u64,
    pub reset_week: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
}

/// Deduplication key: (message.id, requestId).
pub type SeenKeys = HashSet<(String, Option<String>)>;

/// Reads JSONL lines and returns the usage events of assistant messages.
/// Repeated messages (same message.id and requestId) are counted once;
/// messages without a message.id are not deduplicated.
pub fn parse_reader<R: BufRead>(reader: R, count_cache_reads: bool, seen: &mut SeenKeys) -> Vec<Event> {
    let mut out = Vec::new();
    for line in reader.lines() {
        let Ok(line) = line else {
            continue;
        };
        if !line.contains("\"usage\"") {
            continue;
        }
        let Ok(rec) = serde_json::from_str::<Record>(&line) else {
            continue;
        };
        if rec.kind.as_deref() != Some("assistant") {
            continue;
        }
        let Some(msg) = rec.message else {
            continue;
        };
        let Some(usage) = msg.usage else {
            continue;
        };
        if let Some(id) = msg.id.as_deref().filter(|s| !s.is_empty()) {
            if !seen.insert((id.to_string(), rec.request_id.clone())) {
                continue;
            }
        }
        let Some(ts) = rec
            .timestamp
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        else {
            continue;
        };
        let mut tokens = usage.input_tokens.unwrap_or(0)
            + usage.output_tokens.unwrap_or(0)
            + usage.cache_creation_input_tokens.unwrap_or(0);
        if count_cache_reads {
            tokens += usage.cache_read_input_tokens.unwrap_or(0);
        }
        out.push(Event {
            ts: ts.with_timezone(&Utc),
            tokens,
        });
    }
    out
}

fn collect_jsonl(dir: &Path, cutoff: SystemTime, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_jsonl(&path, cutoff, out);
        } else if file_type.is_file()
            && path.extension().and_then(|e| e.to_str()) == Some("jsonl")
        {
            let Ok(modified) = entry.metadata().and_then(|m| m.modified()) else {
                continue;
            };
            if modified >= cutoff {
                out.push(path);
            }
        }
    }
}

/// Loads the events of all .jsonl files modified since `since - 1 day`
/// (same cut-off as the Python version), sorted by date.
pub fn load_events(root: &Path, since: DateTime<Utc>, count_cache_reads: bool) -> Vec<Event> {
    let cutoff_dt = since - Duration::days(1);
    let cutoff = UNIX_EPOCH + std::time::Duration::from_secs(cutoff_dt.timestamp().max(0) as u64);
    let mut files = Vec::new();
    collect_jsonl(root, cutoff, &mut files);
    files.sort();

    let mut seen = SeenKeys::new();
    let mut events = Vec::new();
    for file in &files {
        if let Ok(f) = File::open(file) {
            events.extend(parse_reader(BufReader::new(f), count_cache_reads, &mut seen));
        }
    }
    events.sort_by(|a, b| a.ts.cmp(&b.ts).then(a.tokens.cmp(&b.tokens)));
    events
}

/// Truncates a timestamp to the start of its hour (UTC).
fn floor_hour(t: DateTime<Utc>) -> DateTime<Utc> {
    let s = t.timestamp();
    DateTime::from_timestamp(s - s.rem_euclid(3600), 0).unwrap_or(t)
}

/// Computes the active 5-hour block and the weekly window (last 7 days).
/// `events` must be sorted by date.
pub fn estimate(events: &[Event], now: DateTime<Utc>) -> Estimate {
    let week_start = now - Duration::days(7);
    let in_week = || events.iter().filter(|e| e.ts > week_start);
    let tokens_week: u64 = in_week().map(|e| e.tokens).sum();
    let reset_week = in_week().map(|e| e.ts).min().map(|t| t + Duration::days(7));

    // A block starts at the hour of the first message after the previous one expired.
    let block = Duration::hours(BLOCK_HOURS);
    let mut start: Option<DateTime<Utc>> = None;
    let mut tot = 0u64;
    for e in events {
        let new_block = match start {
            None => true,
            Some(s) => e.ts >= s + block,
        };
        if new_block {
            start = Some(floor_hour(e.ts));
            tot = 0;
        }
        tot += e.tokens;
    }
    let (tokens_5h, reset_5h) = match start {
        Some(s) if now < s + block => (tot, Some(s + block)),
        _ => (0, None),
    };

    Estimate {
        tokens_5h,
        reset_5h,
        tokens_week,
        reset_week,
    }
}

/// Full estimate read from ~/.claude/projects.
pub fn compute_from_disk(now: DateTime<Utc>, count_cache_reads: bool) -> Estimate {
    let root = crate::config::home_dir().join(".claude/projects");
    let events = load_events(&root, now - Duration::days(7), count_cache_reads);
    estimate(&events, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 10, h, m, 0).unwrap()
    }

    fn ev(ts: DateTime<Utc>, tokens: u64) -> Event {
        Event { ts, tokens }
    }

    fn assistant_line(ts: &str, id: Option<&str>, req: &str, input: u64, cache_read: u64) -> String {
        let id_part = match id {
            Some(i) => format!("\"id\":\"{i}\","),
            None => String::new(),
        };
        let usage = format!(
            "{{\"input_tokens\":{input},\"output_tokens\":0,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":{cache_read}}}"
        );
        format!(
            "{{\"type\":\"assistant\",\"timestamp\":\"{ts}\",\"requestId\":\"{req}\",\"message\":{{{id_part}\"usage\":{usage}}}}}"
        )
    }

    #[test]
    fn messages_within_5h_form_one_block() {
        let events = vec![ev(at(10, 30), 100), ev(at(11, 0), 50)];
        let e = estimate(&events, at(12, 0));
        assert_eq!(e.tokens_5h, 150);
        // The block starts on the hour (10:00), so it expires at 15:00.
        assert_eq!(e.reset_5h, Some(at(15, 0)));
    }

    #[test]
    fn message_after_expiry_opens_new_block() {
        let events = vec![ev(at(10, 30), 100), ev(at(15, 45), 70)];
        let e = estimate(&events, at(16, 0));
        assert_eq!(e.tokens_5h, 70);
        assert_eq!(e.reset_5h, Some(at(20, 0)));
    }

    #[test]
    fn expired_block_is_not_counted() {
        let events = vec![ev(at(10, 30), 100)];
        let e = estimate(&events, at(15, 0));
        assert_eq!(e.tokens_5h, 0);
        assert_eq!(e.reset_5h, None);
    }

    #[test]
    fn week_excludes_events_older_than_7_days() {
        let old = Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap();
        let recent = Utc.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap();
        let events = vec![ev(old, 1000), ev(recent, 200)];
        let e = estimate(&events, at(12, 0));
        assert_eq!(e.tokens_week, 200);
        assert_eq!(e.reset_week, Some(recent + Duration::days(7)));
    }

    #[test]
    fn no_events_means_no_reset() {
        let e = estimate(&[], at(12, 0));
        assert_eq!(e, Estimate { tokens_5h: 0, reset_5h: None, tokens_week: 0, reset_week: None });
    }

    #[test]
    fn dedups_by_message_id_and_request_id() {
        let line = assistant_line("2026-12-10T10:00:00.000Z", Some("msg_1"), "req_1", 100, 0);
        let text = format!("{line}\n{line}\n");
        let mut seen = SeenKeys::new();
        let events = parse_reader(text.as_bytes(), false, &mut seen);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].tokens, 100);
    }

    #[test]
    fn same_message_id_different_request_id_not_deduplicated() {
        let a = assistant_line("2026-12-10T10:00:00Z", Some("msg_1"), "req_1", 100, 0);
        let b = assistant_line("2026-12-10T10:01:00Z", Some("msg_1"), "req_2", 100, 0);
        let text = format!("{a}\n{b}\n");
        let mut seen = SeenKeys::new();
        assert_eq!(parse_reader(text.as_bytes(), false, &mut seen).len(), 2);
    }

    #[test]
    fn no_message_id_not_deduplicated() {
        let line = assistant_line("2026-12-10T10:00:00Z", None, "req_1", 100, 0);
        let text = format!("{line}\n{line}\n");
        let mut seen = SeenKeys::new();
        assert_eq!(parse_reader(text.as_bytes(), false, &mut seen).len(), 2);
    }

    #[test]
    fn cache_reads_only_when_configured() {
        let line = assistant_line("2026-12-10T10:00:00Z", Some("m"), "r", 10, 900);
        let mut seen = SeenKeys::new();
        assert_eq!(parse_reader(line.as_bytes(), false, &mut seen)[0].tokens, 10);
        let mut seen = SeenKeys::new();
        assert_eq!(parse_reader(line.as_bytes(), true, &mut seen)[0].tokens, 910);
    }

    #[test]
    fn ignores_non_assistant_or_no_usage_lines() {
        let user = r#"{"type":"user","timestamp":"2026-12-10T10:00:00Z","message":{"usage":{"input_tokens":5}}}"#;
        let no_usage = r#"{"type":"assistant","timestamp":"2026-12-10T10:00:00Z","message":{"content":"usage"}}"#;
        let broken = "{no json \"usage\"";
        let text = format!("{user}\n{no_usage}\n{broken}\n");
        let mut seen = SeenKeys::new();
        assert!(parse_reader(text.as_bytes(), false, &mut seen).is_empty());
    }

    #[test]
    fn timezone_normalized_to_utc() {
        let line = assistant_line("2026-12-10T12:00:00+02:00", Some("m"), "r", 1, 0);
        let mut seen = SeenKeys::new();
        let events = parse_reader(line.as_bytes(), false, &mut seen);
        assert_eq!(events[0].ts, at(10, 0));
    }
}
