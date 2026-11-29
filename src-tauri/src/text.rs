//! Luna's words, drawn by Luna herself from her bundled typeface (Nunito, SIL Open Font
//! License). Pure Rust, so exactly what you see on Windows can be rendered and checked in
//! tests on any machine.
//!
//! Every line box runs from the top of a capital to the bottom of a descender (no empty
//! room above for accents), so text sits optically centred in its bubble and every
//! one-line bubble is the same height. Glyphs are drawn at 3x with fractional positions
//! and scaled down, for smooth, evenly spaced letters at small sizes.

use std::sync::OnceLock;

static NUNITO: &[u8] = include_bytes!("../fonts/LunaNunitoSemiBold.ttf");

fn font() -> Option<&'static fontdue::Font> {
    static F: OnceLock<Option<fontdue::Font>> = OnceLock::new();
    F.get_or_init(|| fontdue::Font::from_bytes(NUNITO, fontdue::FontSettings::default()).ok()).as_ref()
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
    const SS: f64 = 3.0;
    let f = font()?;
    let size = (px * SS) as f32;
    let adv = |a: char, b: Option<char>| -> f64 {
        let m = f.metrics(a, size).advance_width as f64;
        let k = b.and_then(|b| f.horizontal_kern(a, b, size)).unwrap_or(0.0) as f64;
        m + k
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
    let hbig = (box_h * lines.len() as f64 + gap * (lines.len() as f64 - 1.0)).ceil() as usize + 1;
    let mut big = vec![0f32; wbig * hbig];
    let single = lines.len() == 1;
    for (li, line) in lines.iter().enumerate() {
        let baseline = li as f64 * (box_h + gap) + cap_h;
        let mut pen = if single { (wbig as f64 - widths[li]) / 2.0 } else { 1.0 };
        let cs: Vec<char> = line.chars().collect();
        for i in 0..cs.len() {
            let c = cs[i];
            // glyphs placed at fractional positions: draw at the pen's exact offset
            let (m, bmp) = f.rasterize(c, size);
            let ox = pen + m.xmin as f64;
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
    let s = SS as usize;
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
            cov[y * w + x] = ((sum / (s * s) as f32) * 255.0).round().clamp(0.0, 255.0) as u8;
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
