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
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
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

    /// Keep a changing hover preview under the pointer, without moving it when the
    /// natural layout already covers the pointer. It stays centred on Luna: it moves
    /// up or down to take the pointer (a rounded end is full height at its middle) and
    /// sideways only if the pointer is past its side. Whole pixels, for crisp text.
    #[cfg(any(test, windows))]
    pub fn keep_pointer_inside(&mut self, pointer: (f64, f64), area: Area) {
        let (px, py) = pointer;
        let margin = (2.0 * self.dpi).ceil();
        let (hw, hh) = (self.w / 2.0, self.h / 2.0);
        let inside = |x: f64, y: f64| sd_round_rect(px, py, x + hw, y + hh, hw, hh, self.r) <= -margin;
        if inside(self.x, self.y) {
            return;
        }
        let inset = margin.min(hw);
        let x = if px >= self.x + inset && px <= self.x + self.w - inset { self.x } else {
            self.x.clamp(px - self.w + inset, px - inset)
                .clamp(area.x, (area.x + area.w - self.w).max(area.x)).round()
        };
        let on_screen = |y: f64| y.clamp(area.y, (area.y + area.h - self.h).max(area.y)).round();
        let near = on_screen(self.y.clamp(py - self.h + margin.min(hh), py - margin.min(hh)));
        let y = if inside(x, near) { near } else { on_screen(py - hh) };
        self.tip = (self.tip.0 + x - self.x, self.tip.1 + y - self.y);
        self.x = x;
        self.y = y;
    }

    /// Resize the glass around unscaled ink. Expand before bringing in larger
    /// content, and fade larger outgoing content before shrinking around it.
    #[cfg(any(test, windows))]
    pub fn status_morph(self, to: Self, progress: f64, area: Area) -> (Self, f64) {
        let travel = smoothstep(progress);
        let grow = smoothstep(progress / 0.32);
        let shrink = smoothstep((progress - 0.68) / 0.32);
        let mix = smoothstep((progress - 0.32) / 0.36);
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
        let y = if from_tail < 0.0 && to_tail < 0.0 {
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

    /// Paint shadow, surface and hairline edge into a premultiplied canvas.
    pub fn paint(&self, cv: &mut Canvas, theme: &BubbleTheme) {
        let m = 12.0 * self.dpi;
        let (o, sc) = (self.tip, self.scale.max(0.05));
        let to_canvas = |x: f64, y: f64| (o.0 + (x - o.0) * sc, o.1 + (y - o.1) * sc);
        let (x0, y0) = to_canvas(self.x - m, self.tip.1.min(self.y) - m);
        let (x1, y1) = to_canvas(self.x + self.w + m, self.tip.1.max(self.y + self.h) + m);
        let shadow_dy = (3.0 + 3.0 * self.lift) * self.dpi;
        let blur = (7.0 + 5.0 * self.lift) * self.dpi;
        let shadow_a = theme.shadow * (1.0 + 0.6 * self.lift);
        let top = o.1 + (self.y - o.1) * sc;
        let height = (self.h * sc).max(1.0);
        for py in (y0.floor() as i32).max(0)..(y1.ceil() as i32).min(cv.h) {
            // 0 at the top of the bubble, 1 at the bottom (for the light on the glass)
            let t = ((py as f64 + 0.5 - top) / height).clamp(0.0, 1.0);
            for px in (x0.floor() as i32).max(0)..(x1.ceil() as i32).min(cv.w) {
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
                    let sheen = theme.sheen * (1.0 - t).powi(2) * cov;
                    if sheen > 0.003 {
                        over(dst, pm([255, 255, 255, 255], (sheen * 255.0) as u8));
                    }
                    // the edge: a bright rim on top fading down, a faint hairline all round
                    let ring = (1.0 - (d + 0.7).abs()).clamp(0.0, 1.0);
                    if ring > 0.0 {
                        let e = theme.edge.0;
                        over(dst, pm([e[0], e[1], e[2], 255], (ring * theme.edge.1 * self.opacity * 255.0) as u8));
                        let rim = ring * theme.rim * (1.0 - t).powf(1.5) * self.opacity;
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

/// Prefer a free vertical spot for the taller widget notice. If the open panel
/// occupies those spots, try beside Luna instead. Leave the normal position as
/// a last resort on a screen too small to fit both windows without overlap.
pub fn widget_notice_spot(sh: BubbleShape, cat: (f64, f64, f64, f64), a: Area, panel: (f64, f64, f64, f64), above: bool) -> BubbleShape {
    let (x, y, w, h) = cat;
    let (px, py, pw, ph) = panel;
    let gap = (6.0 * sh.dpi).round();
    let fits = |b: &BubbleShape| b.x >= a.x && b.x + b.w <= a.x + a.w
        && b.y >= a.y && b.y + b.h <= a.y + a.h
        && (b.x + b.w <= px || b.x >= px + pw || b.y + b.h <= py || b.y >= py + ph);
    let vertical = |up| {
        let tip = (if up { y - 2.0 * sh.dpi } else { y + h + 2.0 * sh.dpi }).round();
        BubbleShape { y: if up { tip - gap - sh.h } else { tip + gap }, tip: (sh.tip.0, tip), ..sh }
    };
    for b in [vertical(!above), vertical(above)] {
        if fits(&b) { return b; }
    }
    let left = x - a.x > a.x + a.w - x - w;
    let beside = |left| if left { x - sh.w - gap } else { x + w + gap };
    for bx in [beside(left), beside(!left), px - sh.w - gap, px + pw + gap] {
        let by = (y + (h - sh.h) / 2.0).clamp(a.y, (a.y + a.h - sh.h).max(a.y)).round();
        let b = BubbleShape { x: bx.round(), y: by, tail_w: 0.0,
            tip: (bx + sh.w / 2.0, by + sh.h / 2.0), ..sh };
        if fits(&b) { return b; }
    }
    sh
}

#[cfg(test)]
#[test]
fn widget_notice_avoids_a_carried_panel_at_both_screen_edges() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    for (cat, panel, above) in [
        ((730.0, 552.0, 60.0, 48.0), (480.0, 180.0, 320.0, 370.0), true),
        ((10.0, 0.0, 60.0, 48.0), (0.0, 54.0, 320.0, 360.0), false),
    ] {
        let (x, y, w, h) = cat;
        let start = speech_bubble((170.0, 55.0), (12.0, 7.0), x+w/2.0, y, h, a, 1.0, 1.0, 1.0);
        let spot = widget_notice_spot(start, cat, a, panel, above);
        let (px, py, pw, ph) = panel;
        assert!(spot.x >= a.x && spot.x + spot.w <= a.w && spot.y >= a.y && spot.y + spot.h <= a.h);
        assert!(spot.x + spot.w <= px || spot.x >= px+pw || spot.y + spot.h <= py || spot.y >= py+ph);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotsSide { Above, Below, Left, Right }

/// A tuck only delays a new pill. A pill already on the desktop is independent.
pub fn approval_pill_visible(waiting: bool, tucking: bool, already_visible: bool) -> bool {
    waiting && (!tucking || already_visible)
}

/// Keep a visible approval pill on its side when the carried panel disappears.
pub fn approval_pill_spot(mut sh: BubbleShape, cat: (f64, f64, f64, f64), area: Area, carried_above: Option<bool>, previous: Option<DotsSide>) -> BubbleShape {
    let (x, y, w, h) = cat;
    let dpi = sh.dpi;
    let gap = (6.0 * dpi).round();
    let side = carried_above.map(|was_above| if was_above { DotsSide::Below } else { DotsSide::Above }).or(previous);
    let Some(side) = side else { return sh };
    if matches!(side, DotsSide::Above | DotsSide::Below) {
        let up = side == DotsSide::Above;
        let tip = (if up { y - 2.0 * dpi } else { y + h + 2.0 * dpi }).round();
        let by = if up { tip - gap - sh.h } else { tip + gap };
        if by >= area.y && by + sh.h <= area.y + area.h {
            sh.y = by;
            sh.tip.1 = tip;
            return sh;
        }
    }
    // If there's no panel in the way, the default speech spot is free.
    if carried_above.is_none() && matches!(side, DotsSide::Above | DotsSide::Below) {
        return sh;
    }
    let left = x - area.x;
    let right = area.x + area.w - x - w;
    let use_left = match side {
        DotsSide::Left if left >= sh.w + gap => true,
        DotsSide::Right if right >= sh.w + gap => false,
        _ => left > right,
    };
    if left.max(right) >= sh.w + gap {
        sh.x = if use_left { x - sh.w - gap } else { x + w + gap };
        sh.y = (y + (h - sh.h) / 2.0).clamp(area.y, (area.y + area.h - sh.h).max(area.y));
        sh.tip = (sh.x + sh.w / 2.0, sh.y + sh.h / 2.0);
        sh.tail_w = 0.0;
    }
    sh
}

#[cfg(test)]
#[test]
fn a_visible_approval_pill_stays_put_when_another_panel_tucks() {
    assert!(!approval_pill_visible(true, true, false));
    assert!(approval_pill_visible(true, true, true));
    assert!(approval_pill_visible(true, false, false));
    assert!(!approval_pill_visible(false, true, true));

    let area = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    for (cat, side) in [
        ((400.0, 250.0, 60.0, 48.0), DotsSide::Below),
        ((400.0, 552.0, 60.0, 48.0), DotsSide::Left),
    ] {
        let (x, y, w, h) = cat;
        let sh = speech_bubble((100.0, 14.0), (11.0, 7.0), x + w / 2.0, y, h, area, 1.0, 1.0, 1.0);
        let before = approval_pill_spot(sh, cat, area, Some(true), None);
        let after = approval_pill_spot(sh, cat, area, None, Some(side));
        assert_eq!((before.x, before.y, before.tip), (after.x, after.y, after.tip));
    }
}

/// Keep the working shortcut out of the carried panel. With no panel, use the ordinary
/// speech spot. On a screen edge, a compact pill beside Luna is still clickable.
pub fn working_dots_shape(cat: (f64, f64, f64, f64), head_x: f64, a: Area, dpi: f64, panel_above: Option<bool>) -> (BubbleShape, DotsSide) {
    let (x, y, w, h) = cat;
    let mut sh = speech_bubble((24.0 * dpi, 14.0 * dpi), ((11.0 * dpi).round(), (7.0 * dpi).round()),
        head_x, y, h, a, dpi, 1.0, 1.0);
    let speech_side = if sh.y < y { DotsSide::Above } else { DotsSide::Below };
    match panel_above {
        None => return (sh, speech_side),
        Some(false) if speech_side == DotsSide::Above => return (sh, DotsSide::Above),
        Some(true) => {
            let tip = (y + h + 2.0 * dpi).round();
            let below = tip + (6.0 * dpi).round();
            if below + sh.h <= a.y + a.h {
                sh.y = below;
                sh.tip.1 = tip;
                return (sh, DotsSide::Below);
            }
        }
        _ => {}
    }
    let left = x - a.x > a.x + a.w - (x + w);
    let beside = if left { x - sh.w - 6.0 * dpi } else { x + w + 6.0 * dpi };
    sh.x = beside.clamp(a.x, (a.x + a.w - sh.w).max(a.x)).round();
    sh.y = (y + (h - sh.h) / 2.0).clamp(a.y, (a.y + a.h - sh.h).max(a.y)).round();
    sh.tail_w = 0.0;
    sh.tip = (sh.x + sh.w / 2.0, sh.y + sh.h / 2.0);
    (sh, if left { DotsSide::Left } else { DotsSide::Right })
}

#[cfg(test)]
#[test]
fn working_dots_fit_between_luna_and_the_available_screen_space() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let center = (400.0, 300.0, 60.0, 48.0);
    assert_eq!(working_dots_shape(center, 430.0, a, 1.0, None).1, DotsSide::Above);
    assert_eq!(working_dots_shape(center, 430.0, a, 1.0, Some(true)).1, DotsSide::Below);
    let bottom = (730.0, 552.0, 60.0, 48.0);
    let (sh, side) = working_dots_shape(bottom, 760.0, a, 1.0, Some(true));
    assert_eq!(side, DotsSide::Left);
    assert!(sh.x >= a.x && sh.x + sh.w < bottom.0 && sh.y + sh.h <= a.y + a.h);
    let top = (10.0, 0.0, 60.0, 48.0);
    assert_eq!(working_dots_shape(top, 40.0, a, 1.0, None).1, DotsSide::Below);
    assert_eq!(working_dots_shape(top, 40.0, a, 1.0, Some(false)).1, DotsSide::Right);
}

#[test]
fn working_dots_are_centered_on_each_side() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    for dpi in [1.0, 1.25, 2.0] {
        for (cat, panel) in [
            ((400.0, 300.0, 60.0, 48.0), None),
            ((400.0, 300.0, 60.0, 48.0), Some(true)),
            ((730.0, 552.0, 60.0, 48.0), Some(true)),
            ((10.0, 0.0, 60.0, 48.0), Some(false)),
        ] {
            let (pill, _) = working_dots_shape(cat, cat.0 + 30.0, a, dpi, panel);
            let center = (pill.x + pill.w / 2.0, pill.y + pill.h / 2.0);
            assert_eq!(pill.working_dot_center(0), (center.0 - 8.0 * dpi, center.1));
            assert_eq!(pill.working_dot_center(1), center);
            assert_eq!(pill.working_dot_center(2), (center.0 + 8.0 * dpi, center.1));
        }
    }
}

#[test]
fn hover_preview_reflow_keeps_the_pointer_inside_the_glass() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let dots = working_dots_shape((10.0, 64.0, 60.0, 48.0), 40.0, a, 1.25, None).0;
    let preview = speech_bubble((240.0, 60.0), (15.0, 9.0), 40.0, 64.0, 48.0, a, 1.25, 1.0, 1.0);
    // The taller preview would normally flip below Luna, away from the hovered dots.
    assert!(dots.y < 64.0 && preview.y > 64.0);
    let pointer = (dots.x + dots.w / 2.0, dots.y + dots.h / 2.0);
    assert!(preview.sd(pointer.0, pointer.1) > 0.0);
    let mut held = preview;
    held.keep_pointer_inside(pointer, a);
    assert!(held.sd(pointer.0, pointer.1) <= -2.0);
    assert!(held.y >= a.y && held.x >= a.x);

    // A shorter label must still cover a pointer near the old preview's far end.
    let pointer = (held.x + held.w - 16.0, held.y + held.h / 2.0);
    let mut shorter = dots;
    shorter.keep_pointer_inside(pointer, a);
    assert!(shorter.sd(pointer.0, pointer.1) <= -2.0);
    let settled = (shorter.x, shorter.y, shorter.tip);
    shorter.keep_pointer_inside(pointer, a);
    assert_eq!((shorter.x, shorter.y, shorter.tip), settled);
}

#[test]
fn the_bubble_over_her_head_never_steps_sideways() {
    let a = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 };
    for dpi in [1.0_f64, 1.25, 1.5, 1.75, 2.0] {
        let pad = ((11.0 * dpi).round(), (7.0 * dpi).round());
        for head in [600.0, 601.0, 777.0] {
            let cat = (head - 32.0, 500.0, 64.0, 51.0);
            // the working dots, then pills and previews of every width parity
            let mut shapes = vec![working_dots_shape(cat, head, a, dpi, None).0];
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
            // hovering a pill anywhere on it (its rounded ends too) never pushes the
            // wider preview sideways; it may only move toward the pointer, up or down
            let pill = shapes[1];
            let preview = speech_bubble((180.0 * dpi, 40.0 * dpi), (12.0 * dpi, 7.0 * dpi), head, cat.1, cat.3, a, dpi, 1.0, 1.0);
            let m = 3.0 * dpi;
            for (px, py) in [(pill.x - m, pill.y - m), (pill.x + pill.w + m, pill.y + pill.h + m), (head, pill.y + pill.h / 2.0), (pill.x + 1.0, pill.y + 1.0)] {
                let mut held = preview;
                held.keep_pointer_inside((px, py), a);
                assert_eq!(held.x, preview.x, "@{dpi} pointer {px},{py}");
                assert!(held.sd(px, py) <= -(2.0 * dpi).ceil(), "@{dpi} pointer {px},{py} is on the glass");
            }
        }
    }
}

#[test]
fn status_morph_keeps_glass_visible_and_makes_room_for_both_labels() {
    let a = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let from = working_dots_shape((400.0, 300.0, 60.0, 48.0), 430.0, a, 1.25, None).0;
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

/// Draw a text coverage mask (from GDI) at (x, y) in bubble space, scaled with the bubble.
#[allow(clippy::too_many_arguments)]
pub fn paint_text(cv: &mut Canvas, shape: &BubbleShape, cov: &[u8], tw: i32, th: i32, x: f64, y: f64, ink: [u8; 3], boost: bool) {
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
            let a = c / 255.0 * shape.opacity;
            over(&mut cv.px[(py * cv.w + px) as usize], pm([ink[0], ink[1], ink[2], 255], (a * 255.0) as u8));
        }
    }
}

/// The icons in Luna's menu, drawn as smooth strokes (no icon font needed).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Icon {
    Chat,
    Settings,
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
