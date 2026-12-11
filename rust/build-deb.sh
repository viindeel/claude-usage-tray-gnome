#!/usr/bin/env bash
# Build claude-usage-tray release binary and a .deb matching the v2.0.0 layout.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
VERSION="$(awk -F\" '/^version/ {print $2; exit}' "$HERE/Cargo.toml")"
PKG="claude-usage-tray_${VERSION}_amd64"
STAGE="$HERE/target/deb-stage"
ROOT="$STAGE/$PKG"

cargo build --release --manifest-path "$HERE/Cargo.toml"

rm -rf "$STAGE"
mkdir -p "$ROOT/usr/bin" "$ROOT/etc/xdg/autostart" \
  "$ROOT/usr/share/doc/claude-usage-tray"

install -m 755 "$HERE/target/release/claude-usage-tray" "$ROOT/usr/bin/"

cat > "$ROOT/etc/xdg/autostart/claude-usage-tray.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Claude Usage Tray
Comment=Claude Code usage (5-hour and weekly) in the top bar
Exec=/usr/bin/claude-usage-tray
X-GNOME-Autostart-enabled=true
X-GNOME-Autostart-Delay=5
Terminal=false
EOF

gzip -c -9 "$HERE/README.md" > "$ROOT/usr/share/doc/claude-usage-tray/README.md.gz"

cat > "$ROOT/usr/share/doc/claude-usage-tray/copyright" <<'EOF'
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: claude-usage-tray
Source: https://github.com/viindeel/claude-usage-tray-gnome

Files: *
Copyright: claude-usage-tray contributors
License: MIT
 Permission is hereby granted, free of charge, to any person obtaining a copy
 of this software and associated documentation files (the "Software"), to deal
 in the Software without restriction, including without limitation the rights
 to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 copies of the Software, and to permit persons to whom the Software is
 furnished to do so, subject to the following conditions:
 .
 The above copyright notice and this permission notice shall be included in all
 copies or substantial portions of the Software.
 .
 THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 SOFTWARE.
EOF

mkdir -p "$ROOT/DEBIAN"
cat > "$ROOT/DEBIAN/control" <<EOF
Package: claude-usage-tray
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: amd64
Depends: libc6 (>= 2.39)
Recommends: gnome-shell-extension-appindicator
Maintainer: claude-usage-tray contributors <https://github.com/viindeel/claude-usage-tray-gnome>
Homepage: https://github.com/viindeel/claude-usage-tray-gnome
Description: GNOME top-bar indicator for Claude Code usage
 Shows the 5-hour and weekly Claude Code usage windows in the GNOME top bar,
 with the percentage used and the time until each reset. Single binary, no
 Python or GTK needed at runtime. Requires the AppIndicator GNOME extension.
EOF

DEB_OUT="$HERE/target/${PKG}.deb"
dpkg-deb --build --root-owner-group "$ROOT" "$DEB_OUT"
echo "Wrote $DEB_OUT"