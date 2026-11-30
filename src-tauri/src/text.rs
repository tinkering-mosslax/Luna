//! Luna's words, drawn by Luna herself from her bundled typeface (Manrope, SIL Open Font
//! License). Pure Rust, so exactly what you see on Windows can be rendered and checked in
//! tests on any machine.
//!
//! Every line box runs from the top of a capital to the bottom of a descender (no empty
//! room above for accents), so text sits optically centred in its bubble and every
//! one-line bubble is the same height. Glyphs are drawn at 3x with fractional positions
//! and scaled down, for smooth, evenly spaced letters at small sizes.

use std::sync::OnceLock;

static MANROPE: &[u8] = include_bytes!("../fonts/LunaManrope.ttf");

fn font() -> Option<&'static fontdue::Font> {
    static F: OnceLock<Option<fontdue::Font>> = OnceLock::new();
    F.get_or_init(|| fontdue::Font::from_bytes(MANROPE, fontdue::FontSettings::default()).ok()).as_ref()
}

/// A coverage mask (0..255 per pixel) of laid-out text.
#[derive(Clone, Debug)]
pub struct TextMask {
    pub cov: Vec<u8>,
    pub w: i32,
    pub h: i32,
    #[allow(dead_code)]
    pub lines: usize,
}

/// Can Luna's own typeface draw all of this? (If not, the caller falls back to Windows.)
pub fn covers(text: &str) -> bool {
    font().map(|f| text.chars().all(|c| c.is_whitespace() || f.lookup_glyph_index(c) != 0)).unwrap_or(false)
}

/// Lay out and draw `text` at `px` pixels per em, wrapping at `max_w` pixels.
/// One line is centred; longer text wraps into left-aligned lines.
pub fn render(text: &str, px: f64, max_w: f64) -> Option<TextMask> {
    render_with(text, px, max_w, Style::CRISP)
}

/// How letters are put on pixels.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Drawn at this many times the size, then scaled down (1 = drawn at real size).
    pub supersample: f64,
    /// Each letter starts on a whole pixel (sharper stems, like Windows' own text).
    pub snap: bool,
    /// Extra contrast on the soft edge pixels (1 = none).
    pub contrast: f32,
}

impl Style {
    /// What Luna uses: real size, whole pixels, a touch more edge contrast.
    pub const CRISP: Style = Style { supersample: 1.0, snap: true, contrast: 1.25 };
    /// The earlier look: drawn at 3x and scaled down (smooth but softer). For comparison.
    #[cfg(test)]
    pub const SMOOTH: Style = Style { supersample: 3.0, snap: false, contrast: 1.0 };
}

#[allow(non_snake_case)]
pub fn render_with(text: &str, px: f64, max_w: f64, style: Style) -> Option<TextMask> {
    let SS: f64 = style.supersample.max(1.0);
    let f = font()?;
    let size = (px * SS) as f32;
    // small text reads better with a touch of extra letter spacing and a little more room
    // between words (Manrope is set tight, for display sizes)
    let (track, word) = (size as f64 * 0.012, size as f64 * 0.06);
    let adv = |a: char, b: Option<char>| -> f64 {
        let m = f.metrics(a, size).advance_width as f64;
        let k = b.and_then(|b| f.horizontal_kern(a, b, size)).unwrap_or(0.0) as f64;
        m + k + track + if a == ' ' { word } else { 0.0 }
    };
    let width_of = |s: &str| -> f64 {
        let cs: Vec<char> = s.chars().collect();
        (0..cs.len()).map(|i| adv(cs[i], cs.get(i + 1).copied())).sum()
    };
    // greedy word wrap
    let max = max_w * SS;
    let mut lines: Vec<String> = vec![];
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let trial = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && width_of(&trial) > max {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = trial;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    // the line box: cap top to descender bottom, from the letters themselves
    let cap = f.metrics('H', size);
    let desc = f.metrics('g', size);
    let cap_h = (cap.height as f64 + cap.ymin as f64).max(1.0);
    let desc_h = (-(desc.ymin as f64)).max(0.0);
    let box_h = cap_h + desc_h;
    let gap = size as f64 * 0.32; // between lines
    let widths: Vec<f64> = lines.iter().map(|l| width_of(l)).collect();
    let wbig = widths.iter().cloned().fold(1.0, f64::max).ceil() as usize + 2;
    // whole-pixel baselines; the box ends exactly at the last line's descender
    let baseline_of = |li: usize| (li as f64 * (box_h + gap) + cap_h).round();
    let hbig = (baseline_of(lines.len() - 1) + desc_h.round()).max(1.0) as usize;
    let mut big = vec![0f32; wbig * hbig];
    let single = lines.len() == 1;
    for (li, line) in lines.iter().enumerate() {
        let baseline = baseline_of(li);
        let mut pen = if single { (wbig as f64 - widths[li]) / 2.0 } else { 1.0 };
        let cs: Vec<char> = line.chars().collect();
        for i in 0..cs.len() {
            let c = cs[i];
            // glyphs placed at fractional positions: draw at the pen's exact offset
            let (m, bmp) = f.rasterize(c, size);
            let ox = if style.snap { pen.round() + m.xmin as f64 } else { pen + m.xmin as f64 };
            let oy = baseline - (m.height as f64 + m.ymin as f64);
            let (ix, iy) = (ox.floor() as i64, oy.round() as i64);
            let fx = (ox - ox.floor()) as f32;
            for gy in 0..m.height {
                for gx in 0..m.width {
                    let v = bmp[gy * m.width + gx] as f32 / 255.0;
                    if v == 0.0 {
                        continue;
                    }
                    // split each glyph pixel across its two neighbours for sub-pixel x
                    for (dx, wgt) in [(0i64, 1.0 - fx), (1i64, fx)] {
                        let (x, y) = (ix + gx as i64 + dx, iy + gy as i64);
                        if x >= 0 && y >= 0 && (x as usize) < wbig && (y as usize) < hbig {
                            let p = &mut big[y as usize * wbig + x as usize];
                            *p = (*p + v * wgt).min(1.0);
                        }
                    }
                }
            }
            pen += adv(c, cs.get(i + 1).copied());
        }
    }
    // down to the real size: 3x3 box filter
    let s = SS.max(1.0) as usize;
    let (w, h) = (wbig.div_ceil(s), hbig.div_ceil(s));
    let mut cov = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            for sy in 0..s {
                for sx in 0..s {
                    let (bx, by) = (x * s + sx, y * s + sy);
                    if bx < wbig && by < hbig {
                        sum += big[by * wbig + bx];
                    }
                }
            }
            // contrast: pull soft edges toward solid or clear (stems read sharper)
            let v = sum / (s * s) as f32;
            let v = ((v - 0.5) * style.contrast + 0.5).clamp(0.0, 1.0).min(v * style.contrast.max(1.0));
            cov[y * w + x] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Some(TextMask { cov, w: w as i32, h: h as i32, lines: lines.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink_rows(m: &TextMask) -> (i32, i32) {
        let rows: Vec<i32> = (0..m.h).filter(|y| (0..m.w).any(|x| m.cov[(y * m.w + x) as usize] > 40)).collect();
        (*rows.first().unwrap(), *rows.last().unwrap())
    }

    #[test]
    fn one_line_is_always_the_same_height_and_fills_its_box() {
        let a = render("Good evening.", 13.0, 230.0).unwrap();
        let b = render("Mrrp?", 13.0, 230.0).unwrap();
        let c = render("I'm right here.", 13.0, 230.0).unwrap();
        assert_eq!(a.h, b.h);
        assert_eq!(b.h, c.h);
        // capitals reach the top of the box and descenders the bottom (no empty band)
        let (top, bottom) = ink_rows(&a);
        assert!(top <= 1, "text starts at the top of its box, not lower: {top}");
        assert!(bottom >= a.h - 2, "descenders reach the bottom: {bottom} of {}", a.h);
    }

    #[test]
    fn long_text_wraps_within_the_width() {
        let m = render("Pi: The build passes now, and I fixed the two failing tests in the parser.", 13.0, 230.0).unwrap();
        assert!(m.lines >= 2);
        assert!(m.w <= 232, "{}", m.w);
    }

    #[test]
    fn letters_are_crisp_not_smeared() {
        // a good share of fully-inked pixels: stems are solid, not a grey blur
        let m = render("Good evening.", 13.0, 230.0).unwrap();
        let ink = m.cov.iter().filter(|&&v| v > 20).count();
        let solid = m.cov.iter().filter(|&&v| v > 200).count();
        assert!(solid * 4 >= ink, "solid {solid} of {ink}");
    }

    #[test]
    fn covers_latin_and_reports_what_it_cannot_draw() {
        assert!(covers("Good evening. Café, naïve…"));
        assert!(!covers("日本語"));
    }
}

#[cfg(test)]
mod preview {
    use super::*;

    /// `LUNA_PREVIEW_DIR=... cargo test text_styles -- --ignored`: the same words in each style.
    #[test]
    #[ignore]
    fn text_styles() {
        let dir = std::env::var("LUNA_PREVIEW_DIR").unwrap();
        let even = Style { supersample: 1.0, snap: false, contrast: 1.25 };
        let even3 = Style { supersample: 3.0, snap: false, contrast: 1.25 };
        let t = "Good evening. I'm right here. Pi: and I fixed it";
        let rows: Vec<(Style, f64, &str)> = vec![(Style::CRISP, 1.0, t), (even, 1.0, t), (even3, 1.0, t), (even3, 4.0 / 3.0, t)];
        let (w, h) = (560usize, 120usize);
        let mut img = vec![[34u8, 34, 39]; w * h];
        let mut y = 8;
        for (st, ui, t) in rows {
            let m = render_with(t, 13.0 * ui, 1000.0, st).unwrap();
            for yy in 0..m.h as usize {
                for xx in 0..(m.w as usize).min(w - 8) {
                    let a = m.cov[yy * m.w as usize + xx] as f32 / 255.0;
                    let p = &mut img[(y + yy) * w + 8 + xx];
                    for ch in p.iter_mut() {
                        *ch = (*ch as f32 * (1.0 - a) + 244.0 * a) as u8;
                    }
                }
            }
            y += m.h as usize + 14;
        }
        let f = std::fs::File::create(format!("{dir}/styles.png")).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        let flat: Vec<u8> = img.iter().flat_map(|p| p.iter().copied()).collect();
        e.write_header().unwrap().write_image_data(&flat).unwrap();
    }
}
