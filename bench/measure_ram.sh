#!/usr/bin/env bash
# Compares the memory use of the Rust and the Python versions.
# Each version is started SAMPLES times, DURATION seconds each time.
#   Average RSS: mean of VmRSS from second 3 on (ignores startup).
#   Peak RSS: VmHWM (the high-water mark the kernel records), averaged over the samples.
# Requires a graphical session (the Python version needs GTK).
set -euo pipefail

DURATION=${DURATION:-8}
SAMPLES=${SAMPLES:-3}
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_BIN=${RUST_BIN:-$HERE/../rust/target/release/claude-usage-tray}
PY_SCRIPT=${PY_SCRIPT:-$HERE/../python/claude_usage_tray.py}

[[ -x "$RUST_BIN" ]] || { echo "Missing $RUST_BIN. Build it with: cd rust && cargo build --release" >&2; exit 1; }
[[ -f "$PY_SCRIPT" ]] || { echo "Missing $PY_SCRIPT" >&2; exit 1; }

measure() {
  local name=$1; shift
  local rss_sum=0 rss_n=0 hwm_sum=0
  for ((i = 1; i <= SAMPLES; i++)); do
    "$@" >/dev/null 2>&1 &
    local pid=$! hwm=0
    for ((t = 1; t <= DURATION; t++)); do
      sleep 1
      [[ -r /proc/$pid/status ]] || break
      if (( t >= 3 )); then
        rss_sum=$((rss_sum + $(awk '/^VmRSS/{print $2}' /proc/$pid/status)))
        rss_n=$((rss_n + 1))
      fi
      hwm=$(awk '/^VmHWM/{print $2}' /proc/$pid/status)
    done
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    hwm_sum=$((hwm_sum + hwm))
  done
  printf '| %s | %d MB | %d MB |\n' "$name" \
    $((rss_sum / rss_n / 1024)) $((hwm_sum / SAMPLES / 1024))
}

echo "| Version | Average RSS | Peak RSS |"
echo "|---|---|---|"
measure "Rust (ksni, ureq, fontdue)" "$RUST_BIN"
measure "Python (GTK 3, AppIndicator, cairo)" python3 "$PY_SCRIPT"
