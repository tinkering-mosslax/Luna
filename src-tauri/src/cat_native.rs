#![cfg_attr(not(windows), allow(dead_code))]
//! Luna on Windows: a layered, per-pixel-alpha window that draws the pixel sprite
//! directly. No browser engine is involved, so an idle Luna costs a few MB.
//!
//! `Brain` is the behaviour (walking with easing, jumping onto windows, riding and
//! falling off them, napping when you're away…) and is plain Rust so it can be tested
//! anywhere. `win` owns the Win32 window: crisp whole-number pixel scaling, speech
//! bubbles, vsync-paced motion while moving, and a fully idle thread otherwise.

use crate::sprites::{self, Anim};
use crate::talk::Moment;
use std::time::{Duration, Instant};

pub const SPRITE_W: usize = 19;
pub const SPRITE_H: usize = 15;

/// What the rest of the app tells Luna.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inputs {
    pub busy: bool,
    pub unread: bool,
    pub waiting: bool,
    pub chat_open: bool,
    pub wander: bool,
    pub perch: bool,
    pub speed: f64,
    /// Size multiplier: 0.75 small, 1.0 medium (default), 1.25 large.
    pub size: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnimId {
    Sit,
    Blink,
    Ear,
    Walk,
    Sleep,
    Held,
}

pub fn anim(id: AnimId) -> &'static Anim {
    match id {
        AnimId::Sit => &sprites::SIT,
        AnimId::Blink => &sprites::BLINK,
        AnimId::Ear => &sprites::EAR,
        AnimId::Walk => &sprites::WALK,
        AnimId::Sleep => &sprites::SLEEP,
        AnimId::Held => &sprites::HELD,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The top edge of a window Luna can sit on (screen pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub id: isize,
    pub left: f64,
    pub top: f64,
    pub right: f64,
}

/// What Luna can see this frame.
#[derive(Clone, Copy, Debug)]
pub struct World {
    /// The monitor Luna is on (work area, i.e. without the taskbar).
    pub area: Area,
    /// Every monitor's work area (first `n_screens` entries are valid).
    pub screens: [Area; MAX_SCREENS],
    pub n_screens: usize,
    /// Cat size in screen pixels.
    pub size: (f64, f64),
    /// Screen pixels per sprite pixel.
    pub px: f64,
    pub dpi: f64,
    /// The window you're using, if Luna could sit on it.
    pub fg: Option<Surface>,
    /// Where the window she's sitting on is now (None if it's gone, minimised or maximised).
    pub perch_now: Option<Surface>,
    /// Seconds since your last keyboard/mouse input.
    pub user_idle: f64,
    /// Where the mouse pointer is (screen pixels), for her gaze.
    pub cursor: Option<(f64, f64)>,
}

pub const MAX_SCREENS: usize = 8;

impl Area {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    fn distance_to(&self, x: f64, y: f64) -> f64 {
        let dx = (self.x - x).max(0.0).max(x - (self.x + self.w));
        let dy = (self.y - y).max(0.0).max(y - (self.y + self.h));
        dx.hypot(dy)
    }
}

impl World {
    pub fn screens(&self) -> &[Area] {
        &self.screens[..self.n_screens.min(MAX_SCREENS)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Jump {
    from: (f64, f64),
    to: (f64, f64),
    t0: Instant,
    dur: f64,
    height: f64,
    onto: Option<Surface>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Motion {
    Still,
    Walk { tx: f64, ty: f64 },
    Crouch { until: Instant, jump: Jump },
    Jump(Jump),
    Held,
    /// Thrown: she glides to a stop (friction), bouncing softly off screen edges.
    Glide { vx: f64, vy: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    Sit,
    Sleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Dots,
    Alert,
    Ask,
}

/// One picture of Luna.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub anim: AnimId,
    pub index: usize,
    pub left: bool,
    /// Vertical offset in screen pixels (negative = up), for hops and crouches.
    pub dy: i32,
    pub status: Option<(Status, usize)>,
    /// Sleeping "z"s: phase 0..1 of each rising z.
    pub zzz: Vec<u16>,
    /// (x as permille of width, rise permille, opacity)
    pub hearts: Vec<(u16, u16, u8)>,
    /// (direction -1/+1, age permille)
    pub dust: Vec<(i8, u16)>,
}

const BLINK_LEN: Duration = Duration::from_millis(140);
const EAR_LEN: Duration = Duration::from_millis(260);
const HOP_LEN: f64 = 0.5;
const HEART_LEN: f64 = 1.4;
const DUST_LEN: f64 = 0.45;
const AWAY_SECS: f64 = 300.0;
/// Largest window move per frame she'll ride along with (a hand-drag is smaller than this).
const RIDE_MAX_STEP: f64 = 90.0;
/// How far she'll hop onto a window in one go (further away, she ignores it for now).
const JUMP_REACH: f64 = 520.0;

pub struct Brain {
    pub pos: (f64, f64),
    pub left: bool,
    motion: Motion,
    pub rest: Rest,
    /// The window she's sitting on.
    on: Option<Surface>,
    v: f64,
    vmax: f64,
    walked: f64,
    next_decision: Instant,
    sit_streak: u32,
    /// Second half of a trip to another monitor (walk to the shared edge first).
    next_leg: Option<(f64, f64)>,
    /// Things done since the last nap; after a burst of activity she naps.
    busy_streak: u32,
    nap_after: u32,
    rng: u64,
    next_blink: Instant,
    blink_until: Option<Instant>,
    next_ear: Instant,
    ear_until: Option<Instant>,
    hop_since: Option<Instant>,
    pub hovering: bool,
    hover_since: Option<Instant>,
    purred: bool,
    hearts: Vec<(Instant, f64)>,
    next_heart: Instant,
    dust: Vec<(Instant, i8)>,
    last_tick: Instant,
    epoch: Instant,
    asleep_for_away: bool,
    last_ride: Option<Instant>,
    /// Pressed but not yet dragged: a one-pixel squish for instant feedback.
    pub pressed: bool,
    /// She only sometimes follows the cursor with her gaze.
    gaze: bool,
    /// The pointer was near her at the last tick (so it's worth glancing more often).
    pointer_near: bool,
    last_turn: Instant,
}

pub fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Brain {
    pub fn new(pos: (f64, f64), now: Instant, seed: u64) -> Brain {
        Brain {
            pos,
            left: true,
            motion: Motion::Still,
            rest: Rest::Sit,
            on: None,
            v: 0.0,
            vmax: 50.0,
            walked: 0.0,
            next_decision: now + Duration::from_millis(2500),
            sit_streak: 0,
            next_leg: None,
            busy_streak: 0,
            nap_after: 9,
            rng: seed | 1,
            next_blink: now + Duration::from_secs(3),
            blink_until: None,
            next_ear: now + Duration::from_secs(9),
            ear_until: None,
            hop_since: None,
            hovering: false,
            hover_since: None,
            purred: false,
            hearts: vec![],
            next_heart: now,
            dust: vec![],
            last_tick: now,
            epoch: now,
            asleep_for_away: false,
            last_ride: None,
            pressed: false,
            gaze: true,
            pointer_near: false,
            last_turn: now,
        }
    }

    fn rand(&mut self) -> f64 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + self.rand() * (b - a)
    }
    fn secs(&mut self, a: f64, b: f64) -> Duration {
        Duration::from_secs_f64(self.range(a, b))
    }

    pub fn stays(i: &Inputs) -> bool {
        i.chat_open || i.busy || i.unread || i.waiting
    }

    pub fn perched(&self) -> Option<Surface> {
        self.on
    }

    /// The monitor a position belongs to (by Luna's centre), or the nearest one.
    fn screen_of(p: (f64, f64), w: &World) -> Area {
        let (cx, cy) = (p.0 + w.size.0 / 2.0, p.1 + w.size.1 / 2.0);
        let screens = w.screens();
        if let Some(a) = screens.iter().find(|a| a.contains(cx, cy)) {
            return *a;
        }
        screens
            .iter()
            .min_by(|a, b| a.distance_to(cx, cy).total_cmp(&b.distance_to(cx, cy)))
            .copied()
            .unwrap_or(w.area)
    }

    fn clamp_to(a: &Area, p: (f64, f64), w: &World) -> (f64, f64) {
        (p.0.clamp(a.x, (a.x + a.w - w.size.0).max(a.x)), p.1.clamp(a.y, (a.y + a.h - w.size.1).max(a.y)))
    }

    /// Keep Luna fully on whichever monitor she's on.
    fn clamp_to_screen(p: (f64, f64), w: &World) -> (f64, f64) {
        Self::clamp_to(&Self::screen_of(p, w), p, w)
    }

    /// Where to cross from monitor `a` to monitor `b` without walking through a gap:
    /// a point on their shared edge at a height (or x) that exists on both.
    fn crossing(a: &Area, b: &Area, from: (f64, f64), w: &World) -> Option<(f64, f64)> {
        // These are work areas, so a taskbar between two monitors leaves a gap: allow for it.
        let tol = 140.0 * w.dpi;
        let near = |u: f64, v: f64| v - u > -3.0 && v - u < tol;
        // side by side
        for (l, r) in [(a, b), (b, a)] {
            if near(l.x + l.w, r.x) {
                let lo = a.y.max(b.y);
                let hi = (a.y + a.h).min(b.y + b.h) - w.size.1;
                if hi >= lo {
                    let edge = (l.x + l.w + r.x) / 2.0;
                    return Some((edge - w.size.0 / 2.0, from.1.clamp(lo, hi)));
                }
            }
        }
        // stacked
        for (t, u) in [(a, b), (b, a)] {
            if near(t.y + t.h, u.y) {
                let lo = a.x.max(b.x);
                let hi = (a.x + a.w).min(b.x + b.w) - w.size.0;
                if hi >= lo {
                    let edge = (t.y + t.h + u.y) / 2.0;
                    return Some((from.0.clamp(lo, hi), edge - w.size.1 / 2.0));
                }
            }
        }
        None
    }

    fn surface_y(s: &Surface, w: &World) -> f64 {
        // paws rest on the window's top edge
        s.top - w.size.1 + w.px
    }

    fn bounds(&self, w: &World) -> (f64, f64) {
        match self.on {
            Some(s) => (s.left, (s.right - w.size.0).max(s.left)),
            None => (w.area.x, (w.area.x + w.area.w - w.size.0).max(w.area.x)),
        }
    }

    pub fn sitting_target(fg: &Surface, w: &World) -> bool {
        let y = Self::surface_y(fg, w);
        y >= w.area.y + 4.0 && fg.right - fg.left >= w.size.0 * 1.6
    }

    /// Animating = something on screen changes every frame.
    pub fn animating(&self, now: Instant) -> bool {
        !matches!(self.motion, Motion::Still)
            || self.pressed
            || self.hop_since.is_some()
            || !self.hearts.is_empty()
            || !self.dust.is_empty()
            || self.last_ride.map(|t| now - t < Duration::from_millis(300)).unwrap_or(false)
    }

    pub fn is_held(&self) -> bool {
        matches!(self.motion, Motion::Held)
    }

    // ---------- input from the mouse ----------

    pub fn hop(&mut self, now: Instant) {
        if matches!(self.motion, Motion::Still) {
            self.hop_since = Some(now);
        }
        if self.rest == Rest::Sleep {
            self.rest = Rest::Sit;
            self.ear_until = Some(now + EAR_LEN);
        }
    }

    pub fn start_drag(&mut self, now: Instant) -> Option<Moment> {
        self.pressed = false;
        self.next_leg = None;
        self.motion = Motion::Held;
        self.on = None;
        self.rest = Rest::Sit;
        self.hop_since = None;
        self.next_decision = now + Duration::from_secs(4);
        Some(Moment::PickedUp)
    }

    pub fn drop_at(&mut self, now: Instant, w: &World) {
        // Let go right above a window's top edge → she sits on it.
        // Anywhere else she simply stays where you put her.
        if let Some(fg) = w.fg {
            let feet = self.pos.1 + w.size.1 - w.px;
            let cx = self.pos.0 + w.size.0 / 2.0;
            if (feet - fg.top).abs() < 28.0 * w.dpi && cx > fg.left && cx < fg.right && Self::sitting_target(&fg, w) {
                self.on = Some(fg);
                self.pos.1 = Self::surface_y(&fg, w);
                self.land(now);
                return;
            }
        }
        self.pos = Self::clamp_to_screen(self.pos, w);
        self.on = None;
        self.motion = Motion::Still;
        self.rest = Rest::Sit;
        self.next_decision = now + self.secs(2.0, 5.0);
    }

    /// Let go while moving: a quick flick sends her gliding; a gentle release just drops her.
    pub fn release(&mut self, now: Instant, w: &World, velocity: (f64, f64)) {
        let speed = velocity.0.hypot(velocity.1);
        if speed > 450.0 * w.dpi {
            let cap = 2600.0 * w.dpi;
            let k = if speed > cap { cap / speed } else { 1.0 };
            self.on = None;
            self.rest = Rest::Sit;
            if velocity.0.abs() > 30.0 {
                self.left = velocity.0 < 0.0;
            }
            self.motion = Motion::Glide { vx: velocity.0 * k, vy: velocity.1 * k };
            self.next_decision = now + self.secs(2.0, 4.0);
        } else {
            self.drop_at(now, w);
        }
    }

    pub fn set_hover(&mut self, on: bool, now: Instant) {
        if on && !self.hovering {
            self.hover_since = Some(now);
            self.purred = false;
        }
        if !on {
            self.hover_since = None;
        }
        self.hovering = on;
    }

    pub fn go_home(&mut self, pos: (f64, f64), now: Instant) {
        self.pos = pos;
        self.on = None;
        self.motion = Motion::Still;
        self.rest = Rest::Sit;
        self.next_decision = now + Duration::from_secs(4);
    }

    fn land(&mut self, now: Instant) {
        self.motion = Motion::Still;
        self.rest = Rest::Sit;
        self.v = 0.0;
        self.hop_since = None;
        self.dust.push((now, -1));
        self.dust.push((now, 1));
        self.next_decision = now + self.secs(2.0, 5.0);
    }

    // ---------- thinking ----------

    fn decide(&mut self, now: Instant, i: &Inputs, w: &World) {
        if w.user_idle > AWAY_SECS {
            self.rest = Rest::Sleep;
            self.asleep_for_away = true;
            self.next_decision = now + Duration::from_secs(10);
            return;
        }
        if Self::stays(i) {
            self.rest = Rest::Sit;
            self.next_decision = now + Duration::from_secs(5);
            return;
        }
        if !i.wander {
            self.sit_streak += 1;
            self.rest = if self.sit_streak > 6 && self.rand() < 0.5 { Rest::Sleep } else { Rest::Sit };
            self.next_decision = now + self.secs(8.0, 20.0);
            return;
        }
        // A nap after a burst of activity.
        self.busy_streak += 1;
        if self.busy_streak >= self.nap_after {
            self.busy_streak = 0;
            self.nap_after = self.range(7.0, 13.0) as u32;
            self.rest = Rest::Sleep;
            self.next_decision = now + self.secs(18.0, 45.0);
            return;
        }
        let r = self.rand();
        let (x, y) = self.pos;
        // Hop onto the window you're using.
        if i.perch && self.on.is_none() && r < 0.16 {
            if let Some(fg) = w.fg.filter(|f| Self::sitting_target(f, w)) {
                let lo = fg.left + 4.0 * w.dpi;
                let hi = (fg.right - w.size.0 - 4.0 * w.dpi).max(lo);
                let near = x.clamp(lo, hi);
                let tx = (near + self.range(-80.0, 80.0) * w.dpi).clamp(lo, hi);
                let ty = Self::surface_y(&fg, w);
                // Only a hop she could plausibly make from here, on the same screen.
                let same_screen = Self::screen_of((tx, ty), w) == Self::screen_of((x, y), w);
                if same_screen && (tx - x).hypot(ty - y) <= JUMP_REACH * w.dpi {
                    self.start_jump(now, (tx, ty), Some(fg), w);
                    return;
                }
            }
        }
        if r < 0.82 {
            self.sit_streak = 0;
            let target = if self.on.is_some() && self.rand() < 0.45 {
                // stroll along the window she's sitting on
                let (lo, hi) = self.bounds(w);
                (x + self.range(-260.0, 260.0) * w.dpi, y).0.clamp(lo, hi)
            } else {
                f64::NAN
            };
            let (tx, ty) = if target.is_nan() {
                self.on = None;
                let here = Self::screen_of((x, y), w);
                let others: Vec<Area> = w.screens().iter().copied().filter(|a| *a != here).collect();
                if !others.is_empty() && self.rand() < 0.45 {
                    // a trip to another monitor
                    let b = others[((self.rand() * others.len() as f64) as usize).min(others.len() - 1)];
                    let goal = Self::clamp_to(&b, (b.x + self.rand() * (b.w - w.size.0), b.y + self.rand() * (b.h - w.size.1)), w);
                    match Self::crossing(&here, &b, (x, y), w) {
                        Some(edge) => {
                            self.next_leg = Some(goal);
                            edge
                        }
                        None => goal,
                    }
                } else if self.rand() < 0.5 {
                    // somewhere anywhere on this screen
                    let p = (here.x + self.rand() * (here.w - w.size.0), here.y + self.rand() * (here.h - w.size.1));
                    Self::clamp_to(&here, p, w)
                } else {
                    // somewhere nearby
                    let a = self.rand() * std::f64::consts::TAU;
                    let d = self.range(150.0, 480.0) * w.dpi;
                    Self::clamp_to(&here, (x + a.cos() * d, y + a.sin() * d * 0.7), w)
                }
            } else {
                (target, y)
            };
            if (tx - x).hypot(ty - y) >= 12.0 * w.dpi {
                if (tx - x).abs() > 2.0 {
                    self.left = tx < x;
                }
                self.vmax = self.range(55.0, 85.0) * i.speed.clamp(0.3, 3.0) * w.dpi;
                self.v = 0.0;
                self.rest = Rest::Sit;
                self.motion = Motion::Walk { tx, ty };
                // anticipation: ears up for a beat as she sets off (she starts slow anyway)
                self.ear_until = Some(now + Duration::from_millis(140));
                self.gaze = self.rand() < 0.7;
                return;
            }
        }
        self.sit_streak += 1;
        if r < 0.94 {
            self.rest = Rest::Sit;
            self.next_decision = now + self.secs(1.5, 5.0);
        } else {
            self.rest = Rest::Sleep;
            self.next_decision = now + self.secs(12.0, 30.0);
        }
    }

    fn start_jump(&mut self, now: Instant, to: (f64, f64), onto: Option<Surface>, w: &World) {
        let from = self.pos;
        let dist = (to.0 - from.0).hypot(to.1 - from.1);
        let dur = (0.38 + dist / (1400.0 * w.dpi)).clamp(0.45, 0.85);
        let rise = (from.1 - to.1).max(0.0);
        let height = rise + 40.0 * w.dpi;
        if (to.0 - from.0).abs() > 1.0 {
            self.left = to.0 < from.0;
        }
        self.rest = Rest::Sit;
        // A short crouch first (anticipation), then the leap.
        self.motion = Motion::Crouch { until: now + Duration::from_millis(140), jump: Jump { from, to, t0: now, dur, height, onto } };
        self.on = None;
    }

    /// Advance one frame. Returns things worth saying.
    pub fn tick(&mut self, now: Instant, i: &Inputs, w: &World) -> Vec<Moment> {
        let mut said = vec![];
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f64().min(0.1);
        self.last_tick = now;

        // Riding the window she's sitting on.
        if let (Some(on), true) = (self.on, matches!(self.motion, Motion::Still | Motion::Walk { .. })) {
            match w.perch_now {
                Some(s) => {
                    let (dx, dy) = (s.left - on.left, s.top - on.top);
                    let resized = (s.right - s.left - (on.right - on.left)).abs() > 2.0;
                    // Someone dragging the window moves it a little every frame; she rides along.
                    // A big jump (an app resizing or repositioning itself) would teleport her,
                    // so instead she stays exactly where she is, a little startled.
                    if s != on && (dx.hypot(dy) > RIDE_MAX_STEP * w.dpi || (resized && dy.abs() > 2.0)) {
                        self.on = None;
                        if let Motion::Walk { .. } = self.motion {
                            self.motion = Motion::Still;
                            self.v = 0.0;
                        }
                        said.push(Moment::Startled);
                    } else if s != on {
                        self.pos.0 += dx;
                        self.pos.1 = Self::surface_y(&s, w);
                        if let Motion::Walk { tx, ty } = self.motion {
                            self.motion = Motion::Walk { tx: tx + dx, ty: ty + dy };
                        }
                        self.on = Some(s);
                        self.last_ride = Some(now);
                        if s.right - s.left < w.size.0 * 0.8 {
                            self.on = None; // too narrow now: she just stays where she is
                        } else {
                            let (lo, hi) = self.bounds(w);
                            self.pos.0 = self.pos.0.clamp(lo, hi);
                        }
                    }
                }
                None => {
                    // The window closed, minimised or maximised: she stays put, a bit surprised.
                    self.on = None;
                    if let Motion::Walk { .. } = self.motion {
                        self.motion = Motion::Still;
                        self.v = 0.0;
                    }
                    said.push(Moment::Startled);
                }
            }
        }

        // You came back: wake up.
        if self.asleep_for_away && w.user_idle < 3.0 {
            self.asleep_for_away = false;
            self.rest = Rest::Sit;
            self.ear_until = Some(now + EAR_LEN);
            self.next_decision = now + Duration::from_secs(3);
        }

        // little life signs
        if self.blink_until.map(|t| now >= t).unwrap_or(false) {
            self.blink_until = None;
        }
        if now >= self.next_blink {
            self.blink_until = Some(now + BLINK_LEN);
            self.next_blink = now + self.secs(2.5, 6.0);
        }
        if self.ear_until.map(|t| now >= t).unwrap_or(false) {
            self.ear_until = None;
        }
        if now >= self.next_ear {
            if self.rest == Rest::Sit {
                self.ear_until = Some(now + EAR_LEN);
            }
            self.next_ear = now + self.secs(7.0, 16.0);
        }
        if self.hop_since.map(|t| (now - t).as_secs_f64() >= HOP_LEN).unwrap_or(false) {
            self.hop_since = None;
        }
        self.hearts.retain(|(t, _)| (now - *t).as_secs_f64() < HEART_LEN);
        self.dust.retain(|(t, _)| (now - *t).as_secs_f64() < DUST_LEN);
        if self.hovering && !self.is_held() {
            if now >= self.next_heart && self.hearts.len() < 3 {
                let x = self.range(0.45, 0.8);
                self.hearts.push((now, x));
                self.next_heart = now + Duration::from_millis(650);
            }
            if !self.purred && self.hover_since.map(|t| now - t > Duration::from_millis(1500)).unwrap_or(false) {
                self.purred = true;
                said.push(Moment::Purr);
            }
        }

        // something needs her attention: stop and sit
        if Self::stays(i) {
            if let Motion::Walk { .. } = self.motion {
                self.motion = Motion::Still;
                self.v = 0.0;
                self.next_leg = None;
            }
            if self.rest == Rest::Sleep && !self.asleep_for_away {
                self.rest = Rest::Sit;
            }
        }

        // Gaze: when she's sitting and the pointer comes near, she sometimes turns to look.
        // (Never toward it when it's right on top of her, and not too often.)
        if let (Some((cx, cy)), Motion::Still, Rest::Sit, true) = (w.cursor, self.motion, self.rest, self.gaze) {
            let (mx, my) = (self.pos.0 + w.size.0 / 2.0, self.pos.1 + w.size.1 / 2.0);
            let d = (cx - mx).hypot(cy - my);
            self.pointer_near = d < 450.0 * w.dpi;
            if d < 300.0 * w.dpi && (cx - mx).abs() > 40.0 * w.dpi && now - self.last_turn > Duration::from_millis(900) {
                let look_left = cx < mx;
                if look_left != self.left {
                    self.left = look_left;
                    self.last_turn = now;
                }
            }
        }

        match self.motion {
            Motion::Glide { vx, vy } => {
                // friction: the speed halves roughly every 0.14 s
                let f = (-5.0 * dt).exp();
                let (mut vx, mut vy) = (vx * f, vy * f);
                let mut p = (self.pos.0 + vx * dt, self.pos.1 + vy * dt);
                // soft bounce off the edges of her screen
                let a = Self::screen_of(self.pos, w);
                let (x0, x1) = (a.x, a.x + a.w - w.size.0);
                let (y0, y1) = (a.y, a.y + a.h - w.size.1);
                if p.0 < x0 || p.0 > x1 {
                    p.0 = p.0.clamp(x0, x1.max(x0));
                    vx = -vx * 0.35;
                }
                if p.1 < y0 || p.1 > y1 {
                    p.1 = p.1.clamp(y0, y1.max(y0));
                    vy = -vy * 0.35;
                }
                self.pos = p;
                if vx.hypot(vy) < 25.0 * w.dpi {
                    self.motion = Motion::Still;
                    self.next_decision = now + self.secs(2.0, 4.0);
                } else {
                    self.motion = Motion::Glide { vx, vy };
                }
            }
            Motion::Walk { tx, ty } => {
                let ty = match self.on {
                    Some(s) => Self::surface_y(&s, w),
                    None => ty,
                };
                let (dx, dy) = (tx - self.pos.0, ty - self.pos.1);
                let dist = dx.hypot(dy);
                // ease in, and brake smoothly before the target
                let decel = 170.0 * w.dpi;
                let target_v = self.vmax.min((2.0 * decel * dist).sqrt());
                self.v += (target_v - self.v) * (dt * 7.0).min(1.0);
                let step = (self.v * dt).min(dist);
                if dist > 0.0 {
                    self.pos.0 += dx / dist * step;
                    self.pos.1 += dy / dist * step;
                }
                self.walked += step;
                if dist - step < 0.6 {
                    self.pos = (tx, ty);
                    if let Some((nx, ny)) = self.next_leg.take() {
                        // keep going onto the next monitor without stopping
                        if (nx - tx).abs() > 2.0 {
                            self.left = nx < tx;
                        }
                        self.motion = Motion::Walk { tx: nx, ty: ny };
                    } else {
                        self.motion = Motion::Still;
                        self.v = 0.0;
                        self.next_decision = now + self.secs(0.8, 3.0);
                    }
                }
            }
            Motion::Crouch { until, jump } => {
                if now >= until {
                    self.motion = Motion::Jump(Jump { t0: now, ..jump });
                }
            }
            Motion::Jump(j) => {
                let t = ((now - j.t0).as_secs_f64() / j.dur).min(1.0);
                let x = j.from.0 + (j.to.0 - j.from.0) * smoothstep(t);
                let y = j.from.1 + (j.to.1 - j.from.1) * t - j.height * 4.0 * t * (1.0 - t);
                self.pos = (x, y);
                if t >= 1.0 {
                    self.pos = j.to;
                    self.on = j.onto;
                    self.land(now);
                    said.push(Moment::Landed);
                }
            }
            Motion::Held | Motion::Still => {}
        }

        if matches!(self.motion, Motion::Still) && now >= self.next_decision {
            self.decide(now, i, w);
        }
        said
    }

    pub fn status(&self, i: &Inputs) -> Option<Status> {
        if self.is_held() {
            None
        } else if i.waiting {
            Some(Status::Ask)
        } else if i.unread {
            Some(Status::Alert)
        } else if i.busy {
            Some(Status::Dots)
        } else {
            None
        }
    }

    pub fn view(&self, now: Instant, i: &Inputs, w: &World) -> View {
        let px = w.px.max(1.0);
        let (anim_id, index, mut dy) = match self.motion {
            Motion::Held | Motion::Glide { .. } => (AnimId::Held, 0, 0.0),
            Motion::Crouch { .. } => (AnimId::Sit, 0, px),
            Motion::Jump(_) => (AnimId::Walk, 0, 0.0),
            Motion::Walk { .. } => (AnimId::Walk, ((self.walked / (3.0 * px)) as usize) % anim(AnimId::Walk).frames.len().max(1), 0.0),
            Motion::Still => match self.rest {
                Rest::Sleep => (AnimId::Sleep, 0, 0.0),
                Rest::Sit => {
                    if self.ear_until.is_some() {
                        (AnimId::Ear, 0, 0.0)
                    } else if self.blink_until.is_some() {
                        (AnimId::Blink, 0, 0.0)
                    } else {
                        (AnimId::Sit, 0, 0.0)
                    }
                }
            },
        };
        if self.pressed {
            dy += px; // a one-pixel squish the instant you press on her
        }
        if let Some(t) = self.hop_since {
            let s = (now - t).as_secs_f64();
            let h = 5.0 * px;
            dy -= if s < 0.3 {
                h * (std::f64::consts::PI * s / 0.3).sin()
            } else if s < HOP_LEN {
                h * 0.22 * (std::f64::consts::PI * (s - 0.3) / (HOP_LEN - 0.3)).sin()
            } else {
                0.0
            };
        }
        let since_epoch = now.saturating_duration_since(self.epoch).as_secs_f64();
        let status = self.status(i).map(|s| (s, ((since_epoch / 0.33) as usize) % 3));
        let zzz = if self.rest == Rest::Sleep && matches!(self.motion, Motion::Still) {
            (0..3).map(|k| (((since_epoch / 2.4) + k as f64 / 3.0).fract() * 1000.0) as u16).collect()
        } else {
            vec![]
        };
        let hearts = self
            .hearts
            .iter()
            .map(|(t, x)| {
                let p = ((now - *t).as_secs_f64() / HEART_LEN).min(1.0);
                let a = if p < 0.2 { p / 0.2 } else { 1.0 - (p - 0.2) / 0.8 };
                ((x * 1000.0) as u16, (p * 1000.0) as u16, (a.clamp(0.0, 1.0) * 255.0) as u8)
            })
            .collect();
        let dust = self
            .dust
            .iter()
            .map(|(t, dir)| (*dir, (((now - *t).as_secs_f64() / DUST_LEN).min(1.0) * 1000.0) as u16))
            .collect();
        View { anim: anim_id, index, left: self.left, dy: dy.round() as i32, status, zzz, hearts, dust }
    }

    /// When the next thing happens if nothing is animating.
    pub fn next_event(&self, now: Instant, i: &Inputs) -> Duration {
        let ms = Duration::from_millis;
        if self.rest == Rest::Sleep {
            return ms(80); // rising z's
        }
        if self.status(i).is_some() {
            return ms(110);
        }
        let mut next = self.next_decision.min(self.next_blink).min(self.next_ear);
        for t in [self.blink_until, self.ear_until].into_iter().flatten() {
            next = next.min(t);
        }
        if self.hovering {
            next = next.min(self.next_heart);
        }
        // while sitting with a wandering eye, glance at the pointer a few times a second
        if self.gaze && self.pointer_near && self.motion == Motion::Still && self.rest == Rest::Sit {
            next = next.min(now + ms(250));
        }
        next.saturating_duration_since(now).clamp(ms(15), ms(1000))
    }
}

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

pub const Z_GLYPH: [&str; 3] = ["###", ".#.", "###"];
pub const Z_GLYPH_FULL: [&str; 4] = ["####", "..#.", ".#..", "####"];
pub const HEART: [&str; 4] = [".#.#.", "#####", ".###.", "..#.."];

#[cfg(windows)]
pub use win::{quiet_mode, start, user_idle_secs, Shared};

#[cfg(windows)]
mod win {
    use super::*;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmFlush, DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW, DeleteDC, DeleteObject, DrawTextW, EnumDisplayMonitors, GetDC,
        GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA,
        AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER,
        DT_NOPREFIX, DT_WORDBREAK, HBITMAP, HDC, HGDIOBJ, HMONITOR, LOGFONTW, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetLastInputInfo, RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, LASTINPUTINFO, MOD_ALT, MOD_CONTROL,
        MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT,
    };
    use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClassNameW, GetCursorPos, GetForegroundWindow, IsIconic,
        IsWindowVisible, IsZoomed, LoadCursorW, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, PostQuitMessage,
        RegisterClassW, SetCursor, SetWindowPos, ShowWindow, SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, WM_HOTKEY, TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, IDC_HAND,
        MA_NOACTIVATE, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
        PM_REMOVE, QS_ALLINPUT, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
        WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_QUIT,
        WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    /// Sent after TrackMouseEvent(TME_LEAVE) when the pointer leaves the window.
    const WM_MOUSELEAVE: u32 = 0x02A3;

    const INK: [u8; 4] = [30, 30, 38, 255];
    const PAPER: [u8; 4] = [252, 250, 246, 255];
    const ZZZ: [u8; 4] = [176, 190, 226, 255];
    const PINK: [u8; 4] = [240, 120, 150, 255];
    const DUST: [u8; 4] = [190, 190, 198, 255];

    /// Where Luna is, for placing the chat window and saving her spot.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct CatRect {
        pub x: i32,
        pub y: i32,
        pub w: i32,
        pub h: i32,
        pub work: (i32, i32, i32, i32),
        pub scale: f64,
        /// Facing left (her head is on the left side of the sprite).
        pub left: bool,
    }

    struct Speech {
        seq: u64,
        text: String,
        dur: Duration,
    }

    pub struct Shared {
        inputs: Mutex<Inputs>,
        hwnd: AtomicIsize,
        rect: Mutex<CatRect>,
        home: Mutex<bool>,
        speech: Mutex<Speech>,
    }

    impl Shared {
        pub fn update(&self, f: impl FnOnce(&mut Inputs)) {
            if let Ok(mut i) = self.inputs.lock() {
                f(&mut i);
            }
            self.wake();
        }
        pub fn go_home(&self) {
            if let Ok(mut h) = self.home.lock() {
                *h = true;
            }
            self.wake();
        }
        /// Show a speech bubble for a while.
        pub fn say(&self, text: String, dur: Duration) {
            if let Ok(mut s) = self.speech.lock() {
                s.seq += 1;
                s.text = text;
                s.dur = dur;
            }
            self.wake();
        }
        pub fn rect(&self) -> CatRect {
            self.rect.lock().map(|r| *r).unwrap_or_default()
        }
        pub fn close(&self) {
            let h = self.hwnd.load(Ordering::SeqCst);
            if h != 0 {
                unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) };
            }
        }
        fn wake(&self) {
            let h = self.hwnd.load(Ordering::SeqCst);
            if h != 0 {
                unsafe { PostMessageW(h as HWND, WM_APP, 0, 0) };
            }
        }
    }

    type Frames = Vec<(AnimId, Vec<(Vec<[u8; 4]>, usize, usize)>)>;

    struct Callbacks {
        on_click: Box<dyn Fn() + Send + Sync>,
        on_dropped: Box<dyn Fn(i32, i32) + Send + Sync>,
        on_moment: Box<dyn Fn(Moment) + Send + Sync>,
    }

    struct Bubble {
        text: String,
        since: Instant,
        until: Instant,
    }

    struct Surface32 {
        dc: HDC,
        bmp: HBITMAP,
        old: HGDIOBJ,
        bits: *mut u32,
        w: i32,
        h: i32,
    }

    struct State {
        shared: Arc<Shared>,
        cb: Arc<Callbacks>,
        hwnd: HWND,
        brain: Brain,
        inputs: Inputs,
        dpi: f64,
        k: i32,
        area: Area,
        screens: [Area; MAX_SCREENS],
        n_screens: usize,
        frames: Frames,
        surface: Option<Surface32>,
        bubble: Option<Bubble>,
        /// Rendered text (coverage mask) cache: (text, dpi) → (mask, w, h)
        glyph_cache: Option<(String, f64, Vec<u8>, i32, i32)>,
        speech_seq: u64,
        last_key: Option<(View, Option<String>, i32, i32, u8)>,
        pressed: Option<(POINT, (f64, f64))>,
        dragging: bool,
        fg: Option<Surface>,
        perch_now: Option<Surface>,
        user_idle: f64,
        last_env: Instant,
        last_quiet: Instant,
        hidden: bool,
        /// The window itself is hidden (after the fade-out finished).
        window_hidden: bool,
        quiet_since: Option<Instant>,
        fade_from: (f64, Instant),
        /// Foreground window and when it was last seen changing.
        fg_seen: Option<(Surface, Instant)>,
        cursor: Option<(f64, f64)>,
        /// Recent pointer positions while carrying her, for the throw velocity.
        drag_trail: Vec<(Instant, f64, f64)>,
        /// Windows' "Show animations" is off: she stays put.
        reduced_motion: bool,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
        STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn monitor_area(mon: HMONITOR) -> Area {
        unsafe {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            let r = mi.rcWork;
            Area { x: r.left as f64, y: r.top as f64, w: (r.right - r.left) as f64, h: (r.bottom - r.top) as f64 }
        }
    }

    /// Seconds since the last keyboard or mouse input anywhere.
    pub fn user_idle_secs() -> f64 {
        unsafe {
            let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
            if GetLastInputInfo(&mut li) == 0 {
                return 0.0;
            }
            GetTickCount().wrapping_sub(li.dwTime) as f64 / 1000.0
        }
    }

    /// Full-screen game, video or presentation: Luna hides and stays quiet.
    pub fn quiet_mode() -> bool {
        unsafe {
            let mut s = 0;
            if SHQueryUserNotificationState(&mut s) != 0 {
                return false;
            }
            // Not QUNS_BUSY: that's also reported for any full-screen window, including the
            // screenshot overlay and many app launch screens.
            s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE
        }
    }

    /// The visible top edge of a window, if Luna may sit on it.
    fn window_surface(hwnd: HWND) -> Option<Surface> {
        unsafe {
            if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
                return None;
            }
            let mut cloaked: u32 = 0;
            DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut u32 as *mut _, 4);
            if cloaked != 0 {
                return None;
            }
            let mut class = [0u16; 64];
            let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "LunaCat") {
                return None;
            }
            let mut r: RECT = std::mem::zeroed();
            if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32) != 0 {
                return None;
            }
            if r.right - r.left < 120 || r.bottom - r.top < 60 {
                return None;
            }
            Some(Surface { id: hwnd as isize, left: r.left as f64, top: r.top as f64, right: r.right as f64 })
        }
    }

    /// Work areas of all monitors.
    fn all_screens() -> ([Area; MAX_SCREENS], usize) {
        unsafe extern "system" fn each(mon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows_sys::core::BOOL {
            let list = &mut *(data as *mut Vec<Area>);
            if list.len() < MAX_SCREENS {
                list.push(monitor_area(mon));
            }
            1
        }
        let mut list: Vec<Area> = Vec::new();
        unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut list as *mut Vec<Area> as LPARAM) };
        let mut out = [Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; MAX_SCREENS];
        for (i, a) in list.iter().enumerate() {
            out[i] = *a;
        }
        (out, list.len())
    }

    fn monitor_at(x: f64, y: f64) -> HMONITOR {
        unsafe { MonitorFromPoint(POINT { x: x as i32 + 10, y: y as i32 + 10 }, MONITOR_DEFAULTTONEAREST) }
    }

    impl State {
        fn refresh_metrics(&mut self) {
            let dpi = unsafe { GetDpiForWindow(self.hwnd) };
            self.dpi = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
            // Whole-number pixel scale keeps the art crisp. Medium: 3x at 100%, 4x at 125%,
            // 5x at 150-175%, 6x at 200% (Large gives the previous, bigger size).
            self.k = (3.4 * self.dpi * self.inputs.size.clamp(0.5, 2.0)).floor().clamp(2.0, 16.0) as i32;
            self.area = monitor_area(monitor_at(self.brain.pos.0, self.brain.pos.1));
            self.glyph_cache = None;
            self.last_key = None;
        }

        fn cat_size(&self) -> (f64, f64) {
            ((SPRITE_W as i32 * self.k) as f64, (SPRITE_H as i32 * self.k) as f64)
        }

        fn world(&self) -> World {
            World {
                area: self.area,
                screens: self.screens,
                n_screens: self.n_screens,
                size: self.cat_size(),
                px: self.k as f64,
                dpi: self.dpi,
                fg: self.fg,
                perch_now: self.perch_now,
                user_idle: self.user_idle,
                cursor: self.cursor,
            }
        }

        fn poll_environment(&mut self, now: Instant, force: bool) {
            // Riding a window needs its position every frame; everything else 5x a second.
            self.perch_now = self.brain.perched().and_then(|on| window_surface(on.id as HWND));
            if !force && now - self.last_env < Duration::from_millis(200) {
                return;
            }
            self.last_env = now;
            self.user_idle = user_idle_secs();
            let mut pt = POINT { x: 0, y: 0 };
            self.cursor = (unsafe { GetCursorPos(&mut pt) } != 0).then_some((pt.x as f64, pt.y as f64));
            // A window only counts as somewhere to sit once it has stopped moving/resizing
            // for a moment (apps often reposition themselves right after opening).
            let fg = window_surface(unsafe { GetForegroundWindow() });
            match (fg, self.fg_seen) {
                (Some(f), Some((seen, since))) if seen == f => {
                    self.fg = (now - since >= Duration::from_millis(1500)).then_some(f);
                }
                (Some(f), _) => {
                    self.fg_seen = Some((f, now));
                    self.fg = None;
                }
                (None, _) => {
                    self.fg_seen = None;
                    self.fg = None;
                }
            }
            self.area = monitor_area(monitor_at(self.brain.pos.0, self.brain.pos.1));
            if now - self.last_quiet > Duration::from_secs(2) {
                self.last_quiet = now;
                // monitors can be plugged in or out at any time
                let (screens, n) = all_screens();
                if n > 0 {
                    self.screens = screens;
                    self.n_screens = n;
                }
                // She stays visible over full-screen shows and games too (you asked for that);
                // only her chatter goes quiet then (see the companion). Nothing hides her.
                {
                    self.quiet_since = None;
                    if self.hidden {
                        self.hidden = false;
                        self.fade_from = (self.fade_value(now), now);
                        unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
                    }
                }
                // Respect Windows' "Show animations in Windows" setting.
                let mut anim: i32 = 1;
                unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut anim as *mut i32 as *mut _, 0) };
                self.reduced_motion = anim == 0;
                // Some apps put themselves "always on top"; make sure Luna stays above them.
                if !self.hidden {
                    unsafe {
                        SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                    }
                }
            }
        }

        /// Current opacity 0..1, easing toward shown or hidden over 300 ms.
        fn fade_value(&self, now: Instant) -> f64 {
            let (from, t0) = self.fade_from;
            let to = if self.hidden { 0.0 } else { 1.0 };
            let t = ((now - t0).as_secs_f64() / 0.3).min(1.0);
            from + (to - from) * smoothstep(t)
        }

        fn fading(&self, now: Instant) -> bool {
            now - self.fade_from.1 < Duration::from_millis(320)
        }

        fn take_inputs(&mut self, now: Instant) {
            let fresh = self.shared.inputs.lock().map(|i| *i).unwrap_or(self.inputs);
            let size_changed = fresh.size != self.inputs.size;
            self.inputs = fresh;
            if size_changed {
                self.refresh_metrics();
            }
            if self.shared.home.lock().map(|mut h| std::mem::replace(&mut *h, false)).unwrap_or(false) {
                let a = monitor_area(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) });
                let (w, h) = self.cat_size();
                let p = (a.x + a.w - w - 40.0 * self.dpi, a.y + a.h - h);
                self.brain.go_home(p, now);
                let cb = self.cb.clone();
                std::thread::spawn(move || (cb.on_dropped)(p.0 as i32, p.1 as i32));
            }
            if let Ok(sp) = self.shared.speech.lock() {
                if sp.seq != self.speech_seq {
                    self.speech_seq = sp.seq;
                    if !self.hidden {
                        self.bubble = Some(Bubble { text: sp.text.clone(), since: now, until: now + sp.dur });
                    }
                }
            }
        }

        /// One step of life; returns moments for Luna to talk about.
        fn step(&mut self, now: Instant) -> Vec<Moment> {
            self.poll_environment(now, false);
            if self.hidden {
                if self.fading(now) {
                    self.last_key = None;
                    self.draw(now);
                } else if !self.window_hidden {
                    self.window_hidden = true;
                    unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                }
                return vec![];
            }
            self.window_hidden = false;
            if self.fading(now) {
                self.last_key = None; // the picture is the same but its opacity isn't
            }
            let w = self.world();
            let mut inputs = self.inputs;
            if self.reduced_motion {
                inputs.wander = false;
            }
            let said = self.brain.tick(now, &inputs, &w);
            if self.bubble.as_ref().map(|b| now > b.until + Duration::from_millis(250)).unwrap_or(false) {
                self.bubble = None;
            }
            self.draw(now);
            said
        }

        fn animating(&self, now: Instant) -> bool {
            self.fading(now)
                || !self.hidden
                && (self.dragging
                    || self.brain.animating(now)
                    || self.bubble.as_ref().map(|b| now - b.since < Duration::from_millis(220) || now > b.until).unwrap_or(false))
        }

        fn next_wait(&self, now: Instant) -> Duration {
            if self.hidden {
                return Duration::from_millis(1000);
            }
            let mut d = self.brain.next_event(now, &self.inputs).min(Duration::from_millis(250));
            if let Some(b) = &self.bubble {
                d = d.min(b.until.saturating_duration_since(now).max(Duration::from_millis(15)));
            }
            d
        }

        fn frame(&self, id: AnimId, index: usize) -> Option<&(Vec<[u8; 4]>, usize, usize)> {
            self.frames.iter().find(|(a, _)| *a == id).and_then(|(_, f)| f.get(index.min(f.len().saturating_sub(1))))
        }

        /// Render text with GDI once, as a coverage mask (cached until it changes).
        fn glyphs(&mut self, text: &str) -> Option<(Vec<u8>, i32, i32)> {
            if let Some((t, d, m, w, h)) = &self.glyph_cache {
                if t == text && *d == self.dpi {
                    return Some((m.clone(), *w, *h));
                }
            }
            let dpi = self.dpi;
            let wtext: Vec<u16> = text.encode_utf16().collect();
            let out = unsafe {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let mut lf: LOGFONTW = std::mem::zeroed();
                lf.lfHeight = -((12.5 * dpi).round() as i32);
                lf.lfWeight = 600;
                lf.lfQuality = 4; // ANTIALIASED_QUALITY: grayscale edges suit a transparent window
                let face = wide("Segoe UI");
                lf.lfFaceName[..face.len()].copy_from_slice(&face);
                let font = CreateFontIndirectW(&lf);
                let old_font = SelectObject(dc, font as HGDIOBJ);
                let max_w = (210.0 * dpi) as i32;
                let mut r = RECT { left: 0, top: 0, right: max_w, bottom: 0 };
                DrawTextW(dc, wtext.as_ptr(), wtext.len() as i32, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_CENTER);
                let (tw, th) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: tw,
                    biHeight: -th,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                let mut out = None;
                if !bmp.is_null() && !bits.is_null() {
                    let old = SelectObject(dc, bmp as HGDIOBJ);
                    std::slice::from_raw_parts_mut(bits as *mut u32, (tw * th) as usize).fill(0);
                    SetBkMode(dc, TRANSPARENT as i32);
                    SetTextColor(dc, 0x00FF_FFFF);
                    let mut r2 = RECT { left: 0, top: 0, right: tw, bottom: th };
                    DrawTextW(dc, wtext.as_ptr(), wtext.len() as i32, &mut r2, DT_WORDBREAK | DT_NOPREFIX | DT_CENTER);
                    let px = std::slice::from_raw_parts(bits as *const u32, (tw * th) as usize);
                    let cov: Vec<u8> = px.iter().map(|p| ((p >> 16) & 0xff).max((p >> 8) & 0xff).max(p & 0xff) as u8).collect();
                    out = Some((cov, tw, th));
                    SelectObject(dc, old);
                    DeleteObject(bmp as HGDIOBJ);
                }
                SelectObject(dc, old_font);
                DeleteObject(font as HGDIOBJ);
                DeleteDC(dc);
                out
            };
            if let Some((m, w, h)) = &out {
                self.glyph_cache = Some((text.to_string(), dpi, m.clone(), *w, *h));
            }
            out
        }

        fn ensure_surface(&mut self, w: i32, h: i32) -> bool {
            if let Some(s) = &self.surface {
                if s.w == w && s.h == h {
                    return true;
                }
            }
            self.free_surface();
            unsafe {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                if bmp.is_null() || bits.is_null() {
                    DeleteDC(dc);
                    return false;
                }
                let old = SelectObject(dc, bmp as HGDIOBJ);
                self.surface = Some(Surface32 { dc, bmp, old, bits: bits as *mut u32, w, h });
            }
            true
        }

        fn free_surface(&mut self) {
            if let Some(s) = self.surface.take() {
                unsafe {
                    SelectObject(s.dc, s.old);
                    DeleteObject(s.bmp as HGDIOBJ);
                    DeleteDC(s.dc);
                }
            }
        }

        /// Lay out Luna, effects and bubble; draw only when something changed.
        fn draw(&mut self, now: Instant) {
            let w = self.world();
            let view = self.brain.view(now, &self.inputs, &w);
            let k = self.k;
            let u = (k / 2).max(1); // block size for effects and bubble details
            let (cw, ch) = (SPRITE_W as i32 * k, SPRITE_H as i32 * k);
            let cx = self.brain.pos.0.round() as i32;
            let cy = self.brain.pos.1.round() as i32 + view.dy;

            // speech bubble, or a small status bubble ("•••", "!", "?")
            let (text, alpha, lift) = match &self.bubble {
                Some(b) => {
                    let t_in = ((now - b.since).as_secs_f64() / 0.18).min(1.0);
                    let t_out = if now > b.until { 1.0 - ((now - b.until).as_secs_f64() / 0.22).min(1.0) } else { 1.0 };
                    let a = smoothstep(t_in) * smoothstep(t_out);
                    (Some(b.text.clone()), (a * 255.0) as u8, ((1.0 - smoothstep(t_in)) * 6.0 * self.dpi) as i32)
                }
                // Hovering turns the status glyph into a few plain words.
                None if self.brain.hovering && !self.dragging => match view.status {
                    Some((Status::Dots, _)) => (Some("Working…".to_string()), 255, 0),
                    Some((Status::Alert, _)) => (Some("Reply ready · click to read".to_string()), 255, 0),
                    Some((Status::Ask, _)) => (Some("Needs your OK · click".to_string()), 255, 0),
                    None => (None, 0, 0),
                },
                None => match view.status {
                    Some((Status::Dots, f)) => (Some(["•", "••", "•••"][f].to_string()), 255, 0),
                    Some((Status::Alert, _)) => (Some("!".to_string()), 255, 0),
                    Some((Status::Ask, _)) => (Some("?".to_string()), 255, 0),
                    None => (None, 0, 0),
                },
            };
            let key = (view.clone(), text.clone(), cx, cy, alpha);
            if self.last_key.as_ref() == Some(&key) {
                return;
            }
            // status dots keep a constant bubble width so it doesn't wobble
            let measure = match (&self.bubble, view.status) {
                (None, Some((Status::Dots, _))) => Some("•••".to_string()),
                _ => text.clone(),
            };
            let glyphs = text.as_ref().and_then(|t| self.glyphs(t));
            let measured = measure.as_ref().and_then(|m| if Some(m) == text.as_ref() { glyphs.clone() } else { self.glyphs(m).map(|g| g) });
            // re-render the actual text after measuring
            let glyphs = if measure != text { text.as_ref().and_then(|t| self.glyphs(t)) } else { glyphs };

            // layout in screen coordinates
            let head_x = if view.left { cx + (SPRITE_W as i32 - 14) * k } else { cx + 13 * k };
            let headroom = 12 * u;
            let mut left = cx;
            let mut top = cy - headroom;
            let mut right = cx + cw;
            let bottom = cy + ch + 2 * u;
            let mut bubble_rect = None;
            if let (Some((_, tw, th)), Some((_, mw, mh))) = (&glyphs, &measured) {
                let pad_x = 4 * u.max(2);
                let pad_y = 2 * u.max(2);
                let bw = (*mw).max(*tw) + pad_x * 2;
                let bh = (*mh).max(*th) + pad_y * 2;
                let bx = (head_x - bw / 2).clamp(self.area.x as i32, ((self.area.x + self.area.w) as i32 - bw).max(self.area.x as i32));
                let by = cy - bh - 2 * u - lift;
                bubble_rect = Some((bx, by, bw, bh));
                left = left.min(bx);
                right = right.max(bx + bw);
                top = top.min(by);
            }
            left -= 6 * u;
            right += 6 * u;
            let (ww, wh) = (right - left, bottom - top);
            if !self.ensure_surface(ww, wh) {
                return;
            }
            let bits = self.surface.as_ref().unwrap().bits;
            let buf = unsafe { std::slice::from_raw_parts_mut(bits, (ww * wh) as usize) };
            buf.fill(0);
            let mut cv = Canvas { px: buf, w: ww, h: wh };
            let ox = cx - left;
            let oy = cy - top;

            // dust puffs on landing
            for (dir, age) in &view.dust {
                let age = *age as f64 / 1000.0;
                let a = ((1.0 - age) * 220.0) as u8;
                let dx = (*dir as f64 * (cw as f64 * 0.35 + age * 10.0 * k as f64)) as i32;
                let x = ox + cw / 2 + dx;
                let y = oy + ch - 2 * u - (age * 3.0 * u as f64) as i32;
                cv.fill(x, y, 2 * u, 2 * u, pm(DUST, a));
            }
            if let Some((sp, sw, sh)) = self.frame(view.anim, view.index) {
                cv.sprite(sp, *sw, *sh, ox, oy, k, view.left, 255);
            }
            for (p, z) in view.zzz.iter().enumerate() {
                let z = *z as f64 / 1000.0;
                let a = if z < 0.2 { z / 0.2 } else { 1.0 - (z - 0.2) / 0.8 };
                let zx = ox + (if view.left { 4 } else { 14 }) * k + (z * 6.0 * u as f64) as i32 + p as i32 * u;
                let zy = oy + 2 * k - (z * 10.0 * u as f64) as i32;
                let glyph: &[&str] = if p == 2 { &Z_GLYPH_FULL } else { &Z_GLYPH };
                cv.pattern(glyph, zx, zy, (u / 2).max(1), ZZZ, (a.clamp(0.0, 1.0) * 230.0) as u8);
            }
            for (fx, rise, a) in &view.hearts {
                let hx = ox + (*fx as f64 / 1000.0 * cw as f64) as i32;
                let hy = oy + 2 * k - (*rise as f64 / 1000.0 * 10.0 * u as f64) as i32;
                cv.pattern(&HEART, hx, hy, (u / 2).max(1), PINK, *a);
            }
            if let (Some((bx, by, bw, bh)), Some((cov, tw, th))) = (bubble_rect, &glyphs) {
                let (x, y) = (bx - left, by - top);
                let op = alpha;
                // pixel-style bubble: chamfered corners, 1-block outline, little tail
                let paper = pm(PAPER, op);
                let ink = pm(INK, op);
                cv.fill(x + u, y, bw - 2 * u, bh, ink);
                cv.fill(x, y + u, bw, bh - 2 * u, ink);
                cv.fill(x + 2 * u, y + u, bw - 4 * u, bh - 2 * u, paper);
                cv.fill(x + u, y + 2 * u, bw - 2 * u, bh - 4 * u, paper);
                let tail_x = (head_x - left - u).clamp(x + 3 * u, x + bw - 4 * u);
                cv.fill(tail_x - u, y + bh - u, 3 * u, u, paper);
                cv.fill(tail_x, y + bh, u, u, paper);
                cv.fill(tail_x - 2 * u, y + bh - u, u, u, ink);
                cv.fill(tail_x + 2 * u, y + bh - u, u, u, ink);
                cv.fill(tail_x - u, y + bh, u, u, ink);
                cv.fill(tail_x + u, y + bh, u, u, ink);
                cv.fill(tail_x, y + bh + u, u, u, ink);
                let (tx0, ty0) = (x + (bw - tw) / 2, y + (bh - th) / 2);
                for ty in 0..*th {
                    for tx in 0..*tw {
                        let c = cov[(ty * tw + tx) as usize];
                        let (px, py) = (tx0 + tx, ty0 + ty);
                        if c > 0 && px >= 0 && py >= 0 && px < ww && py < wh {
                            let a = (c as u32 * op as u32 / 255) as u8;
                            over(&mut cv.px[(py * ww + px) as usize], pm(INK, a));
                        }
                    }
                }
            }

            unsafe {
                let s = self.surface.as_ref().unwrap();
                let screen = GetDC(std::ptr::null_mut());
                let dst = POINT { x: left, y: top };
                let size = SIZE { cx: ww, cy: wh };
                let src = POINT { x: 0, y: 0 };
                let fade = (self.fade_value(now) * 255.0).round().clamp(0.0, 255.0) as u8;
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: fade, AlphaFormat: AC_SRC_ALPHA as u8 };
                UpdateLayeredWindow(self.hwnd, screen, &dst, &size, s.dc, &src, 0, &blend, ULW_ALPHA);
                ReleaseDC(std::ptr::null_mut(), screen);
            }
            if let Ok(mut r) = self.shared.rect.lock() {
                let a = self.area;
                *r = CatRect { x: cx, y: cy, w: cw, h: ch, work: (a.x as i32, a.y as i32, a.w as i32, a.h as i32), scale: self.dpi, left: view.left };
            }
            self.last_key = Some(key);
        }
    }

    fn fire(moments: Vec<Moment>) {
        if moments.is_empty() {
            return;
        }
        if let Some(cb) = with_state(|s| s.cb.clone()) {
            for m in moments {
                (cb.on_moment)(m);
            }
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let now = Instant::now();
        match msg {
            WM_APP => {
                with_state(|s| s.take_inputs(now));
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                1
            }
            WM_LBUTTONDOWN => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                with_state(|s| {
                    s.pressed = Some((pt, s.brain.pos));
                    s.dragging = false;
                    s.brain.pressed = true; // instant feedback on press, before release
                    s.drag_trail.clear();
                });
                SetCapture(hwnd);
                0
            }
            WM_MOUSEMOVE => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let mut said = vec![];
                let track = with_state(|s| {
                    if let Some((p0, w0)) = s.pressed {
                        let (dx, dy) = ((pt.x - p0.x) as f64, (pt.y - p0.y) as f64);
                        if !s.dragging && dx.hypot(dy) >= 8.0 {
                            s.dragging = true;
                            if let Some(m) = s.brain.start_drag(now) {
                                said.push(m);
                            }
                        }
                        if s.dragging {
                            // 1:1 from where you grabbed her
                            s.brain.pos = (w0.0 + dx, w0.1 + dy);
                            s.drag_trail.push((now, pt.x as f64, pt.y as f64));
                            let cutoff = now - Duration::from_millis(120);
                            s.drag_trail.retain(|(t, _, _)| *t >= cutoff);
                        }
                        false
                    } else if !s.brain.hovering {
                        s.brain.set_hover(true, now);
                        true
                    } else {
                        false
                    }
                });
                fire(said);
                if track == Some(true) {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    TrackMouseEvent(&mut tme);
                }
                0
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                let action = with_state(|s| {
                    s.pressed.take()?;
                    s.brain.pressed = false;
                    if s.dragging {
                        s.dragging = false;
                        s.poll_environment(now, true);
                        let w = s.world();
                        // throw velocity from the last ~120 ms of the drag
                        let v = match (s.drag_trail.first(), s.drag_trail.last()) {
                            (Some(a), Some(b)) if b.0 > a.0 => {
                                let dt = (b.0 - a.0).as_secs_f64().max(0.016);
                                ((b.1 - a.1) / dt, (b.2 - a.2) / dt)
                            }
                            _ => (0.0, 0.0),
                        };
                        // a pointer that stopped before letting go means no throw
                        let stale = s.drag_trail.last().map(|t| now - t.0 > Duration::from_millis(60)).unwrap_or(true);
                        s.brain.release(now, &w, if stale { (0.0, 0.0) } else { v });
                        let p = (s.brain.pos.0 as i32, s.brain.pos.1 as i32);
                        Some((false, p, s.cb.clone()))
                    } else if msg == WM_LBUTTONUP {
                        s.brain.hop(now);
                        Some((true, (0, 0), s.cb.clone()))
                    } else {
                        None
                    }
                })
                .flatten();
                if msg == WM_LBUTTONUP {
                    ReleaseCapture(); // may send WM_CAPTURECHANGED; state is no longer borrowed
                }
                if let Some((clicked, p, cb)) = action {
                    std::thread::spawn(move || if clicked { (cb.on_click)() } else { (cb.on_dropped)(p.0, p.1) });
                }
                0
            }
            WM_HOTKEY => {
                // Ctrl+Alt+L: open or close the chat bubble from anywhere
                if let Some(cb) = with_state(|s| s.cb.clone()) {
                    std::thread::spawn(move || (cb.on_click)());
                }
                0
            }
            WM_MOUSELEAVE => {
                with_state(|s| s.brain.set_hover(false, now));
                0
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE => {
                with_state(|s| s.refresh_metrics());
                0
            }
            WM_DESTROY => {
                with_state(|s| s.free_surface());
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    /// Create Luna's window on its own thread. Returns an error if Windows refuses,
    /// in which case the caller falls back to the webview cat.
    pub fn start(
        start_pos: Option<(i32, i32)>,
        inputs: Inputs,
        on_click: impl Fn() + Send + Sync + 'static,
        on_dropped: impl Fn(i32, i32) + Send + Sync + 'static,
        on_moment: impl Fn(Moment) + Send + Sync + 'static,
    ) -> Result<Arc<Shared>, String> {
        let shared = Arc::new(Shared {
            inputs: Mutex::new(inputs),
            hwnd: AtomicIsize::new(0),
            rect: Mutex::new(CatRect::default()),
            home: Mutex::new(false),
            speech: Mutex::new(Speech { seq: 0, text: String::new(), dur: Duration::ZERO }),
        });
        let cb = Arc::new(Callbacks { on_click: Box::new(on_click), on_dropped: Box::new(on_dropped), on_moment: Box::new(on_moment) });
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let sh = shared.clone();
        std::thread::Builder::new()
            .name("luna-cat".into())
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(std::ptr::null());
                let class = wide("LunaCat");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(wndproc),
                    hInstance: hinst,
                    lpszClassName: class.as_ptr(),
                    hCursor: LoadCursorW(std::ptr::null_mut(), IDC_HAND),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&wc);
                let title = wide("Luna");
                let hwnd = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                    class.as_ptr(),
                    title.as_ptr(),
                    WS_POPUP,
                    start_pos.map(|p| p.0).unwrap_or(0),
                    start_pos.map(|p| p.1).unwrap_or(0),
                    76,
                    60,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    hinst,
                    std::ptr::null(),
                );
                if hwnd.is_null() {
                    let _ = tx.send(Err("Couldn't create Luna's window".into()));
                    return;
                }
                sh.hwnd.store(hwnd as isize, Ordering::SeqCst);
                // Ctrl+Alt+L toggles the chat bubble (ignored if another app already owns it)
                RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'L' as u32);
                let now = Instant::now();
                let frames: Frames = [AnimId::Sit, AnimId::Blink, AnimId::Ear, AnimId::Walk, AnimId::Sleep, AnimId::Held]
                    .iter()
                    .map(|id| (*id, anim(*id).frames.iter().filter_map(|f| decode_rgba(f)).collect()))
                    .collect();
                let seed = (hwnd as u64) ^ (std::process::id() as u64).rotate_left(17) ^ 0x9E37_79B9_7F4A_7C15 ^ (GetTickCount() as u64);
                let mut state = State {
                    shared: sh.clone(),
                    cb,
                    hwnd,
                    brain: Brain::new((0.0, 0.0), now, seed),
                    inputs,
                    dpi: 1.0,
                    k: 4,
                    area: Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 },
                    screens: [Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; MAX_SCREENS],
                    n_screens: 0,
                    frames,
                    surface: None,
                    bubble: None,
                    glyph_cache: None,
                    speech_seq: 0,
                    last_key: None,
                    pressed: None,
                    dragging: false,
                    fg: None,
                    perch_now: None,
                    user_idle: 0.0,
                    last_env: now - Duration::from_secs(1),
                    last_quiet: now - Duration::from_secs(3),
                    hidden: false,
                    window_hidden: false,
                    quiet_since: None,
                    fade_from: (0.0, now),
                    fg_seen: None,
                    cursor: None,
                    drag_trail: vec![],
                    reduced_motion: false,
                };
                state.refresh_metrics();
                let (screens, n) = all_screens();
                state.screens = screens;
                state.n_screens = n;
                let on_screen = start_pos
                    .map(|(x, y)| !MonitorFromPoint(POINT { x: x + 20, y: y + 20 }, MONITOR_DEFAULTTONULL).is_null())
                    .unwrap_or(false);
                let (cw, ch) = state.cat_size();
                state.brain.pos = match (on_screen, start_pos) {
                    (true, Some((x, y))) => (x as f64, y as f64),
                    _ => {
                        let a = monitor_area(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY));
                        (a.x + a.w - cw - 40.0 * state.dpi, a.y + a.h - ch)
                    }
                };
                state.refresh_metrics();
                // a saved spot in mid-air (e.g. on a window that's gone): drop down gently
                state.poll_environment(now, true);
                let w = state.world();
                state.brain.drop_at(now, &w);
                state.draw(now);
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                STATE.with(|s| *s.borrow_mut() = Some(state));
                let _ = tx.send(Ok(()));

                // The loop: vsync-paced while something moves, fully asleep otherwise.
                let mut msg: MSG = std::mem::zeroed();
                loop {
                    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        if msg.message == WM_QUIT {
                            STATE.with(|s| *s.borrow_mut() = None);
                            sh.hwnd.store(0, Ordering::SeqCst);
                            return;
                        }
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let now = Instant::now();
                    let said = with_state(|s| s.step(now)).unwrap_or_default();
                    fire(said);
                    let (animating, wait) = with_state(|s| (s.animating(now), s.next_wait(now))).unwrap_or((false, Duration::from_millis(500)));
                    if animating {
                        // Wait for the next screen refresh so motion lines up with vsync.
                        if DwmFlush() != 0 {
                            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 16, QS_ALLINPUT);
                        }
                    } else {
                        MsgWaitForMultipleObjects(0, std::ptr::null(), 0, wait.as_millis().clamp(1, 1000) as u32, QS_ALLINPUT);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(shared),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("Luna's window didn't start in time".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> Inputs {
        Inputs { busy: false, unread: false, waiting: false, chat_open: false, wander: true, perch: true, speed: 1.0, size: 1.0 }
    }

    fn world(fg: Option<Surface>, perch_now: Option<Surface>) -> World {
        let main = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 };
        let mut screens = [Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; MAX_SCREENS];
        screens[0] = main;
        World { area: main, screens, n_screens: 1, size: (76.0, 60.0), px: 4.0, dpi: 1.0, fg, perch_now, user_idle: 0.0, cursor: None }
    }

    #[test]
    fn walks_across_monitors_through_their_shared_edge() {
        // a 1920x1040 main screen and a smaller 1280x984 screen to its right, top-aligned
        let main = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 };
        let second = Area { x: 1920.0, y: 0.0, w: 1280.0, h: 984.0 };
        let mut w = world(None, None);
        w.screens[1] = second;
        w.n_screens = 2;
        let t0 = Instant::now();
        let mut b = Brain::new((400.0, 900.0), t0, 77);
        let i = Inputs { perch: false, ..inputs() };
        let mut visited_second = false;
        let mut now = t0;
        for _ in 0..120_000 {
            now += Duration::from_millis(16);
            w.area = Brain::screen_of(b.pos, &w);
            b.tick(now, &i, &w);
            let (cx, cy) = (b.pos.0 + 38.0, b.pos.1 + 30.0);
            // her centre is always on some monitor: she never walks through the gap
            // below the smaller screen
            assert!(main.contains(cx, cy) || second.contains(cx, cy), "in the gap at {:?}", b.pos);
            if second.contains(cx, cy) {
                visited_second = true;
            }
        }
        assert!(visited_second, "never went to the second monitor");
    }

    #[test]
    fn sprites_decode() {
        for id in [AnimId::Sit, AnimId::Blink, AnimId::Ear, AnimId::Walk, AnimId::Sleep, AnimId::Held] {
            for f in anim(id).frames {
                let (px, w, h) = decode_rgba(f).expect("decodes");
                assert_eq!((w, h), (SPRITE_W, SPRITE_H));
                assert_eq!(px.len(), w * h);
                assert!(px.iter().any(|p| p[3] == 255));
            }
        }
        // the blue eyes are in the sitting frame
        let (px, w, _) = decode_rgba(sprites::SIT.frames[0]).unwrap();
        assert_eq!(px[6 * w + 12], [96, 176, 246, 255]);
        assert_eq!(px[6 * w + 16], [96, 176, 246, 255]);
    }

    #[test]
    fn roams_the_whole_screen_smoothly() {
        let t0 = Instant::now();
        let mut b = Brain::new((1700.0, 980.0), t0, 42);
        let i = Inputs { perch: false, ..inputs() };
        let w = world(None, None);
        let (mut min_y, mut max_y) = (f64::MAX, f64::MIN);
        let mut last = b.pos;
        let mut walking_frames = 0;
        let mut napped = false;
        for k in 0..60_000u64 {
            let now = t0 + Duration::from_millis(k * 16);
            b.tick(now, &i, &w);
            if matches!(b.motion, Motion::Walk { .. }) {
                walking_frames += 1;
                // smooth: never more than a couple of pixels per frame
                let step = (b.pos.0 - last.0).hypot(b.pos.1 - last.1);
                assert!(step < 3.0, "jumped {step} px");
            }
            if b.rest == Rest::Sleep {
                napped = true;
            }
            last = b.pos;
            assert!(b.pos.0 >= 0.0 && b.pos.0 <= 1920.0 - 76.0, "{:?}", b.pos);
            assert!(b.pos.1 >= 0.0 && b.pos.1 <= 1040.0 - 60.0, "{:?}", b.pos);
            min_y = min_y.min(b.pos.1);
            max_y = max_y.max(b.pos.1);
        }
        // she goes up and down the screen, not just along the bottom
        assert!(max_y - min_y > 400.0, "only moved between y={min_y} and y={max_y}");
        // and she's busy: walking a good part of the time (16 minutes simulated)
        assert!(walking_frames > 60_000 / 4, "walked only {walking_frames} frames");
        assert!(napped, "never took a nap");
    }

    #[test]
    fn jumps_onto_a_window_rides_it_and_stays_put_when_it_closes() {
        let t0 = Instant::now();
        let mut b = Brain::new((800.0, 980.0), t0, 1);
        let i = inputs();
        let fg = Surface { id: 7, left: 500.0, top: 400.0, right: 1300.0 };
        let mut now = t0;
        let mut landed = false;
        for _ in 0..200_000 {
            now += Duration::from_millis(16);
            let perch = b.perched().map(|_| fg);
            b.tick(now, &i, &world(Some(fg), perch));
            if b.perched().is_some() && matches!(b.motion, Motion::Still) {
                landed = true;
                break;
            }
        }
        assert!(landed, "never hopped onto the window");
        assert!((b.pos.1 - (400.0 - 60.0 + 4.0)).abs() < 0.5, "sits on the top edge: {:?}", b.pos);

        // dragging the window (small steps every frame) carries her along
        let x_before = b.pos.0;
        let mut moved = fg;
        for _ in 0..10 {
            moved = Surface { left: moved.left + 10.0, top: moved.top + 5.0, right: moved.right + 10.0, ..moved };
            now += Duration::from_millis(16);
            b.tick(now, &i, &world(Some(moved), Some(moved)));
        }
        assert!((b.pos.0 - (x_before + 100.0)).abs() < 0.5);
        assert!((b.pos.1 - (450.0 - 60.0 + 4.0)).abs() < 0.5);
        assert!(b.perched().is_some());

        // window closes → she stays right there, a little startled
        let here = b.pos;
        now += Duration::from_millis(16);
        let said = b.tick(now, &i, &world(None, None));
        assert!(said.contains(&Moment::Startled));
        assert_eq!(b.pos, here);
        assert!(b.perched().is_none());
    }

    #[test]
    fn sits_still_with_a_status_while_the_agent_works() {
        let t0 = Instant::now();
        let mut b = Brain::new((1000.0, 980.0), t0, 7);
        let mut i = inputs();
        i.perch = false;
        let w = world(None, None);
        let mut now = t0;
        while !matches!(b.motion, Motion::Walk { .. }) {
            now += Duration::from_millis(100);
            b.tick(now, &i, &w);
        }
        i.busy = true;
        now += Duration::from_millis(16);
        b.tick(now, &i, &w);
        assert!(matches!(b.motion, Motion::Still));
        assert_eq!(b.status(&i), Some(Status::Dots));
        i.waiting = true;
        assert_eq!(b.status(&i), Some(Status::Ask));
    }

    #[test]
    fn naps_while_you_are_away_and_wakes_when_you_return() {
        let t0 = Instant::now();
        let mut b = Brain::new((1000.0, 980.0), t0, 9);
        let i = inputs();
        let mut w = world(None, None);
        w.user_idle = 900.0;
        let mut now = t0;
        for _ in 0..400 {
            now += Duration::from_millis(50);
            b.tick(now, &i, &w);
        }
        assert_eq!(b.rest, Rest::Sleep);
        w.user_idle = 0.5;
        now += Duration::from_millis(50);
        b.tick(now, &i, &w);
        assert_eq!(b.rest, Rest::Sit);
    }

    #[test]
    fn a_window_that_jumps_doesnt_teleport_her() {
        // An app repositioning/resizing itself (e.g. a game launcher growing from its
        // splash screen) must not carry her through the air; she stays put instead.
        let t0 = Instant::now();
        let mut b = Brain::new((800.0, 340.0), t0, 3);
        let i = Inputs { wander: false, ..inputs() };
        let fg = Surface { id: 9, left: 500.0, top: 400.0, right: 1300.0 };
        let w = world(Some(fg), Some(fg));
        b.start_drag(t0);
        b.pos = (800.0, 400.0 - 60.0 + 4.0);
        b.drop_at(t0, &w);
        assert!(b.perched().is_some());
        let here = b.pos;
        let jumped = Surface { left: 200.0, top: 120.0, right: 1700.0, ..fg };
        let said = b.tick(t0 + Duration::from_millis(16), &i, &world(Some(jumped), Some(jumped)));
        assert_eq!(b.pos, here, "she moved with the jump");
        assert!(b.perched().is_none());
        assert!(said.contains(&Moment::Startled));
    }

    #[test]
    fn only_hops_onto_windows_within_reach() {
        let t0 = Instant::now();
        let mut b = Brain::new((100.0, 980.0), t0, 11);
        let i = inputs();
        // a window far across the screen
        let far = Surface { id: 4, left: 1500.0, top: 150.0, right: 1900.0 };
        let mut now = t0;
        for _ in 0..3000 {
            now += Duration::from_millis(16);
            let before = b.pos;
            b.tick(now, &i, &world(Some(far), b.perched().map(|_| far)));
            if let Motion::Jump(j) | Motion::Crouch { jump: j, .. } = b.motion {
                let d = (j.to.0 - j.from.0).hypot(j.to.1 - j.from.1);
                assert!(d <= JUMP_REACH + 1.0, "hopped {d} px from {before:?}");
            }
        }
    }

    #[test]
    fn stays_wherever_you_drop_her() {
        let t0 = Instant::now();
        let mut b = Brain::new((500.0, 300.0), t0, 5);
        let i = inputs();
        let w = world(None, None);
        b.start_drag(t0);
        b.pos = (700.0, 120.0);
        b.drop_at(t0, &w);
        let mut now = t0;
        for _ in 0..60 {
            now += Duration::from_millis(16);
            b.tick(now, &i, &w);
        }
        assert_eq!(b.pos, (700.0, 120.0));
    }

    #[test]
    fn a_flick_sends_her_gliding_to_a_soft_stop_on_screen() {
        let t0 = Instant::now();
        let mut b = Brain::new((800.0, 500.0), t0, 5);
        let i = Inputs { wander: false, ..inputs() };
        let w = world(None, None);
        b.start_drag(t0);
        b.release(t0, &w, (2000.0, -300.0));
        assert!(matches!(b.motion, Motion::Glide { .. }));
        let mut now = t0;
        let mut last = b.pos;
        let mut max_step: f64 = 0.0;
        for _ in 0..240 {
            now += Duration::from_millis(16);
            b.tick(now, &i, &w);
            max_step = max_step.max((b.pos.0 - last.0).hypot(b.pos.1 - last.1));
            last = b.pos;
        }
        assert!(matches!(b.motion, Motion::Still), "she comes to rest");
        assert!(b.pos.0 > 1000.0, "she travels in the direction of the flick: {:?}", b.pos);
        assert!(b.pos.0 <= 1920.0 - 76.0 && b.pos.1 >= 0.0, "and stays on screen");
        assert!(max_step < 40.0, "no jumps between frames");
    }

    #[test]
    fn a_gentle_release_just_puts_her_down() {
        let t0 = Instant::now();
        let mut b = Brain::new((800.0, 500.0), t0, 5);
        let w = world(None, None);
        b.start_drag(t0);
        b.release(t0, &w, (120.0, 40.0));
        assert!(!matches!(b.motion, Motion::Glide { .. }));
    }

    #[test]
    fn she_turns_to_look_at_a_nearby_pointer_but_not_constantly() {
        let t0 = Instant::now();
        let mut b = Brain::new((800.0, 500.0), t0, 5);
        b.gaze = true;
        let i = Inputs { wander: false, ..inputs() };
        let mut w = world(None, None);
        let facing0 = b.left;
        // pointer on the side she isn't facing
        let cx = if facing0 { 800.0 + 38.0 + 150.0 } else { 800.0 + 38.0 - 150.0 };
        w.cursor = Some((cx, 530.0));
        let now = t0 + Duration::from_secs(1);
        b.tick(now, &i, &w);
        assert_ne!(b.left, facing0, "she looks toward the pointer");
        // swap sides immediately: she doesn't flip back within 900 ms
        let cx2 = if facing0 { 800.0 + 38.0 - 150.0 } else { 800.0 + 38.0 + 150.0 };
        w.cursor = Some((cx2, 530.0));
        b.tick(now + Duration::from_millis(100), &i, &w);
        assert_ne!(b.left, facing0, "no twitchy back-and-forth");
        // far away: no reaction
        let mut b2 = Brain::new((800.0, 500.0), t0, 5);
        b2.gaze = true;
        let f2 = b2.left;
        w.cursor = Some((if f2 { 1800.0 } else { 10.0 }, 530.0));
        b2.tick(now, &i, &w);
        assert_eq!(b2.left, f2);
    }

    #[test]
    fn idle_luna_lets_the_cpu_sleep() {
        let t0 = Instant::now();
        let b = Brain::new((0.0, 0.0), t0, 3);
        let i = Inputs { wander: false, ..inputs() };
        assert!(!b.animating(t0));
        assert!(b.next_event(t0, &i) >= Duration::from_millis(500));
    }

    #[test]
    fn crisp_sprite_scaling() {
        let (sp, sw, sh) = decode_rgba(sprites::SIT.frames[0]).unwrap();
        let mut buf = vec![0u32; sw * 4 * sh * 4];
        let mut cv = Canvas { px: &mut buf, w: (sw * 4) as i32, h: (sh * 4) as i32 };
        cv.sprite(&sp, sw, sh, 0, 0, 4, false, 255);
        // every 4x4 block is a single colour
        for by in 0..sh {
            for bx in 0..sw {
                let c = buf[(by * 4) * sw * 4 + bx * 4];
                for y in 0..4 {
                    for x in 0..4 {
                        assert_eq!(buf[(by * 4 + y) * sw * 4 + bx * 4 + x], c);
                    }
                }
            }
        }
    }
}
