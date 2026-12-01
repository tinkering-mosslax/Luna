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
    /// Something on one of your lists is due (or nearly): see reminders.rs.
    pub due: bool,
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
    /// Swatting at the pointer, ears back (something's due).
    Swat,
}

pub fn anim(id: AnimId) -> &'static Anim {
    match id {
        AnimId::Sit => &sprites::SIT,
        AnimId::Blink => &sprites::BLINK,
        AnimId::Ear => &sprites::EAR,
        AnimId::Walk => &sprites::WALK,
        AnimId::Sleep => &sprites::SLEEP,
        AnimId::Held => &sprites::HELD,
        AnimId::Swat => &sprites::SWAT,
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

/// Held up: where she was taken hold of (the pointer, from her top-left), since when, and
/// where the pointer is now.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hold {
    grab: (f64, f64),
    since: Instant,
    at: (f64, f64),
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
    /// Something you have to do is due.
    Due,
}

/// One picture of Luna.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub anim: AnimId,
    pub index: usize,
    pub left: bool,
    /// Vertical offset in screen pixels (negative = up), for hops and crouches.
    pub dy: i32,
    /// Sideways offset in screen pixels: the bottom-wiggle before a pounce.
    pub dx: i32,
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
/// How long the one-pixel settle after a landing lasts.
const LAND_SETTLE: Duration = Duration::from_millis(110);
/// Let go of: how far she drops (at 100%), and how long it takes. A very small drop.
const LET_GO_DROP: f64 = 9.0;
const LET_GO_FALL: f64 = 0.13;
/// Held up: where her scruff is (sprite pixels, facing right), and how long she takes to
/// settle there from wherever you took hold of her.
const SCRUFF: (f64, f64) = (13.5, 0.5);
const HOLD_SETTLE: f64 = 0.18;
/// A flurry of swats between frantic leaps: two quick swipes, a wind-up and a strike each.
const SWAT_LEN: Duration = Duration::from_millis(340);
const SWAT_FRAME_MS: u128 = 85;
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
    /// Where the pointer has been lately (for spotting a wiggle she wants to pounce on).
    trail: Vec<(Instant, f64, f64)>,
    last_pounce: Instant,
    /// The leap in progress is a pounce (she says so when she lands).
    pouncing: bool,
    /// Something you have to do is nearly due: until then she leaps at the pointer, from
    /// one side of it to the other, and swats at it (see `frantic`).
    frantic_until: Option<Instant>,
    frantic_side: f64,
    /// ...and between leaps, a flurry of swats at it, starting then.
    swat_since: Option<Instant>,
    /// Held up by the scruff: see `hold`.
    hold: Option<Hold>,
    /// How fast she's being swung sideways while held (smoothed): her legs trail behind.
    swing: f64,
    /// Petting: strokes back and forth over her, and when she was last stroked.
    strokes: u32,
    stroke_dir: f64,
    stroke_travel: f64,
    stroke_x: Option<f64>,
    petted_at: Option<Instant>,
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
    /// She's saying goodbye (Luna is quitting): no more plans of her own.
    pub leaving: bool,
    /// When she last landed from a jump (a one-pixel settle as she absorbs it).
    landed_at: Option<Instant>,
    /// Where her goodbye bed is (she lies there), and since when she's been asleep in it.
    pub bed: Option<(f64, f64)>,
    pub in_bed_since: Option<Instant>,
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
            leaving: false,
            bed: None,
            landed_at: None,
            in_bed_since: None,
            trail: Vec::new(),
            last_pounce: now,
            pouncing: false,
            frantic_until: None,
            frantic_side: 1.0,
            swat_since: None,
            hold: None,
            swing: 0.0,
            strokes: 0,
            stroke_dir: 0.0,
            stroke_travel: 0.0,
            stroke_x: None,
            petted_at: None,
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
        i.chat_open || i.busy || i.unread || i.waiting || i.due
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

    /// The window under her went away or jumped: she stops right where she is, startled.
    fn startled_off(&mut self, said: &mut Vec<Moment>) {
        self.on = None;
        if let Motion::Walk { .. } = self.motion {
            self.motion = Motion::Still;
            self.v = 0.0;
        }
        said.push(Moment::Startled);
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
            || self.landed_at.map(|t| now - t < LAND_SETTLE).unwrap_or(false)
            || self.last_ride.map(|t| now - t < Duration::from_millis(300)).unwrap_or(false)
    }

    /// How many times a pointer path changes direction (ignoring moves shorter than `min`).
    fn wiggles(trail: &[(Instant, f64, f64)], min: f64) -> usize {
        let mut turns = 0;
        let mut dir = (0.0f64, 0.0f64);
        let mut anchor = match trail.first() {
            Some(p) => (p.1, p.2),
            None => return 0,
        };
        for p in trail.iter().skip(1) {
            let (dx, dy) = (p.1 - anchor.0, p.2 - anchor.1);
            if dx.abs() < min && dy.abs() < min {
                continue;
            }
            let (sx, sy) = (if dx.abs() >= min { dx.signum() } else { 0.0 }, if dy.abs() >= min { dy.signum() } else { 0.0 });
            if (sx != 0.0 && dir.0 != 0.0 && sx != dir.0) || (sy != 0.0 && dir.1 != 0.0 && sy != dir.1) {
                turns += 1;
            }
            if sx != 0.0 {
                dir.0 = sx;
            }
            if sy != 0.0 {
                dir.1 = sy;
            }
            anchor = (p.1, p.2);
        }
        turns
    }

    pub fn is_held(&self) -> bool {
        matches!(self.motion, Motion::Held)
    }

    /// Held: hanging still (0), or swung so her legs trail left (1) or right (2), on screen
    /// (the frames are drawn facing right; she may be facing left).
    fn swing_frame(&self, w: &World) -> usize {
        let fast = 120.0 * w.dpi;
        let trail_left = if self.swing > fast { true } else if self.swing < -fast { false } else { return 0 };
        if trail_left != self.left { 1 } else { 2 }
    }

    /// Something's nearly due: she leaps at the pointer and swats at it for `secs` (or
    /// until you click her, open her chat, or pick her up).
    pub fn frantic(&mut self, now: Instant, secs: f64) {
        self.frantic_until = Some(now + Duration::from_secs_f64(secs));
        self.rest = Rest::Sit;
    }
    pub fn calm(&mut self) {
        self.frantic_until = None;
        self.swat_since = None;
    }
    pub fn is_frantic(&self) -> bool {
        self.frantic_until.is_some()
    }

    // ---------- input from the mouse ----------

    /// A little hop (a click, a happy moment). Wakes her from a nap; returns true if it did.
    pub fn hop(&mut self, now: Instant) -> bool {
        if matches!(self.motion, Motion::Still) {
            self.hop_since = Some(now);
        }
        if self.rest == Rest::Sleep {
            self.rest = Rest::Sit;
            self.asleep_for_away = false;
            self.ear_until = Some(now + EAR_LEN);
            self.next_decision = now + self.secs(8.0, 16.0);
            return true;
        }
        false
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

    /// Being carried: the pointer is at `at`. She hangs from it by her scruff (the back of
    /// her neck), easing there from wherever you took hold of her.
    pub fn hold(&mut self, now: Instant, at: (f64, f64)) {
        let grab = (at.0 - self.pos.0, at.1 - self.pos.1);
        let h = self.hold.get_or_insert(Hold { grab, since: now, at });
        h.at = at;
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
        self.next_decision = now + self.secs(6.0, 14.0);
    }

    /// Let go while moving: a quick flick sends her gliding; a gentle release drops her, a
    /// little, the way a cat let go of does (onto a window's top edge if she's over one).
    pub fn release(&mut self, now: Instant, w: &World, velocity: (f64, f64)) {
        self.hold = None;
        self.swing = 0.0;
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
            self.next_decision = now + self.secs(6.0, 14.0);
        } else {
            self.drop_at(now, w);
            if self.on.is_none() {
                self.fall_a_little(now, w);
            }
        }
    }

    /// A short fall (gravity: slow, then quicker) to where she lands, with the landing she
    /// always has (a puff of dust, a pixel's settle). Already on the ground: just the landing.
    fn fall_a_little(&mut self, now: Instant, w: &World) {
        let a = Self::screen_of(self.pos, w);
        let floor = a.y + a.h - w.size.1;
        let to = (self.pos.0, (self.pos.1 + LET_GO_DROP * w.dpi).min(floor));
        let d = to.1 - self.pos.1;
        if d < 1.0 {
            self.land(now);
            return;
        }
        // y = from + d·t² (a quarter of the drop as the "height" turns the arc into a fall)
        self.motion = Motion::Jump(Jump { from: self.pos, to, t0: now, dur: LET_GO_FALL, height: d / 4.0, onto: None });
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
        self.landed_at = Some(now);
        self.motion = Motion::Still;
        self.rest = Rest::Sit;
        self.v = 0.0;
        self.hop_since = None;
        self.dust.push((now, -1));
        self.dust.push((now, 1));
        self.next_decision = now + self.secs(6.0, 14.0);
    }

    // ---------- thinking ----------

    /// Saying goodbye: a little bed appears beside her and she goes to sleep in it.
    /// Returns where she'll lie (the bed is drawn there).
    pub fn go_to_bed(&mut self, now: Instant, w: &World, walk: bool) -> (f64, f64) {
        self.leaving = true;
        self.on = None;
        self.rest = Rest::Sit;
        let a = Self::screen_of(self.pos, w);
        let (x, y) = self.pos;
        // beside her, on the side she's facing if there's room, else the other side
        let step = w.size.0 * 1.25;
        let ahead = if self.left { x - step } else { x + step };
        let behind = if self.left { x + step } else { x - step };
        let fits = |px: f64| px >= a.x + 4.0 && px + w.size.0 <= a.x + a.w - 4.0;
        let spot = if !walk {
            (x, y)
        } else if fits(ahead) {
            (ahead, y)
        } else if fits(behind) {
            (behind, y)
        } else {
            (x, y)
        };
        let spot = Self::clamp_to(&a, spot, w);
        self.bed = Some(spot);
        if (spot.0 - x).abs() > 2.0 {
            self.left = spot.0 < x;
            self.vmax = 120.0 * w.dpi;
            self.v = 0.0;
            self.motion = Motion::Walk { tx: spot.0, ty: spot.1 };
        } else {
            self.motion = Motion::Still;
            self.lie_down(now);
        }
        self.next_decision = now + Duration::from_secs(60);
        spot
    }

    fn lie_down(&mut self, now: Instant) {
        self.rest = Rest::Sleep;
        self.in_bed_since = Some(now);
    }

    fn decide(&mut self, now: Instant, i: &Inputs, w: &World) {
        if self.leaving {
            self.next_decision = now + Duration::from_secs(60);
            return;
        }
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
            self.nap_after = self.range(5.0, 9.0) as u32;
            self.rest = Rest::Sleep;
            self.next_decision = now + self.secs(45.0, 120.0);
            return;
        }
        // Mostly she rests: a stroll or a hop roughly once a minute, with long sits and naps
        // in between (each decision below is followed by 10-30 s of sitting, or a nap).
        let r = self.rand();
        let (x, y) = self.pos;
        // Hop onto the window you're using.
        if i.perch && self.on.is_none() && r < 0.08 {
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
        if r < 0.38 {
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
        if r < 0.86 {
            self.rest = Rest::Sit;
            self.next_decision = now + self.secs(10.0, 30.0);
        } else {
            self.rest = Rest::Sleep;
            self.next_decision = now + self.secs(30.0, 90.0);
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
                        self.startled_off(&mut said);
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
                // The window closed, minimised or maximised: she stays put, a bit surprised.
                None => self.startled_off(&mut said),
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
        // Petting: stroke the pointer back and forth over her. Each change of direction after
        // a little travel is a stroke; a few strokes and she purrs, with hearts while it lasts.
        if self.hovering && !self.is_held() {
            if let Some((cx, _)) = w.cursor {
                if let Some(last) = self.stroke_x {
                    let dx = cx - last;
                    if dx.abs() > 0.5 {
                        if self.stroke_dir != 0.0 && dx.signum() != self.stroke_dir && self.stroke_travel > 10.0 * w.dpi {
                            self.strokes += 1;
                            self.stroke_travel = 0.0;
                            if self.strokes >= 2 {
                                self.petted_at = Some(now);
                            }
                        }
                        self.stroke_dir = dx.signum();
                        self.stroke_travel += dx.abs();
                    }
                }
                self.stroke_x = Some(cx);
            }
            let petted = self.petted_at.map(|t| now - t < Duration::from_millis(1200)).unwrap_or(false);
            if petted && now >= self.next_heart && self.hearts.len() < 4 {
                let x = self.range(0.3, 0.8);
                self.hearts.push((now, x));
                self.next_heart = now + Duration::from_millis(420);
            }
            if !self.purred && self.strokes >= 3 {
                self.purred = true;
                said.push(Moment::Purr);
            }
        } else {
            self.strokes = 0;
            self.stroke_x = None;
            self.stroke_travel = 0.0;
            self.stroke_dir = 0.0;
        }

        // A wiggling pointer nearby is a toy: she crouches, wiggles, and pounces on it.
        if let Some((cx, cy)) = w.cursor {
            let (mx, my) = (self.pos.0 + w.size.0 / 2.0, self.pos.1 + w.size.1 / 2.0);
            let d = (cx - mx).hypot(cy - my);
            if d < 420.0 * w.dpi {
                self.trail.push((now, cx, cy));
            }
            self.trail.retain(|(t, _, _)| now - *t < Duration::from_millis(900));
            let ready = matches!(self.motion, Motion::Still)
                && self.rest == Rest::Sit
                && !self.hovering
                && !self.leaving
                && i.wander
                && !Self::stays(i)
                && now - self.last_pounce > Duration::from_secs(12);
            if ready && d > 70.0 * w.dpi && d < 380.0 * w.dpi && Self::wiggles(&self.trail, 8.0 * w.dpi) >= 4 {
                let a = Self::screen_of(self.pos, w);
                let to = Self::clamp_to(&a, (cx - w.size.0 / 2.0, cy - w.size.1 * 0.7), w);
                self.last_pounce = now;
                self.trail.clear();
                self.on = None;
                self.start_jump(now, to, None, w);
                // a longer crouch than a hop: the bottom-wiggle before the leap
                if let Motion::Crouch { jump, .. } = self.motion {
                    self.motion = Motion::Crouch { until: now + Duration::from_millis(620), jump };
                }
                self.pouncing = true;
            }
        } else {
            self.trail.clear();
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

        if let Some((cx, cy)) = w.cursor {
            let d = (cx - self.pos.0 - w.size.0 / 2.0).hypot(cy - self.pos.1 - w.size.1 / 2.0);
            self.pointer_near = d < 450.0 * w.dpi;
        } else {
            self.pointer_near = false;
        }

        // Gaze: when she's sitting and the pointer comes near, she sometimes turns to look.
        // (Never toward it when it's right on top of her, and not too often.)
        if let (Some((cx, cy)), Motion::Still, Rest::Sit, true) = (w.cursor, self.motion, self.rest, self.gaze) {
            let (mx, my) = (self.pos.0 + w.size.0 / 2.0, self.pos.1 + w.size.1 / 2.0);
            let d = (cx - mx).hypot(cy - my);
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
                    self.next_decision = now + self.secs(6.0, 14.0);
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
                    if self.leaving && self.bed.is_some() && self.next_leg.is_none() {
                        // she's reached her bed: curl up in it
                        self.motion = Motion::Still;
                        self.v = 0.0;
                        self.lie_down(now);
                    } else if let Some((nx, ny)) = self.next_leg.take() {
                        // keep going onto the next monitor without stopping
                        if (nx - tx).abs() > 2.0 {
                            self.left = nx < tx;
                        }
                        self.motion = Motion::Walk { tx: nx, ty: ny };
                    } else {
                        self.motion = Motion::Still;
                        self.v = 0.0;
                        self.next_decision = now + self.secs(6.0, 15.0);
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
                    if self.frantic_until.is_some() {
                        self.swat_since = Some(now);
                    }
                    said.push(if std::mem::take(&mut self.pouncing) { Moment::Pounced } else { Moment::Landed });
                }
            }
            Motion::Held | Motion::Still => {}
        }

        // Held up by the scruff: under the pointer, and swinging as she's carried.
        if let (Motion::Held, Some(h)) = (self.motion, self.hold) {
            let px = w.size.0 / SPRITE_W as f64;
            let scruff = ((if self.left { SPRITE_W as f64 - SCRUFF.0 } else { SCRUFF.0 }) * px, SCRUFF.1 * px);
            let k = smoothstep((now - h.since).as_secs_f64() / HOLD_SETTLE);
            let off = (h.grab.0 + (scruff.0 - h.grab.0) * k, h.grab.1 + (scruff.1 - h.grab.1) * k);
            let was = self.pos.0;
            self.pos = (h.at.0 - off.0, h.at.1 - off.1);
            if dt > 0.0 {
                self.swing += ((self.pos.0 - was) / dt - self.swing) * (dt * 10.0).min(1.0);
            }
        }

        // Frantic: something's nearly due. She leaps to the pointer, swats at it angrily, a
        // flurry, then leaps to its other side and swats again, until it's time (pointing at
        // her, she waits to be clicked).
        if let Some(until) = self.frantic_until {
            let swatting = self.swat_since.is_some_and(|t| now - t < SWAT_LEN);
            if now >= until || i.chat_open || self.is_held() || self.leaving {
                self.calm();
            } else if let (Motion::Still, Some((cx, _)), true) = (self.motion, w.cursor, swatting) {
                // face it while she swats
                let mid = self.pos.0 + w.size.0 / 2.0;
                if (cx - mid).abs() > 4.0 * w.dpi {
                    self.left = cx < mid;
                }
            } else if let (Motion::Still, Some((cx, cy)), false) = (self.motion, w.cursor, self.hovering) {
                self.swat_since = None;
                self.frantic_side = -self.frantic_side;
                let reach = self.range(60.0, 110.0) * w.dpi * self.frantic_side;
                let a = Self::screen_of((cx - w.size.0 / 2.0, cy - w.size.1 / 2.0), w);
                let to = Self::clamp_to(&a, (cx + reach - w.size.0 / 2.0, cy - w.size.1 * 0.8), w);
                self.start_jump(now, to, None, w);
                // no time for a proper crouch
                if let Motion::Crouch { jump, .. } = self.motion {
                    self.motion = Motion::Crouch { until: now + Duration::from_millis(70), jump };
                }
            }
        }

        // You're pointing at her: she stops where she is and stays, so she's easy to reach
        // (a stroll or a pounce about to happen waits until you move off)
        if self.hovering {
            if let Motion::Walk { .. } | Motion::Crouch { .. } = self.motion {
                self.motion = Motion::Still;
                self.v = 0.0;
                self.rest = Rest::Sit;
            }
            self.next_decision = self.next_decision.max(now + Duration::from_secs(2));
        }
        if matches!(self.motion, Motion::Still) && now >= self.next_decision {
            self.decide(now, i, w);
        }
        said
    }

    pub fn status(&self, i: &Inputs) -> Option<Status> {
        // while her bubble is out it shows all of this itself
        if self.is_held() || i.chat_open {
            None
        } else if i.waiting {
            Some(Status::Ask)
        } else if i.due {
            Some(Status::Due)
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
        let swat = self.swat_since.filter(|t| matches!(self.motion, Motion::Still) && now - *t < SWAT_LEN).map(|t| ((now - t).as_millis() / SWAT_FRAME_MS) as usize % 2);
        let (anim_id, index, mut dy) = match self.motion {
            _ if swat.is_some() => (AnimId::Swat, swat.unwrap_or(0), 0.0),
            Motion::Held => (AnimId::Held, self.swing_frame(w), 0.0),
            Motion::Glide { .. } => (AnimId::Held, 0, 0.0),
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
        if self.landed_at.map(|t| now - t < LAND_SETTLE).unwrap_or(false) {
            dy += px; // follow-through: she sinks a pixel as she lands, then rises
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
        // the wiggle before a pounce: a quick side-to-side shuffle, a pixel each way
        let dx = match self.motion {
            Motion::Crouch { until, .. } if self.pouncing && until > now && until - now > Duration::from_millis(140) => {
                if ((now - self.epoch).as_millis() / 70).is_multiple_of(2) { px } else { -px }
            }
            // each swat lunges a pixel at the pointer
            _ if swat == Some(1) => if self.left { -px } else { px },
            _ => 0.0,
        };
        // being petted: eyes closed, content
        let anim_id = if anim_id == AnimId::Sit && self.petted_at.map(|t| now - t < Duration::from_millis(900)).unwrap_or(false) { AnimId::Blink } else { anim_id };
        View { anim: anim_id, index, left: self.left, dy: dy.round() as i32, dx: dx.round() as i32, status, zzz, hearts, dust }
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
        if self.frantic_until.is_some() || self.is_held() {
            return ms(16); // leaping and swatting, or swinging from your pointer: every frame
        }
        let mut next = self.next_decision.min(self.next_blink).min(self.next_ear);
        for t in [self.blink_until, self.ear_until].into_iter().flatten() {
            next = next.min(t);
        }
        if self.hovering {
            next = next.min(self.next_heart);
        }
        // the pointer is near: watch it closely (a wiggle to pounce on, a stroke to purr at)
        if self.pointer_near && self.motion == Motion::Still && self.rest == Rest::Sit {
            next = next.min(now + ms(33));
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

/// The order her menu bubbles sit in (left to right): your saved order, with anything new
/// added at the end and anything gone left out. Items are 0 Chat, 1 Orca, 2 Settings, then
/// your own bubbles.
pub fn menu_order(saved: &[usize], n: usize) -> Vec<usize> {
    let mut order: Vec<usize> = vec![];
    for &i in saved {
        if i < n && !order.contains(&i) {
            order.push(i);
        }
    }
    let missing: Vec<usize> = (0..n).filter(|i| !order.contains(i)).collect();
    order.extend(missing);
    order
}

/// Move `item` to `slot`, the others closing up around it.
pub fn move_to_slot(order: &mut Vec<usize>, item: usize, slot: usize) {
    if let Some(from) = order.iter().position(|&i| i == item) {
        order.remove(from);
        order.insert(slot.min(order.len()), item);
    }
}

/// The place in her menu's row (`places`: each one's x) nearest to `x`.
pub fn nearest_place(places: &[f64], x: f64) -> usize {
    (0..places.len()).min_by(|&p, &q| (places[p] - x).abs().total_cmp(&(places[q] - x).abs())).unwrap_or(0)
}

/// Her menu either side of her (her chat on one side, no room on the other): `left` of the
/// `n` bubbles go on her left, the rest on her right, as evenly as the screen allows.
pub fn menu_left_count(n: usize, cat: (f64, f64), area: (f64, f64), d: f64, gap: f64) -> usize {
    let (cx, cw) = cat;
    let (ax, aw) = area;
    let fits_left = |k: usize| cx - gap - k as f64 * (d + gap) >= ax;
    let fits_right = |k: usize| cx + cw + gap + k as f64 * (d + gap) <= ax + aw;
    let mut left = n / 2;
    while left > 0 && !fits_left(left) {
        left -= 1;
    }
    while left < n && !fits_right(n - left) {
        left += 1;
    }
    left
}

/// Which side of her the menu's row is on: under or over her, or either side of her (this
/// many on her left).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuSide {
    pub above: bool,
    pub beside: Option<usize>,
}

/// Her menu turning to her other side: how long each bubble takes, and how far behind the
/// one before it each starts.
const TURN_LEN: f64 = 0.38;
const TURN_STAGGER: f64 = 0.03;

/// A bubble going round `about` from `from` to `to` (`k`: 0 to 1), the way a wheel turns,
/// on its own side of her: one on her left goes round her left, one on her right round
/// her right, so the row keeps its order.
pub fn orbit(from: (f64, f64), to: (f64, f64), about: (f64, f64), k: f64) -> (f64, f64) {
    use std::f64::consts::{PI, TAU};
    let polar = |p: (f64, f64)| ((p.1 - about.1).atan2(p.0 - about.0), (p.0 - about.0).hypot(p.1 - about.1));
    let ((a0, r0), (a1, r1)) = (polar(from), polar(to));
    let left = to.0 < about.0;
    // the shorter way round, unless that's round her other side
    let mut turn = (a1 - a0 + PI).rem_euclid(TAU) - PI;
    if ((a0 + turn / 2.0).cos() < 0.0) != left {
        turn -= turn.signum() * TAU;
    }
    let (a, r) = (a0 + turn * k, r0 + (r1 - r0) * k);
    (about.0 + r * a.cos(), about.1 + r * a.sin())
}

/// Where place `s` (fractional while one slides) goes when her menu is either side of her
/// (`cat`: her x and width).
pub fn beside_x(s: f64, left: usize, cat: (f64, f64), d: f64, gap: f64) -> f64 {
    let (cx, cw) = cat;
    let l = left as f64;
    if s < l - 0.5 {
        cx - gap - d / 2.0 - (l - 1.0 - s) * (d + gap)
    } else {
        cx + cw + gap + d / 2.0 + (s - l) * (d + gap)
    }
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
    let (bw, bh) = (bw.round(), bh.round());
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
    Orca,
    Settings,
    Folder,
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
                Icon::Orca => {
                    // an orca: body, dorsal fin and tail flukes as one shape, with its
                    // white eye patch cut out (drawn ~15% larger: it's a solid shape on a
                    // smaller footprint than the outlined icons)
                    const K: f64 = 1.15;
                    let p = (p.0 / K + 0.3, p.1 / K);
                    let ell = |p: (f64, f64), c: (f64, f64), r: (f64, f64)| {
                        let q = ((p.0 - c.0) / r.0, (p.1 - c.1) / r.1);
                        (q.0.hypot(q.1) - 1.0) * r.0.min(r.1)
                    };
                    let body = ell(p, (0.6, 1.6), (7.2, 3.5));
                    let fin = sd_triangle(p, (-1.6, -1.0), (1.9, -1.0), (-1.2, -6.6));
                    let stem = sd_segment(p, (-6.0, 1.4), (-8.4, 0.4)) - 1.1;
                    let fluke1 = sd_triangle(p, (-7.6, 0.6), (-10.4, -2.6), (-8.9, 1.2));
                    let fluke2 = sd_triangle(p, (-7.6, 0.6), (-10.4, 3.4), (-8.6, 0.0));
                    let flipper = sd_triangle(p, (0.4, 3.6), (3.2, 3.9), (0.2, 7.0));
                    let mut shape = smin(body, fin, 1.2);
                    shape = smin(shape, stem, 1.0).min(fluke1).min(fluke2);
                    shape = smin(shape, flipper, 0.8);
                    let eye = ell(p, (4.4, 0.4), (1.7, 0.85));
                    let belly = ell(p, (2.6, 3.4), (3.6, 0.9));
                    (f64::MAX, shape.max(-eye).max(-belly) * K)
                }
                Icon::Folder => {
                    let body = sd_round_rect(p.0, p.1, 0.0, 1.4, 7.6, 5.0, 1.8).abs();
                    let tab = sd_segment(p, (-7.6, -2.0), (-7.6, -5.4))
                        .min(sd_segment(p, (-7.6, -5.4), (-2.6, -5.4)))
                        .min(sd_segment(p, (-2.6, -5.4), (-0.9, -3.6)));
                    (body.min(tab), f64::MAX)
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
const BED_RIM: [u8; 4] = [38, 56, 98, 255];
const BED_RIM_LIGHT: [u8; 4] = [62, 88, 140, 255];
const BED_INSIDE: [u8; 4] = [112, 140, 192, 255];
const BED_SHADE: [u8; 4] = [26, 38, 70, 255];

pub const Z_GLYPH: [&str; 3] = ["###", ".#.", "###"];
pub const Z_GLYPH_FULL: [&str; 4] = ["####", "..#.", ".#..", "####"];
pub const HEART: [&str; 4] = [".#.#.", "#####", ".###.", "..#.."];

#[cfg(windows)]
pub use win::{glyph_of, quiet_mode, start, user_idle_secs, Handlers, Shared, ShortcutBubble};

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
        AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_LEFT, DT_SINGLELINE, GetTextFaceW, GetTextMetricsW, TEXTMETRICW,
        DT_NOPREFIX, DT_WORDBREAK, HBITMAP, HDC, HGDIOBJ, HMONITOR, LOGFONTW, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::HiDpi::{
        GetDpiForSystem, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetLastInputInfo, RegisterHotKey, VK_LBUTTON, VK_RBUTTON, ReleaseCapture, SetCapture, TrackMouseEvent, LASTINPUTINFO, MOD_ALT, MOD_CONTROL,
        MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT,
    };
    use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClassNameW, GetCursorPos, GetForegroundWindow, IsIconic,
        IsWindowVisible, IsZoomed, LoadCursorW, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, PostQuitMessage,
        RegisterClassW, SetCursor, SetWindowPos, ShowWindow, SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, WM_HOTKEY, TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, IDC_HAND,
        MA_NOACTIVATE, MSG, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
        PM_REMOVE, QS_ALLINPUT, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
        WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_QUIT,
        WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    /// Sent after TrackMouseEvent(TME_LEAVE) when the pointer leaves the window.
    const WM_MOUSELEAVE: u32 = 0x02A3;

    /// A 32-bit top-down drawing surface for `dc` (null on failure).
    unsafe fn dib32(dc: HDC, w: i32, h: i32) -> (HBITMAP, *mut core::ffi::c_void) {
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
        (bmp, bits)
    }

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
        /// The selected agent's name, for status words ("Pi is working on it…").
        agent: Mutex<String>,
        /// Things she might say when you rest the pointer on her (from the companion).
        hover_lines: Mutex<Vec<String>>,
        /// The gist of the reply waiting for you (shown on "Reply" when you point at her).
        reply: Mutex<Option<String>>,
        /// What's due, said when you point at her "Due" bubble.
        due: Mutex<Option<String>>,
        /// Frantic for this many seconds (asked from elsewhere: see `frantic`).
        frantic_req: Mutex<Option<f64>>,
        hop_req: Mutex<bool>,
        farewell_req: Mutex<bool>,
        /// Extra bubbles you added in Settings (after Chat, Orca and Settings).
        shortcuts: Mutex<Vec<ShortcutBubble>>,
        /// The order her menu bubbles sit in (yours, saved).
        menu_order: Mutex<Vec<usize>>,
        /// Bubbles you took out of her menu (item numbers: 0 Chat, 1 Orca).
        hidden_bubbles: Mutex<Vec<usize>>,
        /// Her goodbye has finished (she's walked off and faded out).
        gone: std::sync::atomic::AtomicBool,
        /// Ask Luna to show her three-bubble menu (e.g. "back" from the chat).
        menu_req: Mutex<bool>,
        /// The chat bubble's window and size (physical px): Luna moves it with her, in the
        /// same frame, so it never lags behind while she's carried.
        bubble_hwnd: AtomicIsize,
        bubble_size: Mutex<(i32, i32, i32)>,
        /// The window she carries is her chat (not a site's page).
        chat_attached: std::sync::atomic::AtomicBool,
        /// Where her menu's bubbles are while it's out (centre and radius, screen px).
        menu_spots: Mutex<Vec<(f64, f64, f64)>>,
        /// Orca's program, whose own icon goes on the middle bubble.
        orca_exe: Mutex<Option<std::path::PathBuf>>,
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
        /// Show the Chat / Orca / Settings bubbles around Luna.
        pub fn show_menu(&self) {
            if let Ok(mut m) = self.menu_req.lock() {
                *m = true;
            }
            self.wake();
        }
        /// The chat bubble window to carry along with her (0 to stop).
        /// Carry her chat's window (placed by `chat_spot`: see-through, for any size).
        /// Her chat's page changed side or size: she carries its window anew at once.
        pub fn chat_moved(&self) {
            self.wake();
        }
        pub fn attach_bubble(&self, hwnd: isize, size: (i32, i32)) {
            self.attach_window(hwnd, size, 0);
            self.chat_attached.store(hwnd != 0, Ordering::SeqCst);
        }
        /// The window she's carrying (0: none).
        pub fn attached(&self) -> isize {
            self.bubble_hwnd.load(Ordering::SeqCst)
        }
        /// Carry a window with her, `gap` pixels clear of her (a site's page: it has no
        /// tail reaching down to her).
        pub fn attach_window(&self, hwnd: isize, size: (i32, i32), gap: i32) {
            self.chat_attached.store(false, Ordering::SeqCst);
            if let Ok(mut s) = self.bubble_size.lock() {
                *s = (size.0, size.1, gap);
            }
            self.bubble_hwnd.store(hwnd, Ordering::SeqCst);
            self.wake();
        }
        pub fn set_orca_exe(&self, exe: std::path::PathBuf) {
            if let Ok(mut o) = self.orca_exe.lock() {
                *o = Some(exe);
            }
        }
        pub fn set_reply(&self, gist: Option<String>) {
            if let Ok(mut r) = self.reply.lock() {
                *r = gist;
            }
        }
        pub fn set_hover_lines(&self, lines: Vec<String>) {
            if let Ok(mut l) = self.hover_lines.lock() {
                *l = lines;
            }
        }
        pub fn set_shortcuts(&self, list: Vec<ShortcutBubble>) {
            if let Ok(mut s) = self.shortcuts.lock() {
                *s = list.into_iter().take(crate::config::MAX_SHORTCUTS).collect();
            }
        }
        pub fn set_hidden_bubbles(&self, hidden: Vec<usize>) {
            if let Ok(mut h) = self.hidden_bubbles.lock() {
                *h = hidden;
            }
        }
        pub fn set_menu_order(&self, order: Vec<usize>) {
            if let Ok(mut o) = self.menu_order.lock() {
                *o = order;
            }
        }
        /// Luna is quitting: she waves goodbye and walks off. `gone()` turns true when done.
        pub fn farewell(&self) {
            if let Ok(mut f) = self.farewell_req.lock() {
                *f = true;
            }
            self.wake();
        }
        pub fn gone(&self) -> bool {
            self.gone.load(Ordering::SeqCst)
        }
        /// What's due (None: nothing): her "Due" bubble, saying this when you point at it.
        pub fn set_due(&self, what: Option<String>) {
            let due = what.is_some();
            if let Ok(mut d) = self.due.lock() {
                *d = what;
            }
            self.update(|i| i.due = due);
        }
        /// Something's nearly due: she leaps at the pointer and swats at it for `secs` (0:
        /// calm again).
        pub fn frantic(&self, secs: f64) {
            if let Ok(mut f) = self.frantic_req.lock() {
                *f = Some(secs);
            }
            self.wake();
        }
        /// A happy little hop (e.g. when a long task is done).
        pub fn hop(&self) {
            if let Ok(mut h) = self.hop_req.lock() {
                *h = true;
            }
            self.wake();
        }
        pub fn set_agent(&self, name: &str) {
            if let Ok(mut a) = self.agent.lock() {
                if *a != name {
                    *a = name.to_string();
                }
            }
        }
        /// Is this screen point on one of her menu's bubbles (they're hers, like she is)?
        pub fn on_menu(&self, x: i32, y: i32) -> bool {
            self.menu_spots.lock().map(|m| m.iter().any(|(cx, cy, r)| (x as f64 - cx).hypot(y as f64 - cy) <= r + 4.0)).unwrap_or(false)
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

    /// What Luna tells the app.
    pub struct Handlers {
        /// Clicked her (or Ctrl+Alt+L): the chat.
        pub on_click: Box<dyn Fn() + Send + Sync>,
        /// Put down somewhere after being carried: where.
        pub on_dropped: Box<dyn Fn(i32, i32) + Send + Sync>,
        pub on_moment: Box<dyn Fn(Moment) + Send + Sync>,
        /// A bubble in her menu was clicked: 0 chat, 1 Orca, 2 settings.
        pub on_menu: Box<dyn Fn(usize) + Send + Sync>,
        /// The menu bubbles were rearranged: their new order, left to right.
        pub on_reorder: Box<dyn Fn(Vec<usize>) + Send + Sync>,
        /// Her status bubble was clicked (true: it says the agent needs your OK).
        /// Her status bubble clicked (or her, while she's frantic about something due).
        pub on_status: Box<dyn Fn(Status) + Send + Sync>,
        /// Files dropped on her: their paths.
        pub on_files: Box<dyn Fn(Vec<String>) + Send + Sync>,
    }

    /// The three bubbles that pop out of Luna when you click her.
    struct Menu {
        since: Instant,
        closing: Option<Instant>,
        /// Came out because you rested the pointer on her (tucks away when you move off).
        by_hover: bool,
        /// Since when the pointer has been away from her and her bubbles.
        away_since: Option<Instant>,
        /// Button under the pointer, and since when (for the hover spring).
        hover: Option<(usize, Instant)>,
        pressed: Option<usize>,
        last_active: Instant,
        /// Which side of her the row is on.
        side: MenuSide,
        /// Moving to that side from another (it was there, since then): each bubble goes round
        /// her, on its own side of her, to its new place (see `orbit`).
        turning: Option<(MenuSide, Instant)>,
        /// How "hovered" each bubble is, 0..1, eased toward the pointer's closeness.
        hov: Vec<f64>,
        /// The extra bubbles shown this time (fixed while the menu is out).
        extra: Vec<ShortcutBubble>,
        hov_at: Instant,
        settled: bool,
        /// Left to right: which item sits in each place (see `menu_order`).
        order: Vec<usize>,
        /// Each item's place in the row as it slides there (a fraction mid-move).
        slot: Vec<f64>,
        /// Where each place in the row is (x), for working out where a dragged bubble belongs.
        places: Vec<f64>,
        /// A bubble held to rearrange the row.
        drag: Option<MenuDrag>,
    }

    /// A menu bubble being held: it follows the pointer, the others make room.
    struct MenuDrag {
        item: usize,
        /// Where it was pressed (it only lifts once the pointer moves a little).
        from: (i32, i32),
        /// The pointer, now.
        at: (f64, f64),
        /// From the pointer to the bubble's centre, so it doesn't jump to the pointer.
        grab: (f64, f64),
        active: bool,
    }

    /// A straight-alpha RGBA picture and its size.
    type Image = (Vec<[u8; 4]>, usize, usize);
    /// Text drawn once and kept: (key, size key, coverage, width, height).
    type CachedGlyphs = (String, i32, Vec<u8>, i32, i32);

    /// A bubble you added. Its picture, in Luna's line style: the program's own icon (apps),
    /// a website's own icon (`picture`, PNG), else `icon`.
    #[derive(Clone, Debug, Default)]
    pub struct ShortcutBubble {
        pub icon: Icon,
        pub exe: Option<std::path::PathBuf>,
        pub picture: Option<std::path::PathBuf>,
    }

    /// The menu bubbles' diameter (at 100% scale): small enough to feel like part of her.
    const MENU_D: f64 = 30.0;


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
        cb: Arc<Handlers>,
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
        glyph_cache: Vec<CachedGlyphs>,
        speech_seq: u64,
        last_key: Option<(View, String, i32, i32)>,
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
        /// Windows is in dark mode: her speech bubbles follow it.
        dark: bool,
        /// The hover label and when it appeared (it fades in).
        label: Option<(String, Instant)>,
        epoch: Instant,
        menu: Option<Menu>,
        /// Menu buttons on screen: centre x, centre y, radius (physical px).
        menu_hits: Vec<(f64, f64, f64)>,
        /// The status bubble over her (working dots, "Reply", "Needs OK"): x, y, w, h. A
        /// click on it opens the chat.
        status_hit: Option<(f64, f64, f64, f64)>,
        /// It's being pressed (it dips a little, like her menu bubbles).
        status_pressed: bool,
        status_press_at: (i32, i32),
        /// The pointer is on it.
        status_hover: bool,
        /// Where Luna was drawn (x, y, w, h), for telling her apart from her menu.
        cat_box: (i32, i32, i32, i32),
        /// The mouse is being tracked for WM_MOUSELEAVE.
        tracking: bool,
        bubble_last: (i32, i32, isize),
        /// Which side of her the window she carries (her chat, a site's page) is on, if any:
        /// her menu comes out on the other side, so it never covers it.
        carried_above: Option<bool>,
        /// Orca's app icon (straight RGBA), loaded the first time the menu shows.
        orca_icon: Option<Option<Image>>,
        /// Icons of the apps in your own bubbles.
        app_icons: Vec<(std::path::PathBuf, Option<Image>)>,
        was_chat_open: bool,
        /// Saying goodbye since (and whether she has set off walking yet).
        leaving: Option<(Instant, bool)>,
        /// When her goodbye bed appeared.
        bed_since: Option<Instant>,
        /// The status pill shown and since when (for its fade-in).
        status_since: Option<(Status, Instant)>,
        /// What she says when you rest the pointer on her (kept for the whole hover).
        hover_line: Option<String>,
        /// Her bubbles already came out for this visit of the pointer (they don't pop
        /// back out until you leave her and come back).
        hover_menu_shown: bool,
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

    /// Luna's typeface (Manrope, SIL Open Font License; see fonts/Manrope-OFL.txt), made
    /// available to this process only (for the rare text Windows draws for her).
    static MANROPE: &[u8] = include_bytes!("../fonts/LunaManrope.ttf");
    fn load_fonts() {
        use windows_sys::Win32::Graphics::Gdi::AddFontMemResourceEx;
        let n = 0u32;
        unsafe { AddFontMemResourceEx(MANROPE.as_ptr() as *const _, MANROPE.len() as u32, std::ptr::null(), &n) };
    }

    /// A bubble's own icon (its site's, its app's, its kind's), redrawn in her line style:
    /// white marks on clear. The same in her menu and in Settings.
    pub fn glyph_of(b: &ShortcutBubble) -> Option<Image> {
        let (px, w, h) = match (&b.picture, &b.exe) {
            (Some(pic), _) => std::fs::read(pic).ok().and_then(|bytes| decode_rgba(&bytes))?,
            (None, Some(exe)) => app_icon(exe)?,
            _ => return None,
        };
        Some((themed_glyph(&px, w, h), w, h))
    }

    /// The icon Windows shows for a program, as straight RGBA (64 px).
    fn app_icon(exe: &std::path::Path) -> Option<Image> {
        use windows_sys::Win32::Graphics::Gdi::{GetDIBits, GetObjectW, BITMAP};
        use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};
        let path = wide(&exe.to_string_lossy());
        let mut buf = [0u16; 260];
        let n = path.len().min(259);
        buf[..n].copy_from_slice(&path[..n]);
        unsafe {
            let mut icon: HICON = std::ptr::null_mut();
            let is_shortcut = exe.extension().map(|x| x.eq_ignore_ascii_case("lnk") || x.eq_ignore_ascii_case("url")).unwrap_or(false);
            // a shortcut: the icon it names (without the arrow Windows draws over shortcuts)
            let own = if is_shortcut { crate::widgets::lnk_icon(exe) } else { None };
            if let Some((file, index)) = own.filter(|(f, _)| !f.extension().map(|x| x.eq_ignore_ascii_case("lnk")).unwrap_or(false)) {
                let w = wide(&file.to_string_lossy());
                let mut b2 = [0u16; 260];
                let n2 = w.len().min(259);
                b2[..n2].copy_from_slice(&w[..n2]);
                let got = PrivateExtractIconsW(b2.as_ptr(), index, 64, 64, &mut icon, std::ptr::null_mut(), 1, 0);
                if got == 0 || got == u32::MAX {
                    icon = std::ptr::null_mut();
                }
            }
            if !icon.is_null() {
                // got it from the shortcut's own icon file
            } else if is_shortcut {
                // a Start-menu app: ask the shell for the icon Explorer shows for it
                use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
                let mut info: SHFILEINFOW = std::mem::zeroed();
                let ok = SHGetFileInfoW(buf.as_ptr(), 0, &mut info, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
                if ok == 0 || info.hIcon.is_null() {
                    return None;
                }
                icon = info.hIcon;
            } else {
                let got = PrivateExtractIconsW(buf.as_ptr(), 0, 64, 64, &mut icon, std::ptr::null_mut(), 1, 0);
                if got == 0 || got == u32::MAX || icon.is_null() {
                    return None;
                }
            }
            let mut info: ICONINFO = std::mem::zeroed();
            let mut out = None;
            if GetIconInfo(icon, &mut info) != 0 && !info.hbmColor.is_null() {
                let mut bm: BITMAP = std::mem::zeroed();
                GetObjectW(info.hbmColor as HGDIOBJ, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut BITMAP as *mut _);
                let (w, h) = (bm.bmWidth.max(0) as usize, bm.bmHeight.max(0) as usize);
                if w > 0 && h > 0 {
                    let mut bi: BITMAPINFO = std::mem::zeroed();
                    bi.bmiHeader = BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w as i32,
                        biHeight: -(h as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..std::mem::zeroed()
                    };
                    let mut px = vec![0u32; w * h];
                    let dc = GetDC(std::ptr::null_mut());
                    let lines = GetDIBits(dc, info.hbmColor, 0, h as u32, px.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
                    ReleaseDC(std::ptr::null_mut(), dc);
                    if lines > 0 {
                        let has_alpha = px.iter().any(|p| p >> 24 != 0);
                        let rgba: Vec<[u8; 4]> = px
                            .iter()
                            .map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, if has_alpha { (p >> 24) as u8 } else { 255 }])
                            .collect();
                        out = Some((rgba, w, h));
                    }
                }
            }
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor as HGDIOBJ);
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask as HGDIOBJ);
            }
            DestroyIcon(icon);
            out
        }
    }

    /// Windows' app theme (Settings > Personalisation > Colours).
    fn theme_is_dark() -> bool {
        use winreg::enums::HKEY_CURRENT_USER;
        winreg::RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
            .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
            .map(|v| v == 0)
            .unwrap_or(false)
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
            self.dpi = self.screen_dpi();
            // Whole-number pixel scale keeps the art crisp. Medium: 3x at 100%, 4x at 125%,
            // 5x at 150-175%, 6x at 200% (Large gives the previous, bigger size).
            self.k = (3.4 * self.dpi * self.inputs.size.clamp(0.5, 2.0)).floor().clamp(2.0, 16.0) as i32;
            self.area = monitor_area(monitor_at(self.brain.pos.0, self.brain.pos.1));
            self.glyph_cache.clear();
            self.last_key = None;
        }

        /// The scale of everything drawn around her (bubbles, text, menu), tied to her own
        /// pixel size so they keep the same proportions to her on every screen.
        fn ui(&self) -> f64 {
            self.k as f64 / 3.0
        }

        /// The one display scale Luna sizes herself by: your main display's (125% = 1.25).
        /// The same on every screen, so she never changes size when she moves between them.
        fn screen_dpi(&self) -> f64 {
            let d = unsafe { GetDpiForSystem() };
            if d == 0 { 1.0 } else { d as f64 / 96.0 }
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
            // The pointer every frame (she watches it, and you can pet her); riding a window
            // needs its position every frame; everything else 5x a second.
            let mut pt = POINT { x: 0, y: 0 };
            self.cursor = (unsafe { GetCursorPos(&mut pt) } != 0).then_some((pt.x as f64, pt.y as f64));
            self.perch_now = self.brain.perched().and_then(|on| window_surface(on.id as HWND));
            if !force && now - self.last_env < Duration::from_millis(200) {
                return;
            }
            self.last_env = now;
            self.user_idle = user_idle_secs();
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
            // moved onto a screen with different scaling: re-size everything for it
            if (self.screen_dpi() - self.dpi).abs() > 0.01 && !self.dragging {
                self.refresh_metrics();
            }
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
                let dark = theme_is_dark();
                if dark != self.dark {
                    self.dark = dark;
                    self.last_key = None;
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
            let len = if self.leaving.is_some() { 0.7 } else { 0.3 };
            let t = ((now - t0).as_secs_f64() / len).min(1.0);
            from + (to - from) * smoothstep(t)
        }

        /// Carry the window she's carrying (her chat, a site's page) on her: every frame, not
        /// only when she's redrawn (its page may change side or size while she sits still).
        fn carry(&mut self, base_x: i32, base_y: i32, cw: i32, ch: i32) {
            let bh = self.shared.bubble_hwnd.load(Ordering::SeqCst);
            if bh == 0 {
                self.carried_above = None;
            } else {
                let (bw_, bh_, gap) = self.shared.bubble_size.lock().map(|s| *s).unwrap_or((0, 0, 0));
                if bw_ > 0 {
                    let a = self.area;
                    let (cat, work) = ((base_x, base_y, cw, ch), (a.x as i32, a.y as i32, a.w as i32, a.h as i32));
                    let (x, y, above) = if self.shared.chat_attached.load(Ordering::SeqCst) {
                        // her chat: on the side its page is laid out for, the bubble kept on screen
                        let (place, s) = (crate::util::chat_place(), crate::util::system_scale());
                        let up = place.up.unwrap_or_else(|| crate::util::chat_side(cat, work, s, None));
                        let (x, y, _, _) = crate::util::chat_spot(cat, work, s, (bw_ as f64, bh_ as f64), place.bubble_w, up);
                        (x, y, up)
                    } else {
                        crate::util::bubble_spot(cat, work, self.dpi, bw_ as f64, bh_ as f64)
                    };
                    self.carried_above = Some(above);
                    let y = if above { y - gap } else { y + gap };
                    if (x, y, bh) != self.bubble_last {
                        self.bubble_last = (x, y, bh);
                        unsafe {
                            SetWindowPos(bh as HWND, std::ptr::null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                        }
                    }
                }
            }
        }

        fn fading(&self, now: Instant) -> bool {
            now - self.fade_from.1 < Duration::from_millis(if self.leaving.is_some() { 720 } else { 320 })
        }

        /// Which side of her the menu's row goes on: the other side of her from her open chat
        /// (or a site's page), never over it, or either side of her when there's no room
        /// there; otherwise under her, or over her when there's no room under her.
        fn menu_side(&self, shown: usize) -> MenuSide {
            let (cx, cy, cw, ch) = self.cat_box;
            let (ui, a) = (self.ui(), self.area);
            let d = MENU_D * ui;
            let room_below = (cy + ch) as f64 + 10.0 * ui + d + 20.0 * ui <= a.y + a.h;
            let room_above = cy as f64 - 8.0 * ui - d - 20.0 * ui >= a.y;
            let (above, beside_her) = match self.carried_above.filter(|_| self.inputs.chat_open) {
                Some(true) => (false, !room_below),
                Some(false) => (true, !room_above),
                None => (!room_below, false),
            };
            let beside = beside_her.then(|| menu_left_count(shown, (cx as f64, cw as f64), (a.x, a.w), d, 10.0 * ui));
            MenuSide { above, beside }
        }

        fn open_menu(&mut self, now: Instant) {
            if self.menu.as_ref().map(|m| m.closing.is_none()).unwrap_or(false) {
                return;
            }
            if self.orca_icon.is_none() {
                let exe = self.shared.orca_exe.lock().ok().and_then(|o| o.clone());
                self.orca_icon = Some(exe.and_then(|e| app_icon(&e)));
            }
            let cb = self.cb.clone();
            std::thread::spawn(move || (cb.on_menu)(99));
            let extra = self.shared.shortcuts.lock().map(|s| s.clone()).unwrap_or_default();
            // your apps and sites show their own icons, drawn in her line style
            for e in &extra {
                for path in [&e.picture, &e.exe].into_iter().flatten() {
                    if !self.app_icons.iter().any(|(p, _)| p == path) {
                        self.app_icons.push((path.clone(), glyph_of(e)));
                    }
                }
            }
            let n = 3 + extra.len();
            let saved = self.shared.menu_order.lock().map(|o| o.clone()).unwrap_or_default();
            // bubbles you took out of her menu (Chat or Orca) don't come out
            let hidden = self.shared.hidden_bubbles.lock().map(|h| h.clone()).unwrap_or_default();
            let order: Vec<usize> = menu_order(&saved, n).into_iter().filter(|i| !hidden.contains(i)).collect();
            let mut slot = vec![0.0; n];
            for (place, &item) in order.iter().enumerate() {
                slot[item] = place as f64;
            }
            let side = self.menu_side(order.len());
            self.menu = Some(Menu {
                since: now,
                closing: None,
                hover: None,
                pressed: None,
                last_active: now,
                side,
                turning: None,
                hov: vec![0.0; n],
                extra,
                hov_at: now,
                settled: false,
                order,
                slot,
                places: vec![],
                drag: None,
                by_hover: false,
                away_since: None,
            });
            self.bubble = None; // she stops mid-sentence to listen
            self.last_key = None;
        }

        fn close_menu(&mut self, now: Instant) {
            if let Some(m) = self.menu.as_mut() {
                if m.closing.is_none() {
                    m.closing = Some(now);
                    self.last_key = None;
                }
            }
        }

        fn menu_open(&self) -> bool {
            self.menu.as_ref().map(|m| m.closing.is_none()).unwrap_or(false)
        }

        /// The pointer is around the menu, so its bubbles follow it every frame.
        fn pointer_near_menu(&self) -> bool {
            let mut pt = POINT { x: 0, y: 0 };
            unsafe { GetCursorPos(&mut pt) };
            self.menu_hits.iter().any(|(cx, cy, r)| (pt.x as f64 - cx).hypot(pt.y as f64 - cy) < r * 3.0)
        }

        /// Which menu button is at this screen point.
        fn on_status(&self, x: i32, y: i32) -> bool {
            let (x, y) = (x as f64, y as f64);
            let m = (3.0 * self.ui()).round();
            self.status_hit.map(|(bx, by, bw, bh)| x >= bx - m && x <= bx + bw + m && y >= by - m && y <= by + bh + m).unwrap_or(false)
        }

        fn menu_hit(&self, x: i32, y: i32) -> Option<usize> {
            if !self.menu_open() {
                return None;
            }
            self.menu_hits.iter().position(|(cx, cy, r)| (x as f64 - cx).hypot(y as f64 - cy) <= r + 2.0)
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
            if self.leaving.is_none() && self.shared.farewell_req.lock().map(|mut m| std::mem::replace(&mut *m, false)).unwrap_or(false) {
                // goodbye: a little hop as she says it, then she sets off
                self.leaving = Some((now, false));
                self.close_menu(now);
                self.brain.leaving = true;
                let _ = self.brain.hop(now);
                self.last_key = None;
            }
            if let Some(secs) = self.shared.frantic_req.lock().ok().and_then(|mut f| f.take()) {
                if secs > 0.0 {
                    self.brain.frantic(now, secs);
                } else {
                    self.brain.calm();
                }
            }
            if self.shared.hop_req.lock().map(|mut m| std::mem::replace(&mut *m, false)).unwrap_or(false) {
                let _ = self.brain.hop(now);
            }
            if self.shared.menu_req.lock().map(|mut m| std::mem::replace(&mut *m, false)).unwrap_or(false) {
                self.open_menu(now);
            }
            if self.inputs.chat_open && !self.was_chat_open {
                self.close_menu(now); // the chat just opened: the menu has done its job
                // and the chat says it all now: whatever she was saying fades away
                if let Some(b) = self.bubble.as_mut() {
                    b.until = b.until.min(now);
                }
            }
            self.was_chat_open = self.inputs.chat_open;
            if let Ok(sp) = self.shared.speech.lock() {
                if sp.seq != self.speech_seq {
                    self.speech_seq = sp.seq;
                    // never over her open chat (her goodbye as it closes is the one exception)
                    if !self.hidden && (!self.inputs.chat_open || self.leaving.is_some()) {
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
            if self.menu.is_some() {
                inputs.chat_open = true; // she stays put while her menu is out
            }
            // Rest the pointer on her and her bubbles come out (no click needed).
            if !self.brain.hovering {
                self.hover_menu_shown = false;
            }
            let rested = self.brain.hover_since.map(|t| now - t >= Duration::from_millis(250)).unwrap_or(false);
            // (her chat or a page being open too: she's always the way to everything)
            if self.menu.is_none() && rested && !self.hover_menu_shown && !self.dragging && self.pressed.is_none() && self.leaving.is_none() {
                self.hover_menu_shown = true;
                self.open_menu(now);
                if let Some(m) = self.menu.as_mut() {
                    m.by_hover = true;
                }
            }
            // ...and tuck away once the pointer has been off her and them for a moment (the
            // space between her and the row counts as hers, so moving down to one is fine)
            if self.menu.as_ref().map(|m| m.by_hover && m.closing.is_none() && m.drag.is_none()).unwrap_or(false) {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe { GetCursorPos(&mut pt) };
                let pad = 14.0 * self.ui();
                let (x, y, w, h) = self.cat_box;
                let (mut l, mut t, mut r, mut b) = (x as f64, y as f64, (x + w) as f64, (y + h) as f64);
                for (cx, cy, rad) in &self.menu_hits {
                    if *cx > -1e8 {
                        l = l.min(cx - rad);
                        t = t.min(cy - rad);
                        r = r.max(cx + rad);
                        b = b.max(cy + rad);
                    }
                }
                let near = (pt.x as f64) >= l - pad && (pt.x as f64) <= r + pad && (pt.y as f64) >= t - pad && (pt.y as f64) <= b + pad;
                let m = self.menu.as_mut().unwrap();
                if near {
                    m.away_since = None;
                } else if m.away_since.get_or_insert(now).elapsed() >= Duration::from_millis(450) {
                    self.close_menu(now);
                }
            }
            // The menu tucks away on its own: after a while untouched, or when you click elsewhere.
            if let Some(m) = &self.menu {
                if m.closing.is_none() {
                    let idle = now - m.last_active > Duration::from_secs(8);
                    let mut pt = POINT { x: 0, y: 0 };
                    unsafe { GetCursorPos(&mut pt) };
                    let mine = self.menu_hit(pt.x, pt.y).is_some() || {
                        let (x, y, w, h) = self.cat_box;
                        pt.x >= x && pt.x < x + w && pt.y >= y && pt.y < y + h
                    };
                    let clicked_elsewhere = !mine && unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 || (GetAsyncKeyState(VK_RBUTTON as i32) as u16 & 0x8000) != 0 };
                    if idle || clicked_elsewhere || self.dragging {
                        self.close_menu(now);
                    }
                } else if m.closing.map(|c| now - c > Duration::from_millis(200)).unwrap_or(false) {
                    self.menu = None;
                    self.menu_hits.clear();
                    if let Ok(mut m) = self.shared.menu_spots.lock() {
                        m.clear();
                    }
                    self.last_key = None;
                }
            }
            // Goodbye: she says it with a hop, her bed appears beside her, she trots over and
            // curls up in it, and a moment later everything fades out.
            if let Some((since, started)) = self.leaving {
                let t = (now - since).as_secs_f64();
                let bed_at = if self.reduced_motion { 0.0 } else { 0.45 };
                if t >= bed_at && !started {
                    self.brain.go_to_bed(now, &w, !self.reduced_motion);
                    self.bed_since = Some(now);
                    self.leaving = Some((since, true));
                }
                let asleep = self.brain.in_bed_since.map(|s| (now - s).as_secs_f64());
                let fade_now = asleep.map(|a| a >= if self.reduced_motion { 0.8 } else { 1.3 }).unwrap_or(false) || t > 5.0;
                if fade_now && !self.hidden {
                    self.hidden = true;
                    self.fade_from = (self.fade_value(now), now);
                }
                if self.hidden && now - self.fade_from.1 > Duration::from_millis(750) {
                    self.shared.gone.store(true, Ordering::SeqCst);
                }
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
            self.leaving.is_some() || self.bed_since.is_some()
                || self.fading(now)
                || !self.hidden
                && (self.dragging
                    || self.brain.animating(now)
                    || self.bubble.as_ref().map(|b| now - b.since < Duration::from_millis(700) || now > b.until).unwrap_or(false)
                    || self.label.as_ref().map(|(_, t)| now - *t < Duration::from_millis(600)).unwrap_or(false)
                    || self.status_since.map(|(_, t)| now - t < Duration::from_millis(350)).unwrap_or(false)
                    || self.menu.as_ref().map(|m| now - m.since < Duration::from_millis(700) || m.closing.is_some() || !m.settled || self.pointer_near_menu()).unwrap_or(false))
        }

        fn next_wait(&self, now: Instant) -> Duration {
            if self.hidden {
                return Duration::from_millis(1000);
            }
            let mut d = self.brain.next_event(now, &self.inputs).min(Duration::from_millis(250));
            if let Some(b) = &self.bubble {
                d = d.min(b.until.saturating_duration_since(now).max(Duration::from_millis(15)));
            }
            // the working dots breathe smoothly (25 fps is plenty for that, and cheap)
            if self.bubble.is_none() && matches!(self.brain.status(&self.inputs), Some(Status::Dots)) {
                d = d.min(Duration::from_millis(40));
            }
            // while the menu is out, follow the pointer at full frame rate
            if self.menu.is_some() {
                d = d.min(Duration::from_millis(16));
            }
            // the hover hint appears after a short rest of the pointer
            if self.brain.hovering && self.label.is_none() {
                d = d.min(Duration::from_millis(60));
            }
            d
        }

        fn frame(&self, id: AnimId, index: usize) -> Option<&(Vec<[u8; 4]>, usize, usize)> {
            self.frames.iter().find(|(a, _)| *a == id).and_then(|(_, f)| f.get(index.min(f.len().saturating_sub(1))))
        }

        /// Her words as a coverage mask (the last few are cached). Short text is centred on
        /// one line; longer text wraps, left-aligned.
        fn glyphs(&mut self, text: &str, size: f64, weight: i32) -> Option<(Vec<u8>, i32, i32)> {
            // Luna draws her own words (same result on every PC, and tested); Windows only
            // steps in for characters her typeface doesn't have
            let own = crate::text::covers(text);
            let key_px = (size * self.ui() * 100.0).round() as i32 * 1000 + if own { 1 } else { weight };
            if let Some((_, _, m, w, h)) = self.glyph_cache.iter().find(|(t, k, ..)| t == text && *k == key_px) {
                return Some((m.clone(), *w, *h));
            }
            let out = if own {
                crate::text::render(text, size * self.ui(), 230.0 * self.ui()).map(|m| (m.cov, m.w, m.h))
            } else {
                self.gdi_glyphs(text, size, weight)
            };
            if let Some((m, w, h)) = &out {
                if self.glyph_cache.len() >= 10 {
                    self.glyph_cache.remove(0);
                }
                self.glyph_cache.push((text.to_string(), key_px, m.clone(), *w, *h));
            }
            out
        }

        /// The same with Windows' text, in the first of these faces that's installed.
        fn gdi_glyphs(&self, text: &str, size: f64, weight: i32) -> Option<(Vec<u8>, i32, i32)> {
            let faces = ["Luna Manrope", "Segoe UI Variable Text", "Segoe UI"];
            let dpi = self.ui();
            let wtext: Vec<u16> = text.encode_utf16().collect();
            unsafe {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let mut lf: LOGFONTW = std::mem::zeroed();
                // drawn at 3x and scaled down: smooth, even letter shapes at any size
                const SS: i32 = 3;
                lf.lfHeight = -((size * dpi * SS as f64).round() as i32);
                lf.lfWeight = weight;
                lf.lfQuality = 4; // ANTIALIASED_QUALITY: grayscale edges suit a transparent window
                // Windows quietly substitutes missing fonts, so check what we actually got.
                let mut font = std::ptr::null_mut();
                let mut old_font = std::ptr::null_mut();
                for (n, f) in faces.iter().enumerate() {
                    let face = wide(f);
                    // Luna's own fonts carry their weight in their name
                    lf.lfWeight = if f.starts_with("Luna ") { 400 } else { weight };
                    lf.lfFaceName = [0; 32];
                    let len = face.len().min(31);
                    lf.lfFaceName[..len].copy_from_slice(&face[..len]);
                    let candidate = CreateFontIndirectW(&lf);
                    if candidate.is_null() {
                        continue;
                    }
                    let prev = SelectObject(dc, candidate as HGDIOBJ);
                    let mut got = [0u16; 32];
                    let n_got = GetTextFaceW(dc, 32, got.as_mut_ptr()).max(0) as usize;
                    let got = String::from_utf16_lossy(&got[..n_got.min(32)]).trim_end_matches('\0').to_lowercase();
                    if got == f.to_lowercase() || n == faces.len() - 1 {
                        font = candidate;
                        old_font = prev;
                        break;
                    }
                    SelectObject(dc, prev);
                    DeleteObject(candidate as HGDIOBJ);
                }
                if font.is_null() {
                    DeleteDC(dc);
                    return None;
                }
                let max_w = (230.0 * dpi) as i32 * SS;
                let mut one = RECT { left: 0, top: 0, right: 10_000, bottom: 0 };
                DrawTextW(dc, wtext.as_ptr(), wtext.len() as i32, &mut one, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
                let wraps = one.right - one.left > max_w;
                let flags = if wraps { DT_WORDBREAK | DT_NOPREFIX | DT_LEFT } else { DT_SINGLELINE | DT_NOPREFIX | DT_CENTER };
                let mut r = RECT { left: 0, top: 0, right: if wraps { max_w } else { one.right }, bottom: 0 };
                DrawTextW(dc, wtext.as_ptr(), wtext.len() as i32, &mut r, DT_CALCRECT | flags);
                let (tw, th) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
                let (bmp, bits) = dib32(dc, tw, th);
                let mut out = None;
                if !bmp.is_null() && !bits.is_null() {
                    let old = SelectObject(dc, bmp as HGDIOBJ);
                    std::slice::from_raw_parts_mut(bits as *mut u32, (tw * th) as usize).fill(0);
                    SetBkMode(dc, TRANSPARENT as i32);
                    SetTextColor(dc, 0x00FF_FFFF);
                    let mut r2 = RECT { left: 0, top: 0, right: tw, bottom: th };
                    DrawTextW(dc, wtext.as_ptr(), wtext.len() as i32, &mut r2, flags);
                    let px = std::slice::from_raw_parts(bits as *const u32, (tw * th) as usize);
                    let full: Vec<u8> = px.iter().map(|p| ((p >> 16) & 0xff).max((p >> 8) & 0xff).max(p & 0xff) as u8).collect();
                    // Windows' line box has empty room above the letters (for accents), which
                    // made words sit high in their bubbles. Keep just cap-top to descender, from
                    // the font's own metrics: every line the same height, optically centred.
                    let mut tm: TEXTMETRICW = std::mem::zeroed();
                    GetTextMetricsW(dc, &mut tm);
                    let line_h = tm.tmHeight.max(1);
                    let em = (tm.tmHeight - tm.tmInternalLeading).max(1) as f64;
                    let top = ((tm.tmAscent as f64 - 0.80 * em).floor() as i32).clamp(0, line_h - 1);
                    let bot = ((tm.tmAscent as f64 + 0.27 * em).ceil() as i32).clamp(top + 1, line_h);
                    let lines = ((th as f64 / line_h as f64).round() as i32).max(1);
                    let y1 = ((lines - 1) * line_h + bot).min(th);
                    let th = (y1 - top).max(1);
                    let big: Vec<u8> = full[(top * tw) as usize..(y1 * tw) as usize].to_vec();
                    // box-filter down to the real size
                    let (ow, oh) = ((tw + SS - 1) / SS, (th + SS - 1) / SS);
                    let mut cov = vec![0u8; (ow * oh) as usize];
                    for y in 0..oh {
                        for x in 0..ow {
                            let mut sum = 0u32;
                            for sy in 0..SS {
                                for sx in 0..SS {
                                    let (bx, by) = (x * SS + sx, y * SS + sy);
                                    if bx < tw && by < th {
                                        sum += big[(by * tw + bx) as usize] as u32;
                                    }
                                }
                            }
                            cov[(y * ow + x) as usize] = (sum / (SS * SS) as u32) as u8;
                        }
                    }
                    out = Some((cov, ow, oh));
                    SelectObject(dc, old);
                    DeleteObject(bmp as HGDIOBJ);
                }
                SelectObject(dc, old_font);
                DeleteObject(font as HGDIOBJ);
                DeleteDC(dc);
                out
            }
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
                let (bmp, bits) = dib32(dc, w, h);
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
            let (cw, ch) = (SPRITE_W as i32 * k, SPRITE_H as i32 * k);
            // where she stands; her hops, squishes and wiggles are drawn on top of this, so
            // the things attached to her (words, chat) stay still while she moves
            let base_x = self.brain.pos.0.round() as i32;
            let cx = base_x + view.dx;
            let base_y = self.brain.pos.1.round() as i32;
            let cy = base_y + view.dy;

            // What appears above her head: something she says, a hover hint, or her status.
            let dpi = self.ui();
            let status = view.status.map(|(st, _)| st);
            // pointing at her status bubble: it says what it's about (a reply: its gist)
            let on_status = self.status_hover && status.is_some();
            // (never over her open chat)
            let hover_ok = self.brain.hovering && !self.dragging && self.menu.is_none() && !self.inputs.chat_open && self.brain.hover_since.map(|t| now - t > Duration::from_millis(350)).unwrap_or(false);
            let agent = self.shared.agent.lock().map(|a| a.clone()).unwrap_or_default();
            let agent = if agent.is_empty() { "your agent".to_string() } else { agent };
            enum Over {
                // `rise`: whole pixels it still has to travel as it appears (never scaled, so
                // the words are drawn pixel-exact in every frame: no shimmer). One voice:
                // hover lines look exactly like everything else she says.
                Words { text: String, rise: f64, opacity: f64 },
                Dots,
                Pill { status: Status, text: &'static str },
            }
            let over = if let Some(b) = &self.bubble {
                let t = (now - b.since).as_secs_f64();
                let e = if now > b.until { smoothstep((now - b.until).as_secs_f64() / 0.22) } else { 0.0 };
                let (rise, fade_in) = if self.reduced_motion { (0.0, 1.0) } else { ((1.0 - settle(t, 0.3)) * 6.0 * dpi + e * 3.0 * dpi, smoothstep(t / 0.16)) };
                Some(Over::Words { text: b.text.clone(), rise: rise.round(), opacity: fade_in * (1.0 - e) })
            } else if hover_ok || (on_status && self.menu.is_none()) {
                let text = match status {
                    Some(Status::Dots) => format!("{agent} is working on it…"),
                    // what it said, so you know whether to open it now
                    Some(Status::Alert) => match self.shared.reply.lock().ok().and_then(|r| r.clone()) {
                        Some(gist) => format!("{agent}: {gist}"),
                        None => format!("{agent} replied · click me"),
                    },
                    Some(Status::Ask) => format!("{agent} needs your OK"),
                    Some(Status::Due) => self.shared.due.lock().ok().and_then(|d| d.clone()).unwrap_or_else(|| "Something's due".into()),
                    None => {
                        // something of her own, picked once per visit of the pointer
                        if self.hover_line.is_none() {
                            let lines = self.shared.hover_lines.lock().map(|l| l.clone()).unwrap_or_default();
                            let pick = if lines.is_empty() {
                                "Mrrp?".to_string()
                            } else {
                                let n = ((now - self.epoch).as_nanos() as usize / 7919) % lines.len();
                                lines[n].clone()
                            };
                            self.hover_line = Some(pick);
                        }
                        self.hover_line.clone().unwrap_or_default()
                    }
                };
                if self.label.as_ref().map(|(t, _)| t != &text).unwrap_or(true) {
                    self.label = Some((text.clone(), now));
                }
                let t = self.label.as_ref().map(|(_, since)| (now - *since).as_secs_f64()).unwrap_or(1.0);
                let (rise, opacity) = if self.reduced_motion { (0.0, 1.0) } else { ((1.0 - settle(t, 0.26)) * 4.0 * dpi, smoothstep(t / 0.14)) };
                Some(Over::Words { text, rise: rise.round(), opacity })
            } else if self.menu.is_some() {
                self.label = None;
                self.hover_line = None;
                None
            } else {
                self.label = None;
                self.hover_line = None;
                match status {
                    Some(Status::Dots) => Some(Over::Dots),
                    Some(Status::Alert) => Some(Over::Pill { status: Status::Alert, text: "Reply" }),
                    Some(Status::Ask) => Some(Over::Pill { status: Status::Ask, text: "Needs OK" }),
                    Some(Status::Due) => Some(Over::Pill { status: Status::Due, text: "Due" }),
                    None => None,
                }
            };
            // when the status shown changed (it fades in)
            let shown_status = match &over {
                Some(Over::Dots) => Some(Status::Dots),
                Some(Over::Pill { status, .. }) => Some(*status),
                _ => None,
            };
            if shown_status != self.status_since.map(|(s, _)| s) {
                self.status_since = shown_status.map(|s| (s, now));
            }
            let phase = (now - self.epoch).as_secs_f64();
            let sig = match &over {
                Some(Over::Words { text, rise, opacity }) => {
                    format!("{text}|{rise}|{}", (opacity * 255.0) as i32)
                }
                Some(Over::Dots) => format!("dots|{}", (phase * 25.0) as i64),
                Some(Over::Pill { text, .. }) => text.to_string(),
                None => String::new(),
            };
            // the row's side follows her chat opening or closing: it turns round her to it
            if let Some(shown) = self.menu.as_ref().filter(|m| m.closing.is_none() && m.drag.is_none()).map(|m| m.order.len()) {
                let want = self.menu_side(shown);
                if let Some(m) = self.menu.as_mut().filter(|m| m.side != want) {
                    m.turning = Some((m.side, now));
                    m.side = want;
                }
            }
            let menu_sig = self.menu.as_ref().map(|m| {
                format!(
                    "{}|{:?}|{:?}|{:?}|{}",
                    ((now - m.since).as_secs_f64() * 120.0).min(200.0) as i32,
                    m.closing.map(|c| ((now - c).as_secs_f64() * 120.0) as i32),
                    m.hover.map(|(i, t)| (i, ((now - t).as_secs_f64() * 120.0).min(80.0) as i32)),
                    (m.pressed, m.hov.iter().chain(&m.slot).map(|h| (h * 200.0) as i32).collect::<Vec<_>>(), m.drag.as_ref().map(|g| (g.at.0 as i32, g.at.1 as i32)), m.side, m.turning.map(|(_, t)| ((now - t).as_secs_f64() * 120.0) as i32)),
                    self.inputs.unread as u8 + 2 * self.inputs.waiting as u8
                )
            });
            // a status pill fading in changes every frame for a moment
            let status_fade = self.status_since.map(|(_, t)| ((now - t).as_secs_f64() * 60.0).min(30.0) as i32).unwrap_or(30);
            let key = (view.clone(), format!("{sig}|{status_fade}|{}|{}|{menu_sig:?}", self.dark, self.status_pressed), cx, cy);
            self.carry(base_x, base_y, cw, ch);
            if self.last_key.as_ref() == Some(&key) {
                return;
            }
            let theme = BubbleTheme::new(self.dark);

            // where the tail points: the middle of her, not her head, so turning to look
            // around doesn't make her words jump from side to side
            let head_x = (base_x + cw / 2) as f64;
            // content: text mask and padding, or the dots
            let mut text_mask = None;
            let (cw_, ch_, pad_x, pad_y) = match &over {
                Some(Over::Words { text, .. }) => {
                    text_mask = self.glyphs(text, 13.0, 400);
                    let (w_, h_) = text_mask.as_ref().map(|g| (g.1, g.2)).unwrap_or((1, 1));
                    (w_ as f64, h_ as f64, 12.0 * dpi, 7.0 * dpi)
                }
                Some(Over::Pill { text, .. }) => {
                    text_mask = self.glyphs(text, 13.0, 400);
                    let (w_, h_) = text_mask.as_ref().map(|g| (g.1, g.2)).unwrap_or((1, 1));
                    // room for the coloured dot in front of the word
                    (w_ as f64 + 12.0 * dpi, h_ as f64, 11.0 * dpi, 7.0 * dpi)
                }
                // exactly as tall as a line of her words, so every bubble she shows matches
                Some(Over::Dots) => (24.0 * dpi, self.glyphs("Mrrp", 13.0, 400).map(|g| g.2 as f64).unwrap_or(14.0 * dpi), 11.0 * dpi, 7.0 * dpi),
                None => (0.0, 0.0, 0.0, 0.0),
            };
            // padding on whole pixels: with whole-pixel text, the words sit exactly centred
            let (pad_x, pad_y) = (pad_x.round(), pad_y.round());
            let shape = over.as_ref().map(|o| {
                let (rise, opacity) = match o {
                    Over::Words { rise, opacity, .. } => (*rise, *opacity),
                    // the status pill/dots: a quick fade and two-pixel rise when it changes
                    _ => {
                        let age = self.status_since.map(|(_, t)| (now - t).as_secs_f64()).unwrap_or(1.0);
                        if self.reduced_motion { (0.0, 1.0) } else { (((1.0 - settle(age, 0.22)) * 2.0 * dpi).round(), smoothstep(age / 0.14)) }
                    }
                };
                // pressed, the status bubble dips a pixel toward her (whole pixels: crisp)
                let press = if self.status_pressed && !matches!(o, Over::Words { .. }) { dpi.round().max(1.0) } else { 0.0 };
                let mut sh = speech_bubble((cw_, ch_), (pad_x, pad_y), head_x, base_y as f64, ch as f64, self.area, dpi, 1.0, opacity);
                // it rises toward its place from Luna's side (from below if it's above her)
                let toward = if sh.tip.1 < sh.y { -1.0 } else { 1.0 };
                sh.y += toward * (rise - press);
                sh.tip.1 += toward * (rise - press);
                sh
            });
            self.status_hit = match (&over, &shape) {
                (Some(Over::Dots | Over::Pill { .. }), Some(sh)) => Some((sh.x, sh.y, sh.w, sh.h)),
                // her words while something waits for you ("Pi replied…", or its gist while you
                // point at it) are that status too: clicking them opens the chat, never her menu
                (Some(Over::Words { .. }), Some(sh)) if on_status || status.is_some() => Some((sh.x, sh.y, sh.w, sh.h)),
                _ => None,
            };

            // the menu: three round bubbles in a row under her (or over her near the bottom)
            struct Btn {
                cx: f64,
                cy: f64,
                r: f64,
                scale: f64,
                opacity: f64,
                hov: f64,
            }
            let mut btns: Vec<Btn> = Vec::new();
            // ease each bubble's hover toward how close the pointer is to it
            let hits = self.menu_hits.clone();
            if let Some(m) = self.menu.as_mut() {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe { GetCursorPos(&mut pt) };
                let dt = (now - m.hov_at).as_secs_f64().min(0.05);
                m.hov_at = now;
                let k = 1.0 - (-dt * 22.0).exp();
                let mut settled = true;
                for i in 0..m.hov.len() {
                    let target = match (hits.get(i), m.closing) {
                        (Some(&(cx_, cy_, r)), None) => {
                            let d = ((pt.x as f64 - cx_).hypot(pt.y as f64 - cy_) - r * 0.55).max(0.0);
                            (-(d / (r * 1.2)).powi(2)).exp()
                        }
                        _ => 0.0,
                    };
                    let dragged = m.drag.as_ref().map(|d| d.active && d.item == i).unwrap_or(false);
                    let target = if self.reduced_motion || dragged || m.drag.as_ref().map(|d| d.active).unwrap_or(false) { 0.0 } else { target };
                    m.hov[i] += (target - m.hov[i]) * k;
                    if (target - m.hov[i]).abs() > 0.004 {
                        settled = false;
                    }
                    // slide toward its place in the row (the others make room for a held one)
                    let place = m.order.iter().position(|&x| x == i).unwrap_or(i) as f64;
                    let ks = if self.reduced_motion { 1.0 } else { 1.0 - (-dt * 18.0).exp() };
                    m.slot[i] += (place - m.slot[i]) * ks;
                    if (place - m.slot[i]).abs() > 0.002 {
                        settled = false;
                    } else {
                        m.slot[i] = place;
                    }
                }
                if m.drag.as_ref().map(|d| d.active).unwrap_or(false) {
                    settled = false;
                }
                m.settled = settled;
            }
            let reduced = self.reduced_motion;
            if let Some(m) = self.menu.as_mut() {
                let d = MENU_D * dpi;
                let gap = 10.0 * dpi;
                let a = self.area;
                let n = m.hov.len();
                // the row is as long as the bubbles that are shown
                let shown = m.order.len().max(1);
                let half = (shown as f64 - 1.0) / 2.0 * (d + gap) + d / 2.0;
                let mid = (cx as f64 + cw as f64 / 2.0).clamp(a.x + half + 8.0 * dpi, (a.x + a.w - half - 8.0 * dpi).max(a.x));
                let c = (shown as f64 - 1.0) / 2.0;
                m.places = (0..shown)
                    .map(|p| match m.side.beside {
                        Some(left) => beside_x(p as f64, left, (cx as f64, cw as f64), d, gap),
                        None => mid + (p as f64 - c) * (d + gap),
                    })
                    .collect();
                // where place `s` is with the row on `side`: under or over her in a gentle arc
                // (the middle bubbles a little further out), or either side of her, level
                let home_on = |side: MenuSide, s: f64| {
                    let u_ = if c > 0.0 { (s - c) / c } else { 0.0 };
                    let out = 7.0 * dpi * (1.0 - u_ * u_).max(0.0);
                    let row_y = if side.above { cy as f64 - 8.0 * dpi - d / 2.0 } else { (cy + ch) as f64 + 8.0 * dpi + d / 2.0 };
                    match side.beside {
                        Some(left) => (beside_x(s, left, (cx as f64, cw as f64), d, gap), cy as f64 + ch as f64 * 0.55),
                        None => (mid + (s - c) * (d + gap), row_y + if side.above { -out } else { out }),
                    }
                };
                let origin = (cx as f64 + cw as f64 / 2.0, cy as f64 + ch as f64 / 2.0);
                if m.turning.is_some_and(|(_, t)| reduced || (now - t).as_secs_f64() > TURN_LEN + TURN_STAGGER * shown as f64) {
                    m.turning = None;
                }
                for i in 0..n {
                    // its place in the row (sliding, if the row is being rearranged)
                    let s = m.slot[i];
                    let Some(place) = m.order.iter().position(|&x| x == i) else {
                        // not in her menu: nowhere, so it can't be seen or clicked
                        btns.push(Btn { cx: -1e9, cy: -1e9, r: 0.0, scale: 0.0, opacity: 0.0, hov: 0.0 });
                        continue;
                    };
                    let mut home = home_on(m.side, s);
                    // turning to her other side: round her, one after another
                    if let Some((from, since)) = m.turning {
                        let t = ((now - since).as_secs_f64() - place as f64 * TURN_STAGGER) / TURN_LEN;
                        home = orbit(home_on(from, s), home, origin, smoothstep(t.clamp(0.0, 1.0)));
                    }
                    // pop out of her one after another (left to right), tuck back in reverse
                    let (mut p, mut op) = if reduced {
                        (1.0, 1.0)
                    } else {
                        let t = (now - m.since).as_secs_f64() - place as f64 * 0.03;
                        (settle(t, 0.3), smoothstep(t / 0.1))
                    };
                    if let Some(c) = m.closing {
                        let t = ((now - c).as_secs_f64() - (shown - 1 - place) as f64 * 0.025) / 0.13;
                        let e = smoothstep(t);
                        p *= 1.0 - 0.35 * e;
                        op *= 1.0 - e;
                    }
                    let mut scale = 0.4 + 0.6 * p;
                    // swell toward the pointer, Dock-style, eased (see `hov` above)
                    let h = m.hov[i];
                    scale *= 1.0 + 0.12 * h;
                    let held = m.drag.as_ref().filter(|g| g.active && g.item == i);
                    if m.pressed == Some(i) && held.is_none() {
                        scale *= 0.92;
                    }
                    let k_in = 0.25 + 0.75 * p; // slides out from her centre
                    let mut c = (origin.0 + (home.0 - origin.0) * k_in, origin.1 + (home.1 - origin.1) * k_in - 3.0 * dpi * h);
                    let mut lift = h;
                    if let Some(g) = held {
                        // held: it follows the pointer, a little larger and lifted
                        c = (g.at.0 + g.grab.0, g.at.1 + g.grab.1);
                        scale *= 1.12;
                        lift = 1.0;
                    }
                    btns.push(Btn { cx: c.0, cy: c.1, r: d / 2.0, scale, opacity: op.clamp(0.0, 1.0), hov: lift });
                }
            }
            self.menu_hits = btns.iter().map(|b| (b.cx, b.cy, b.r * b.scale)).collect();
            if let Ok(mut m) = self.shared.menu_spots.lock() {
                if *m != self.menu_hits {
                    m.clone_from(&self.menu_hits);
                }
            }

            // window bounds: Luna, plus the bubble and room for its shadow
            let u = (k / 2).max(1);
            let headroom = 12 * u;
            let mut left = cx - 6 * u;
            let mut top = cy - headroom;
            let mut right = cx + cw + 6 * u;
            let mut bottom = cy + ch + 2 * u;
            if let Some(b) = self.brain.bed {
                left = left.min(b.0.round() as i32 - 3 * k);
                right = right.max(b.0.round() as i32 + cw + 3 * k);
                bottom = bottom.max(b.1.round() as i32 + ch + 3 * k);
            }
            if !btns.is_empty() {
                let m = 16.0 * dpi;
                let label_room = 34.0 * dpi;
                for b in &btns {
                    let r = b.r * 1.1;
                    left = left.min((b.cx - r - m - 30.0 * dpi).floor() as i32);
                    right = right.max((b.cx + r + m + 30.0 * dpi).ceil() as i32);
                    top = top.min((b.cy - r - m - label_room).floor() as i32);
                    bottom = bottom.max((b.cy + r + m + label_room).ceil() as i32);
                }
            }
            if let Some(sh) = &shape {
                let m = 14.0 * dpi;
                left = left.min((sh.x - m).floor() as i32);
                right = right.max((sh.x + sh.w + m).ceil() as i32);
                top = top.min((sh.y - m).floor() as i32);
                bottom = bottom.max((sh.y + sh.h + m).ceil() as i32);
            }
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
            // her goodbye bed: it pops up with a little settle, behind and in front of her
            let bed = self.brain.bed.zip(self.bed_since).map(|(b, since)| {
                let t = (now - since).as_secs_f64();
                let a = if self.reduced_motion { 1.0 } else { smoothstep(t / 0.25) };
                let lift = if self.reduced_motion { 0 } else { ((1.0 - settle(t, 0.3)) * 3.0 * k as f64).round() as i32 };
                ((b.0.round() as i32 - left) - 2 * k, (b.1.round() as i32 - top) + 10 * k + lift, (a * 255.0) as u8)
            });
            if let Some((bx, by, a)) = bed {
                cv.pattern(&BED_BACK, bx, by, k, BED_RIM, a);
                cv.pattern(&BED_CUSHION, bx, by + k, k, BED_INSIDE, a);
            }
            if let Some((sp, sw, sh)) = self.frame(view.anim, view.index) {
                cv.sprite(sp, *sw, *sh, ox, oy, k, view.left, 255);
            }
            if let Some((bx, by, a)) = bed {
                cv.pattern(&BED_FRONT, bx, by + 2 * k, k, BED_RIM, a);
                cv.pattern(&BED_FRONT_LIGHT, bx, by + 2 * k, k, BED_RIM_LIGHT, a);
                cv.pattern(&BED_FRONT_SHADE, bx, by + 2 * k, k, BED_SHADE, a);
            }
            for (p, z) in view.zzz.iter().enumerate() {
                let z = *z as f64 / 1000.0;
                let a = if z < 0.2 { z / 0.2 } else { 1.0 - (z - 0.2) / 0.8 };
                let zx = ox + (if view.left { 4 } else { 14 }) * k + (z * 6.0 * u as f64) as i32 + p as i32 * u;
                let zy = oy + 2 * k - (z * 10.0 * u as f64) as i32;
                let glyph: &[&str] = if p == 2 { &Z_GLYPH_FULL } else { &Z_GLYPH };
                cv.pattern(glyph, zx, zy, (u / 2).max(1), ZZZ, (a.clamp(0.0, 1.0) * 230.0) as u8);
            }
            let something_above = shape.is_some();
            for (fx, rise, a) in &view.hearts {
                let (hx, hy) = if something_above {
                    // beside her, so they don't float into the bubble above her head
                    let side = if view.left { 0.06 } else { 0.78 };
                    (ox + ((side + *fx as f64 / 1000.0 * 0.16) * cw as f64) as i32, oy + ch / 3 - (*rise as f64 / 1000.0 * 6.0 * u as f64) as i32)
                } else {
                    (ox + (*fx as f64 / 1000.0 * cw as f64) as i32, oy + 2 * k - (*rise as f64 / 1000.0 * 10.0 * u as f64) as i32)
                };
                cv.pattern(&HEART, hx, hy, (u / 2).max(1), PINK, *a);
            }

            // the bubble, in canvas coordinates
            if let (Some(mut sh), Some(o)) = (shape, over) {
                let (dx, dy) = (left as f64, top as f64);
                sh.x -= dx;
                sh.y -= dy;
                sh.tip = (sh.tip.0 - dx, sh.tip.1 - dy);
                sh.paint(&mut cv, &theme);
                let (tx, ty) = (sh.x + pad_x, sh.y + pad_y);
                match o {
                    Over::Words { .. } => {
                        if let Some((cov, tw, th)) = &text_mask {
                            paint_text(&mut cv, &sh, cov, *tw, *th, tx, ty, theme.ink, !self.dark);
                        }
                    }
                    // monochrome, like everything of hers: the dot is the same ink as the words
                    Over::Pill { .. } => {
                        let (dxc, dyc) = sh.map(tx + 3.5 * dpi, sh.y + sh.h / 2.0);
                        paint_dot(&mut cv, dxc, dyc, 3.5 * dpi, theme.ink, 1.0);
                        if let Some((cov, tw, th)) = &text_mask {
                            paint_text(&mut cv, &sh, cov, *tw, *th, tx + 12.0 * dpi, ty, theme.ink, !self.dark);
                        }
                    }
                    Over::Dots => {
                        // three dots breathing in sequence
                        for i in 0..3 {
                            let wave = 0.5 + 0.5 * (std::f64::consts::TAU * (phase / 1.2) - i as f64 * 0.9).sin();
                            let r = 2.6 * dpi * (0.85 + 0.15 * wave);
                            let (px, py) = (tx + 4.0 * dpi + i as f64 * 8.0 * dpi, sh.y + sh.h / 2.0);
                            paint_dot(&mut cv, px, py, r, theme.muted, 0.35 + 0.65 * wave);
                        }
                    }
                }
            }

            // the menu bubbles: glass circles with an icon, a badge on Chat when there's news
            if !btns.is_empty() {
                let (dx, dy) = (left as f64, top as f64);
                let theme = BubbleTheme::new(self.dark);
                // a held bubble is drawn over the others
                let held = self.menu.as_ref().and_then(|m| m.drag.as_ref().filter(|g| g.active).map(|g| g.item));
                for i in (0..btns.len()).filter(|&i| Some(i) != held).chain(held) {
                    let b = &btns[i];
                    if b.opacity <= 0.01 {
                        continue;
                    }
                    let r = b.r;
                    let mut sh = BubbleShape {
                        lift: 0.0,
                        x: b.cx - dx - r,
                        y: b.cy - dy - r,
                        w: 2.0 * r,
                        h: 2.0 * r,
                        r,
                        tip: (b.cx - dx, b.cy - dy),
                        tail_w: 0.0,
                        scale: b.scale,
                        opacity: b.opacity,
                        dpi,
                    };
                    sh.lift = b.hov;
                    sh.paint(&mut cv, &theme);
                    let extra = self.menu.as_ref().and_then(|m| m.extra.get(i.wrapping_sub(3))).cloned();
                    let icon = match i {
                        0 => Icon::Chat,
                        1 => Icon::Orca,
                        2 => Icon::Settings,
                        _ => extra.as_ref().map(|e| e.icon).unwrap_or(Icon::Open),
                    };
                    let own = |p: &std::path::PathBuf| self.app_icons.iter().find(|(x, _)| x == p).and_then(|(_, i)| i.as_ref());
                    let image = match (&icon, &extra) {
                        // Orca's own app icon, straight from your Orca install
                        (Icon::Orca, _) => self.orca_icon.as_ref().and_then(|o| o.as_ref()),
                        (_, Some(e)) => e.picture.as_ref().and_then(own).or_else(|| e.exe.as_ref().and_then(own)),
                        _ => None,
                    };
                    let color = theme.ink;
                    match image {
                        Some(im) => paint_image(&mut cv, im, b.cx - dx, b.cy - dy, 18.0 * dpi * b.scale, b.opacity),
                        None => paint_icon(&mut cv, icon, b.cx - dx, b.cy - dy, 0.74 * dpi * b.scale, color, b.opacity),
                    }
                    if i == 0 && (self.inputs.unread || self.inputs.waiting) {
                        let col = theme.ink;
                        let (bx, by) = sh.map(sh.x + 1.72 * r, sh.y + 0.28 * r);
                        paint_dot(&mut cv, bx, by, 3.7 * dpi * b.scale, theme.surface, b.opacity);
                        paint_dot(&mut cv, bx, by, 2.8 * dpi * b.scale, col, b.opacity);
                    }
                }
            }
            self.cat_box = (cx, cy, cw, ch);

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
                *r = CatRect { x: base_x, y: base_y, w: cw, h: ch, work: (a.x as i32, a.y as i32, a.w as i32, a.h as i32), scale: self.dpi };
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
                    if let Some(i) = s.menu_hit(pt.x, pt.y) {
                        // pressing a menu bubble, not Luna: a click, or held and moved, a drag
                        // to rearrange the row
                        let centre = s.menu_hits.get(i).map(|h| (h.0, h.1)).unwrap_or((pt.x as f64, pt.y as f64));
                        if let Some(m) = s.menu.as_mut() {
                            m.pressed = Some(i);
                            m.last_active = now;
                            let at = (pt.x as f64, pt.y as f64);
                            m.drag = Some(MenuDrag { item: i, from: (pt.x, pt.y), at, grab: (centre.0 - at.0, centre.1 - at.1), active: false });
                        }
                        return;
                    }
                    if s.on_status(pt.x, pt.y) {
                        s.status_pressed = true;
                        s.status_press_at = (pt.x, pt.y);
                        s.last_key = None;
                        return;
                    }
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
                    if let Some(m) = s.menu.as_mut() {
                        if let Some(g) = m.drag.as_mut() {
                            g.at = (pt.x as f64, pt.y as f64);
                            if !g.active && ((pt.x - g.from.0) as f64).hypot((pt.y - g.from.1) as f64) >= 6.0 {
                                g.active = true;
                                m.hover = None;
                            }
                            if g.active {
                                let item = g.item;
                                let place = nearest_place(&m.places, g.at.0 + g.grab.0);
                                move_to_slot(&mut m.order, item, place);
                            }
                            m.last_active = now;
                            s.last_key = None;
                            return false;
                        }
                    }
                    if let Some((p0, _)) = s.pressed {
                        let (dx, dy) = ((pt.x - p0.x) as f64, (pt.y - p0.y) as f64);
                        if !s.dragging && dx.hypot(dy) >= 8.0 {
                            s.dragging = true;
                            if let Some(m) = s.brain.start_drag(now) {
                                said.push(m);
                            }
                        }
                        if s.dragging {
                            // she hangs from the pointer by her scruff
                            s.brain.hold(now, (pt.x as f64, pt.y as f64));
                            s.drag_trail.push((now, pt.x as f64, pt.y as f64));
                            let cutoff = now - Duration::from_millis(120);
                            s.drag_trail.retain(|(t, _, _)| *t >= cutoff);
                        }
                        false
                    } else {
                        // over one of her menu bubbles, or over Luna herself?
                        let hit = s.menu_hit(pt.x, pt.y);
                        if let Some(m) = s.menu.as_mut() {
                            if m.hover.map(|(i, _)| i) != hit {
                                m.hover = hit.map(|i| (i, now));
                            }
                            m.last_active = now;
                        }
                        let on_status = s.on_status(pt.x, pt.y);
                        if on_status != s.status_hover {
                            s.status_hover = on_status;
                            s.last_key = None;
                        }
                        let (x, y, w, h) = s.cat_box;
                        let on_cat = pt.x >= x && pt.x < x + w && pt.y >= y && pt.y < y + h;
                        if on_cat != s.brain.hovering {
                            s.brain.set_hover(on_cat, now);
                        }
                        let start = !s.tracking;
                        s.tracking = true;
                        start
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
                let mut menu_action = None;
                let mut reordered = None;
                let mut woke = false;
                let mut status_click = None;
                let action = with_state(|s| {
                    // a bubble that was held and moved: dropped into its new place
                    if let Some(m) = s.menu.as_mut() {
                        if m.drag.as_ref().map(|g| g.active).unwrap_or(false) {
                            m.drag = None;
                            m.pressed = None;
                            m.last_active = now;
                            reordered = Some((m.order.clone(), s.cb.clone()));
                            s.last_key = None;
                            return None;
                        }
                        if msg == WM_LBUTTONUP {
                            m.drag = None;
                        }
                    }
                    // the status bubble: let go on it and the chat opens, straight to the reply
                    if std::mem::take(&mut s.status_pressed) {
                        s.last_key = None;
                        let mut pt = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut pt);
                        // (it may have changed shape under the pointer meanwhile: a click that
                        // barely moved still counts)
                        let (px, py) = s.status_press_at;
                        let still = ((pt.x - px) as f64).hypot((pt.y - py) as f64) < 6.0 * s.ui();
                        if msg == WM_LBUTTONUP && (still || s.on_status(pt.x, pt.y)) {
                            status_click = s.brain.status(&s.inputs).map(|st| (st, s.cb.clone()));
                        }
                        return None;
                    }
                    if msg == WM_LBUTTONUP {
                        if let Some(i) = s.menu.as_mut().and_then(|m| m.pressed.take()) {
                            let mut pt = POINT { x: 0, y: 0 };
                            GetCursorPos(&mut pt);
                            if s.menu_hit(pt.x, pt.y) == Some(i) {
                                s.close_menu(now);
                                menu_action = Some((i, s.cb.clone()));
                            }
                            return None;
                        }
                    }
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
                        if s.brain.is_frantic() {
                            // frantic about something due: clicking her opens it
                            s.brain.calm();
                            status_click = Some((Status::Due, s.cb.clone()));
                            None
                        } else if s.brain.hop(now) {
                            // she was napping: this click wakes her (the next one opens her bubbles)
                            woke = true;
                            None
                        } else if s.inputs.chat_open {
                            // the chat is open: clicking her closes it (or brings it back to front)
                            Some((true, (0, 0), s.cb.clone()))
                        } else {
                            // otherwise her three bubbles pop out (or tuck away)
                            if s.menu_open() {
                                s.close_menu(now);
                            } else {
                                s.open_menu(now);
                            }
                            None
                        }
                    } else {
                        None
                    }
                })
                .flatten();
                if msg == WM_LBUTTONUP {
                    ReleaseCapture(); // may send WM_CAPTURECHANGED; state is no longer borrowed
                }
                if woke {
                    fire(vec![Moment::Woken]);
                }
                if let Some((i, cb)) = menu_action {
                    std::thread::spawn(move || (cb.on_menu)(i));
                }
                if let Some((order, cb)) = reordered {
                    std::thread::spawn(move || (cb.on_reorder)(order));
                }
                if let Some((status, cb)) = status_click {
                    std::thread::spawn(move || (cb.on_status)(status));
                }
                if let Some((clicked, p, cb)) = action {
                    std::thread::spawn(move || if clicked { (cb.on_click)() } else { (cb.on_dropped)(p.0, p.1) });
                }
                0
            }
            WM_DROPFILES => {
                use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
                let drop = wparam as HDROP;
                let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
                let paths: Vec<String> = (0..count)
                    .filter_map(|i| {
                        let len = DragQueryFileW(drop, i, std::ptr::null_mut(), 0) as usize;
                        let mut buf = vec![0u16; len + 1];
                        (DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32) > 0).then(|| String::from_utf16_lossy(&buf[..len]))
                    })
                    .collect();
                DragFinish(drop);
                if let (Some(cb), false) = (with_state(|s| s.cb.clone()), paths.is_empty()) {
                    std::thread::spawn(move || (cb.on_files)(paths));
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
                with_state(|s| {
                    s.tracking = false;
                    s.status_hover = false;
                    s.last_key = None;
                    s.brain.set_hover(false, now);
                    if let Some(m) = s.menu.as_mut() {
                        m.hover = None;
                        m.pressed = None;
                    }
                });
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

    /// Create Luna's window on its own thread. Returns an error if Windows refuses.
    pub fn start(start_pos: Option<(i32, i32)>, inputs: Inputs, handlers: Handlers) -> Result<Arc<Shared>, String> {
        let shared = Arc::new(Shared {
            inputs: Mutex::new(inputs),
            hwnd: AtomicIsize::new(0),
            rect: Mutex::new(CatRect::default()),
            home: Mutex::new(false),
            speech: Mutex::new(Speech { seq: 0, text: String::new(), dur: Duration::ZERO }),
            agent: Mutex::new(String::new()),
            hover_lines: Mutex::new(Vec::new()),
            reply: Mutex::new(None),
            due: Mutex::new(None),
            frantic_req: Mutex::new(None),
            hop_req: Mutex::new(false),
            farewell_req: Mutex::new(false),
            shortcuts: Mutex::new(Vec::new()),
            menu_order: Mutex::new(Vec::new()),
            hidden_bubbles: Mutex::new(Vec::new()),
            gone: std::sync::atomic::AtomicBool::new(false),
            menu_req: Mutex::new(false),
            bubble_hwnd: AtomicIsize::new(0),
            bubble_size: Mutex::new((0, 0, 0)),
            chat_attached: std::sync::atomic::AtomicBool::new(false),
            menu_spots: Mutex::new(vec![]),
            orca_exe: Mutex::new(None),
        });
        let cb = Arc::new(handlers);
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let sh = shared.clone();
        std::thread::Builder::new()
            .name("luna-cat".into())
            .spawn(move || unsafe {
                // this thread works in real pixels on every screen, whatever their scaling
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                load_fonts();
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
                // files dropped on her go with your next message
                windows_sys::Win32::UI::Shell::DragAcceptFiles(hwnd, 1);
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
                    glyph_cache: Vec::new(),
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
                    dark: theme_is_dark(),
                    label: None,
                    epoch: now,
                    menu: None,
                    menu_hits: Vec::new(),
                    status_hit: None,
                    status_pressed: false,
                    status_press_at: (0, 0),
                    status_hover: false,
                    cat_box: (0, 0, 0, 0),
                    tracking: false,
                    bubble_last: (0, 0, 0),
                    carried_above: None,
                    orca_icon: None,
                    app_icons: Vec::new(),
                    was_chat_open: false,
                    leaving: None,
                    bed_since: None,
                    status_since: None,
                    hover_line: None,
                    hover_menu_shown: false,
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
        Inputs { busy: false, unread: false, waiting: false, due: false, chat_open: false, wander: true, perch: true, speed: 1.0, size: 1.0 }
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
        // mostly resting, but she does get around (16 minutes simulated): walking roughly
        // 3-20% of the time
        assert!(walking_frames > 60_000 * 3 / 100, "walked only {walking_frames} frames");
        assert!(walking_frames < 60_000 / 5, "walked {walking_frames} frames: too restless");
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
    fn her_status_bubble_waits_while_the_chat_is_open() {
        let b = Brain::new((100.0, 100.0), Instant::now(), 1);
        let mut i = Inputs { busy: true, unread: false, waiting: false, due: false, chat_open: true, wander: true, perch: true, speed: 1.0, size: 1.0 };
        // the chat shows the work itself: no dots over her while it's open
        assert_eq!(b.status(&i), None);
        i.waiting = true;
        assert_eq!(b.status(&i), None);
        // closed, and she says so again
        i.chat_open = false;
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
    fn she_stops_and_stays_while_you_point_at_her() {
        let t0 = Instant::now();
        let mut b = Brain::new((1000.0, 980.0), t0, 7);
        let i = inputs();
        let w = world(None, None);
        let mut now = t0;
        while !matches!(b.motion, Motion::Walk { .. }) {
            now += Duration::from_millis(100);
            b.tick(now, &i, &w);
            assert!(now - t0 < Duration::from_secs(600), "she never set off");
        }
        b.set_hover(true, now);
        now += Duration::from_millis(16);
        b.tick(now, &i, &w);
        assert!(matches!(b.motion, Motion::Still), "she stops at once");
        let at = b.pos;
        // and stays put however long you point at her
        for _ in 0..3000 {
            now += Duration::from_millis(100);
            b.tick(now, &i, &w);
        }
        assert!(matches!(b.motion, Motion::Still) && b.pos == at, "she waited while hovered");
        // off her again: she carries on with her day
        b.set_hover(false, now);
        let mut moved = false;
        for _ in 0..6000 {
            now += Duration::from_millis(100);
            b.tick(now, &i, &w);
            if !matches!(b.motion, Motion::Still) {
                moved = true;
                break;
            }
        }
        assert!(moved, "she sets off again in time");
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
    fn let_go_of_she_drops_a_little_and_lands_with_a_puff() {
        let t0 = Instant::now();
        let mut b = Brain::new((500.0, 300.0), t0, 5);
        let i = inputs();
        let w = world(None, None);
        b.start_drag(t0);
        b.hold(t0, (720.0, 130.0));
        b.tick(t0 + Duration::from_millis(400), &i, &w);
        let held = b.pos;
        b.release(t0 + Duration::from_millis(400), &w, (0.0, 0.0));
        let mut now = t0 + Duration::from_millis(400);
        let mut ys = vec![];
        let mut said = vec![];
        for _ in 0..30 {
            now += Duration::from_millis(16);
            said.extend(b.tick(now, &i, &w));
            ys.push(b.pos.1);
        }
        let dropped = b.pos.1 - held.1;
        assert!((dropped - 9.0).abs() < 0.01 && b.pos.0 == held.0, "a very small drop, straight down: {dropped}");
        assert!(ys.windows(2).all(|p| p[1] >= p[0]), "only down");
        assert!(said.contains(&Moment::Landed) && b.dust.len() >= 2, "and lands, with a puff of dust");
        assert!(matches!(b.motion, Motion::Still));
        // let go on the ground: no further to fall, just the landing
        let mut b = Brain::new((500.0, 1040.0 - w.size.1), t0, 5);
        b.start_drag(t0);
        b.release(t0, &w, (0.0, 0.0));
        assert_eq!(b.pos.1, 1040.0 - w.size.1);
        assert!(b.dust.len() >= 2);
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
    fn saying_goodbye_she_curls_up_in_her_bed_beside_her() {
        let t0 = Instant::now();
        let w = world(None, None);
        let i = inputs();
        let mut b = Brain::new((800.0, 500.0), t0, 3);
        let bed = b.go_to_bed(t0, &w, true);
        assert!((bed.0 - 800.0).abs() > 50.0 && (bed.0 - 800.0).abs() < 120.0, "the bed is right beside her: {bed:?}");
        let mut now = t0;
        for _ in 0..120 {
            now += Duration::from_millis(16);
            b.tick(now, &i, &w);
        }
        assert_eq!(b.pos, bed, "she walked into it");
        assert_eq!(b.rest, Rest::Sleep, "and curled up asleep");
        assert!(b.in_bed_since.is_some());
        // at a screen edge the bed goes on the side with room
        let mut b = Brain::new((1920.0 - 80.0, 500.0), t0, 3);
        b.left = false;
        let bed = b.go_to_bed(t0, &w, true);
        assert!(bed.0 < 1840.0, "{bed:?}");
        // with animations off she just goes to sleep where she is
        let mut b = Brain::new((800.0, 500.0), t0, 3);
        assert_eq!(b.go_to_bed(t0, &w, false), (800.0, 500.0));
        assert_eq!(b.rest, Rest::Sleep);
    }

    #[test]
    fn she_pounces_on_a_wiggling_pointer_but_not_a_passing_one() {
        let t0 = Instant::now();
        let i = inputs();
        let mut w = world(None, None);
        // a pointer gliding past: no pounce
        let mut b = Brain::new((800.0, 500.0), t0, 9);
        b.last_pounce = t0 - Duration::from_secs(60);
        let mut now = t0;
        for k in 0..40 {
            now += Duration::from_millis(16);
            w.cursor = Some((900.0 + k as f64 * 6.0, 420.0));
            b.tick(now, &i, &w);
        }
        assert!(!b.pouncing && matches!(b.motion, Motion::Still), "a passing pointer isn't a toy");
        // wiggled back and forth 200 px away: she crouches, wiggles, pounces, lands on it
        let mut b = Brain::new((800.0, 500.0), t0, 9);
        b.last_pounce = t0 - Duration::from_secs(60);
        let mut now = t0;
        let mut said = vec![];
        let mut wiggled = false;
        for k in 0..240 {
            now += Duration::from_millis(16);
            let x = 1050.0 + if (k / 4) % 2 == 0 { 0.0 } else { 30.0 };
            w.cursor = Some((x, 500.0));
            said.extend(b.tick(now, &i, &w));
            if b.view(now, &i, &w).dx != 0 {
                wiggled = true;
            }
        }
        assert!(wiggled, "a bottom-wiggle before the leap");
        assert!(said.contains(&Moment::Pounced), "{said:?}");
        assert!((b.pos.0 + 38.0 - 1050.0).abs() < 60.0, "she landed by the pointer: {:?}", b.pos);
    }

    #[test]
    fn something_nearly_due_makes_her_leap_at_the_pointer_and_swat_at_it_until_its_time() {
        let t0 = Instant::now();
        let i = inputs();
        let mut w = world(None, None);
        w.cursor = Some((1200.0, 400.0));
        let mut b = Brain::new((600.0, 800.0), t0, 3);
        b.frantic(t0, 6.0);
        let (mut now, mut sides, mut leaps, mut swats, mut facing, mut lunges) = (t0, vec![], 0, 0, true, 0);
        for _ in 0..(5.5 / 0.016) as usize {
            now += Duration::from_millis(16);
            let was = matches!(b.motion, Motion::Jump(_));
            b.tick(now, &i, &w);
            if was && !matches!(b.motion, Motion::Jump(_)) {
                leaps += 1;
                sides.push(b.pos.0 + w.size.0 / 2.0 > 1200.0);
            }
            let v = b.view(now, &i, &w);
            if v.anim == AnimId::Swat {
                swats += 1;
                // facing the pointer, and each strike lunges at it
                let pointer_left = 1200.0 < b.pos.0 + w.size.0 / 2.0;
                facing &= v.left == pointer_left;
                if v.index == 1 && v.dx == if v.left { -(w.px as i32) } else { w.px as i32 } {
                    lunges += 1;
                }
            }
        }
        assert!(leaps >= 5, "leap after leap: {leaps}");
        assert!(sides.windows(2).skip(1).all(|p| p[0] != p[1]), "from one side of the pointer to the other: {sides:?}");
        assert!(swats > 40 && lunges > 15, "a flurry of swats between leaps: {swats} frames, {lunges} lunging");
        assert!(facing, "she swats at it, facing it");
        // it's time: she stops
        for _ in 0..80 {
            now += Duration::from_millis(16);
            b.tick(now, &i, &w);
        }
        assert!(!b.is_frantic() && b.view(now, &i, &w).anim != AnimId::Swat);
        // her chat opening calms her at once
        b.frantic(now, 6.0);
        b.tick(now + Duration::from_millis(16), &Inputs { chat_open: true, ..i }, &w);
        assert!(!b.is_frantic());
    }

    #[test]
    fn carried_she_hangs_by_her_scruff_and_swings_as_you_move() {
        let t0 = Instant::now();
        let i = inputs();
        let w = world(None, None);
        let px = w.size.0 / SPRITE_W as f64;
        let mut b = Brain::new((800.0, 500.0), t0, 2);
        b.left = false;
        // taken hold of by her bottom-left: she eases round until her scruff is under it
        b.start_drag(t0);
        let grab = (810.0, 550.0);
        b.hold(t0, grab);
        let mut now = t0 + Duration::from_millis(16);
        b.tick(now, &i, &w);
        assert!((b.pos.0 - 800.0).abs() < 8.0, "no jump at first: {:?}", b.pos);
        for _ in 0..20 {
            now += Duration::from_millis(16);
            b.tick(now, &i, &w);
        }
        let scruff = (b.pos.0 + SCRUFF.0 * px, b.pos.1 + SCRUFF.1 * px);
        assert!((scruff.0 - grab.0).abs() < 0.5 && (scruff.1 - grab.1).abs() < 0.5, "her scruff under the pointer: {scruff:?}");
        let v = b.view(now, &i, &w);
        assert_eq!((v.anim, v.index), (AnimId::Held, 0), "hanging still");
        // carried quickly to the right: her legs trail left
        let mut x = grab.0;
        for _ in 0..8 {
            now += Duration::from_millis(16);
            x += 12.0;
            b.hold(now, (x, grab.1));
            b.tick(now, &i, &w);
        }
        assert_eq!(b.view(now, &i, &w).index, 1, "legs trailing behind");
        // ...to the left: the other way
        for _ in 0..12 {
            now += Duration::from_millis(16);
            x -= 12.0;
            b.hold(now, (x, grab.1));
            b.tick(now, &i, &w);
        }
        assert_eq!(b.view(now, &i, &w).index, 2);
        // still again: she settles
        for _ in 0..30 {
            now += Duration::from_millis(16);
            b.tick(now, &i, &w);
        }
        assert_eq!(b.view(now, &i, &w).index, 0, "hanging still again");
        // let go: no longer held
        b.release(now, &w, (0.0, 0.0));
        assert!(b.hold.is_none() && !b.is_held());
    }

    #[test]
    fn stroking_her_makes_her_purr_but_just_resting_the_pointer_doesnt() {
        let t0 = Instant::now();
        let i = inputs();
        let mut w = world(None, None);
        let mut b = Brain::new((800.0, 500.0), t0, 4);
        b.set_hover(true, t0);
        let mut now = t0;
        let mut said = vec![];
        for _ in 0..90 {
            now += Duration::from_millis(16);
            w.cursor = Some((830.0, 520.0)); // resting on her
            said.extend(b.tick(now, &i, &w));
        }
        assert!(!said.contains(&Moment::Purr) && b.hearts.is_empty(), "no purring without petting");
        for k in 0..120 {
            now += Duration::from_millis(16);
            let x = 810.0 + if (k / 6) % 2 == 0 { 0.0 } else { 30.0 }; // strokes back and forth
            w.cursor = Some((x, 520.0));
            said.extend(b.tick(now, &i, &w));
        }
        assert!(said.contains(&Moment::Purr), "{said:?}");
        assert!(!b.hearts.is_empty(), "hearts while you pet her");
        assert_eq!(b.view(now, &i, &w).anim, AnimId::Blink, "eyes closed, content");
    }

    #[test]
    fn a_click_wakes_her_from_a_nap() {
        let t0 = Instant::now();
        let mut b = Brain::new((800.0, 500.0), t0, 4);
        b.rest = Rest::Sleep;
        assert!(b.hop(t0), "it woke her");
        assert_eq!(b.rest, Rest::Sit);
        assert!(!b.hop(t0 + Duration::from_secs(1)), "already awake");
    }

    #[test]
    fn things_that_appear_settle_without_bouncing() {
        let mut last = 0.0;
        for i in 0..=200 {
            let v = settle(i as f64 * 0.005, 0.3);
            assert!(v >= last - 1e-12 && v <= 1.0, "monotonic and never past 1: {v} at {i}");
            last = v;
        }
        assert!(settle(0.3, 0.3) > 0.98, "settled by its response time");
        assert!(settle(0.05, 0.3) > 0.1, "but it starts moving at once (no sluggish start)");
    }

    #[test]
    fn she_sinks_a_pixel_as_she_lands_then_rises() {
        let t0 = Instant::now();
        let i = Inputs { wander: false, ..inputs() };
        let w = world(None, None);
        let mut b = Brain::new((800.0, 500.0), t0, 3);
        b.start_jump(t0, (900.0, 400.0), None, &w);
        let mut now = t0;
        let mut landed = None;
        while landed.is_none() {
            now += Duration::from_millis(8);
            b.tick(now, &i, &w);
            if matches!(b.motion, Motion::Still) {
                landed = Some(now);
            }
        }
        assert_eq!(b.view(now, &i, &w).dy, 4, "a one-pixel settle (4 screen px at 4x)");
        assert_eq!(b.view(now + Duration::from_millis(150), &i, &w).dy, 0, "then back up");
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
    fn app_icons_are_scaled_smoothly_and_keep_their_transparency() {
        // a 64 px icon: opaque red disc on a transparent background
        let mut img = vec![[0u8; 4]; 64 * 64];
        for y in 0..64 {
            for x in 0..64 {
                if ((x as f64 - 31.5).hypot(y as f64 - 31.5)) < 28.0 {
                    img[y * 64 + x] = [220, 30, 30, 255];
                }
            }
        }
        let mut px = vec![0u32; 40 * 40];
        let mut cv = Canvas { px: &mut px, w: 40, h: 40 };
        paint_image(&mut cv, &(img, 64, 64), 20.0, 20.0, 24.0, 1.0);
        let c = cv.px[20 * 40 + 20];
        assert_eq!(c >> 24, 255, "solid in the middle");
        assert!(((c >> 16) & 0xff) > 200 && (c & 0xff) < 50, "and red: {c:08x}");
        assert_eq!(cv.px[2 * 40 + 2], 0, "transparent corners stay transparent");
        let edge = cv.px[20 * 40 + 8 + 1] >> 24;
        assert!(edge > 0 && edge < 255 || cv.px[20 * 40 + 8] >> 24 < 255, "soft edge");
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
        let (tx, ty) = (sh.x + pad_x, sh.y + pad_y);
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

#[cfg(test)]
mod menu_order_tests {
    use super::*;

    #[test]
    fn your_order_is_kept_with_new_bubbles_added_at_the_end() {
        assert_eq!(menu_order(&[], 4), vec![0, 1, 2, 3]);
        assert_eq!(menu_order(&[3, 0, 2, 1], 4), vec![3, 0, 2, 1]);
        // a bubble added since: at the end; one removed: gone; repeats ignored
        assert_eq!(menu_order(&[2, 0, 1], 5), vec![2, 0, 1, 3, 4]);
        assert_eq!(menu_order(&[4, 0, 0, 1, 2, 3], 4), vec![0, 1, 2, 3]);
    }

    #[test]
    fn a_dragged_bubble_takes_the_place_it_is_dropped_on() {
        let mut o = vec![0, 1, 2, 3];
        move_to_slot(&mut o, 3, 0);
        assert_eq!(o, vec![3, 0, 1, 2]);
        move_to_slot(&mut o, 3, 9);
        assert_eq!(o, vec![0, 1, 2, 3]);
        // the place under the pointer: four places 40 px apart around x = 100
        let row = [40.0, 80.0, 120.0, 160.0];
        assert_eq!(nearest_place(&row, 100.0 - 60.0), 0);
        assert_eq!(nearest_place(&row, 100.0 + 61.0), 3);
        assert_eq!(nearest_place(&row, -500.0), 0);
        assert_eq!(nearest_place(&row, 101.0), 2);
    }

    #[test]
    fn turning_to_her_other_side_each_bubble_goes_round_her_on_its_own_side() {
        let her = (500.0, 400.0);
        let close = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
        // under her, left of her, to over her: round her left
        let (from, to) = ((440.0, 450.0), (440.0, 350.0));
        assert!(close(orbit(from, to, her, 0.0), from) && close(orbit(from, to, her, 1.0), to));
        let halfway = orbit(from, to, her, 0.5);
        assert!(halfway.0 < 440.0 && (halfway.1 - 400.0).abs() < 1.0, "out to her left: {halfway:?}");
        // right of her: round her right
        let halfway = orbit((560.0, 450.0), (560.0, 350.0), her, 0.5);
        assert!(halfway.0 > 560.0, "out to her right: {halfway:?}");
        // and back again the same way round
        let back = orbit((440.0, 350.0), (440.0, 450.0), her, 0.5);
        assert!(back.0 < 440.0, "{back:?}");
        // always out round her, never through her
        for k in 0..=20 {
            let p = orbit(from, to, her, k as f64 / 20.0);
            assert!((p.0 - her.0).hypot(p.1 - her.1) >= 70.0 - 1e-6, "{p:?}");
        }
    }

    #[test]
    fn with_her_chat_open_and_no_room_her_menu_goes_either_side_of_her() {
        let (d, gap) = (40.0, 10.0);
        // in the middle of the screen: half each side, clear of her
        let cat = (900.0, 60.0);
        let left = menu_left_count(5, cat, (0.0, 1920.0), d, gap);
        assert_eq!(left, 2);
        let xs: Vec<f64> = (0..5).map(|p| beside_x(p as f64, left, cat, d, gap)).collect();
        assert!(xs[0] < xs[1] && xs[1] < 900.0 - gap && xs[2] > 960.0 + gap && xs[2] < xs[3]);
        assert_eq!(xs[1] + d / 2.0 + gap, 900.0, "the nearest one just clear of her");
        assert_eq!(xs[3] - xs[2], d + gap);
        // near the left edge of the screen: more of them on her right
        let near = (60.0, 60.0);
        let left = menu_left_count(5, near, (0.0, 1920.0), d, gap);
        assert_eq!(left, 1);
        assert!(beside_x(0.0, left, near, d, gap) - d / 2.0 >= 0.0);
        // at the right edge: all of them on her left
        assert_eq!(menu_left_count(4, (1880.0, 40.0), (0.0, 1920.0), d, gap), 4);
        // dropping a dragged one: the nearest place either side of her
        let row: Vec<f64> = (0..4).map(|p| beside_x(p as f64, 2, cat, d, gap)).collect();
        assert_eq!(nearest_place(&row, 905.0), 1);
        assert_eq!(nearest_place(&row, 958.0), 2);
    }
}
