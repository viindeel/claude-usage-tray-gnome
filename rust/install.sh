#!/usr/bin/env bash
# Installs claude-usage-tray for the current user (no root needed).
# Requires a previous build: cargo build --release
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_SRC="$HERE/target/release/claude-usage-tray"
BIN_DEST="$HOME/.local/bin/claude-usage-tray"
AUTOSTART="$HOME/.config/autostart/claude-usage-tray.desktop"

[[ -x "$BIN_SRC" ]] || {
  echo "Missing $BIN_SRC. Build it first with: cargo build --release" >&2
  exit 1
}

mkdir -p "$(dirname "$BIN_DEST")" "$(dirname "$AUTOSTART")"
install -m 755 "$BIN_SRC" "$BIN_DEST"

cat > "$AUTOSTART" <<EOF
[Desktop Entry]
Type=Application
Name=Claude Usage Tray
Comment=Uso de Claude Code (5h y semanal) en la barra superior
Exec=$BIN_DEST
X-GNOME-Autostart-enabled=true
X-GNOME-Autostart-Delay=5
Terminal=false
EOF

echo "Binary installed to $BIN_DEST"
echo "Autostart entry: $AUTOSTART"
echo "To start it now: $BIN_DEST &"
