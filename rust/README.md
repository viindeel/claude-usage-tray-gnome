# claude-usage-tray (Rust)

> This is the Rust version. The Python version is in [`../python`](../python/README.md). Memory comparison in the [main README](../README.md).

A GNOME top-bar indicator that shows your Claude Code usage in the 5-hour window and the weekly window. It is a Rust port of the Python indicator: a single binary, with no Python, GTK or cairo needed at runtime.

![Top bar with the indicator](../docs/barra.png)

## What it shows

- An icon with two bars, "5h" and "7d", each with its usage percentage.
- A menu with each window's percentage and reset time, how long is left, the data source, and when it was last updated.
- Actions: "Refresh now", "Edit limits" (opens the configuration) and "Quit".

Percentages come from the usage endpoint of Claude Code. If it fails, the indicator shows the last real data it got, with its age. It only estimates tokens from the local logs in `~/.claude/projects` if there has never been real data, and it says so in the menu.

If the endpoint answers with HTTP 429 (rate limit), the indicator waits before asking again: 5 minutes, then 10, 20, 40 and at most 60 minutes. It honours the `Retry-After` header when the server sends one. The wait resets after the first successful response.

> **Warning:** the endpoint `https://api.anthropic.com/api/oauth/usage` is not officially documented and can change or stop working without notice. In that case the indicator falls back to the local estimate.

## Requirements

- GNOME with the **AppIndicator / KStatusNotifierItem** extension (package `gnome-shell-extension-appindicator` on Debian/Ubuntu) enabled.
- Claude Code installed and signed in (the file `~/.claude/.credentials.json` must exist).
- To compile: stable Rust with `cargo` (for example, via [rustup](https://rustup.rs)).

## Installation

```bash
git clone https://github.com/viindeel/claude-usage-tray-gnome.git
cd claude-usage-tray-gnome/rust
cargo build --release
./install.sh
```

`install.sh` copies the binary to `~/.local/bin/claude-usage-tray` and creates `~/.config/autostart/claude-usage-tray.desktop` with the absolute path, so it starts when you log in. Make sure `~/.local/bin` is in your `PATH` if you want to launch it by hand.

To start it now:

```bash
~/.local/bin/claude-usage-tray &
```

## Configuration

File: `~/.config/claude-usage-tray/config.json`. It is created with the default values if missing, and it is read again on every refresh.

```json
{
  "limit_5h_tokens": 2000000,
  "limit_week_tokens": 20000000,
  "count_cache_reads": false,
  "refresh_seconds": 60
}
```

- `limit_5h_tokens` and `limit_week_tokens`: limits used only for the local estimate.
- `count_cache_reads`: if `true`, cache-read tokens count in the estimate.
- `refresh_seconds`: refresh interval.

## Development

```bash
cargo test
cargo clippy
```

Layout: `config.rs` (configuration), `usage_api.rs` (endpoint client and token reading), `local_estimate.rs` (estimate from the JSONL logs), `icon.rs` (icon drawing), `tray.rs` (menu and indicator) and `main.rs` (refresh loop).

## Memory usage

See the table in the [main README](../README.md).

Measured on one laptop with Ubuntu and GNOME, so it is an indication, not a thorough benchmark. To repeat it, build this version and run `../bench/measure_ram.sh` from the repository.

## Privacy

The token in `~/.claude/.credentials.json` is only sent to Anthropic's endpoint. It is never printed or stored anywhere else.

## License

MIT. See [LICENSE](../LICENSE). The embedded font `assets/NotoSans-Bold.ttf` is Noto Sans, under the SIL Open Font License 1.1 (text in `assets/NotoSans-LICENSE.txt`).
