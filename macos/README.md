# claude-usage-tray (macOS)

> **Status: experimental, not tested on a Mac yet.** It was written without access to macOS, so it has not been compiled or run. If you try it, please open an issue with what happened, especially the output of `./build-app.sh` and `swift test`.
>
> The Linux versions are in [`../rust`](../rust/README.md) and [`../python`](../python/README.md).

A native macOS menu bar app that shows your Claude Code usage: the **5-hour** window and the **weekly** window, with the percentage used and the time left until each reset. It does the same as the Linux versions:

- Menu bar: an icon with two bars (5h on top, 7d below) and the text `29% · 33%`.
- Menu: each window's percentage, reset time and time left, when it was last updated, and where the data comes from.
- Actions: "Refresh now", "Edit limits", "Open at login" and "Quit".
- If the API fails, it shows the last real data with its age. It only estimates from the local logs if there has never been real data.
- After HTTP 429 it waits 5, 10, 20, 40 and at most 60 minutes, and honours `Retry-After`.

## Requirements

- macOS 13 (Ventura) or newer.
- Xcode, or the Command Line Tools (`xcode-select --install`), with Swift 5.9 or newer.
- Claude Code installed and signed in.

## Build and install

```bash
git clone https://github.com/viindeel/claude-usage-tray-gnome.git
cd claude-usage-tray-gnome/macos
swift test            # optional: tests of the core logic (may need the full Xcode, not just the Command Line Tools)
./build-app.sh
cp -R "build/Claude Usage Tray.app" /Applications/
open "/Applications/Claude Usage Tray.app"
```

Because you build it on your own Mac, Gatekeeper does not block it: only apps downloaded from the internet get the quarantine flag.

To start it at login, use **Open at login** in the menu, or add it in System Settings → General → Login Items.

## Credentials

The app reads the Claude Code OAuth token from:

1. `~/.claude/.credentials.json`, if it exists.
2. Otherwise, the Keychain item that Claude Code uses on macOS, `Claude Code-credentials`.

The first time, macOS asks whether "Claude Usage Tray" may read that Keychain item. Choose **Always Allow**. Because the build is only ad-hoc signed, macOS may ask again after each rebuild.

> The Keychain item name is based on how Claude Code stores credentials on macOS, but it still needs checking on a real Mac. If the menu shows "no credentials", run `security find-generic-password -s "Claude Code-credentials"` in Terminal and report the result (without the password) in an issue.

The token is only sent to Anthropic's endpoint. It is never printed or stored anywhere else.

## Configuration

Same file as on Linux: `~/.config/claude-usage-tray/config.json`. It is created with the defaults if missing, and read again on every refresh.

The menu includes a **Claude status** section (same data sources as the Rust version) and **Open status page**.

| Key | Default | Meaning |
|---|---|---|
| `limit_5h_tokens` | `2000000` | Tokens counted as 100% in the 5-hour window (local estimate only) |
| `limit_week_tokens` | `20000000` | Tokens counted as 100% in the week (local estimate only) |
| `count_cache_reads` | `false` | Whether cache-read tokens count in the local estimate |
| `refresh_seconds` | `60` | Refresh interval |

## Layout

- `Sources/UsageCore`: logic without AppKit (config, API parsing, local estimate, menu text). Covered by `swift test`.
- `Sources/ClaudeUsageTray`: the menu bar app (AppKit), the Keychain reader and the HTTP client.
- `build-app.sh` and `Info.plist`: build the `.app` bundle.

## Disclaimer

The endpoint `https://api.anthropic.com/api/oauth/usage` is not officially documented and can change or stop working at any time.
