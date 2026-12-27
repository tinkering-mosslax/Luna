//! Pixels: her sprites, her speech bubbles, the icons and glyphs on her menu, her bed.

use super::*;

// ---------- pixels ----------

/// Decode a 1x sprite PNG into straight-alpha RGBA.
pub fn decode_rgba(png_bytes: &[u8]) -> Option<(Vec<[u8; 4]>, usize, usize)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(png_bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let ch = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        _ => return None,
    };
    let px = buf[..w * h * ch]
        .chunks_exact(ch)
        .map(|p| match ch {
            4 => [p[0], p[1], p[2], p[3]],
            3 => [p[0], p[1], p[2], 255],
            2 => [p[0], p[0], p[0], p[1]],
            _ => [p[0], p[0], p[0], 255],
        })
        .collect();
    Some((px, w, h))
}

/// Premultiplied BGRA from straight RGBA and an extra opacity.
#[inline]
pub fn pm(rgba: [u8; 4], opacity: u8) -> u32 {
    let a = rgba[3] as u32 * opacity as u32 / 255;
    let c = |v: u8| v as u32 * a / 255;
    (a << 24) | (c(rgba[0]) << 16) | (c(rgba[1]) << 8) | c(rgba[2])
}

/// An app's colourful icon redrawn in Luna's style: white lines on her glass, like Chat and
/// Settings. It keeps the icon's outline and whatever stands out from its main colour (the
/// play triangle on a red disc, a note on a green circle), so it still reads as that app.
pub fn themed_glyph(img: &[[u8; 4]], w: usize, h: usize) -> Vec<[u8; 4]> {
    let lum = |p: &[u8; 4]| (0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64) / 255.0;
    // the main colour's brightness: the median over the solid pixels
    let mut ls: Vec<f64> = img.iter().filter(|p| p[3] > 160).map(lum).collect();
    if ls.is_empty() {
        return vec![[255, 255, 255, 0]; w * h];
    }
    ls.sort_by(|a, b| a.total_cmp(b));
    let main = ls[ls.len() / 2];
    let a = |x: i64, y: i64| -> f64 {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            0.0
        } else {
            img[y as usize * w + x as usize][3] as f64 / 255.0
        }
    };
    // outline: solid pixels near transparent ones, about 1/24 of the icon thick
    let r = (w.max(h) as f64 / 24.0).round().max(1.0) as i64;
    let mut out = vec![[255, 255, 255, 0]; w * h];
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let here = a(x, y);
            if here == 0.0 {
                continue;
            }
            let mut lowest: f64 = 1.0;
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx * dx + dy * dy <= r * r {
                        lowest = lowest.min(a(x + dx, y + dy));
                    }
                }
            }
            let edge = (here - lowest).clamp(0.0, 1.0);
            let p = &img[y as usize * w + x as usize];
            let detail = ((lum(p) - main).abs() - 0.14) / 0.22;
            let v = edge.max(detail.clamp(0.0, 1.0) * here);
            out[y as usize * w + x as usize][3] = (v * 255.0).round() as u8;
        }
    }
    out
}

/// A critically damped spring from 0 to 1 at time `t` s: it eases into place and never
/// overshoots (things that simply appear shouldn't bounce; only a flick earns a bounce).
/// `response` is how long it takes to look settled.
pub fn settle(t: f64, response: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    let w = std::f64::consts::TAU / response;
    1.0 - (-w * t).exp() * (1.0 + w * t)
}

/// Signed distance to a rounded rectangle centred at (cx, cy) with half-size (hw, hh).
fn sd_round_rect(px: f64, py: f64, cx: f64, cy: f64, hw: f64, hh: f64, r: f64) -> f64 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    // (only a corner needs the square root: every pixel of every bubble comes through here)
    let d = if qx > 0.0 && qy > 0.0 { (qx * qx + qy * qy).sqrt() } else { qx.max(qy) };
    d - r
}

/// Signed distance to a triangle (Inigo Quilez's formulation).
fn sd_triangle(p: (f64, f64), a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> f64 {
    let sub = |u: (f64, f64), v: (f64, f64)| (u.0 - v.0, u.1 - v.1);
    let dot = |u: (f64, f64), v: (f64, f64)| u.0 * v.0 + u.1 * v.1;
    let (e0, e1, e2) = (sub(b, a), sub(c, b), sub(a, c));
    let (v0, v1, v2) = (sub(p, a), sub(p, b), sub(p, c));
    let proj = |v: (f64, f64), e: (f64, f64)| {
        let h = (dot(v, e) / dot(e, e)).clamp(0.0, 1.0);
        (v.0 - e.0 * h, v.1 - e.1 * h)
    };
    let (pq0, pq1, pq2) = (proj(v0, e0), proj(v1, e1), proj(v2, e2));
    let s = (e0.0 * e2.1 - e0.1 * e2.0).signum();
    let d0 = (dot(pq0, pq0), s * (v0.0 * e0.1 - v0.1 * e0.0));
    let d1 = (dot(pq1, pq1), s * (v1.0 * e1.1 - v1.1 * e1.0));
    let d2 = (dot(pq2, pq2), s * (v2.0 * e2.1 - v2.1 * e2.0));
    let d = (d0.0.min(d1.0).min(d2.0), d0.1.min(d1.1).min(d2.1));
    -d.0.sqrt() * d.1.signum()
}

/// Smooth union: the tail flows into the bubble instead of meeting it at a corner.
fn smin(a: f64, b: f64, k: f64) -> f64 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// Colours for Luna's little speech bubbles, following Windows' light/dark setting.
#[derive(Clone, Copy, PartialEq)]
pub struct BubbleTheme {
    pub surface: [u8; 3],
    /// How solid the glass is (the rest of what's behind shows through).
    pub glass: f64,
    /// A soft light falling on the top of the glass, and a bright rim along its upper edge.
    pub sheen: f64,
    pub rim: f64,
    pub ink: [u8; 3],
    pub muted: [u8; 3],
    pub edge: ([u8; 3], f64),
    pub shadow: f64,
}

impl BubbleTheme {
    pub fn new(dark: bool) -> BubbleTheme {
        if dark {
            BubbleTheme {
                surface: [34, 34, 39],
                glass: 0.74,
                sheen: 0.07,
                rim: 0.22,
                ink: [244, 244, 246],
                muted: [170, 170, 178],
                edge: ([255, 255, 255], 0.13),
                shadow: 0.42,
            }
        } else {
            BubbleTheme {
                surface: [250, 250, 252],
                glass: 0.76,
                sheen: 0.4,
                rim: 0.85,
                ink: [24, 24, 30],
                muted: [110, 110, 120],
                edge: ([0, 0, 0], 0.13),
                shadow: 0.18,
            }
        }
    }
}

/// Glass that's drawn again and again just as it was: the dots' bubble while an agent works,
/// the circles of her menu. Working out every pixel of it is most of what a frame costs.
#[derive(Default)]
pub struct GlassCache(Vec<([u64; 8], BubbleTheme, Vec<u32>, i32, i32)>);

impl GlassCache {
    const KEPT: usize = 6;

    /// The same as `shape.paint`. (One that's growing, fading or lifting differs in every
    /// frame: that's painted directly.)
    pub fn paint(&mut self, shape: &BubbleShape, cv: &mut Canvas, theme: &BubbleTheme) {
        if shape.scale != 1.0 || shape.opacity != 1.0 || shape.lift != 0.0 {
            return shape.paint(cv, theme);
        }
        let (x0, y0, x1, y1) = shape.extent();
        let at = BubbleShape { x: shape.x - x0 as f64, y: shape.y - y0 as f64, tip: (shape.tip.0 - x0 as f64, shape.tip.1 - y0 as f64), ..*shape };
        // (to a 64th of a pixel: her menu's places are worked out afresh each frame)
        let key = [at.x, at.y, at.w, at.h, at.r, at.tip.0, at.tip.1, at.tail_w].map(|v| (v * 64.0).round() as i64 as u64);
        let found = self.0.iter().position(|(k, t, ..)| *k == key && t == theme);
        let entry = match found {
            Some(i) => self.0.remove(i),
            None => {
                let (w, h) = (x1 - x0, y1 - y0);
                let mut px = vec![0; (w.max(0) * h.max(0)) as usize];
                at.paint(&mut Canvas { px: &mut px, w, h }, theme);
                (key, *theme, px, w, h)
            }
        };
        let (_, _, px, w, h) = &entry;
        for y in (-y0).max(0)..(*h).min(cv.h - y0) {
            for x in (-x0).max(0)..(*w).min(cv.w - x0) {
                let p = px[(y * w + x) as usize];
                if p != 0 { over(&mut cv.px[((y0 + y) * cv.w + x0 + x) as usize], p); }
            }
        }
        self.0.push(entry);
        if self.0.len() > Self::KEPT { self.0.remove(0); }
    }
}

#[cfg(test)]
#[test]
fn kept_glass_looks_exactly_like_fresh_glass() {
    let area = Area { x: 0.0, y: 0.0, w: 400.0, h: 400.0 };
    let mut cache = GlassCache::default();
    for dark in [true, false] {
        let theme = BubbleTheme::new(dark);
        // (over her, partly off the canvas, and twice: the second time from the cache)
        for (head, base) in [(120.0, 90.0), (20.0, 60.0), (120.0, 90.0), (150.0, 91.0)] {
            let shape = speech_bubble((24.0, 14.0), (11.0, 7.0), head, base, 48.0, area, 1.0, 1.0, 1.0);
            let (mut fresh, mut kept) = (vec![0; 200 * 100], vec![0; 200 * 100]);
            shape.paint(&mut Canvas { px: &mut fresh, w: 200, h: 100 }, &theme);
            cache.paint(&shape, &mut Canvas { px: &mut kept, w: 200, h: 100 }, &theme);
            assert!(fresh.iter().any(|p| *p != 0) && fresh == kept, "{head},{base}");
        }
    }
    assert!(cache.0.len() <= 4, "the same glass somewhere else is the same glass");
}

/// The shape of a speech bubble with a tail, for drawing.
#[derive(Clone, Copy, Debug)]
pub struct BubbleShape {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub r: f64,
    /// Tail tip (pointing down at Luna's head).
    pub tip: (f64, f64),
    pub tail_w: f64,
    /// Scale about the tail tip, for the pop-in.
    pub scale: f64,
    pub opacity: f64,
    pub dpi: f64,
    /// 0..1: lifted toward you (hover): a deeper, softer shadow.
    pub lift: f64,
}

impl BubbleShape {
    fn sd(&self, px: f64, py: f64) -> f64 {
        let body = sd_round_rect(px, py, self.x + self.w / 2.0, self.y + self.h / 2.0, self.w / 2.0, self.h / 2.0, self.r);
        if self.tail_w <= 0.0 {
            return body;
        }
        // the tail points from whichever side of the bubble she is on
        let base = if self.tip.1 < self.y { self.y + 1.5 * self.dpi } else { self.y + self.h - 1.5 * self.dpi };
        let tail = sd_triangle((px, py), (self.tip.0 - self.tail_w / 2.0, base), (self.tip.0 + self.tail_w / 2.0, base), self.tip);
        smin(body, tail - 0.6 * self.dpi, 3.0 * self.dpi)
    }

    #[cfg(any(test, windows))]
    pub fn working_dot_center(&self, i: usize) -> (f64, f64) {
        self.map(self.x + self.w / 2.0 + (i as f64 - 1.0) * 8.0 * self.dpi, self.y + self.h / 2.0)
    }

    /// Grow a hovered status pill (Reply, Due) from where it rests, never from the
    /// mouse entry point. The
    /// destination contains the pill's entire body, including its rounded ends.
    /// Preserve its facing edge and use the screen boundary if that side is tight.
    #[cfg(any(test, windows))]
    pub fn fit_reply_pill(&mut self, pill: Self, area: Area) {
        let center = self.x + self.w / 2.0;
        let below = pill.tip.1 < pill.y;
        self.w = self.w.max(pill.w);
        // One line widens the pill without adding any vertical padding.
        self.h = self.h.max(pill.h);
        self.r = self.r.min(pill.r);
        self.x = (center - self.w / 2.0).round().clamp(pill.x + pill.w - self.w, pill.x)
            .clamp(area.x, (area.x + area.w - self.w).max(area.x));
        let y = if below { pill.y } else { pill.y + pill.h - self.h };
        self.y = y.clamp(area.y, (area.y + area.h - self.h).max(area.y));
        self.tip = (pill.tip.0, if below { self.y + (pill.tip.1 - pill.y) }
            else { self.y + self.h + (pill.tip.1 - (pill.y + pill.h)) });
    }

    /// This far out of her (0 to 1): a small drop at her head, growing to its full size from
    /// there. Also how far its ink has come in: only once there's room, and never scaled.
    #[cfg(any(test, windows))]
    pub fn emerge(self, out: f64) -> (Self, f64) {
        if out >= 1.0 { return (self, 1.0); }
        let s = 0.3 + 0.7 * out;
        let at = |v: f64, tip: f64| tip + (v - tip) * s;
        let shape = Self {
            x: at(self.x, self.tip.0), y: at(self.y, self.tip.1),
            w: self.w * s, h: self.h * s, r: self.r * s, tail_w: self.tail_w * s,
            opacity: self.opacity * smoothstep(out / 0.35),
            ..self
        };
        (shape, smoothstep((out - 0.45) / 0.45))
    }

    /// Resize the glass around unscaled ink. Expand before bringing in larger
    /// content, and fade larger outgoing content before shrinking around it.
    #[cfg(any(test, windows))]
    pub fn status_morph(self, to: Self, progress: f64, area: Area) -> (Self, f64) {
        self.morph_with_ink(to, progress, area, false)
    }

    /// Time the most-travelled edge in logical pixels, not the physical DPI or the
    /// length of the reply. A short collapse hands back control a little sooner.
    #[cfg(any(test, windows))]
    pub fn reply_preview_duration(self, to: Self, opening: bool) -> f64 {
        let distance = [(self.x - to.x).abs(), (self.y - to.y).abs(),
            (self.x + self.w - to.x - to.w).abs(), (self.y + self.h - to.y - to.h).abs()]
            .into_iter().fold(0.0_f64, f64::max) / to.dpi.max(0.01);
        let seconds = (0.138 + distance * 0.00052).min(0.228);
        if opening { seconds } else { seconds * 0.80 }
    }

    /// Reply previews unroll their text and glass together. The painter soft-clips
    /// ink at the moving edge, so there's no separate empty, expanded balloon.
    #[cfg(any(test, windows))]
    pub fn reply_preview_morph(self, to: Self, progress: f64, area: Area, initial_mix: f64) -> (Self, f64) {
        let (shape, mix) = self.morph_with_ink(to, progress, area, true);
        (shape, initial_mix + (1.0 - initial_mix) * mix)
    }

    #[cfg(any(test, windows))]
    fn morph_with_ink(self, to: Self, progress: f64, area: Area, reveal: bool) -> (Self, f64) {
        let travel = if reveal {
            // Zero velocity at both ends, but peak speed at 1/3 rather than 1/2.
            // This gives a quick response without taking a step on the first frame.
            let t = progress.clamp(0.0, 1.0);
            t * t * (6.0 - 8.0 * t + 3.0 * t * t)
        } else { smoothstep(progress) };
        let grow = if reveal { travel } else { smoothstep(progress / 0.32) };
        let shrink = if reveal { travel } else { smoothstep((progress - 0.68) / 0.32) };
        let mix = if reveal { smoothstep((progress - 0.02) / 0.76) } else { smoothstep((progress - 0.32) / 0.36) };
        let mix_at = |a: f64, b: f64, t: f64| a + (b - a) * t;
        let glide = |a, b| mix_at(a, b, travel);
        let size = |a: f64, b: f64| {
            let wide = a.max(b);
            mix_at(a, wide, grow) + (b - wide) * shrink
        };
        // an even width keeps it on the same centre in every frame (no 1 px wobble)
        let w = (size(self.w, to.w) / 2.0).round() * 2.0;
        let h = size(self.h, to.h).round();
        let x = (glide(self.x + self.w / 2.0, to.x + to.w / 2.0) - w / 2.0).round();
        let tail_offset = |s: Self| {
            if s.tail_w <= 0.0 { 0.0 }
            else if s.tip.1 < s.y { s.tip.1 - s.y }
            else { (s.tip.1 - s.y - s.h).max(0.0) }
        };
        let (from_tail, to_tail) = (tail_offset(self), tail_offset(to));
        // Grow away from Luna when the tail is staying on the same edge.
        let y = if reveal || (from_tail < 0.0 && to_tail < 0.0) {
            glide(self.y, to.y)
        } else if from_tail > 0.0 && to_tail > 0.0 {
            glide(self.y + self.h, to.y + to.h) - h
        } else {
            glide(self.y + self.h / 2.0, to.y + to.h / 2.0) - h / 2.0
        }.round();
        let x_on_screen = x.clamp(area.x, (area.x + area.w - w).max(area.x));
        let y = y.clamp(area.y, (area.y + area.h - h).max(area.y));
        let depth = glide(from_tail, to_tail);
        let tip_y = if depth < 0.0 { y + depth } else { y + h + depth };
        let tail_w = glide(self.tail_w, to.tail_w) * (depth.abs() / (4.0 * to.dpi)).min(1.0);
        let shape = Self {
            x: x_on_screen, y, w, h,
            r: glide(self.r, to.r).min(w.min(h) / 2.0),
            tip: (glide(self.tip.0, to.tip.0) + x_on_screen - x, tip_y),
            tail_w,
            opacity: glide(self.opacity, to.opacity),
            ..to
        };
        (shape, mix)
    }

    /// The canvas pixels it touches, its shadow included: left, top, right, bottom.
    fn extent(&self) -> (i32, i32, i32, i32) {
        let m = 12.0 * self.dpi;
        let (o, sc) = (self.tip, self.scale.max(0.05));
        let to_canvas = |x: f64, y: f64| (o.0 + (x - o.0) * sc, o.1 + (y - o.1) * sc);
        let (x0, y0) = to_canvas(self.x - m, self.tip.1.min(self.y) - m);
        let (x1, y1) = to_canvas(self.x + self.w + m, self.tip.1.max(self.y + self.h) + m);
        (x0.floor() as i32, y0.floor() as i32, x1.ceil() as i32, y1.ceil() as i32)
    }

    /// Paint shadow, surface and hairline edge into a premultiplied canvas.
    pub fn paint(&self, cv: &mut Canvas, theme: &BubbleTheme) {
        let (o, sc) = (self.tip, self.scale.max(0.05));
        let (x0, y0, x1, y1) = self.extent();
        let shadow_dy = (3.0 + 3.0 * self.lift) * self.dpi;
        let blur = (7.0 + 5.0 * self.lift) * self.dpi;
        let shadow_a = theme.shadow * (1.0 + 0.6 * self.lift);
        let top = o.1 + (self.y - o.1) * sc;
        let height = (self.h * sc).max(1.0);
        for py in y0.max(0)..y1.min(cv.h) {
            // 0 at the top of the bubble, 1 at the bottom (for the light on the glass)
            let t = ((py as f64 + 0.5 - top) / height).clamp(0.0, 1.0);
            let (sheen_here, rim_here) = (theme.sheen * (1.0 - t).powi(2), theme.rim * (1.0 - t).powf(1.5));
            for px in x0.max(0)..x1.min(cv.w) {
                // back into the bubble's own (unscaled) space
                let (sx, sy) = (o.0 + (px as f64 + 0.5 - o.0) / sc, o.1 + (py as f64 + 0.5 - o.1) / sc);
                let d = self.sd(sx, sy) * sc;
                let dst = &mut cv.px[(py * cv.w + px) as usize];
                // soft shadow, a little below, only outside the glass (it would muddy it)
                let outside = (d + 0.5).clamp(0.0, 1.0);
                if outside > 0.0 {
                    let ds = self.sd(sx, sy - shadow_dy / sc) * sc;
                    if ds < blur {
                        let u = ((ds + blur * 0.35) / (blur * 1.35)).clamp(0.0, 1.0);
                        let a = (1.0 - smoothstep(u)) * shadow_a * self.opacity * outside;
                        over(dst, pm([0, 0, 0, 255], (a * 255.0) as u8));
                    }
                }
                if d < 1.0 {
                    let cov = (0.5 - d).clamp(0.0, 1.0) * self.opacity;
                    let c = theme.surface;
                    over(dst, pm([c[0], c[1], c[2], 255], (cov * theme.glass * 255.0) as u8));
                    // light on the upper part of the glass
                    let sheen = sheen_here * cov;
                    if sheen > 0.003 {
                        over(dst, pm([255, 255, 255, 255], (sheen * 255.0) as u8));
                    }
                    // the edge: a bright rim on top fading down, a faint hairline all round
                    let ring = (1.0 - (d + 0.7).abs()).clamp(0.0, 1.0);
                    if ring > 0.0 {
                        let e = theme.edge.0;
                        over(dst, pm([e[0], e[1], e[2], 255], (ring * theme.edge.1 * self.opacity * 255.0) as u8));
                        let rim = ring * rim_here * self.opacity;
                        if rim > 0.003 {
                            over(dst, pm([255, 255, 255, 255], (rim * 255.0) as u8));
                        }
                    }
                }
            }
        }
    }

    /// Where a point in the bubble's own space lands on the canvas.
    pub fn map(&self, x: f64, y: f64) -> (f64, f64) {
        (self.tip.0 + (x - self.tip.0) * self.scale, self.tip.1 + (y - self.tip.1) * self.scale)
    }
}

/// Where a speech bubble goes and its shape, for content of `content` size with `pad`
/// around it, above Luna's head (`head_x`, standing at `base_y`, `cat_h` tall) or under her
/// paws near the top of the screen. Used by the app and by the tests, so both see the same.
#[allow(clippy::too_many_arguments)]
pub fn speech_bubble(content: (f64, f64), pad: (f64, f64), head_x: f64, base_y: f64, cat_h: f64, a: Area, dpi: f64, scale: f64, opacity: f64) -> BubbleShape {
    let (bw, bh) = (content.0 + 2.0 * pad.0, content.1 + 2.0 * pad.1);
    let tail_h = 6.0 * dpi;
    // An even width centres it on her head exactly, so the dots, a pill and its preview all
    // share one centre: none of them steps a pixel sideways when another replaces it.
    let (bw, bh) = ((bw / 2.0).round() * 2.0, bh.round());
    let bx = (head_x - bw / 2.0).clamp(a.x + 4.0 * dpi, (a.x + a.w - bw - 4.0 * dpi).max(a.x)).round();
    let above_tip = (base_y - 2.0 * dpi).round();
    let fits_above = above_tip - tail_h - bh >= a.y + 2.0 * dpi;
    let tail_h = tail_h.round();
    let below_tip = (base_y + cat_h + 2.0 * dpi).round();
    let (tip_y, by) = if fits_above { (above_tip, above_tip - tail_h - bh) } else { (below_tip, below_tip + tail_h) };
    let one_line = content.1 < 22.0 * dpi;
    BubbleShape {
        lift: 0.0,
        x: bx,
        y: by,
        w: bw,
        h: bh,
        r: if one_line { bh / 2.0 } else { 13.0 * dpi },
        tip: (head_x.clamp(bx + 14.0 * dpi, bx + bw - 14.0 * dpi), tip_y),
        tail_w: 12.0 * dpi,
        scale,
        opacity,
        dpi,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotsSide { Above, Below, Left, Right }

/// Which side of her a pill is on and, beside her, how much width it takes there.
pub fn pill_claim((x, y, w, h): (f64, f64, f64, f64), cat: (f64, f64, f64, f64), dpi: f64) -> (DotsSide, f64) {
    let pad = w + 6.0 * dpi;
    if x + w <= cat.0 { (DotsSide::Left, pad) }
    else if x >= cat.0 + cat.2 { (DotsSide::Right, pad) }
    else { (if y + h <= cat.1 + dpi { DotsSide::Above } else { DotsSide::Below }, 0.0) }
}

/// Where a pill goes while a panel has one side of her (`panel_above`): over or under her on
/// the other side or, with no room there, beside her. (Room for its taller preview too, so
/// pointing at it doesn't move it.)
pub fn beside_panel(mut sh: BubbleShape, cat: (f64, f64, f64, f64), area: Area, panel_above: bool) -> BubbleShape {
    let (x, y, w, h) = cat;
    let (dpi, gap) = (sh.dpi, (6.0 * sh.dpi).round());
    let need = sh.h.max(80.0 * dpi);
    let tip = (if panel_above { y + h + 2.0 * dpi } else { y - 2.0 * dpi }).round();
    if if panel_above { tip + gap + need <= area.y + area.h } else { tip - gap - need >= area.y } {
        sh.y = if panel_above { tip + gap } else { tip - gap - sh.h };
        sh.tip.1 = tip;
        return sh;
    }
    let left = x - area.x > area.x + area.w - (x + w);
    let spot = if left { x - sh.w - gap } else { x + w + gap };
    sh.x = spot.clamp(area.x, (area.x + area.w - sh.w).max(area.x)).round();
    sh.y = (y + (h - sh.h) / 2.0).clamp(area.y, (area.y + area.h - sh.h).max(area.y)).round();
    sh.tip = (if left { sh.x + sh.w } else { sh.x }, sh.y + sh.h / 2.0); // (it grows from the edge facing her)
    sh.tail_w = 0.0;
    sh
}

#[cfg(test)]
#[test]
fn a_pill_beside_a_panel_keeps_off_it_and_its_preview_stays_on_that_side() {
    let area = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let shape = |size, (x, y, w, h): (f64, f64, f64, f64)| speech_bubble(size, (11.0, 7.0), x + w / 2.0, y, h, area, 1.0, 1.0, 1.0);
    for (cat, above, side) in [
        ((400.0, 300.0, 60.0, 48.0), true, DotsSide::Below),
        ((400.0, 100.0, 60.0, 48.0), false, DotsSide::Above),
        ((700.0, 552.0, 60.0, 48.0), true, DotsSide::Left),
        ((40.0, 500.0, 60.0, 48.0), true, DotsSide::Right),
        ((40.0, 0.0, 60.0, 48.0), false, DotsSide::Right),
    ] {
        for size in [(50.0, 14.0), (200.0, 55.0)] {
            let sh = beside_panel(shape(size, cat), cat, area, above);
            assert!(sh.x >= 0.0 && sh.x + sh.w <= 800.0 && sh.y >= 0.0 && sh.y + sh.h <= 600.0, "{sh:?}");
            assert_eq!(pill_claim((sh.x, sh.y, sh.w, sh.h), cat, 1.0).0, side);
            assert!(match side {
                DotsSide::Above => sh.y + sh.h <= cat.1,
                DotsSide::Below => sh.y >= cat.1 + cat.3,
                DotsSide::Left => sh.x + sh.w <= cat.0,
                DotsSide::Right => sh.x >= cat.0 + cat.2,
            }, "{side:?} {sh:?}");
        }
    }
}

/// The working dots, in the ordinary speech spot.
pub fn working_dots_shape(cat: (f64, f64, f64, f64), head_x: f64, a: Area, dpi: f64) -> BubbleShape {
    let (_, y, _, h) = cat;
    speech_bubble((24.0 * dpi, 14.0 * dpi), ((11.0 * dpi).round(), (7.0 * dpi).round()),
        head_x, y, h, a, dpi, 1.0, 1.0)
}

#[cfg(test)]
#[test]
fn working_dots_are_over_her_unless_the_screen_ends_there() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let center = (400.0, 300.0, 60.0, 48.0);
    let side = |cat, head| {
        let s = working_dots_shape(cat, head, a, 1.0);
        pill_claim((s.x, s.y, s.w, s.h), cat, 1.0).0
    };
    assert_eq!(side(center, 430.0), DotsSide::Above);
    let bottom = (730.0, 552.0, 60.0, 48.0);
    assert_eq!(side(bottom, 760.0), DotsSide::Above);
    let top = (10.0, 0.0, 60.0, 48.0);
    assert_eq!(side(top, 40.0), DotsSide::Below);
}

#[test]
fn working_dots_are_centered_on_each_side() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    for dpi in [1.0, 1.25, 2.0] {
        for cat in [(400.0, 300.0, 60.0, 48.0), (730.0, 552.0, 60.0, 48.0), (10.0, 0.0, 60.0, 48.0)] {
            let pill = working_dots_shape(cat, cat.0 + 30.0, a, dpi);
            let center = (pill.x + pill.w / 2.0, pill.y + pill.h / 2.0);
            assert_eq!(pill.working_dot_center(0), (center.0 - 8.0 * dpi, center.1));
            assert_eq!(pill.working_dot_center(1), center);
            assert_eq!(pill.working_dot_center(2), (center.0 + 8.0 * dpi, center.1));
        }
    }
}

#[test]
fn the_bubble_over_her_head_never_steps_sideways() {
    let a = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 };
    for dpi in [1.0_f64, 1.25, 1.5, 1.75, 2.0] {
        let pad = ((11.0 * dpi).round(), (7.0 * dpi).round());
        for head in [600.0, 601.0, 777.0] {
            let cat = (head - 32.0, 500.0, 64.0, 51.0);
            // the working dots, then pills and previews of every width parity
            let mut shapes = vec![working_dots_shape(cat, head, a, dpi)];
            for content in [37.0, 38.0, 51.5, 120.0, 121.0, 229.0] {
                shapes.push(speech_bubble((content * dpi, 14.0 * dpi), pad, head, cat.1, cat.3, a, dpi, 1.0, 1.0));
            }
            for s in &shapes {
                assert_eq!(s.x + s.w / 2.0, head, "@{dpi} {s:?}");
                assert_eq!(s.x, s.x.round());
            }
            // and while one turns into another, frame by frame
            for from in &shapes {
                for to in &shapes {
                    for i in 0..=60 {
                        let (s, _) = from.status_morph(*to, i as f64 / 60.0, a);
                        assert_eq!(s.x + s.w / 2.0, head, "@{dpi} frame {i}: {s:?}");
                    }
                }
            }
            // a hovered pill's wider preview stays on the same centre and covers the
            // whole resting pill, wherever the pointer entered it
            let pill = shapes[1];
            let mut held = speech_bubble((180.0 * dpi, 40.0 * dpi), (12.0 * dpi, 7.0 * dpi), head, cat.1, cat.3, a, dpi, 1.0, 1.0);
            let centre = held.x;
            held.fit_reply_pill(pill, a);
            assert_eq!(held.x, centre, "@{dpi}");
            for (px, py) in [(pill.x + pill.r, pill.y + 1.0), (pill.x + pill.w - pill.r, pill.y + pill.h - 1.0), (head, pill.y + pill.h / 2.0), (pill.x + 1.0, pill.y + pill.h / 2.0)] {
                assert!(held.sd(px, py) <= 0.0, "@{dpi} pointer {px},{py} is on the glass");
            }
        }
    }
}

#[test]
fn status_morph_keeps_glass_visible_and_makes_room_for_both_labels() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let from = working_dots_shape((400.0, 300.0, 60.0, 48.0), 430.0, a, 1.25);
    let to = speech_bubble((250.0, 60.0), (15.0, 9.0), 430.0, 300.0, 48.0, a, 1.25, 1.0, 1.0);
    let pointer = (from.x + from.w / 2.0, from.y + from.h / 2.0);
    for (start, end) in [(from, to), (to, from)] {
        let rect = |s: BubbleShape| (s.x, s.y, s.w, s.h);
        assert_eq!(rect(start.status_morph(end, 0.0, a).0), rect(start));
        assert_eq!(rect(start.status_morph(end, 1.0, a).0), rect(end));
        let mut previous_mix = 0.0;
        for i in 0..=100 {
            let (shape, mix) = start.status_morph(end, i as f64 / 100.0, a);
            assert_eq!(shape.opacity, 1.0);
            assert_eq!(shape.y + shape.h, start.y + start.h);
            assert!(shape.sd(pointer.0, pointer.1) < 0.0);
            assert!(mix >= previous_mix);
            if mix < 1.0 { assert!(shape.w >= start.w && shape.h >= start.h); }
            if mix > 0.0 { assert!(shape.w >= end.w && shape.h >= end.h); }
            previous_mix = mix;
        }
        assert_eq!(previous_mix, 1.0);
    }
}

#[test]
fn one_line_reply_hover_keeps_the_pill_height_and_vertical_position() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    for dpi in [1.0, 1.25, 1.5, 2.0] {
        let glyph_size = |s| {
            let m = crate::text::render(s, 13.0 * dpi, 230.0 * dpi).unwrap();
            (m.w as f64, m.h as f64)
        };
        let (w, h) = glyph_size("Reply");
        for base in [10.0, 250.0] {
            let pad_y = (7.0 * dpi).round();
            let pill = speech_bubble((w + 12.0 * dpi, h), ((11.0 * dpi).round(), pad_y), 400.0, base, 48.0 * dpi, a, dpi, 1.0, 1.0);
            let mut preview = speech_bubble(glyph_size("Open the unread reply"), ((12.0 * dpi).round(), pad_y), 400.0, base, 48.0 * dpi, a, dpi, 1.0, 1.0);
            preview.fit_reply_pill(pill, a);
            for n in 0..=30 {
                let (frame, _) = pill.reply_preview_morph(preview, n as f64 / 30.0, a, 0.0);
                assert_eq!((frame.h, frame.y, frame.r, frame.tip.1), (pill.h, pill.y, pill.r, pill.tip.1), "dpi {dpi}, frame {n}");
            }
        }
    }
}

#[test]
fn reply_hover_uses_the_same_destination_from_every_edge() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let pill = speech_bubble((48.0, 14.0), (12.0, 7.0), 300.0, 60.0, 48.0, a, 1.0, 1.0, 1.0);
    let mut preview = speech_bubble((240.0, 60.0), (12.0, 7.0), 300.0, 60.0, 48.0, a, 1.0, 1.0, 1.0);
    assert!(preview.tip.1 < preview.y, "the unanchored preview would flip below Luna");
    preview.fit_reply_pill(pill, a);
    assert_eq!(preview.y, a.y, "near the top, use the available space without flipping sides");
    assert!(preview.tip.1 > preview.y + preview.h, "the pill's tail stays on the same edge");
    let (x, y) = (pill.x + pill.w / 2.0, pill.y + pill.h / 2.0);
    let approaches = [(x, pill.y + 2.0), (x, pill.y + pill.h - 2.0), (pill.x + 2.0, y), (pill.x + pill.w - 2.0, y)];
    for i in 0..=60 {
        let (frame, _) = pill.reply_preview_morph(preview, i as f64 / 60.0, a, 0.0);
        assert!(approaches.iter().all(|&(x, y)| frame.sd(x, y) <= 0.0), "all four approaches stay on the same painted path at frame {i}");
    }
}

#[test]
fn reply_hover_does_not_jolt_on_its_first_frame_at_a_rounded_corner() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let pill = speech_bubble((48.0, 14.0), (12.0, 7.0), 300.0, 60.0, 48.0, a, 1.0, 1.0, 1.0);
    let mut preview = speech_bubble((240.0, 60.0), (12.0, 7.0), 300.0, 60.0, 48.0, a, 1.0, 1.0, 1.0);
    let pointer = (pill.x + pill.w - 3.0, pill.y + 6.0);
    assert!(pill.sd(pointer.0, pointer.1) < 0.0, "the pointer starts on painted glass");
    preview.fit_reply_pill(pill, a);
    let mut previous = pill;
    for i in 0..=60 {
        let (shape, _) = pill.reply_preview_morph(preview, i as f64 / 60.0, a, 0.0);
        assert!((shape.x - previous.x).abs() <= 4.0 && (shape.y - previous.y).abs() <= 3.0, "jump at frame {i}: {previous:?} → {shape:?}");
        assert!(shape.sd(pointer.0, pointer.1) < 0.5, "the painted hit stays under a stationary pointer at frame {i}");
        previous = shape;
    }
    assert_eq!((previous.x, previous.y), (preview.x, preview.y));
}

#[test]
fn reply_hover_stays_under_the_pointer_near_screen_edges_and_at_different_scales() {
    let a = Area { x: -800.0, y: 0.0, w: 800.0, h: 600.0 };
    for dpi in [1.0, 1.25, 1.5, 2.0] {
        for (x, y) in [(-790.0, 58.0), (-12.0, 76.0), (-400.0, 260.0), (-760.0, 470.0)] {
            let bubble = |w, h| speech_bubble((w * dpi, h * dpi), (12.0 * dpi, 7.0 * dpi), x, y, 48.0 * dpi, a, dpi, 1.0, 1.0);
            let from = bubble(50.0, 14.0);
            let mut to = bubble(180.0, 57.0);
            to.fit_reply_pill(from, a);
            for x_fraction in [0.07, 0.15, 0.50, 0.85, 0.93] {
                for y_fraction in [0.08, 0.20, 0.50, 0.80, 0.92] {
                    let p = (from.x + x_fraction * from.w, from.y + y_fraction * from.h);
                    if from.sd(p.0, p.1) > -1.0 { continue; }
                    for n in 0..=60 {
                        let (frame, _) = from.reply_preview_morph(to, n as f64 / 60.0, a, 0.0);
                        assert!(frame.sd(p.0, p.1) <= 0.0, "{dpi}x frame {n}: {p:?} lost from {frame:?}");
                        assert!(frame.x >= a.x && frame.y >= a.y && frame.x + frame.w <= a.x + a.w && frame.y + frame.h <= a.y + a.h);
                    }
                }
            }
        }
    }
}

#[test]
fn reply_preview_pacing_follows_edge_travel_not_resolution() {
    let a = Area { x: 0.0, y: 0.0, w: 1600.0, h: 1200.0 };
    let sample = |dpi| {
        let bubble = |w, h| speech_bubble((w * dpi, h * dpi), (12.0 * dpi, 7.0 * dpi), 600.0, 440.0, 50.0 * dpi, a, dpi, 1.0, 1.0);
        let pill = bubble(48.0, 14.0);
        let small = bubble(90.0, 14.0);
        let large = bubble(230.0, 60.0);
        let small_time = pill.reply_preview_duration(small, true);
        let large_time = pill.reply_preview_duration(large, true);
        let halfway = pill.reply_preview_morph(large, 0.4, a, 0.0).0;
        assert!((0.14..0.17).contains(&small_time));
        assert!((0.18..0.21).contains(&large_time));
        assert!(large_time - small_time >= 0.025, "large changes get more time");
        assert!(halfway.w >= (pill.w + large.w) / 2.0 && large_time * 0.4 < 0.08);
        assert!(large.reply_preview_duration(pill, false) < large_time);
        assert!(halfway.reply_preview_duration(pill, false) < large.reply_preview_duration(pill, false));
        let first = pill.reply_preview_morph(large, 0.0, a, 0.0).0;
        assert_eq!((first.x, first.y, first.w, first.h), (pill.x, pill.y, pill.w, pill.h));
        (small_time, large_time)
    };
    assert_eq!(sample(1.0), sample(2.0));
}

#[test]
fn reply_preview_reveals_ink_while_the_glass_is_still_growing() {
    let a = Area { x: 0.0, y: 0.0, w: 600.0, h: 400.0 };
    let pill = speech_bubble((33.0, 13.0), (12.0, 7.0), 300.0, 220.0, 40.0, a, 1.0, 1.0, 1.0);
    let preview = speech_bubble((220.0, 58.0), (12.0, 7.0), 300.0, 220.0, 40.0, a, 1.0, 1.0, 1.0);
    let (early, mix) = pill.reply_preview_morph(preview, 0.24, a, 0.0);
    assert!(mix > 0.0 && early.w > pill.w && early.w < preview.w);
    assert!(early.h > pill.h && early.h < preview.h);
    let (middle, mix) = pill.reply_preview_morph(preview, 0.4, a, 0.0);
    assert!(mix > 0.45 && mix < 0.55 && middle.w > early.w && middle.w < preview.w);
    assert!(middle.w > (pill.w + preview.w) / 2.0, "it reaches the halfway size early without overshooting");
    assert_eq!(pill.reply_preview_morph(preview, 1.0, a, 0.0).0.w, preview.w);
    let (reversed, reverse_mix) = middle.reply_preview_morph(pill, 0.0, a, 1.0 - mix);
    assert_eq!((reversed.x, reversed.y, reversed.w, reversed.h), (middle.x, middle.y, middle.w, middle.h));
    assert_eq!(reverse_mix, 1.0 - mix, "reversing preserves both labels' current opacity");
    let mut px = vec![0; 600 * 400];
    let mut c = Canvas { px: &mut px, w: 600, h: 400 };
    paint_revealing_text(&mut c, &early, &vec![255; 220 * 58], 220, 58,
        early.x + (early.w - 220.0) / 2.0, early.y + (early.h - 58.0) / 2.0, [255; 3], false);
    assert!(c.px.iter().any(|p| *p >> 24 > 0));
    for (n, _) in c.px.iter().enumerate().filter(|(_, p)| **p >> 24 > 0) {
        assert!(early.sd((n % 600) as f64 + 0.5, (n / 600) as f64 + 0.5) < 0.0);
    }
}

/// Draw a text coverage mask (from GDI) at (x, y) in bubble space, scaled with the bubble.
#[allow(clippy::too_many_arguments)]
pub fn paint_text(cv: &mut Canvas, shape: &BubbleShape, cov: &[u8], tw: i32, th: i32, x: f64, y: f64, ink: [u8; 3], boost: bool) {
    paint_text_inner(cv, shape, cov, tw, th, x, y, ink, boost, false);
}

#[allow(clippy::too_many_arguments)]
pub fn paint_revealing_text(cv: &mut Canvas, shape: &BubbleShape, cov: &[u8], tw: i32, th: i32, x: f64, y: f64, ink: [u8; 3], boost: bool) {
    paint_text_inner(cv, shape, cov, tw, th, x, y, ink, boost, true);
}

#[allow(clippy::too_many_arguments)]
fn paint_text_inner(cv: &mut Canvas, shape: &BubbleShape, cov: &[u8], tw: i32, th: i32, x: f64, y: f64, ink: [u8; 3], boost: bool, reveal: bool) {
    let sc = shape.scale.max(0.05);
    let (cx0, cy0) = shape.map(x, y);
    let (cx1, cy1) = shape.map(x + tw as f64, y + th as f64);
    let sample = |u: f64, v: f64| -> f64 {
        // bilinear, so the text stays smooth while the bubble scales
        let (u, v) = (u - 0.5, v - 0.5);
        let (iu, iv) = (u.floor() as i32, v.floor() as i32);
        let (fu, fv) = (u - iu as f64, v - iv as f64);
        let g = |a: i32, b: i32| if a >= 0 && b >= 0 && a < tw && b < th { cov[(b * tw + a) as usize] as f64 } else { 0.0 };
        let top = g(iu, iv) * (1.0 - fu) + g(iu + 1, iv) * fu;
        let bot = g(iu, iv + 1) * (1.0 - fu) + g(iu + 1, iv + 1) * fu;
        top * (1.0 - fv) + bot * fv
    };
    for py in (cy0.floor() as i32).max(0)..(cy1.ceil() as i32).min(cv.h) {
        for px in (cx0.floor() as i32).max(0)..(cx1.ceil() as i32).min(cv.w) {
            let (u, v) = (x + (px as f64 + 0.5 - cx0) / sc - x, y + (py as f64 + 0.5 - cy0) / sc - y);
            let c = if (sc - 1.0).abs() < 1e-3 {
                let (a, b) = (u.floor() as i32, v.floor() as i32);
                if a >= 0 && b >= 0 && a < tw && b < th { cov[(b * tw + a) as usize] as f64 } else { 0.0 }
            } else {
                sample(u, v)
            };
            if c <= 0.0 {
                continue;
            }
            // dark text on a light bubble reads thin with grayscale coverage: lift it a little
            let c = if boost { 255.0 * (c / 255.0).powf(0.78) } else { c };
            let edge = if reveal { ((-shape.sd(x + u, y + v) - 2.0 * shape.dpi) / (5.0 * shape.dpi)).clamp(0.0, 1.0) } else { 1.0 };
            let a = c / 255.0 * shape.opacity * edge;
            over(&mut cv.px[(py * cv.w + px) as usize], pm([ink[0], ink[1], ink[2], 255], (a * 255.0) as u8));
        }
    }
}

/// The icons in Luna's menu, drawn as smooth strokes (no icon font needed).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Icon {
    Chat,
    Settings,
    Add,
    Globe,
    /// Something else you added (a file, a script): "open".
    #[default]
    Open,
}

fn sd_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (pa, ba) = ((p.0 - a.0, p.1 - a.1), (b.0 - a.0, b.1 - a.1));
    let h = ((pa.0 * ba.0 + pa.1 * ba.1) / (ba.0 * ba.0 + ba.1 * ba.1)).clamp(0.0, 1.0);
    (pa.0 - ba.0 * h).hypot(pa.1 - ba.1 * h)
}

/// Draw `icon` centred at (cx, cy); `unit` is the size of one icon unit (the icons are
/// designed on a 20-unit grid), `color` mixes toward the accent as it's hovered.
pub fn paint_icon(cv: &mut Canvas, icon: Icon, cx: f64, cy: f64, unit: f64, color: [u8; 3], opacity: f64) {
    let half = 11.0 * unit;
    let stroke = 0.85; // half the stroke width, in units
    for py in ((cy - half).floor() as i32).max(0)..((cy + half).ceil() as i32).min(cv.h) {
        for px in ((cx - half).floor() as i32).max(0)..((cx + half).ceil() as i32).min(cv.w) {
            let p = ((px as f64 + 0.5 - cx) / unit, (py as f64 + 0.5 - cy) / unit);
            // distance to the drawing's strokes (`line`) and to its filled parts (`fill`)
            let (line, fill) = match icon {
                Icon::Chat => {
                    let body = sd_round_rect(p.0, p.1, 0.0, -1.2, 7.4, 5.4, 3.6).abs();
                    let tail = sd_segment(p, (-3.4, 4.2), (-5.0, 7.4)).min(sd_segment(p, (-5.0, 7.4), (0.2, 4.2)));
                    let dots = [-3.2, 0.0, 3.2].iter().map(|x| (p.0 - x).hypot(p.1 + 1.2) - 1.05).fold(f64::MAX, f64::min);
                    // keep the tail's join clean: hide the outline where the tail leaves it
                    let gap = if p.1 > 3.0 && p.0 > -4.0 && p.0 < 0.0 { f64::MAX } else { body };
                    (gap.min(tail), dots)
                }
                Icon::Globe => {
                    // ellipse distance with an even stroke all round (gradient-corrected)
                    let ell = |rx: f64, ry: f64| {
                        let k0 = (p.0 / rx).hypot(p.1 / ry);
                        let k1 = (p.0 / (rx * rx)).hypot(p.1 / (ry * ry)).max(1e-6);
                        k0 * (k0 - 1.0) / k1
                    };
                    let rim = ((p.0).hypot(p.1) - 7.6).abs();
                    let meridian = ell(3.3, 7.0).abs();
                    let equator = sd_segment(p, (-7.6, 0.0), (7.6, 0.0));
                    (rim.min(meridian).min(equator), f64::MAX)
                }
                Icon::Open => {
                    let frame = sd_round_rect(p.0, p.1, -1.0, 1.0, 6.2, 6.2, 2.4).abs();
                    let frame = if p.0 > 0.6 && p.1 < -0.6 { f64::MAX } else { frame };
                    let arrow = sd_segment(p, (-0.6, 0.6), (6.8, -6.8))
                        .min(sd_segment(p, (1.8, -6.8), (6.8, -6.8)))
                        .min(sd_segment(p, (6.8, -6.8), (6.8, -1.8)));
                    (frame.min(arrow), f64::MAX)
                }
                Icon::Add => (
                    sd_segment(p, (-4.0, 0.0), (4.0, 0.0))
                        .min(sd_segment(p, (0.0, -4.0), (0.0, 4.0))),
                    f64::MAX,
                ),
                Icon::Settings => {
                    // two sliders
                    let k1 = (p.0 - 2.6).hypot(p.1 + 3.6) - 2.3;
                    let k2 = (p.0 + 2.6).hypot(p.1 - 3.6) - 2.3;
                    let l1 = sd_segment(p, (-7.5, -3.6), (7.5, -3.6)).max(0.9 - k1);
                    let l2 = sd_segment(p, (-7.5, 3.6), (7.5, 3.6)).max(0.9 - k2);
                    (l1.min(l2).min(k1.abs()).min(k2.abs()), f64::MAX)
                }
            };
            let d = (line - stroke).min(fill) * unit;
            let cov = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if cov > 0.0 {
                over(&mut cv.px[(py * cv.w + px) as usize], pm([color[0], color[1], color[2], 255], (cov * 255.0) as u8));
            }
        }
    }
}

/// Draw a straight-alpha RGBA image (e.g. an app's icon) centred at (cx, cy), `size` px
/// across, smoothly resampled.
pub fn paint_image(cv: &mut Canvas, image: &(Vec<[u8; 4]>, usize, usize), cx: f64, cy: f64, size: f64, opacity: f64) {
    let (img, iw, ih) = (&image.0, image.1, image.2);
    if iw == 0 || ih == 0 || size <= 0.0 {
        return;
    }
    let k = iw.max(ih) as f64 / size;
    let (w, h) = (iw as f64 / k, ih as f64 / k);
    let (x0, y0) = (cx - w / 2.0, cy - h / 2.0);
    let at = |x: i64, y: i64| -> [f64; 4] {
        if x < 0 || y < 0 || x >= iw as i64 || y >= ih as i64 {
            return [0.0; 4];
        }
        let p = img[y as usize * iw + x as usize];
        let a = p[3] as f64 / 255.0;
        [p[0] as f64 * a, p[1] as f64 * a, p[2] as f64 * a, a] // premultiplied
    };
    for py in (y0.floor() as i32).max(0)..((y0 + h).ceil() as i32).min(cv.h) {
        for px in (x0.floor() as i32).max(0)..((x0 + w).ceil() as i32).min(cv.w) {
            // area-average when shrinking a lot, bilinear otherwise
            let (u0, v0) = ((px as f64 - x0) * k, (py as f64 - y0) * k);
            let n = k.ceil().max(1.0) as i64;
            let mut acc = [0.0; 4];
            let mut cnt = 0.0;
            for sy in 0..n {
                for sx in 0..n {
                    let (u, v) = (u0 + (sx as f64 + 0.5) * k / n as f64 - 0.5, v0 + (sy as f64 + 0.5) * k / n as f64 - 0.5);
                    let (iu, iv) = (u.floor() as i64, v.floor() as i64);
                    let (fu, fv) = (u - iu as f64, v - iv as f64);
                    let (a, b, c, d) = (at(iu, iv), at(iu + 1, iv), at(iu, iv + 1), at(iu + 1, iv + 1));
                    for ch in 0..4 {
                        acc[ch] += (a[ch] * (1.0 - fu) + b[ch] * fu) * (1.0 - fv) + (c[ch] * (1.0 - fu) + d[ch] * fu) * fv;
                    }
                    cnt += 1.0;
                }
            }
            let a = (acc[3] / cnt * opacity).clamp(0.0, 1.0);
            if a <= 0.002 {
                continue;
            }
            let ch = |i: usize| (acc[i] / cnt * opacity).clamp(0.0, 255.0).round() as u32;
            let src = (((a * 255.0).round() as u32) << 24) | (ch(0) << 16) | (ch(1) << 8) | ch(2);
            over(&mut cv.px[(py * cv.w + px) as usize], src);
        }
    }
}

/// A filled anti-aliased dot.
pub fn paint_dot(cv: &mut Canvas, cx: f64, cy: f64, r: f64, rgb: [u8; 3], opacity: f64) {
    for py in ((cy - r - 1.0).floor() as i32).max(0)..((cy + r + 1.0).ceil() as i32).min(cv.h) {
        for px in ((cx - r - 1.0).floor() as i32).max(0)..((cx + r + 1.0).ceil() as i32).min(cv.w) {
            let d = (px as f64 + 0.5 - cx).hypot(py as f64 + 0.5 - cy) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if cov > 0.0 {
                over(&mut cv.px[(py * cv.w + px) as usize], pm([rgb[0], rgb[1], rgb[2], 255], (cov * 255.0) as u8));
            }
        }
    }
}

/// Unlike an ordinary window, a Win32 per-pixel layered window passes input through
/// pixels with zero alpha. Paint a faint fill under the dotted rim so a press between
/// the dots or beside the plus glyph still lands on Luna.
pub fn paint_new_widget_button(cv: &mut Canvas, sh: &BubbleShape, theme: &BubbleTheme) {
    let (cx, cy) = sh.tip;
    let radius = sh.r * sh.scale;
    paint_dot(cv, cx, cy, radius, theme.surface, sh.opacity * (0.08 + 0.08 * sh.lift));
    for dot in 0..24 {
        let angle = dot as f64 * std::f64::consts::TAU / 24.0;
        let edge = radius - sh.dpi * sh.scale;
        paint_dot(cv, cx + edge * angle.cos(), cy + edge * angle.sin(),
            0.75 * sh.dpi * sh.scale, theme.ink, sh.opacity * (0.36 + 0.30 * sh.lift));
    }
}

#[cfg(test)]
#[test]
fn dotted_new_widget_button_has_a_contiguous_input_surface() {
    let mut px = [0; 64 * 64];
    let mut cv = Canvas { px: &mut px, w: 64, h: 64 };
    let sh = BubbleShape { x: 14.0, y: 14.0, w: 36.0, h: 36.0, r: 18.0,
        tip: (32.0, 32.0), tail_w: 0.0, scale: 1.0, opacity: 1.0, dpi: 1.0, lift: 0.0 };
    paint_new_widget_button(&mut cv, &sh, &BubbleTheme::new(true));
    for y in 0..64 {
        for x in 0..64 {
            let distance = (x as f64 + 0.5 - 32.0).hypot(y as f64 + 0.5 - 32.0);
            let alpha = px[y * 64 + x] >> 24;
            if distance < 17.5 { assert!(alpha > 0, "click would pass through at {x}, {y}"); }
            if distance > 19.0 { assert_eq!(alpha, 0, "surrounding desktop at {x}, {y}"); }
        }
    }
}

/// A count on one of her menu bubbles (how many are left on its list): a small pill in her
/// ink, ringed in her surface colour so it reads on the glass, with the number in the
/// surface colour, centred on its ink (not its line box).
pub fn paint_badge(cv: &mut Canvas, cx: f64, cy: f64, label: &crate::text::TextMask, h: f64, theme: &BubbleTheme, opacity: f64) {
    let (hh, hw) = (h / 2.0, ((label.w as f64 + h * 0.55) / 2.0).max(h / 2.0));
    let ring = h * 0.13;
    for py in ((cy - hh - ring - 1.0).floor() as i32).max(0)..((cy + hh + ring + 1.0).ceil() as i32).min(cv.h) {
        for px in ((cx - hw - ring - 1.0).floor() as i32).max(0)..((cx + hw + ring + 1.0).ceil() as i32).min(cv.w) {
            let d = sd_round_rect(px as f64 + 0.5, py as f64 + 0.5, cx, cy, hw, hh, hh);
            let (outer, inner) = ((0.5 - (d - ring)).clamp(0.0, 1.0) * opacity, (0.5 - d).clamp(0.0, 1.0) * opacity);
            let dst = &mut cv.px[(py * cv.w + px) as usize];
            if outer > 0.0 {
                over(dst, pm([theme.surface[0], theme.surface[1], theme.surface[2], 255], (outer * 255.0) as u8));
            }
            if inner > 0.0 {
                over(dst, pm([theme.ink[0], theme.ink[1], theme.ink[2], 255], (inner * 255.0) as u8));
            }
        }
    }
    let rows: Vec<i32> = (0..label.h).filter(|&y| (0..label.w).any(|x| label.cov[(y * label.w + x) as usize] > 60)).collect();
    let (Some(&top), Some(&bottom)) = (rows.first(), rows.last()) else { return };
    let (x0, y0) = ((cx - label.w as f64 / 2.0).round() as i32, (cy - (top + bottom + 1) as f64 / 2.0).round() as i32);
    for y in 0..label.h {
        for x in 0..label.w {
            let c = label.cov[(y * label.w + x) as usize] as f64 / 255.0 * opacity;
            let (px, py) = (x0 + x, y0 + y);
            if c > 0.0 && px >= 0 && py >= 0 && px < cv.w && py < cv.h {
                over(&mut cv.px[(py * cv.w + px) as usize], pm([theme.surface[0], theme.surface[1], theme.surface[2], 255], (c * 255.0) as u8));
            }
        }
    }
}

/// "Source over" for premultiplied pixels.
#[inline]
pub fn over(dst: &mut u32, src: u32) {
    let sa = src >> 24;
    if sa == 0 {
        return;
    }
    if sa == 255 || *dst == 0 {
        *dst = src;
        return;
    }
    let inv = 255 - sa;
    let d = *dst;
    let ch = |s: u32| {
        let v = ((src >> s) & 0xff) + ((d >> s) & 0xff) * inv / 255;
        v.min(255) << s
    };
    *dst = ch(24) | ch(16) | ch(8) | ch(0);
}

/// A canvas of premultiplied BGRA pixels.
pub struct Canvas<'a> {
    pub px: &'a mut [u32],
    pub w: i32,
    pub h: i32,
}

impl Canvas<'_> {
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        for yy in y.max(0)..(y + h).min(self.h) {
            for xx in x.max(0)..(x + w).min(self.w) {
                over(&mut self.px[(yy * self.w + xx) as usize], color);
            }
        }
    }

    /// Draw a 1x sprite scaled by a whole number `k` (crisp pixels), optionally mirrored.
    #[allow(clippy::too_many_arguments)]
    pub fn sprite(&mut self, sp: &[[u8; 4]], sw: usize, sh: usize, x: i32, y: i32, k: i32, mirror: bool, opacity: u8) {
        for sy in 0..sh {
            for sx in 0..sw {
                let p = sp[sy * sw + if mirror { sw - 1 - sx } else { sx }];
                if p[3] == 0 {
                    continue;
                }
                self.fill(x + sx as i32 * k, y + sy as i32 * k, k, k, pm(p, opacity));
            }
        }
    }

    /// Draw a tiny bitmap pattern ('#' = on) in blocks of `u` pixels.
    pub fn pattern(&mut self, rows: &[&str], x: i32, y: i32, u: i32, color: [u8; 4], opacity: u8) {
        for (ry, r) in rows.iter().enumerate() {
            for (rx, c) in r.bytes().enumerate() {
                if c == b'#' {
                    self.fill(x + rx as i32 * u, y + ry as i32 * u, u, u, pm(color, opacity));
                }
            }
        }
    }
}

/// Luna's goodbye bed, in her own pixels: a cushioned basket 23 wide. The back is drawn
/// behind her and the front rim over her, so she's tucked in. Rows start at sprite row 10,
/// columns at sprite column -2.
pub const BED_BACK: [&str; 2] = ["..###################..", ".#####################."];
pub const BED_CUSHION: [&str; 1] = ["..###################.."];
pub const BED_FRONT: [&str; 4] = [".#####################.", "#######################", "#######################", ".#####################."];
pub const BED_FRONT_LIGHT: [&str; 1] = ["..###################.."];
/// The basket's darker base, for a little depth.
pub const BED_FRONT_SHADE: [&str; 4] = ["", "", "", "..###################.."];
pub(super) const BED_RIM: [u8; 4] = [38, 56, 98, 255];
pub(super) const BED_RIM_LIGHT: [u8; 4] = [62, 88, 140, 255];
pub(super) const BED_INSIDE: [u8; 4] = [112, 140, 192, 255];
pub(super) const BED_SHADE: [u8; 4] = [26, 38, 70, 255];

pub const Z_GLYPH: [&str; 3] = ["###", ".#.", "###"];
pub const Z_GLYPH_FULL: [&str; 4] = ["####", "..#.", ".#..", "####"];
pub const HEART: [&str; 4] = [".#.#.", "#####", ".###.", "..#.."];

#[cfg(test)]
mod speech_render_tests {
    use super::*;

    /// Lay out a line exactly as the app does (Luna's padding, her layout, her renderer)
    /// and measure where the ink lands inside the bubble.
    fn measure(text: &str, ui: f64) -> (f64, f64, f64, f64, BubbleShape) {
        let m = crate::text::render(text, 13.0 * ui, 230.0 * ui).unwrap();
        let (pad_x, pad_y) = ((12.0 * ui).round(), (7.0 * ui).round());
        let area = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 };
        let sh = speech_bubble((m.w as f64, m.h as f64), (pad_x, pad_y), 600.0, 500.0, 60.0, area, ui, 1.0, 1.0);
        // where the app puts the words: centred in the glass, on whole pixels (BubbleInk::paint)
        let (tx, ty) = ((sh.x + (sh.w - m.w as f64) / 2.0).round(), (sh.y + (sh.h - m.h as f64) / 2.0).round());
        let ink: Vec<(i32, i32)> = (0..m.h).flat_map(|y| (0..m.w).map(move |x| (x, y))).filter(|&(x, y)| m.cov[(y * m.w + x) as usize] > 60).collect();
        let (x0, x1) = (ink.iter().map(|p| p.0).min().unwrap() as f64, ink.iter().map(|p| p.0).max().unwrap() as f64 + 1.0);
        let (y0, y1) = (ink.iter().map(|p| p.1).min().unwrap() as f64, ink.iter().map(|p| p.1).max().unwrap() as f64 + 1.0);
        let left = tx + x0 - sh.x;
        let right = sh.x + sh.w - (tx + x1);
        let top = ty + y0 - sh.y;
        let bottom = sh.y + sh.h - (ty + y1);
        (left, right, top, bottom, sh)
    }

    #[test]
    fn her_words_sit_centred_in_every_bubble_at_every_scale() {
        for ui in [1.0, 4.0 / 3.0, 5.0 / 3.0, 2.0] {
            let mut heights = vec![];
            for text in ["Good evening.", "Mrrp?", "I'm right here.", "Pi is working on it…", "Need anything?"] {
                let (l, r, t, b, sh) = measure(text, ui);
                assert!((l - r).abs() <= 2.0, "{text} @{ui}: left {l} vs right {r}");
                // with a descender (g, p, y) the ink box is cap-top..descender: equal gaps
                if text.chars().any(|c| "gpqy,".contains(c)) {
                    assert!((t - b).abs() <= 1.5, "{text} @{ui}: top {t} vs bottom {b}");
                }
                assert!(t >= 4.0 * ui && b >= 2.0 * ui, "{text} @{ui}: text must not touch the edge ({t}, {b})");
                heights.push(sh.h);
            }
            assert!(heights.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01), "one-line bubbles all the same height @{ui}: {heights:?}");
        }
    }

    #[test]
    fn bubbles_sit_on_whole_pixels_so_text_is_never_resampled() {
        let area = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 };
        for ui in [1.0, 1.25, 4.0 / 3.0, 1.5, 5.0 / 3.0] {
            for head_x in [600.3, 600.5, 600.77] {
                for base_y in [500.2, 500.6] {
                    let m = crate::text::render("Good evening.", 13.0 * ui, 230.0 * ui).unwrap();
                    let sh = speech_bubble((m.w as f64, m.h as f64), ((12.0 * ui).round(), (7.0 * ui).round()), head_x, base_y, 60.0, area, ui, 1.0, 1.0);
                    for v in [sh.x, sh.y, sh.w, sh.h, sh.tip.1] {
                        assert_eq!(v, v.round(), "@{ui} {head_x},{base_y}: {sh:?}");
                    }
                    assert_eq!(sh.scale, 1.0);
                }
            }
        }
        // and painting text at a whole-pixel spot reproduces the glyphs exactly
        let m = crate::text::render("Mrrp?", 13.0, 230.0).unwrap();
        let mut px = vec![0u32; 200 * 60];
        let mut cv = Canvas { px: &mut px, w: 200, h: 60 };
        let sh = BubbleShape { lift: 0.0, x: 10.0, y: 10.0, w: 120.0, h: 30.0, r: 15.0, tip: (60.0, 46.0), tail_w: 12.0, scale: 1.0, opacity: 1.0, dpi: 1.0 };
        paint_text(&mut cv, &sh, &m.cov, m.w, m.h, 20.0, 17.0, [255, 255, 255], false);
        for y in 0..m.h {
            for x in 0..m.w {
                let a = (cv.px[((17 + y) * 200 + 20 + x) as usize] >> 24) as i32;
                assert!((a - m.cov[(y * m.w + x) as usize] as i32).abs() <= 1, "pixel ({x},{y})");
            }
        }
    }

    /// Writes real-size bubbles (light/dark, 100%/125%/150%) for eyeballing:
    /// `LUNA_PREVIEW_DIR=... cargo test real_speech -- --ignored`
    #[test]
    #[ignore]
    fn real_speech_preview() {
        let dir = std::env::var("LUNA_PREVIEW_DIR").expect("LUNA_PREVIEW_DIR");
        let texts = ["Good evening.", "Mrrp?", "I'm right here.", "Pi: The build passes now, and I fixed the two failing tests."];
        for dark in [false, true] {
            for (si, ui) in [1.0, 4.0 / 3.0, 5.0 / 3.0].iter().enumerate() {
                let (w, h) = (1300, (110.0 * ui) as i32);
                let mut px = vec![0u32; (w * h) as usize];
                for p in px.iter_mut() {
                    *p = if dark { 0xff1b1b1f } else { 0xffb8c4d4 };
                }
                let theme = BubbleTheme::new(dark);
                let mut cv = Canvas { px: &mut px, w, h };
                let mut x = 20.0;
                for t in texts {
                    let m = crate::text::render(t, 13.0 * ui, 230.0 * ui).unwrap();
                    let (pad_x, pad_y) = ((12.0 * ui).round(), (7.0 * ui).round());
                    let (bw, bh) = (m.w as f64 + 2.0 * pad_x, m.h as f64 + 2.0 * pad_y);
                    let area = Area { x: 0.0, y: 0.0, w: w as f64, h: h as f64 + 400.0 };
                    let base = h as f64 - 6.0 * ui;
                    let sh = speech_bubble((m.w as f64, m.h as f64), (pad_x, pad_y), x + bw / 2.0, base, 60.0, area, *ui, 1.0, 1.0);
                    sh.paint(&mut cv, &theme);
                    paint_text(&mut cv, &sh, &m.cov, m.w, m.h, sh.x + pad_x, sh.y + pad_y, theme.ink, !dark);
                    x += bw + 24.0 * ui;
                    let _ = bh;
                }
                let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                for p in cv.px.iter() {
                    rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
                }
                let f = std::fs::File::create(format!("{dir}/speech-{}-{}.png", if dark { "dark" } else { "light" }, [100, 133, 167][si])).unwrap();
                let mut e = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
                e.set_color(png::ColorType::Rgba);
                e.set_depth(png::BitDepth::Eight);
                e.write_header().unwrap().write_image_data(&rgba).unwrap();
            }
        }
    }
}

#[cfg(test)]
mod bed_preview {
    use super::*;

    /// `LUNA_PREVIEW_DIR=... cargo test bed_preview -- --ignored`: Luna asleep in her bed.
    #[test]
    #[ignore]
    fn bed_preview() {
        let dir = std::env::var("LUNA_PREVIEW_DIR").unwrap();
        let k = 4;
        let (w, h) = (2 * (SPRITE_W as i32 + 8) * k, (SPRITE_H as i32 + 8) * k);
        let mut px = vec![0xff1b1b1fu32; (w * h) as usize];
        let mut cv = Canvas { px: &mut px, w, h };
        for (n, (anim, left)) in [(&sprites::SLEEP, false), (&sprites::SIT, true)].iter().enumerate() {
            let (sp, sw, sh) = decode_rgba(anim.frames[0]).unwrap();
            let ox = n as i32 * (SPRITE_W as i32 + 8) * k + 4 * k;
            let oy = 3 * k;
            let (bx, by) = (ox - 2 * k, oy + 10 * k);
            cv.pattern(&BED_BACK, bx, by, k, BED_RIM, 255);
            cv.pattern(&BED_CUSHION, bx, by + k, k, BED_INSIDE, 255);
            cv.sprite(&sp, sw, sh, ox, oy, k, *left, 255);
            cv.pattern(&BED_FRONT, bx, by + 2 * k, k, BED_RIM, 255);
            cv.pattern(&BED_FRONT_LIGHT, bx, by + 2 * k, k, BED_RIM_LIGHT, 255);
            cv.pattern(&BED_FRONT_SHADE, bx, by + 2 * k, k, BED_SHADE, 255);
        }
        let mut rgba = Vec::new();
        for p in cv.px.iter() {
            rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
        }
        let f = std::fs::File::create(format!("{dir}/bed.png")).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&rgba).unwrap();
    }
}

#[cfg(test)]
mod glyph_preview {
    use super::*;

    fn disc(n: usize, f: impl Fn(f64, f64) -> [u8; 4]) -> Vec<[u8; 4]> {
        (0..n * n).map(|i| f((i % n) as f64 + 0.5 - n as f64 / 2.0, (i / n) as f64 + 0.5 - n as f64 / 2.0)).collect()
    }

    /// Icons like a music app's: a red disc with a white ring and play triangle, a green disc
    /// with dark lines. The glyph keeps their marks and outline, in white.
    fn music_like(n: usize) -> Vec<[u8; 4]> {
        let r = n as f64 / 2.0 - 1.0;
        disc(n, |x, y| {
            let d = x.hypot(y);
            if d > r {
                return [0, 0, 0, 0];
            }
            let ring = (d - r * 0.55).abs() < r * 0.06;
            let tri = x > -r * 0.18 && x < r * 0.3 && y.abs() < (r * 0.3 - x) * 0.6 && y.abs() < r * 0.28;
            if ring || tri { [255, 255, 255, 255] } else { [255, 0, 0, 255] }
        })
    }

    #[test]
    fn a_coloured_icon_becomes_white_marks_with_its_outline() {
        let n = 64;
        let g = themed_glyph(&music_like(n), n, n);
        let at = |x: usize, y: usize| g[y * n + x][3];
        assert!(g.iter().all(|p| p[0] == 255 && p[1] == 255 && p[2] == 255), "white only");
        assert!(at(n / 2 + 3, n / 2) > 200, "the play mark shows");
        assert!(at(n / 2, 1) > 120 || at(n / 2, 2) > 120, "the outline shows");
        assert!(at(n / 2 - 8, n / 2 - 8) < 30, "the flat red fill is see-through");
    }

    #[test]
    fn an_icon_without_marks_still_shows_its_outline() {
        let n = 48;
        let flat = disc(n, |x, y| if x.hypot(y) < 20.0 { [0, 160, 80, 255] } else { [0; 4] });
        let g = themed_glyph(&flat, n, n);
        assert!(g.iter().any(|p| p[3] > 200));
        assert!(g[(n / 2) * n + n / 2][3] == 0, "hollow inside");
    }

    /// `LUNA_PREVIEW_DIR=... cargo test glyph_preview -- --ignored`: app icons as menu bubbles.
    #[test]
    #[ignore]
    fn glyph_sheet() {
        let dir = std::env::var("LUNA_PREVIEW_DIR").unwrap();
        let mut icons: Vec<(Vec<[u8; 4]>, usize, usize)> = vec![(music_like(64), 64, 64)];
        for path in std::env::var("LUNA_ICONS").unwrap_or_default().split(':').filter(|p| !p.is_empty()) {
            let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
            let mut r = dec.read_info().unwrap();
            let mut buf = vec![0; r.output_buffer_size().unwrap()];
            let info = r.next_frame(&mut buf).unwrap();
            let (w, h) = (info.width as usize, info.height as usize);
            let px: Vec<[u8; 4]> = match info.color_type {
                png::ColorType::Rgba => buf.chunks(4).take(w * h).map(|c| [c[0], c[1], c[2], c[3]]).collect(),
                png::ColorType::Rgb => buf.chunks(3).take(w * h).map(|c| [c[0], c[1], c[2], 255]).collect(),
                _ => continue,
            };
            icons.push((px, w, h));
        }
        let dpi = 2.0;
        let d = 30.0 * dpi;
        let cell = (d + 24.0) as i32;
        let (w, h) = (cell * icons.len() as i32 + 12, cell * 2 + 12);
        let mut px = vec![0xff101014u32; (w * h) as usize];
        let mut cv = Canvas { px: &mut px, w, h };
        let theme = BubbleTheme::new(true);
        for (i, im) in icons.iter().enumerate() {
            for row in 0..2 {
                let (cx, cy) = (12.0 + i as f64 * cell as f64 + d / 2.0, 12.0 + row as f64 * cell as f64 + d / 2.0);
                let r = d / 2.0;
                let sh = BubbleShape { lift: 0.0, x: cx - r, y: cy - r, w: d, h: d, r, tip: (cx, cy), tail_w: 0.0, scale: 1.0, opacity: 1.0, dpi };
                sh.paint(&mut cv, &theme);
                if row == 0 {
                    paint_image(&mut cv, im, cx, cy, 18.0 * dpi, 1.0);
                } else {
                    let g = (themed_glyph(&im.0, im.1, im.2), im.1, im.2);
                    paint_image(&mut cv, &g, cx, cy, 18.0 * dpi, 1.0);
                }
            }
        }
        let mut rgba = Vec::new();
        for p in cv.px.iter() {
            rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
        }
        let f = std::fs::File::create(format!("{dir}/glyphs.png")).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&rgba).unwrap();
    }
}
