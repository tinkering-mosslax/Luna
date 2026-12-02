//! Her behaviour: walking with easing, jumping onto windows, riding and falling off
//! them, napping when you're away, swatting when something is due. Plain Rust, tested anywhere.

use super::*;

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
    pub(super) hover_since: Option<Instant>,
    purred: bool,
    /// Where the pointer has been lately (for spotting a wiggle she wants to pounce on).
    trail: Vec<(Instant, f64, f64)>,
    last_pounce: Instant,
    /// The leap in progress is a pounce (she says so when she lands).
    pouncing: bool,
    /// Something you have to do is nearly due, or past due: until it's done she leaps at the
    /// pointer, from one side of it to the other, and swats at it (see `set_frantic`).
    frantic: bool,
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
            frantic: false,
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

    /// Something's nearly due (or past it), not done: she leaps at the pointer and swats at
    /// it, whatever you're doing, until it's done (`false`). Only her chat or list being open,
    /// or you holding her, pauses her; pointing at her, she waits to be clicked.
    pub fn set_frantic(&mut self, on: bool) {
        if on && !self.frantic {
            self.rest = Rest::Sit;
        }
        self.frantic = on;
        if !on {
            self.swat_since = None;
        }
    }
    pub fn is_frantic(&self) -> bool {
        self.frantic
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
                    if self.frantic {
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
        // flurry, then leaps to its other side and swats again, until it's done (pointing at
        // her, she waits to be clicked; her chat or list open, or held, she pauses).
        if self.frantic {
            let swatting = self.swat_since.is_some_and(|t| now - t < SWAT_LEN);
            if i.chat_open || self.is_held() || self.leaving {
                self.swat_since = None;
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
        // (frantic but waiting, your pointer on her: no need for every frame)
        if (self.frantic && !i.chat_open && !self.hovering) || self.is_held() {
            return ms(16); // leaping and swatting, or swinging from your pointer: every frame
        }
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
        // the pointer is near: watch it closely (a wiggle to pounce on, a stroke to purr at)
        if self.pointer_near && self.motion == Motion::Still && self.rest == Rest::Sit {
            next = next.min(now + ms(33));
        }
        next.saturating_duration_since(now).clamp(ms(15), ms(1000))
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
        for id in [AnimId::Sit, AnimId::Blink, AnimId::Ear, AnimId::Walk, AnimId::Sleep, AnimId::Held, AnimId::Swat] {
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
    fn something_due_makes_her_leap_at_the_pointer_and_swat_at_it_until_its_done() {
        let t0 = Instant::now();
        let i = inputs();
        let mut w = world(None, None);
        w.cursor = Some((1200.0, 400.0));
        let mut b = Brain::new((600.0, 800.0), t0, 3);
        b.set_frantic(true);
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
        // whatever you do, she keeps at it: a minute later she's still leaping
        let mut later = 0;
        for _ in 0..(60.0 / 0.016) as usize {
            now += Duration::from_millis(16);
            let was = matches!(b.motion, Motion::Jump(_));
            b.tick(now, &i, &w);
            later += (was && !matches!(b.motion, Motion::Jump(_))) as u32;
        }
        assert!(b.is_frantic() && later > 30, "still at it: {later} leaps in a minute");
        // her list open: a moment's peace (no leaps), and she carries on once it's closed
        let open = Inputs { chat_open: true, ..i };
        for _ in 0..120 {
            now += Duration::from_millis(16);
            b.tick(now, &open, &w);
        }
        assert!(b.is_frantic() && !matches!(b.motion, Motion::Jump(_) | Motion::Crouch { .. }) && b.view(now, &open, &w).anim != AnimId::Swat);
        let mut again = false;
        for _ in 0..120 {
            now += Duration::from_millis(16);
            b.tick(now, &i, &w);
            again |= matches!(b.motion, Motion::Jump(_));
        }
        assert!(again, "closed and still not done: at it again");
        // done: she calms down
        b.set_frantic(false);
        for _ in 0..80 {
            now += Duration::from_millis(16);
            b.tick(now, &i, &w);
        }
        assert!(!b.is_frantic() && b.view(now, &i, &w).anim != AnimId::Swat);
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
