# claude-usage-tray

A top-bar indicator for GNOME (Linux) and the macOS menu bar that shows your Claude Code usage: the **5-hour** window and the **weekly** window, with the percentage used and the time left until each reset.

![Indicator in the GNOME top bar](docs/barra.png)

There are versions for Linux and macOS, with the same behaviour:

| | Version | Platform | Guide |
|---|---|---|---|
| 🦀 | **Rust** (recommended) | Linux (GNOME) | [rust/README.md](rust/README.md) |
| 🐍 | **Python** | Linux (GNOME) | [python/README.md](python/README.md) |
| 🍎 | **Swift** (experimental, not tested yet) | macOS 13+ | [macos/README.md](macos/README.md) |

## Memory usage

Measured on a laptop running Ubuntu and GNOME with [`bench/measure_ram.sh`](bench/measure_ram.sh): 3 runs of 8 s per version. The measurement was taken with the Rust version from before the latest menu and backoff changes.

| Version | Average RSS | Peak RSS |
|---|---|---|
| **Rust** (ksni, ureq, fontdue) | **18 MB** | **18 MB** |
| Python (GTK 3, AppIndicator, cairo) | 57 MB | 57 MB |

The Rust version uses roughly a third of the memory. This is one machine and a short measurement, so treat it as an indication, not a thorough benchmark. To repeat it:

```bash
cd rust && cargo build --release && cd ..
./bench/measure_ram.sh
```

It needs a graphical session, because the Python version requires GTK.

## Which one to choose

- **Rust:** a single binary with no Python or GTK at runtime, and much lower memory use. You need to compile it with `cargo`.
- **Python:** easier to read and modify, and it installs without compiling, using your distro's GTK packages.

## What it shows and how it works

- The icon has two bars, "5h" and "7d", each with its percentage.
- The menu lists every usage limit Claude reports (session, weekly, per model when your plan has them) with a colour for its severity, the reset time and how long is left, plus this week's usage split by product (Claude Code, Chats, Cowork…).
- Every 60 seconds (configurable, minimum 30 s) it fetches the real percentage from Anthropic's API using your local Claude Code token.
- If the API does not respond, it shows the last real data with its age. It only estimates from your local logs if there has never been real data, and it says so.
- At the bottom of the menu, a **Claude status** section mirrors [status.claude.com](https://status.claude.com): overall status, every service, open incidents and maintenance in progress.

## Upgrading on Linux (Mint, Ubuntu, etc.)

**From the `.deb` (recommended):** download `claude-usage-tray_2.2.0_amd64.deb` from the [latest release](https://github.com/viindeel/claude-usage-tray-gnome/releases), verify with `SHA256SUMS`, then install over your existing package:

```bash
sudo apt install ./claude-usage-tray_2.2.0_amd64.deb
```

Restart the indicator (log out/in, or kill `claude-usage-tray` and let autostart run it again). Config in `~/.config/claude-usage-tray/config.json` is kept.

**From source:**

```bash
cd claude-usage-tray-gnome/rust
git pull
cargo build --release
./install.sh
```

If you use the system-wide `.deb` autostart (`/etc/xdg/autostart`), disable the user autostart from `install.sh` or prefer only one autostart entry to avoid two instances.

## Releases

Tagged releases (`v*`) are built by GitHub Actions: Linux x86_64 binary, `.deb`, and checksums. To publish after merging, tag and push:

```bash
git tag v2.2.0
git push origin v2.2.0
```

## Disclaimer

The endpoint `https://api.anthropic.com/api/oauth/usage` is **not officially documented**. It can change or stop working at any time. Check Anthropic's terms of use before using these tools.

The token in `~/.claude/.credentials.json` is only sent to Anthropic. Never upload that file.

## License

MIT. See [LICENSE](LICENSE).
