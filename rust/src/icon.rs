//! Top-bar icon (200x48): two rounded bars labelled "5h" and "7d" with the percentage.
//! Mirrors the drawing of the Python version (cairo), with its own rasterizer and an embedded font.

use fontdue::{Font, FontSettings};
use std::sync::OnceLock;

pub const WIDTH: usize = 200;
pub const HEIGHT: usize = 48;

/// #D97757, Claude's colour.
const ACCENT: [f32; 3] = [217.0 / 255.0, 119.0 / 255.0, 87.0 / 255.0];
const TRACK: [f32; 3] = [0.5, 0.5, 0.5];
const TRACK_ALPHA: f32 = 0.35;
const BAR_HEIGHT: f64 = 20.0;
const BAR_RADIUS: f64 = 6.0;
const TEXT_PX: f32 = 19.0;
/// Samples per side for antialiasing (4x4).
const SUPERSAMPLE: usize = 4;

const FONT_BYTES: &[u8] = include_bytes!("../assets/NotoSans-Bold.ttf");
static FONT: OnceLock<Font> = OnceLock::new();

fn font() -> &'static Font {
    FONT.get_or_init(|| {
        Font::from_bytes(FONT_BYTES, FontSettings::default())
            .expect("the embedded font is valid")
    })
}

/// RGBA image with non-premultiplied alpha.
#[derive(Debug, Clone)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Canvas {
    fn new() -> Self {
        Canvas {
            width: WIDTH,
            height: HEIGHT,
            rgba: vec![0; WIDTH * HEIGHT * 4],
        }
    }

    /// "Over" compositing of a colour with alpha onto the pixel (x, y).
    fn blend(&mut self, x: usize, y: usize, color: [f32; 3], alpha: f32) {
        if alpha <= 0.0 || x >= self.width || y >= self.height {
            return;
        }
        let i = (y * self.width + x) * 4;
        let px = &mut self.rgba[i..i + 4];
        let dst_a = px[3] as f32 / 255.0;
        let out_a = alpha + dst_a * (1.0 - alpha);
        if out_a <= 0.0 {
            return;
        }
        for k in 0..3 {
            let dst_c = px[k] as f32 / 255.0;
            let out_c = (color[k] * alpha + dst_c * dst_a * (1.0 - alpha)) / out_a;
            px[k] = (out_c * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        px[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

/// Point inside a rounded rectangle (x, y, w, h) with radius r.
fn in_rounded_rect(px: f64, py: f64, x: f64, y: f64, w: f64, h: f64, r: f64) -> bool {
    if px < x || px > x + w || py < y || py > y + h {
        return false;
    }
    let cx = px.clamp(x + r, x + w - r);
    let cy = py.clamp(y + r, y + h - r);
    let (dx, dy) = (px - cx, py - cy);
    dx * dx + dy * dy <= r * r
}

/// Fills the `inside` region with a colour and alpha, using sampled antialiasing.
fn fill_region(c: &mut Canvas, inside: impl Fn(f64, f64) -> bool, color: [f32; 3], alpha: f32) {
    let samples = (SUPERSAMPLE * SUPERSAMPLE) as f32;
    for py in 0..c.height {
        for px in 0..c.width {
            let mut hits = 0usize;
            for sy in 0..SUPERSAMPLE {
                for sx in 0..SUPERSAMPLE {
                    let x = px as f64 + (sx as f64 + 0.5) / SUPERSAMPLE as f64;
                    let y = py as f64 + (sy as f64 + 0.5) / SUPERSAMPLE as f64;
                    if inside(x, y) {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                c.blend(px, py, color, alpha * hits as f32 / samples);
            }
        }
    }
}

fn text_width(text: &str) -> f64 {
    let f = font();
    text.chars()
        .map(|ch| f.metrics(ch, TEXT_PX).advance_width as f64)
        .sum()
}

/// Draws text with its baseline at `baseline`.
fn draw_text(c: &mut Canvas, text: &str, x: f64, baseline: f64, color: [f32; 3], alpha: f32) {
    let f = font();
    let mut pen = x;
    for ch in text.chars() {
        let (m, bitmap) = f.rasterize(ch, TEXT_PX);
        let gx0 = (pen + m.xmin as f64).round() as i64;
        let gy0 = baseline.round() as i64 - (m.ymin as i64 + m.height as i64);
        for row in 0..m.height {
            for col in 0..m.width {
                let cov = bitmap[row * m.width + col] as f32 / 255.0;
                let px = gx0 + col as i64;
                let py = gy0 + row as i64;
                if px >= 0 && py >= 0 {
                    c.blend(px as usize, py as usize, color, alpha * cov);
                }
            }
        }
        pen += m.advance_width as f64;
    }
}

/// Renders the icon. `five_hour` and `seven_day` are fractions (0.0 - 1.0; clamped to that range).
pub fn render_usage(five_hour: f64, seven_day: f64) -> Canvas {
    let mut c = Canvas::new();
    let w = WIDTH as f64;
    let rows = [("5h", five_hour, 2.0), ("7d", seven_day, 26.0)];
    for (label, value, y) in rows {
        let p = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
        let in_bar = move |px: f64, py: f64| in_rounded_rect(px, py, 0.0, y, w, BAR_HEIGHT, BAR_RADIUS);

        // Pista gris.
        fill_region(&mut c, in_bar, TRACK, TRACK_ALPHA);
        // Terracotta fill (minimum 8 px so it is visible).
        if p > 0.0 {
            let fill_w = (w * p).max(8.0);
            fill_region(&mut c, move |px, py| in_bar(px, py) && px <= fill_w, ACCENT, 1.0);
        }

        // Label on the left and percentage on the right, with a shadow.
        let pct = format!("{:.0}%", p * 100.0);
        let baseline = y + 15.0;
        let pct_x = w - text_width(&pct) - 8.0;
        for (text, x) in [(label, 6.0), (pct.as_str(), pct_x)] {
            draw_text(&mut c, text, x + 1.0, baseline + 1.0, [0.0, 0.0, 0.0], 0.55);
            draw_text(&mut c, text, x, baseline, [1.0, 1.0, 1.0], 1.0);
        }
    }
    c
}

/// Converts the canvas to ARGB32 in network byte order (SNI icon_pixmap format).
pub fn to_argb32(c: &Canvas) -> Vec<u8> {
    let mut out = Vec::with_capacity(c.rgba.len());
    for px in c.rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
    }
    out
}

/// Icon ready for the StatusNotifierItem protocol.
pub fn tray_icon(five_hour: f64, seven_day: f64) -> ksni::Icon {
    let canvas = render_usage(five_hour, seven_day);
    ksni::Icon {
        width: WIDTH as i32,
        height: HEIGHT as i32,
        data: to_argb32(&canvas),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(c: &Canvas, x: usize, y: usize) -> [u8; 4] {
        let i = (y * c.width + x) * 4;
        [c.rgba[i], c.rgba[i + 1], c.rgba[i + 2], c.rgba[i + 3]]
    }

    #[test]
    fn generates_200x48_image() {
        let c = render_usage(0.5, 0.25);
        assert_eq!(c.width, 200);
        assert_eq!(c.height, 48);
        assert_eq!(c.rgba.len(), 200 * 48 * 4);
    }

    #[test]
    fn terracotta_fill_up_to_percentage() {
        let c = render_usage(0.5, 0.0);
        // x=50 falls inside the fill (50%) and outside the text.
        let [r, g, b, a] = pixel(&c, 50, 12);
        assert_eq!(a, 255);
        assert!((r as i32 - 217).abs() <= 2, "r={r}");
        assert!((g as i32 - 119).abs() <= 2, "g={g}");
        assert!((b as i32 - 87).abs() <= 2, "b={b}");
    }

    #[test]
    fn grey_track_outside_fill() {
        let c = render_usage(0.5, 0.0);
        // x=120 is on the track (the fill reaches x=100) and away from the text.
        let [r, g, b, a] = pixel(&c, 120, 12);
        assert!((r as i32 - 128).abs() <= 3 && (g as i32 - 128).abs() <= 3 && (b as i32 - 128).abs() <= 3);
        assert!((80..=100).contains(&a), "track alpha={a}");
    }

    #[test]
    fn out_of_range_values_do_not_fail() {
        let c = render_usage(1.7, -3.0);
        assert_eq!(c.rgba.len(), 200 * 48 * 4);
        let full = pixel(&c, 150, 12);
        assert_eq!(full[3], 255, "at 100% the bar is full");
    }

    #[test]
    fn draws_white_text() {
        let c = render_usage(0.0, 0.0);
        let white = c
            .rgba
            .chunks_exact(4)
            .filter(|px| px[0] > 240 && px[1] > 240 && px[2] > 240 && px[3] > 200)
            .count();
        assert!(white > 50, "too few text pixels: {white}");
    }

    #[test]
    fn argb32_has_correct_byte_order() {
        let c = render_usage(1.0, 1.0);
        let argb = to_argb32(&c);
        assert_eq!(argb.len(), 200 * 48 * 4);
        let i = (12 * 200 + 50) * 4;
        assert_eq!(&argb[i..i + 4], &[255, 217, 119, 87]);
    }
}
