//! How what's over Luna's head (dots, "Reply", a request, a message, her words) comes and goes.
//! It grows out of her and sinks back into her, the way her panels do. To get to her other side
//! it sinks in and grows out over there: it's never in two places, and never slides across her.
use super::settle;
use std::time::{Duration, Instant};

/// Growing out: a spring without overshoot that looks settled after this long.
const GROW: f64 = 0.3;
/// Sinking in: quicker, and it accelerates.
const SINK: f64 = 0.14;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shown {
    Nothing,
    /// Where it's wanted, this far out of her (0 to 1).
    Here(f64),
    /// The one before is still sinking in, this far out of her.
    Leaving(f64),
}

/// `K`: what makes it a different one, so that it sinks in and comes out anew (the side of her
/// it's on; which of her lines it is).
pub(super) struct Presence<K> {
    key: Option<K>,
    from: f64,
    since: Instant,
    leaving: bool,
}

impl<K: Copy + PartialEq> Presence<K> {
    pub(super) fn new(now: Instant) -> Self {
        Self { key: None, from: 0.0, since: now, leaving: false }
    }

    /// It's there as `key` and staying.
    pub(super) fn is(&self, key: K) -> bool {
        self.key == Some(key) && !self.leaving
    }

    fn level(&self, now: Instant) -> f64 {
        let t = now.saturating_duration_since(self.since).as_secs_f64();
        if self.leaving {
            let k = (t / SINK).min(1.0);
            self.from * (1.0 - k * k)
        } else {
            let p = self.from + (1.0 - self.from) * settle(t, GROW);
            if p > 0.999 { 1.0 } else { p }
        }
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        self.key.is_some() && (self.leaving || self.level(now) < 1.0)
    }

    /// Turn round from wherever it is now, so an interruption never jumps.
    fn turn(&mut self, leaving: bool, now: Instant) {
        self.from = self.level(now);
        self.since = now;
        self.leaving = leaving;
    }

    pub(super) fn step(&mut self, want: Option<K>, now: Instant, still: bool) -> Shown {
        if self.key.is_some() && self.key != want {
            if !self.leaving { self.turn(true, now); }
            if still || self.level(now) <= 0.0 { self.key = None; }
        } else if self.key.is_some() && self.leaving {
            self.turn(false, now);
        }
        if self.key.is_none() {
            let Some(want) = want else { return Shown::Nothing };
            *self = Self { key: Some(want), from: if still { 1.0 } else { 0.0 }, since: now, leaving: false };
        }
        let level = self.level(now);
        if self.leaving { Shown::Leaving(level) } else { Shown::Here(level) }
    }
}

/// How long the row of her menu takes to tuck in, however many bubbles it has.
pub(super) const ROW_TUCK: Duration = Duration::from_millis(200);

/// How far bubble `place` of `shown` has tucked in (0 to 1), the last one first. All are in
/// when the row is taken away.
pub(super) fn row_tuck(since_closing: f64, place: usize, shown: usize) -> f64 {
    let (one, all) = (0.13, ROW_TUCK.as_secs_f64());
    let after = shown.saturating_sub(1).saturating_sub(place) as f64;
    let wait = after * ((all - one) / shown.saturating_sub(1).max(1) as f64).min(0.025);
    ((since_closing - wait) / one).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cat_native::{beside_panel, over, pm, working_dots_shape, Area, BubbleShape, BubbleTheme, Canvas, DotsSide, paint_dot, paint_revealing_text};

    /// `LUNA_PREVIEW_DIR=... cargo test moving_over -- --ignored`: the dots, then Reply, going from
    /// over her to under her, a frame every 32 ms.
    #[test]
    #[ignore]
    fn moving_over_filmstrip() {
        let dir = std::env::var("LUNA_PREVIEW_DIR").expect("LUNA_PREVIEW_DIR");
        let (cell, tall, n, ui) = (170, 230, 14, 4.0 / 3.0);
        let words = crate::text::render("Reply", 13.0 * ui, 200.0).unwrap();
        let (w, h) = (cell * n, tall * 4);
        let mut px = vec![0u32; (w * h) as usize];
        for (row, dark) in [(0, true), (1, true), (2, false), (3, false)] {
            let theme = BubbleTheme::new(dark);
            for i in 0..n {
                let mut one = vec![if dark { 0xff26262b } else { 0xffe9e4bf }; (cell * tall) as usize];
                let mut cv = Canvas { px: &mut one, w: cell, h: tall };
                let area = Area { x: 0.0, y: 0.0, w: cell as f64, h: 400.0 };
                let cat = (45.0, 85.0, 80.0, 64.0);
                cv.fill(57, 93, 56, 56, pm([20, 20, 24, 255], 255));
                let mut now = Instant::now();
                let mut p = Presence::new(now);
                p.step(Some(DotsSide::Above), now, true);
                let mut shown = Shown::Here(1.0);
                for _ in 0..i * 4 { now += FRAME; shown = p.step(Some(DotsSide::Below), now, false); }
                let dots = working_dots_shape(cat, 85.0, area, ui);
                let full = if row % 2 == 0 { dots } else { BubbleShape { x: 85.0 - 38.0 * ui, w: 76.0 * ui, ..dots } };
                let full = if p.key == Some(DotsSide::Below) { beside_panel(full, cat, area, true) } else { full };
                let (sh, inked) = full.emerge(level(shown));
                sh.paint(&mut cv, &theme);
                let ink = BubbleShape { opacity: sh.opacity * inked, ..sh };
                if row % 2 == 0 {
                    for d in 0..3 { let (x, y) = ink.working_dot_center(d); paint_dot(&mut cv, x, y, 2.6 * ui, theme.ink, ink.opacity); }
                } else {
                    let x = (sh.x + (sh.w - words.w as f64) / 2.0).round();
                    paint_revealing_text(&mut cv, &ink, &words.cov, words.w, words.h, x, (sh.y + (sh.h - words.h as f64) / 2.0).round(), theme.ink, !dark);
                }
                for y in 0..tall { for x in 0..cell { over(&mut px[((row * tall + y) * w + i * cell + x) as usize], one[(y * cell + x) as usize]); } }
            }
        }
        let rgba: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect();
        let mut e = png::Encoder::new(std::fs::File::create(format!("{dir}/moving-over.png")).unwrap(), w as u32, h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&rgba).unwrap();
    }
    const FRAME: Duration = Duration::from_millis(8);

    fn frames(p: &mut Presence<u8>, want: Option<u8>, now: &mut Instant, n: usize) -> Vec<(Option<u8>, Shown)> {
        (0..n).map(|_| { *now += FRAME; let s = p.step(want, *now, false); (p.key, s) }).collect()
    }
    fn level(s: Shown) -> f64 {
        match s { Shown::Nothing => 0.0, Shown::Here(p) | Shown::Leaving(p) => p }
    }

    #[test]
    fn it_sinks_in_before_it_comes_out_on_her_other_side() {
        let mut now = Instant::now();
        let mut p = Presence::new(now);
        frames(&mut p, Some(1), &mut now, 60);
        assert!(p.is(1) && !p.moving(now));
        let seen = frames(&mut p, Some(2), &mut now, 90);
        let turn = seen.iter().position(|(k, _)| *k == Some(2)).unwrap();
        assert!(level(seen[turn - 1].1) < 0.2 && level(seen[turn].1) < 0.05, "it changes sides inside her: {seen:?}");
        assert!((0.12..0.17).contains(&(turn as f64 * 0.008)), "{turn}");
        assert!(level(seen[42].1) > 0.9, "out again within about a third of a second");
        assert_eq!(seen[89].1, Shown::Here(1.0));
    }

    #[test]
    fn nothing_ever_jumps_even_when_it_is_interrupted() {
        let mut now = Instant::now();
        let mut p = Presence::new(now);
        let mut last = 0.0;
        for (want, n) in [(Some(1), 9), (None, 6), (Some(1), 7), (Some(2), 11), (Some(1), 30), (Some(2), 5), (Some(1), 40), (None, 30)] {
            for (_, s) in frames(&mut p, want, &mut now, n) {
                assert!((level(s) - last).abs() < 0.16, "{want:?}: {last} to {s:?}");
                last = level(s);
            }
        }
        assert_eq!(last, 0.0);
        assert!(!p.moving(now));
    }

    #[test]
    fn without_animations_it_is_simply_there_or_not() {
        let now = Instant::now();
        let mut p = Presence::new(now);
        assert_eq!(p.step(Some(1), now, true), Shown::Here(1.0));
        assert_eq!(p.step(Some(2), now, true), Shown::Here(1.0));
        assert_eq!(p.step(None::<u8>, now, true), Shown::Nothing);
    }

    #[test]
    fn every_bubble_of_the_row_has_tucked_in_before_the_row_is_taken_away() {
        for shown in 1..=9 {
            for place in 0..shown {
                assert_eq!(row_tuck(0.0, place, shown), 0.0);
                assert!(row_tuck(ROW_TUCK.as_secs_f64(), place, shown) > 0.999, "{place} of {shown}");
            }
        }
    }
}
