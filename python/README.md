# claude-usage-tray (Python)

> **Note (v2.1.0):** Claude service status in the tray menu is implemented in the [Rust](../rust/README.md) and [macOS](../macos/README.md) versions first. Python parity is planned as a follow-up.

> This is the Python version. The Rust version is in [`../rust`](../rust/README.md). Memory comparison in the [main README](../README.md).

A GNOME top-bar indicator (Linux) that shows your Claude Code usage: the **5-hour** window and the **weekly** window, with the percentage used and the time left until each reset.

[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](../LICENSE)
![Python 3](https://img.shields.io/badge/python-3-blue.svg)
![Platform](https://img.shields.io/badge/platform-Linux%20%2F%20GNOME-orange.svg)

![Indicator in the GNOME top bar](../docs/barra.png)

## Requirements

- Linux with GNOME Shell and the application indicator extension (AppIndicator / KStatusNotifierItem), which is enabled by default on Ubuntu.
- Python 3 with GTK 3, AyatanaAppIndicator3 and pycairo:

```bash
sudo apt install python3-gi gir1.2-gtk-3.0 gir1.2-ayatanaappindicator3-0.1 python3-cairo
```

- Claude Code installed and signed in (the indicator reads `~/.claude/.credentials.json` and the logs in `~/.claude/projects/`).

## Installation

```bash
git clone https://github.com/viindeel/claude-usage-tray-gnome.git
cd claude-usage-tray-gnome/python
./install.sh
```

`install.sh` copies the script to `~/.local/share/claude-usage-tray/` and creates an autostart entry in `~/.config/autostart/`. To start it without logging out:

```bash
python3 ~/.local/share/claude-usage-tray/claude_usage_tray.py &
```

## How it works

1. Every 60 seconds it fetches the real usage percentage from Anthropic's API, using your local Claude Code token.
2. If that request fails (no network, expired token, rate limit), it computes an **estimate** by adding up the tokens in your local logs `~/.claude/projects/**/*.jsonl`. The menu shows the source of the data.
3. The menu shows the percentage, the time until the reset, and when it was last updated.

## Configuration

The first run creates `~/.config/claude-usage-tray/config.json`:

| Key | Default | Meaning |
|---|---|---|
| `limit_5h_tokens` | `2000000` | Tokens counted as 100% in the 5-hour window (used only for the local estimate) |
| `limit_week_tokens` | `20000000` | Tokens counted as 100% in the weekly window (used only for the local estimate) |
| `count_cache_reads` | `false` | Whether cache-read tokens also count in the local estimate |
| `refresh_seconds` | `60` | Refresh interval |

The default limits are approximations, not official Anthropic figures. Adjust them if the estimate does not match what you see in Claude.

## FAQ

**Does it work on Fedora, Arch or other distros?**
Yes, if you have GNOME with AppIndicator support. Replace the dependency command with your distro's equivalent (the `gi` bindings, GTK 3, AyatanaAppIndicator3 and pycairo).

**Does it work on KDE, XFCE or Windows?**
Not tested on KDE or XFCE. It does not work on Windows or macOS as is.

**What happens if Anthropic changes or closes the endpoint?**
The indicator automatically switches to the local estimate from your logs. The menu shows the data source ("API" or "local"), so you always know what you are looking at.

**Why does the local estimate not match what I see in Claude?**
The default limits are approximate. Adjust `limit_5h_tokens` and `limit_week_tokens` in `~/.config/claude-usage-tray/config.json`.

**Does my data leave my machine?**
Only your token is sent, to `api.anthropic.com`, to read your usage percentage. There is no telemetry and no servers of our own.

**How do I uninstall it?**
Delete `~/.local/share/claude-usage-tray/`, `~/.config/autostart/claude-usage-tray.desktop` and, if you want, `~/.config/claude-usage-tray/`.

## Disclaimer

This project uses an Anthropic API endpoint (`/api/oauth/usage`) that is **not officially documented**. It can change or stop working at any time. Check Anthropic's terms of use before using it.

The token is never shown or stored outside your machine. Never upload `~/.claude/.credentials.json`.

## Contributing

Issues and pull requests are welcome, especially reports from distros or desktops where it works or fails.
