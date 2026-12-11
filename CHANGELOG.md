# Changelog

All notable changes to this project are documented here.

## [2.2.0] — 2026-12-11

### Added

- **All usage limits** in the menu (Rust): every limit the usage endpoint reports (current session, weekly, per model such as Opus or Sonnet when the plan has them), each with a severity colour (🟢 / 🟡 / 🔴) from the server.
- **Weekly usage by product**: share of the weekly limit used by Claude Code, Chats, Cowork…, sorted from largest to smallest.
- **Extra usage** spend line when extra usage is enabled.

### Changed

- The **Claude status** block moves to the **bottom of the menu** (just above *Quit*) and mirrors status.claude.com: every top-level service, open incidents (up to 3) and maintenance in progress. The action is now *Open status.claude.com*.
- Reset times read as today's time, *tomorrow HH:MM*, or a date.
- The icon bars use the precise percentages when the server sends them.

### Fixed

- Long incident titles were cut by bytes, which could crash the tray with non-ASCII characters.
- The stale status line said "ago" twice.

## [2.1.0] — 2026-12-11

### Added

- **Claude service status** in the tray menu (Rust and macOS): overall status, Claude Code / API / claude.ai indicators, open incidents, 30-day success rates, last check time, and **Open status page** (`https://status.claude.com`). Public endpoints only; no OAuth token sent.
- Background polling: status summary about every **5 minutes**, availability metrics about **hourly**, independent of the usage refresh loop.
- Unit tests with JSON fixtures for status parsing (Rust; macOS `UsageCore`).
- GitHub Actions **Release** workflow: on tag `v*`, builds the Rust binary and `.deb` on `ubuntu-24.04`, uploads assets matching the v2.0.0 naming (`claude-usage-tray-linux-x86_64`, `claude-usage-tray_VERSION_amd64.deb`, `SHA256SUMS`).
- CI workflow: `cargo test` and `cargo clippy` on Ubuntu 24.04.

### Changed

- Version aligned to **2.1.0** (`Cargo.toml` and user-facing docs).
- Usage API: honors **`CLAUDE_CONFIG_DIR`** for credentials and project logs (`$CLAUDE_CONFIG_DIR/.credentials.json`, `$CLAUDE_CONFIG_DIR/projects`).
- Usage API: **HTTP 401/403** backs off for 30 minutes with a clear menu message (*token expired/invalid — open Claude Code*); does not rotate OAuth tokens.
- Config: minimum **`refresh_seconds`** is **30** (was effectively 1).
- README: Linux Mint / Ubuntu upgrade instructions (`.deb` and from source).

### Follow-up

- **Python** tray: Claude status section not yet ported (Rust + macOS in this release).

## [2.0.0] — 2026-12-10

- Rust and Python releases; `.deb` and standalone Linux binary on GitHub Releases.

## [1.0.0] — 2026-12-10

- Initial Python indicator.

[2.2.0]: https://github.com/viindeel/claude-usage-tray-gnome/compare/v2.1.0...v2.2.0
[2.1.0]: https://github.com/viindeel/claude-usage-tray-gnome/compare/v2.0.0...v2.1.0
[2.0.0]: https://github.com/viindeel/claude-usage-tray-gnome/releases/tag/v2.0.0
[1.0.0]: https://github.com/viindeel/claude-usage-tray-gnome/releases/tag/v1.0.0