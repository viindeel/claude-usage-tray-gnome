#!/usr/bin/env python3
"""Top-bar indicator showing Claude Code usage (5-hour and weekly windows).
Reads the local logs ~/.claude/projects/**/*.jsonl. Refreshes every 60 s."""
import urllib.error, json, glob, os, time, signal, tempfile, urllib.request
from datetime import datetime, timedelta, timezone
import gi
gi.require_version('Gtk', '3.0')
gi.require_version('AyatanaAppIndicator3', '0.1')
from gi.repository import Gtk, GLib, AyatanaAppIndicator3 as AI
import cairo

CFG = os.path.expanduser('~/.config/claude-usage-tray/config.json')
DEFAULT = {"limit_5h_tokens": 2_000_000, "limit_week_tokens": 20_000_000,
           "count_cache_reads": False, "refresh_seconds": 60}
ICON_DIR = tempfile.mkdtemp(prefix='claude-usage-')

def cfg():
    c = dict(DEFAULT)
    try: c.update(json.load(open(CFG)))
    except Exception: json.dump(DEFAULT, open(CFG, 'w'), indent=2)
    return c

def load_events(since, count_cache):
    seen, ev = set(), []
    cutoff = since.timestamp() - 86400
    for f in glob.glob(os.path.expanduser('~/.claude/projects/**/*.jsonl'), recursive=True):
        try:
            if os.path.getmtime(f) < cutoff: continue
            for line in open(f, errors='ignore'):
                if '"usage"' not in line: continue
                try: d = json.loads(line)
                except Exception: continue
                m = d.get('message') or {}
                u = m.get('usage')
                if not u or d.get('type') != 'assistant': continue
                key = (m.get('id'), d.get('requestId'))
                if key in seen and key[0]: continue
                seen.add(key)
                ts = datetime.fromisoformat(d['timestamp'].replace('Z', '+00:00'))
                n = (u.get('input_tokens', 0) + u.get('output_tokens', 0)
                     + u.get('cache_creation_input_tokens', 0)
                     + (u.get('cache_read_input_tokens', 0) if count_cache else 0))
                ev.append((ts, n))
        except Exception: pass
    ev.sort()
    return ev

def compute(c):
    now = datetime.now(timezone.utc)
    ev = load_events(now - timedelta(days=7), c['count_cache_reads'])
    week = sum(n for t, n in ev if t > now - timedelta(days=7))
    # 5-hour block: starts at the first message after the previous block expired
    start = None; tot = 0
    for t, n in ev:
        if start is None or t >= start + timedelta(hours=5):
            start, tot = t.replace(minute=0, second=0, microsecond=0), 0
        tot += n
    if start is None or now >= start + timedelta(hours=5):
        start, tot = None, 0
    reset5 = start + timedelta(hours=5) if start else None
    oldest = min((t for t, n in ev if t > now - timedelta(days=7)), default=None)
    return tot, reset5, week, (oldest + timedelta(days=7) if oldest else None)

TERRACOTA = (0xD9/255, 0x77/255, 0x57/255)   # #D97757, Claude's orange/terracotta

def rrect(c, x, y, w, h, r):
    c.new_sub_path()
    c.arc(x + w - r, y + r, r, -1.5708, 0); c.arc(x + w - r, y + h - r, r, 0, 1.5708)
    c.arc(x + r, y + h - r, r, 1.5708, 3.1416); c.arc(x + r, y + r, r, 3.1416, 4.7124)
    c.close_path()

def draw_icon(p5, pw, path):
    W, H = 200, 48
    s = cairo.ImageSurface(cairo.FORMAT_ARGB32, W, H); c = cairo.Context(s)
    c.select_font_face('Sans', cairo.FONT_SLANT_NORMAL, cairo.FONT_WEIGHT_BOLD)
    c.set_font_size(19); fo = cairo.FontOptions(); fo.set_antialias(cairo.ANTIALIAS_GRAY); c.set_font_options(fo)
    for lbl, p, y in (('5h', p5, 2), ('7d', pw, 26)):
        p = min(max(p, 0), 1.0); h = 20
        rrect(c, 0, y, W, h, 6); c.set_source_rgba(0.5, 0.5, 0.5, .35); c.fill()          # track
        if p > 0:
            c.save(); rrect(c, 0, y, W, h, 6); c.clip()
            c.set_source_rgb(*TERRACOTA); c.rectangle(0, y, max(W * p, 8), h); c.fill(); c.restore()
        for txt, x in ((lbl, 6), (f'{p*100:.0f}%', None)):
            e = c.text_extents(txt); xx = x if x is not None else W - e.width - 8
            c.set_source_rgba(0, 0, 0, .55); c.move_to(xx + 1, y + 16); c.show_text(txt)
            c.set_source_rgb(1, 1, 1); c.move_to(xx, y + 15); c.show_text(txt)
    s.write_to_png(path)

CRED = os.path.expanduser('~/.claude/.credentials.json')
_backoff_until = 0

def fetch_api():
    """Real percentages (as other tools such as claude-usage-tray or claudewatch do)."""
    global _backoff_until
    if time.time() < _backoff_until: raise RuntimeError('backoff')
    tok = json.load(open(CRED))['claudeAiOauth']['accessToken']
    req = urllib.request.Request('https://api.anthropic.com/api/oauth/usage', headers={
        'Authorization': 'Bearer ' + tok, 'anthropic-beta': 'oauth-2025-04-20',
        'User-Agent': 'claude-code/2.1.0', 'Accept': 'application/json'})
    try:
        d = json.load(urllib.request.urlopen(req, timeout=10))
    except urllib.error.HTTPError as e:
        if e.code == 429: _backoff_until = time.time() + 300
        raise
    def win(k):
        w = d.get(k) or {}
        r = w.get('resets_at')
        r = datetime.fromisoformat(r.replace('Z', '+00:00')) if r else None
        return (w.get('utilization') or 0) / 100.0, r
    return win('five_hour'), win('seven_day')

def fmt(n): return f'{n/1e6:.2f}M' if n >= 1e6 else f'{n/1e3:.0f}k'
def left(t):
    if not t: return '—'
    d = t - datetime.now(timezone.utc)
    m = max(int(d.total_seconds() // 60), 0)
    return f'{m//1440}d {m%1440//60}h' if m >= 1440 else f'{m//60}h {m%60:02d}m'

class App:
    def __init__(self):
        self.n = 0
        self.ind = AI.Indicator.new('claude-usage', 'dialog-information', AI.IndicatorCategory.APPLICATION_STATUS)
        self.ind.set_status(AI.IndicatorStatus.ACTIVE)
        self.menu = Gtk.Menu()
        self.items = [Gtk.MenuItem(label='…') for _ in range(4)]
        for i in self.items: i.set_sensitive(False); self.menu.append(i)
        self.menu.append(Gtk.SeparatorMenuItem())
        for lbl, cb in (('Refresh now', lambda *_: self.refresh()),
                        ('Edit limits', lambda *_: os.system(f'xdg-open {CFG} &')),
                        ('Quit', lambda *_: Gtk.main_quit())):
            mi = Gtk.MenuItem(label=lbl); mi.connect('activate', cb); self.menu.append(mi)
        self.menu.show_all(); self.ind.set_menu(self.menu)
        self.refresh()
        GLib.timeout_add_seconds(cfg()['refresh_seconds'], self.refresh)

    def refresh(self):
        c = cfg()
        src = 'API'
        try:
            (p5, r5), (pw, rw) = fetch_api()
            self.last = (p5, r5, pw, rw)
            l5 = lw = f'{p5*100:.0f}% used'
        except Exception as e:
            src = f'local (API: {type(e).__name__})'
            t5, r5, tw, rw = compute(c)
            p5, pw = t5 / c['limit_5h_tokens'], tw / c['limit_week_tokens']
            l5, lw = f'{fmt(t5)} / {fmt(c["limit_5h_tokens"])} (estimated)', f'{fmt(tw)} / {fmt(c["limit_week_tokens"])} (estimated)'
        self.n += 1
        path = f'{ICON_DIR}/i{self.n}.png'   # new name to force a reload
        draw_icon(p5, pw, path)
        self.ind.set_icon_full(path, 'Claude usage')
        self.ind.set_label(f' {p5*100:.0f}% · {pw*100:.0f}%', '100% · 100%')
        self.items[0].set_label(f'5h session: {p5*100:.0f}%  · {l5}')
        self.items[1].set_label(f'   resets in {left(r5)}')
        self.items[2].set_label(f'Week: {pw*100:.0f}%  · {lw}')
        self.items[3].set_label(f'   resets in {left(rw)} · source: {src} · {datetime.now():%H:%M:%S}')
        if self.n > 1:
            try: os.remove(f'{ICON_DIR}/i{self.n-1}.png')
            except OSError: pass
        return True

if __name__ == '__main__':
    signal.signal(signal.SIGINT, signal.SIG_DFL)
    App(); Gtk.main()
