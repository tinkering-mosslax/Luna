//! Placement and motion for moving off a display occupied by exclusive fullscreen.
use super::Area;
use std::time::Instant;
#[cfg(test)]
use std::time::Duration;

fn center(a: Area) -> (f64, f64) { (a.x + a.w / 2.0, a.y + a.h / 2.0) }

/// The nearest usable screen, independent of Windows' enumeration order on ties.
pub(super) fn escape_screen(occupied: Area, screens: &[Area], pos: (f64, f64), size: (f64, f64)) -> Option<Area> {
    let distance = |a: Area| {
        let x = pos.0.clamp(a.x, a.x + a.w);
        let y = pos.1.clamp(a.y, a.y + a.h);
        (x - pos.0).hypot(y - pos.1)
    };
    screens.iter().copied().filter(|a| *a != occupied && a.w >= size.0 && a.h >= size.1)
        .min_by(|a, b| distance(*a).total_cmp(&distance(*b)).then_with(|| a.x.total_cmp(&b.x)).then_with(|| a.y.total_cmp(&b.y)))
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Hop {
    pub area: Area,
    pub end: (f64, f64),
    start: (f64, f64),
    arc: (f64, f64),
    since: Instant,
    duration: f64,
    reduced: bool,
}

impl Hop {
    // The takeoff on the game's display cannot be shown. Begin just beyond
    // the facing edge of the free display, regardless of any desktop gap.
    pub fn new(source: Area, area: Area, pos: (f64, f64), size: (f64, f64), dpi: f64, now: Instant, reduced: bool) -> Self {
        let (sx, sy) = center(source);
        let (tx, ty) = center(area);
        let dx = (tx - sx) / ((area.w + source.w) / 2.0);
        let dy = (ty - sy) / ((area.h + source.h) / 2.0);
        let clamp_x = |x: f64| x.clamp(area.x, (area.x + area.w - size.0).max(area.x));
        let clamp_y = |y: f64| y.clamp(area.y, (area.y + area.h - size.1).max(area.y));
        let inset = 128.0 * dpi;
        let (start, end, arc) = if dx.abs() >= dy.abs() {
            // Leave a little headroom for the hop, even near the top of the screen.
            let y = clamp_y(if reduced { pos.1 } else { pos.1.max(area.y + 26.0 * dpi) });
            let arc = (0.0, -(y - area.y).min(36.0 * dpi));
            if dx >= 0.0 { ((area.x - size.0, y), (clamp_x(area.x + inset), y), arc) }
            else { ((area.x + area.w, y), (clamp_x(area.x + area.w - size.0 - inset), y), arc) }
        } else {
            let x = clamp_x(pos.0);
            // For stacked displays bend sideways into the available room rather
            // than folding back up toward the entry edge.
            let west = x - area.x;
            let east = (area.x + area.w - size.0 - x).max(0.0);
            let arc = (if east >= west { east.min(30.0 * dpi) } else { -west.min(30.0 * dpi) }, 0.0);
            if dy >= 0.0 { ((x, area.y - size.1), (x, clamp_y(area.y + inset)), arc) }
            else { ((x, area.y + area.h), (x, clamp_y(area.y + area.h - size.1 - inset)), arc) }
        };
        let distance_dp = (end.0 - start.0).hypot(end.1 - start.1) / dpi.max(0.5);
        let duration = if reduced { 0.24 } else { (0.25 + distance_dp / 1600.0).clamp(0.30, 0.46) };
        Self { area, end, start, arc, since: now, duration, reduced }
    }

    pub fn frame(self, now: Instant) -> ((f64, f64), f64, bool) {
        let t = (now.saturating_duration_since(self.since).as_secs_f64() / self.duration).min(1.0);
        if t >= 1.0 { return (self.end, 1.0, true); }
        let ease = |x: f64| x * x * (3.0 - 2.0 * x);
        let p = ease(t);
        let pos = if self.reduced { self.end } else {
            // Both progress and lift have zero velocity at the endpoints. The
            // arrival has no snap when control returns to the resting sprite.
            let lift = 16.0 * t * t * (1.0 - t) * (1.0 - t);
            (self.start.0 + (self.end.0 - self.start.0) * p + self.arc.0 * lift,
             self.start.1 + (self.end.1 - self.start.1) * p + self.arc.1 * lift)
        };
        let opacity = if self.reduced { p } else { ease((t / 0.32).min(1.0)) };
        (pos, opacity, false)
    }

    pub fn airborne(self) -> bool { !self.reduced }

    pub fn facing_left(self) -> Option<bool> {
        (!self.reduced && self.end.0 != self.start.0).then_some(self.end.0 < self.start.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(x: f64, y: f64) -> Area { Area { x, y, w: 1280.0, h: 720.0 } }

    #[test]
    fn single_screen_parks_and_multiple_screens_choose_the_nearest_one_that_fits() {
        let a = screen(0.0, 0.0);
        let left = screen(-1280.0, 0.0);
        let right = screen(1280.0, 0.0);
        let size = (96.0, 96.0);
        assert_eq!(escape_screen(a, &[a], (1200.0, 300.0), size), None);
        assert_eq!(escape_screen(a, &[left, right, a], (1200.0, 300.0), size), Some(right));
        assert_eq!(escape_screen(a, &[right, a, left], (50.0, 300.0), size), Some(left));
    }

    #[test]
    fn hops_from_the_facing_edge_with_a_visible_arc_and_a_stable_landing() {
        let now = Instant::now();
        let source = screen(0.0, 0.0);
        for dpi in [1.0, 1.25, 2.0] {
            let size = (96.0 * dpi, 96.0 * dpi);
            for (to, horizontal) in [(screen(1280.0, 0.0), true), (screen(-1400.0, 50.0), true),
                (screen(400.0, -720.0), false), (screen(0.0, 800.0), false)] {
                let hop = Hop::new(source, to, (900.0, 2.0), size, dpi, now, false);
                let (start, alpha, done) = hop.frame(now);
                assert_eq!(alpha, 0.0);
                assert!(!done && hop.airborne());
                let mid = hop.frame(now + Duration::from_secs_f64(hop.duration / 2.0));
                assert!(!mid.2 && mid.1 == 1.0);
                if horizontal {
                    assert!(start.0 + size.0 <= to.x || start.0 >= to.x + to.w);
                    assert!(mid.0.1 < start.1 && mid.0.1 >= to.y);
                    assert_eq!(hop.facing_left(), Some(hop.end.0 < start.0));
                } else {
                    assert!(start.1 + size.1 <= to.y || start.1 >= to.y + to.h);
                    assert_ne!(mid.0.0, start.0);
                    assert!(mid.0.0 >= to.x && mid.0.0 + size.0 <= to.x + to.w);
                    assert_eq!(hop.facing_left(), None);
                }
                let before = hop.frame(now + Duration::from_secs_f64(hop.duration - 0.001)).0;
                assert!((before.0 - hop.end.0).hypot(before.1 - hop.end.1) < 0.06);
                assert_eq!(hop.frame(now + Duration::from_millis(460)), (hop.end, 1.0, true));
                assert!(hop.end.0 >= to.x && hop.end.0 + size.0 <= to.x + to.w);
                assert!(hop.end.1 >= to.y && hop.end.1 + size.1 <= to.y + to.h);

                let still = Hop::new(source, to, (900.0, 2.0), size, dpi, now, true);
                assert_eq!(still.frame(now), (still.end, 0.0, false));
                assert_eq!(still.frame(now + Duration::from_millis(240)), (still.end, 1.0, true));
                assert!(!still.airborne() && still.facing_left().is_none());
            }
        }
    }
}
