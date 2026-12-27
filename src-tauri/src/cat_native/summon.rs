//! Recognize a deliberate pointer circle without retaining cursor history.
//! Samples are local, scaled desktop coordinates; history is only the current motion.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SummonKey {
    pub modifiers: u32,
    pub key: u32,
}

impl SummonKey {
    pub const DEFAULT: Self = Self { modifiers: 3, key: b'L' as u32 };
    pub fn parse(chord: &str) -> Result<Self, String> {
        let bad = || "Use Ctrl or Alt, optionally Shift, and a letter, number, or F1–F12.".to_string();
        let mut parts = chord.split('+').map(str::trim);
        let key_name = parts.next_back().ok_or_else(bad)?.to_ascii_uppercase();
        let mut modifiers = 0;
        for part in parts {
            // Win32 MOD_ALT, MOD_CONTROL and MOD_SHIFT; deliberately no Win-key chords.
            let bit = match part.to_ascii_lowercase().as_str() {
                "alt" => 1, "ctrl" => 2, "shift" => 4, _ => return Err(bad()),
            };
            if modifiers & bit != 0 { return Err(bad()); }
            modifiers |= bit;
        }
        if modifiers & 3 == 0 { return Err(bad()); }
        let key = match key_name.as_bytes() {
            [c] if c.is_ascii_alphanumeric() => *c as u32,
            _ => key_name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())
                .filter(|n| (1..=12).contains(n)).map(|n| 0x6F + n).ok_or_else(bad)?,
        };
        Ok(Self { modifiers, key })
    }
}

#[test]
fn summon_shortcut_parses_only_deliberate_chords() {
    assert_eq!(SummonKey::parse("Ctrl+Alt+L"), Ok(SummonKey::DEFAULT));
    assert_eq!(SummonKey::parse("Alt+Shift+F12"), Ok(SummonKey { modifiers: 5, key: 0x7B }));
    for bad in ["L", "Shift+L", "Win+F1", "Ctrl+Ctrl+L", "Ctrl+F13", "Ctrl+"] {
        assert!(SummonKey::parse(bad).is_err(), "{bad}");
    }
}

/// A deliberate circle: one smooth, round, closed loop, drawn quickly with no button held.
///
/// Ordinary pointer use makes loops too: going round a button and back, a quick triangle
/// to a menu, a fidget in place, a long curving sweep. Each test below rules one out:
///
/// - **size**: 40 to 420 logical pixels across, so fidgets and screen-wide sweeps don't count;
/// - **time**: 0.16 to 1.3 seconds, without a pause;
/// - **closed**: it comes most of the way round (306°) and back near where it began, so
///   Luna leaps as the hand finishes the circle;
/// - **round**: measured against the loop's own oval (hands draw tilted ovals), points
///   keep near one distance from its centre, and the oval isn't flat;
/// - **one way**: it turns about the centre once, without turning back;
/// - **smooth**: the turning is spread along the loop, not gathered at a few corners: not
///   at two tips (out to a menu and back) nor at the corners of a rectangle or triangle.
///
/// `summon_stats` (an ignored test) measures all of this on hand-like circles and on
/// ordinary pointer use; change a threshold only with its numbers.
#[derive(Default)]
pub struct Circle {
    points: std::collections::VecDeque<(u64, f64, f64)>,
    #[cfg(test)]
    fired: Vec<(f64, f64)>,
}

const MIN_DIAMETER: f64 = 40.0;
const MAX_DIAMETER: f64 = 420.0;
const MIN_MS: u64 = 160;
const MAX_MS: u64 = 1300;
const PAUSE_MS: u64 = 150;
/// Most points a loop is resampled to (fewer for a quick loop with fewer samples, so
/// resampling never invents straight runs between them).
const STEPS: usize = 48;
/// How much of a turn counts: a loop that comes round most of the way (306°) and back
/// near its start, so Luna leaps as the hand finishes the circle rather than after.
const MIN_TURN: f64 = 0.85;
/// How near it ends to where it began, as a share of its size.
const CLOSE: f64 = 0.42;
/// The flattest oval that still counts (its short axis to its long one).
const FLATTEST: f64 = 0.45;

impl Circle {
    pub fn reset(&mut self) { self.points.clear(); }

    pub fn sample(&mut self, ms: u64, x: f64, y: f64) -> bool {
        if let Some(&(last, px, py)) = self.points.back() {
            if ms.saturating_sub(last) > PAUSE_MS {
                self.reset();
            } else if (x - px).hypot(y - py) < 2.0 {
                return false;
            }
        }
        self.points.push_back((ms, x, y));
        while self.points.front().is_some_and(|p| ms - p.0 > MAX_MS) || self.points.len() > 180 {
            self.points.pop_front();
        }
        let n = self.points.len();
        if n < 12 { return false; }
        // Arc length from each point to the end, to find loops that close here.
        let mut length = vec![0.0; n];
        for i in (0..n - 1).rev() {
            let (_, ax, ay) = self.points[i];
            let (_, bx, by) = self.points[i + 1];
            length[i] = length[i + 1] + (bx - ax).hypot(by - ay);
        }
        for i in (0..=n - 12).rev() {
            let (at, sx, sy) = self.points[i];
            if ms - at < MIN_MS { continue; }
            let across = length[i] / std::f64::consts::PI;
            if across < MIN_DIAMETER * 0.9 { continue; }
            if across > MAX_DIAMETER * 1.2 { break; }
            if (x - sx).hypot(y - sy) > across * CLOSE { continue; }
            let path: Vec<(f64, f64)> = self.points.iter().skip(i).map(|&(_, x, y)| (x, y)).collect();
            if round_loop(&path) {
                #[cfg(test)]
                { self.fired = path.clone(); }
                // Consuming the loop stops its tail from counting again; a second circle
                // needs no cooldown.
                self.reset();
                return true;
            }
        }
        false
    }
}

/// `path` resampled to `steps` points evenly spaced along it.
fn resample(path: &[(f64, f64)], steps: usize) -> Vec<(f64, f64)> {
    let total: f64 = path.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
    let step = total / (steps - 1) as f64;
    let mut out = vec![path[0]];
    let (mut walked, mut want) = (0.0, step);
    for w in path.windows(2) {
        let seg = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        while seg > 0.0 && walked + seg >= want && out.len() < steps {
            let t = (want - walked) / seg;
            out.push((w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t));
            want += step;
        }
        walked += seg;
    }
    while out.len() < steps { out.push(*path.last().unwrap()); }
    out
}

fn round_loop(path: &[(f64, f64)]) -> bool { not_round(path).is_none() }

/// What a loop looks like, in the terms the tests below decide by.
#[derive(Debug, Clone, Copy)]
struct Shape {
    /// mean distance from its centre (logical px)
    size: f64,
    /// short axis over long axis of its oval
    aspect: f64,
    /// on its own oval: how far points stray from one radius (spread is relative)
    spread: f64,
    lo: f64,
    hi: f64,
    /// turns about the centre: net, and against the way it mostly goes (radians)
    sweep: f64,
    against: f64,
    /// heading changes over 20 steps: the largest, the share of the four largest,
    /// turns the wrong way, and the share of nearly straight steps
    sharpest: f64,
    corners: f64,
    /// share of the two largest (a stroke out and back has two sharp tips)
    tips: f64,
    /// the second largest, relative to the median step's turn
    second: f64,
    wrong_way: usize,
    straight: f64,
}

fn shape(path: &[(f64, f64)]) -> Shape {
    use std::f64::consts::{PI, TAU};
    let steps = path.len().clamp(16, STEPS);
    let p = resample(path, steps);
    let k = steps as f64;
    let (cx, cy) = p.iter().fold((0.0, 0.0), |(a, b), &(x, y)| (a + x / k, b + y / k));
    let size = p.iter().map(|&(x, y)| (x - cx).hypot(y - cy)).sum::<f64>() / k;
    // A hand draws an oval at a tilt more often than a true circle: measure the loop
    // against its own oval, with axes from the points' spread.
    let (sxx, syy, sxy) = p.iter().fold((0.0, 0.0, 0.0), |(a, b, c), &(x, y)| {
        let (dx, dy) = (x - cx, y - cy);
        (a + dx * dx / k, b + dy * dy / k, c + dx * dy / k)
    });
    let half = (sxx + syy) / 2.0;
    let root = (((sxx - syy) / 2.0).powi(2) + sxy * sxy).sqrt();
    let (major, minor) = ((half + root).max(1e-9), (half - root).max(1e-9));
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let (cos, sin, a, b) = (angle.cos(), angle.sin(), major.sqrt(), minor.sqrt());
    let round: Vec<(f64, f64)> = p.iter().map(|&(x, y)| {
        let (dx, dy) = (x - cx, y - cy);
        ((dx * cos + dy * sin) / a, (dy * cos - dx * sin) / b)
    }).collect();
    let radii: Vec<f64> = round.iter().map(|&(x, y)| x.hypot(y)).collect();
    let mean = radii.iter().sum::<f64>() / k;
    let spread = (radii.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / k).sqrt() / mean;
    let (lo, hi) = radii.iter().fold((f64::MAX, 0.0_f64), |(lo, hi), &r| (lo.min(r), hi.max(r)));
    let (mut forward, mut backward) = (0.0_f64, 0.0_f64);
    for pair in round.windows(2) {
        let d = (pair[1].1.atan2(pair[1].0) - pair[0].1.atan2(pair[0].0) + PI).rem_euclid(TAU) - PI;
        forward += d.max(0.0);
        backward += (-d).max(0.0);
    }
    let (sweep, against) = if forward >= backward { (forward - backward, backward) } else { (backward - forward, forward) };
    let coarse = resample(path, 20);
    let mut turns: Vec<f64> = coarse.windows(3).map(|t| {
        let a = (t[1].1 - t[0].1).atan2(t[1].0 - t[0].0);
        let b = (t[2].1 - t[1].1).atan2(t[2].0 - t[1].0);
        (b - a + PI).rem_euclid(TAU) - PI
    }).collect();
    let net: f64 = turns.iter().sum();
    let wrong_way = turns.iter().filter(|t| t.signum() != net.signum() && t.abs() > 0.15).count();
    let straight = turns.iter().filter(|t| t.abs() < 0.06).count() as f64 / turns.len() as f64;
    turns.iter_mut().for_each(|t| *t = t.abs());
    turns.sort_by(|a, b| b.total_cmp(a));
    let total: f64 = turns.iter().sum::<f64>().max(1e-9);
    Shape { size, aspect: (minor / major).sqrt(), spread, lo: lo / mean, hi: hi / mean, sweep, against,
        sharpest: turns[0], corners: turns.iter().take(4).sum::<f64>() / total, tips: (turns[0] + turns[1]) / total,
        second: turns[1] / turns[turns.len() / 2].max(1e-3), wrong_way, straight }
}

/// Why `path` isn't one round loop (None: it is).
fn not_round(path: &[(f64, f64)]) -> Option<&'static str> {
    use std::f64::consts::TAU;
    let s = shape(path);
    if !(MIN_DIAMETER / 2.0..=MAX_DIAMETER / 2.0).contains(&s.size) { return Some("size"); }
    if s.aspect < FLATTEST { return Some("flat"); }
    if s.spread > 0.2 || s.lo < 0.55 || s.hi > 1.45 { return Some("uneven radius"); }
    if !(TAU * MIN_TURN..=TAU * 1.5).contains(&s.sweep) { return Some("sweep"); }
    if s.against > 0.4 { return Some("turns back"); }
    if s.sharpest > 1.0 || s.corners > 0.58 { return Some("corners"); }
    // out to something and back: a lens, its turning gathered at its two tips
    if s.tips > 0.3 { return Some("two tips"); }
    // a rectangle or triangle: sharp corners joined by straight sides
    if s.second > 6.0 { return Some("polygon"); }
    if s.wrong_way > 1 { return Some("wiggles"); }
    if s.straight > 0.25 { return Some("straight runs"); }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// A tiny repeatable random source.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn jitter(&mut self, by: f64) -> f64 { (self.next() - 0.5) * 2.0 * by }
    }

    /// Feed `points` at Luna's 12 ms polling cadence; how many summons they make.
    fn run(c: &mut Circle, start: u64, points: &[(f64, f64)]) -> usize {
        points.iter().enumerate().filter(|&(i, &(x, y))| c.sample(start + 12 * i as u64, x, y)).count()
    }

    /// An oval drawn over `ms`, from angle `from`, `laps` times round, either way.
    fn oval(rx: f64, ry: f64, ms: u64, laps: f64, from: f64, way: f64, noise: f64, seed: u64) -> Vec<(f64, f64)> {
        let mut r = Lcg(seed);
        let n = (ms / 12) as usize;
        (0..=n).map(|i| {
            // people speed up and slow down round a circle
            let t = i as f64 / n as f64;
            let eased = t + 0.06 * (TAU * t).sin();
            let a = from + way * TAU * laps * eased;
            (500.0 + rx * a.cos() + r.jitter(noise), 400.0 + ry * a.sin() + r.jitter(noise))
        }).collect()
    }

    /// Straight lines through `corners`, at `speed` pixels per 12 ms poll.
    fn polyline(corners: &[(f64, f64)], speed: f64) -> Vec<(f64, f64)> {
        let mut out = vec![corners[0]];
        for w in corners.windows(2) {
            let steps = ((w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) / speed).ceil().max(1.0) as usize;
            for s in 1..=steps {
                let t = s as f64 / steps as f64;
                out.push((w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t));
            }
        }
        out
    }

    #[test]
    fn deliberate_circles_summon_once_whatever_their_size_speed_or_direction() {
        let mut seed = 1;
        for (rx, ry, ms) in [(32.0, 30.0, 320), (45.0, 38.0, 450), (80.0, 70.0, 700), (140.0, 120.0, 1000), (60.0, 42.0, 600)] {
            for way in [-1.0, 1.0] {
                for from in [0.0, 1.3, 3.9] {
                    seed += 1;
                    let mut c = Circle::default();
                    let loop_ = oval(rx, ry, ms, 1.0, from, way, 2.0, seed);
                    assert_eq!(run(&mut c, 0, &loop_), 1, "{rx}x{ry} in {ms} ms from {from} way {way}");
                }
            }
        }
    }

    #[test]
    fn a_circle_after_moving_there_still_counts_and_its_tail_does_not_count_again() {
        let mut c = Circle::default();
        let mut path = polyline(&[(100.0, 100.0), (420.0, 380.0), (580.0, 400.0)], 14.0);
        path.extend(oval(80.0, 80.0, 650, 1.25, 0.0, 1.0, 1.5, 7));
        assert_eq!(run(&mut c, 0, &path), 1);
        // and another, straight after landing
        assert_eq!(run(&mut c, 2000, &oval(70.0, 66.0, 600, 1.0, 2.0, -1.0, 1.5, 8)), 1);
    }

    #[test]
    fn going_round_a_button_or_a_menu_is_not_a_circle() {
        for (w, h, speed) in [(90.0, 60.0, 9.0), (160.0, 120.0, 14.0), (220.0, 200.0, 20.0), (120.0, 120.0, 10.0)] {
            let rect = polyline(&[(400.0, 300.0), (400.0 + w, 300.0), (400.0 + w, 300.0 + h), (400.0, 300.0 + h), (400.0, 302.0)], speed);
            assert_eq!(run(&mut Circle::default(), 0, &rect), 0, "rectangle {w}x{h}");
            let tri = polyline(&[(400.0, 300.0), (400.0 + w, 300.0 + h / 2.0), (400.0, 300.0 + h), (401.0, 302.0)], speed);
            assert_eq!(run(&mut Circle::default(), 0, &tri), 0, "triangle {w}x{h}");
        }
    }

    #[test]
    fn fidgets_arcs_figure_eights_sweeps_shakes_and_slow_loops_are_ignored() {
        let cases: Vec<(&str, Vec<(f64, f64)>)> = vec![
            ("small fidget", oval(18.0, 16.0, 300, 1.0, 0.0, 1.0, 1.0, 1)),
            ("three-quarter arc", oval(80.0, 80.0, 600, 0.72, 0.0, 1.0, 1.0, 2)),
            ("slow loop", oval(80.0, 80.0, 2200, 1.0, 0.0, 1.0, 1.0, 3)),
            ("flat oval", oval(120.0, 40.0, 600, 1.0, 0.0, 1.0, 1.0, 4)),
            ("screen sweep", oval(420.0, 380.0, 1200, 1.0, 0.0, 1.0, 1.0, 5)),
            ("shake", (0..80).map(|i| (500.0 + if i % 8 < 4 { 60.0 } else { -60.0 } * ((i % 4) as f64 / 4.0), 400.0)).collect()),
            ("diagonal back and forth", polyline(&[(300.0, 300.0), (420.0, 400.0), (300.0, 300.0), (420.0, 400.0)], 12.0)),
        ];
        for (name, path) in cases {
            assert_eq!(run(&mut Circle::default(), 0, &path), 0, "{name}");
        }
    }

    /// One aimed pointer move: a bowed stroke with a minimum-jerk speed profile (fast in
    /// the middle, easing in and out), sometimes overshooting and coming back.
    fn stroke(r: &mut Lcg, from: (f64, f64), to: (f64, f64), out: &mut Vec<(u64, f64, f64)>, at: &mut u64) {
        let distance = (to.0 - from.0).hypot(to.1 - from.1);
        let ms = (180.0 + distance * (0.6 + 0.6 * r.next())).min(1100.0);
        let polls = (ms / 12.0).ceil() as usize;
        let bow = r.jitter(0.25) * distance;
        let (nx, ny) = ((from.1 - to.1) / distance.max(1.0), (to.0 - from.0) / distance.max(1.0));
        for i in 1..=polls {
            let t = i as f64 / polls as f64;
            let s = t * t * t * (10.0 - 15.0 * t + 6.0 * t * t);
            let side = bow * 4.0 * s * (1.0 - s);
            *at += 12;
            out.push((*at, from.0 + (to.0 - from.0) * s + nx * side + r.jitter(1.2), from.1 + (to.1 - from.1) * s + ny * side + r.jitter(1.2)));
        }
    }

    #[test]
    fn ordinary_pointer_use_never_summons() {
        let mut r = Lcg(42);
        let mut summons = 0;
        for session in 0..300 {
            let mut c = Circle::default();
            let (mut moves, mut at, mut here) = (Vec::new(), 0u64, (900.0, 500.0));
            for _ in 0..12 {
                let reach = 60.0 + 700.0 * r.next();
                let angle = r.next() * TAU;
                let target = ((here.0 + reach * angle.cos()).clamp(0.0, 1900.0), (here.1 + reach * angle.sin()).clamp(0.0, 1060.0));
                let roll = r.next();
                if roll < 0.25 {
                    // overshoot, then correct back
                    let past = (target.0 + 0.12 * (target.0 - here.0), target.1 + 0.12 * (target.1 - here.1));
                    stroke(&mut r, here, past, &mut moves, &mut at);
                    stroke(&mut r, past, target, &mut moves, &mut at);
                } else if roll < 0.45 {
                    // out to something and straight back (a scrollbar, a menu)
                    stroke(&mut r, here, target, &mut moves, &mut at);
                    let back = (here.0 + r.jitter(20.0), here.1 + r.jitter(20.0));
                    stroke(&mut r, target, back, &mut moves, &mut at);
                    here = back;
                    at += 60 + (r.next() * 300.0) as u64;
                    continue;
                } else {
                    stroke(&mut r, here, target, &mut moves, &mut at);
                }
                here = target;
                // a short dwell, sometimes long enough to end the motion
                at += 40 + (r.next() * 400.0) as u64;
            }
            for &(ms, x, y) in &moves {
                if c.sample(ms, x, y) { summons += 1; eprintln!("summoned in session {session} at {ms} ms"); }
            }
        }
        assert_eq!(summons, 0);
    }

    /// A circle as a hand draws one quickly: an oval at any tilt, its radius wobbling,
    /// speeding up and slowing down, not always quite closed or stopping at once.
    fn hand_circle(r: &mut Lcg) -> Vec<(f64, f64)> {
        let rx = 28.0 + 130.0 * r.next();
        let ry = rx * (0.5 + 0.5 * r.next());
        let tilt = r.next() * TAU;
        let ms = 200.0 + 700.0 * r.next();
        let laps = 0.93 + 0.25 * r.next();
        let (from, way) = (r.next() * TAU, if r.next() < 0.5 { 1.0 } else { -1.0 });
        let (wobble, phase, noise) = (0.12 * r.next(), r.next() * TAU, 1.0 + 3.0 * r.next());
        let n = (ms / 12.0) as usize;
        (0..=n).map(|i| {
            let t = i as f64 / n as f64;
            let eased = t + 0.08 * (TAU * t).sin();
            let a = from + way * TAU * laps * eased;
            let k = 1.0 + wobble * (2.0 * a + phase).sin();
            let (x, y) = (rx * k * a.cos(), ry * k * a.sin());
            (700.0 + x * tilt.cos() - y * tilt.sin() + r.jitter(noise), 450.0 + x * tilt.sin() + y * tilt.cos() + r.jitter(noise))
        }).collect()
    }

    #[test]
    fn hand_drawn_circles_summon_reliably_and_before_the_hand_stops() {
        let mut r = Lcg(2024);
        let (mut hit, mut at) = (0, Vec::new());
        for _ in 0..1000 {
            let path = hand_circle(&mut r);
            let mut c = Circle::default();
            if let Some(i) = path.iter().enumerate().position(|(i, &(x, y))| c.sample(12 * i as u64, x, y)) {
                hit += 1;
                at.push(i as f64 / (path.len() - 1) as f64);
            }
        }
        at.sort_by(f64::total_cmp);
        assert!(hit >= 950, "{hit}/1000 hand-drawn circles summoned");
        assert!(at[at.len() / 2] <= 0.92, "fired at {:.2} of the stroke", at[at.len() / 2]);
    }

    /// cargo test --release --lib summon_cost -- --ignored --nocapture
    #[test]
    #[ignore]
    fn summon_cost() {
        // what one 12 ms tick costs, worst cases first: circling without closing (every
        // point is a candidate), a big loop, ordinary aimed moves
        let cases: Vec<(&str, Vec<(f64, f64)>)> = vec![
            ("spiral, never closes", (0..2000).map(|i| { let a = i as f64 * 0.09; let r = 40.0 + i as f64 * 0.05; (700.0 + r * a.cos(), 450.0 + r * a.sin()) }).collect()),
            ("circling round and round", oval(90.0, 80.0, 12 * 2000, 20.0, 0.0, 1.0, 1.5, 3)),
            ("small fast circling", oval(25.0, 22.0, 12 * 2000, 40.0, 0.0, 1.0, 1.0, 4)),
        ];
        for (name, path) in cases {
            let mut c = Circle::default();
            let t = std::time::Instant::now();
            let mut worst = std::time::Duration::ZERO;
            for (i, &(x, y)) in path.iter().enumerate() {
                let s = std::time::Instant::now();
                c.sample(12 * i as u64, x, y);
                worst = worst.max(s.elapsed());
            }
            eprintln!("cost {name}: mean {:?} per tick, worst {:?}", t.elapsed() / path.len() as u32, worst);
        }
    }

    /// cargo test --lib summon_stats -- --ignored --nocapture
    #[test]
    #[ignore]
    fn summon_stats() {
        let mut r = Lcg(7);
        let (mut hit, mut lag, total) = (0, Vec::new(), 4000);
        let mut why = std::collections::BTreeMap::new();
        let mut circles = Vec::new();
        for _ in 0..total {
            let path = hand_circle(&mut r);
            let mut c = Circle::default();
            if let Some(i) = path.iter().enumerate().position(|(i, &(x, y))| c.sample(12 * i as u64, x, y)) {
                hit += 1;
                circles.push(shape(&c.fired));
                lag.push(i as f64 / (path.len() - 1) as f64);
            } else {
                let ms = 12 * (path.len() as u64 - 1);
                let length: f64 = path.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
                let gap = (path[0].0 - path.last().unwrap().0).hypot(path[0].1 - path.last().unwrap().1);
                let reason = if ms < MIN_MS { "too quick" } else if gap > length / std::f64::consts::PI * CLOSE { "not closed" }
                    else { not_round(&path).unwrap_or("window") };
                *why.entry(reason).or_insert(0) += 1;
            }
        }
        eprintln!("missed: {why:?}");
        lag.sort_by(f64::total_cmp);
        let q = |p: f64| lag.get(((lag.len() as f64 - 1.0) * p) as usize).copied().unwrap_or(f64::NAN);
        eprintln!("hand circles: {hit}/{total} summoned; fired at {:.2} / {:.2} / {:.2} of the stroke (p10/median/p90)", q(0.1), q(0.5), q(0.9));
        let mut r = Lcg(std::env::var("SUMMON_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(99));
        let mut false_alarms = 0;
        let mut alarms = Vec::new();
        for _ in 0..3000 {
            let mut c = Circle::default();
            let (mut moves, mut at, mut here) = (Vec::new(), 0u64, (900.0, 500.0));
            for _ in 0..12 {
                let reach = 60.0 + 700.0 * r.next();
                let angle = r.next() * TAU;
                let target = ((here.0 + reach * angle.cos()).clamp(0.0, 1900.0), (here.1 + reach * angle.sin()).clamp(0.0, 1060.0));
                if r.next() < 0.3 {
                    stroke(&mut r, here, target, &mut moves, &mut at);
                    let back = (here.0 + r.jitter(20.0), here.1 + r.jitter(20.0));
                    stroke(&mut r, target, back, &mut moves, &mut at);
                    here = back;
                } else {
                    stroke(&mut r, here, target, &mut moves, &mut at);
                    here = target;
                }
                at += 40 + (r.next() * 400.0) as u64;
            }
            for &(ms, x, y) in &moves {
                if c.sample(ms, x, y) { false_alarms += 1; alarms.push(shape(&c.fired)); }
            }
        }
        eprintln!("ordinary use: {false_alarms} false summons in 3000 sessions");
        let pct = |v: &mut Vec<f64>, p: f64| { v.sort_by(f64::total_cmp); v.get(((v.len() as f64 - 1.0) * p) as usize).copied().unwrap_or(f64::NAN) };
        let show = |name: &str, list: &[Shape]| {
            let fields: [(&str, fn(&Shape) -> f64); 11] = [("tips", |s| s.tips), ("second", |s| s.second), ("aspect", |s| s.aspect), ("spread", |s| s.spread), ("lo", |s| s.lo), ("hi", |s| s.hi),
                ("sweep", |s| s.sweep / TAU), ("against", |s| s.against), ("sharpest", |s| s.sharpest), ("corners", |s| s.corners), ("straight", |s| s.straight)];
            let row: Vec<String> = fields.iter().map(|(n, f)| {
                let mut v: Vec<f64> = list.iter().map(f).collect();
                format!("{n} {:.2}/{:.2}/{:.2}", pct(&mut v, 0.02), pct(&mut v, 0.5), pct(&mut v, 0.98))
            }).collect();
            eprintln!("shape {name} (p2/median/p98): {}", row.join("  "));
        };
        // rectangles and triangles drawn round and back to the start, any size and speed
        let (mut polygons, mut shapes) = (0, Vec::new());
        for _ in 0..2000 {
            let (w, h) = (50.0 + 250.0 * r.next(), 50.0 + 250.0 * r.next());
            let (x, y) = (400.0 + r.jitter(100.0), 300.0 + r.jitter(100.0));
            let corners: Vec<(f64, f64)> = if r.next() < 0.5 {
                vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x + r.jitter(6.0), y + r.jitter(6.0))]
            } else {
                vec![(x, y), (x + w, y + h / 2.0), (x, y + h), (x + r.jitter(6.0), y + r.jitter(6.0))]
            };
            let noisy: Vec<(f64, f64)> = polyline(&corners, 6.0 + 18.0 * r.next()).into_iter().map(|(a, b)| (a + r.jitter(2.0), b + r.jitter(2.0))).collect();
            let mut c = Circle::default();
            for (i, &(x, y)) in noisy.iter().enumerate() {
                if c.sample(12 * i as u64, x, y) { polygons += 1; shapes.push(shape(&c.fired)); }
            }
        }
        eprintln!("ordinary use: {polygons} summons from 2000 rectangles and triangles");
        show("circles", &circles);
        show("alarms", &alarms);
        for p in &shapes { eprintln!("shape polygon {p:?}"); }
    }

    #[test]
    fn resetting_clears_a_partial_gesture() {
        let mut c = Circle::default();
        let path = oval(80.0, 80.0, 650, 1.0, 0.0, 1.0, 0.0, 9);
        for (i, &(x, y)) in path.iter().enumerate() {
            if i == path.len() / 2 { c.reset(); }
            assert!(!c.sample(i as u64 * 12, x, y));
        }
    }
}
