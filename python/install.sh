#!/usr/bin/env bash
# Installs claude-usage-tray for the current user (no root needed).
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST="$HOME/.local/share/claude-usage-tray"
AUTOSTART="$HOME/.config/autostart/claude-usage-tray.desktop"

for cmd in python3; do
  command -v "$cmd" >/dev/null || { echo "Missing $cmd" >&2; exit 1; }
done
python3 -c "import gi, cairo" 2>/dev/null || {
  echo "Missing dependencies. Install them with:" >&2
  echo "  sudo apt install python3-gi gir1.2-gtk-3.0 gir1.2-ayatanaappindicator3-0.1 python3-cairo" >&2
  exit 1
}

mkdir -p "$DEST" "$(dirname "$AUTOSTART")"
install -m 755 "$HERE/claude_usage_tray.py" "$DEST/claude_usage_tray.py"

cat > "$AUTOSTART" <<EOF
[Desktop Entry]
Type=Application
Name=Claude Usage Tray
Comment=Claude Code usage (5h and weekly) in the top bar
Exec=python3 $DEST/claude_usage_tray.py
X-GNOME-Autostart-enabled=true
X-GNOME-Autostart-Delay=5
Terminal=false
EOF

echo "Installed to $DEST"
echo "It will start at login. To start it now:"
echo "  python3 $DEST/claude_usage_tray.py &"
