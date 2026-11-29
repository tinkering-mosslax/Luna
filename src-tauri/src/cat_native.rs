#![cfg_attr(not(windows), allow(dead_code))]
//! The native cat (Windows): a layered, per-pixel-alpha window drawn from pre-rendered
//! frames (see tools/render-sprites.js). No browser engine is involved, so an idle cat
//! costs a few MB instead of a WebView2 instance. The webview cat (ui/cat.html) remains
//! as a fallback and for other platforms.
//!
//! `Brain` holds the behaviour (wandering, poses, blinking…) and is plain Rust so it can be
//! tested anywhere; `win` owns the Win32 window.

use crate::sprites::{self, Anim};
use std::time::{Duration, Instant};

/// What the rest of the app tells the cat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inputs {
    pub busy: bool,
    pub unread: bool,
    pub waiting: bool,
    pub chat_open: bool,
    pub wander: bool,
    pub floor: bool,
    pub speed: f64,
    pub cat_scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pose {
    Walk,
    Sit,
    Sleep,
    Held,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnimId {
    Walk,
    Sit,
    Blink,
    Flick,
    Sleep,
    Held,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bubble {
    Dots,
    Alert,
    Ask,
}

pub fn anim(id: AnimId) -> &'static Anim {
    match id {
        AnimId::Walk => &sprites::WALK,
        AnimId::Sit => &sprites::SIT,
        AnimId::Blink => &sprites::BLINK,
        AnimId::Flick => &sprites::FLICK,
        AnimId::Sleep => &sprites::SLEEP,
        AnimId::Held => &sprites::HELD,
    }
}

pub fn bubble_anim(b: Bubble) -> &'static Anim {
    match b {
        Bubble::Dots => &sprites::DOTS,
        Bubble::Alert => &sprites::ALERT,
        Bubble::Ask => &sprites::ASK,
    }
}

/// Work area of the monitor the cat is on, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// One picture of the cat: which frame, which way, and what's drawn on top.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub anim: AnimId,
    pub index: usize,
    pub left: bool,
    pub bubble: Option<(Bubble, usize)>,
    /// Upward offset for the click hop, in logical pixels.
    pub hop: i32,
    /// (x as a fraction of the width, rise in logical px, opacity 0..255)
    pub hearts: Vec<(f64, i32, u8)>,
}

const FLICK_LEN: Duration = Duration::from_millis(1800);
const BLINK_LEN: Duration = Duration::from_millis(140);
const HOP_LEN: Duration = Duration::from_millis(450);
const HEART_LEN: Duration = Duration::from_millis(1400);

pub struct Brain {
    pub pose: Pose,
    pub left: bool,
    /// Top-left of the window, physical pixels.
    pub pos: (f64, f64),
    pub target: Option<(f64, f64)>,
    /// Physical pixels per second.
    speed: f64,
    pose_since: Instant,
    epoch: Instant,
    next_decision: Instant,
    sit_streak: u32,
    rng: u64,
    next_blink: Instant,
    blink_until: Option<Instant>,
    next_flick: Instant,
    flick_since: Option<Instant>,
    hop_since: Option<Instant>,
    pub hovering: bool,
    hearts: Vec<(Instant, f64)>,
    next_heart: Instant,
    last_tick: Instant,
}

impl Brain {
    pub fn new(pos: (f64, f64), now: Instant, seed: u64) -> Brain {
        Brain {
            pose: Pose::Sit,
            left: true,
            pos,
            target: None,
            speed: 60.0,
            pose_since: now,
            epoch: now,
            next_decision: now + Duration::from_millis(1500),
            sit_streak: 0,
            rng: seed | 1,
            next_blink: now + Duration::from_secs(3),
            blink_until: None,
            next_flick: now + Duration::from_secs(6),
            flick_since: None,
            hop_since: None,
            hovering: false,
            hearts: vec![],
            next_heart: now,
            last_tick: now,
        }
    }

    fn rand(&mut self) -> f64 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let v = self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (v >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + self.rand() * (b - a)
    }

    fn secs(&mut self, a: f64, b: f64) -> Duration {
        Duration::from_secs_f64(self.range(a, b))
    }

    /// The cat stays put (and shows a bubble) while you're chatting or the agent needs you.
    pub fn stays(i: &Inputs) -> bool {
        i.chat_open || i.busy || i.unread || i.waiting
    }

    pub fn set_pose(&mut self, p: Pose, now: Instant) {
        if self.pose != p {
            self.pose = p;
            self.pose_since = now;
        }
        if p != Pose::Sit {
            self.flick_since = None;
            self.blink_until = None;
        }
    }

    pub fn hop(&mut self, now: Instant) {
        self.hop_since = Some(now);
    }

    pub fn start_drag(&mut self, now: Instant) {
        self.target = None;
        self.set_pose(Pose::Held, now);
    }

    pub fn end_drag(&mut self, now: Instant) {
        self.set_pose(Pose::Sit, now);
        self.next_decision = now + self.secs(3.0, 6.0);
    }

    pub fn decide_now(&mut self, now: Instant) {
        self.next_decision = now;
    }

    pub fn go_home(&mut self, pos: (f64, f64), now: Instant) {
        self.pos = pos;
        self.target = None;
        self.set_pose(Pose::Sit, now);
        self.next_decision = now + self.secs(3.0, 6.0);
    }

    fn decide(&mut self, now: Instant, i: &Inputs, area: &Area, size: (f64, f64), dpi: f64) {
        if self.pose == Pose::Held {
            return;
        }
        if Brain::stays(i) {
            self.target = None;
            self.set_pose(Pose::Sit, now);
            self.next_decision = now + Duration::from_secs(5);
            return;
        }
        if !i.wander {
            self.target = None;
            self.sit_streak += 1;
            let sleep = self.sit_streak > 6 && self.rand() < 0.5;
            self.set_pose(if sleep { Pose::Sleep } else { Pose::Sit }, now);
            self.next_decision = now + self.secs(8.0, 20.0);
            return;
        }
        let r = self.rand();
        if r < 0.55 || self.sit_streak > 3 {
            self.sit_streak = 0;
            self.walk_somewhere(now, i, area, size, dpi);
        } else if r < 0.87 {
            self.sit_streak += 1;
            self.set_pose(Pose::Sit, now);
            self.next_decision = now + self.secs(4.0, 11.0);
        } else {
            self.sit_streak += 1;
            self.set_pose(Pose::Sleep, now);
            self.next_decision = now + self.secs(15.0, 40.0);
        }
    }

    fn walk_somewhere(&mut self, now: Instant, i: &Inputs, area: &Area, size: (f64, f64), dpi: f64) {
        let (x, y) = self.pos;
        let min_x = area.x;
        let max_x = (area.x + area.w - size.0).max(min_x);
        let floor_y = area.y + area.h - size.1;
        let on_floor = (y - floor_y).abs() < 8.0 * dpi;
        let ty = if i.floor {
            floor_y
        } else {
            let p = if on_floor { 0.35 } else { 0.5 };
            if self.rand() < p {
                floor_y
            } else {
                self.range(area.y, floor_y.max(area.y))
            }
        };
        let sign = if self.rand() < 0.5 { -1.0 } else { 1.0 };
        let dist = self.range(140.0, 620.0) * dpi * sign;
        let mut tx = (x + dist).clamp(min_x, max_x);
        if (tx - x).abs() < 40.0 * dpi {
            tx = (x - dist).clamp(min_x, max_x);
        }
        if (tx - x).abs() < 10.0 && (ty - y).abs() < 10.0 {
            self.set_pose(Pose::Sit, now);
            self.next_decision = now + Duration::from_secs(4);
            return;
        }
        self.left = tx < x;
        self.speed = self.range(48.0, 72.0) * i.speed.clamp(0.3, 3.0) * dpi;
        self.target = Some((tx, ty));
        self.set_pose(Pose::Walk, now);
        // Safety net in case the walk can't finish (e.g. the screen changed).
        let secs = ((tx - x).hypot(ty - y) / self.speed).min(120.0) + 5.0;
        self.next_decision = now + Duration::from_secs_f64(secs);
    }

    /// Advance timers and walking. Returns true when the window moved.
    pub fn tick(&mut self, now: Instant, i: &Inputs, area: &Area, size: (f64, f64), dpi: f64) -> bool {
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f64().min(0.1);
        self.last_tick = now;
        if self.pose == Pose::Held {
            return false;
        }

        // blinking and the occasional tail swish while sitting
        if self.blink_until.map(|t| now >= t).unwrap_or(false) {
            self.blink_until = None;
        }
        if now >= self.next_blink {
            if self.pose == Pose::Sit {
                self.blink_until = Some(now + BLINK_LEN);
            }
            self.next_blink = now + self.secs(2.5, 6.0);
        }
        if self.flick_since.map(|t| now - t >= FLICK_LEN).unwrap_or(false) {
            self.flick_since = None;
        }
        if now >= self.next_flick {
            if self.pose == Pose::Sit {
                self.flick_since = Some(now);
            }
            self.next_flick = now + self.secs(5.0, 11.0);
        }
        if self.hop_since.map(|t| now - t >= HOP_LEN).unwrap_or(false) {
            self.hop_since = None;
        }

        // hearts while the mouse rests on the cat
        self.hearts.retain(|(t, _)| now - *t < HEART_LEN);
        if self.hovering && now >= self.next_heart && self.hearts.len() < 3 {
            let x = self.range(0.40, 0.75);
            self.hearts.push((now, x));
            self.next_heart = now + Duration::from_millis(700);
        }

        // something needs the cat to stop and sit?
        if Brain::stays(i) && matches!(self.pose, Pose::Walk | Pose::Sleep) {
            self.next_decision = now;
        }

        let mut moved = false;
        if let Some((tx, ty)) = self.target {
            let (x, y) = self.pos;
            let step = self.speed * dt;
            let (dx, dy) = (tx - x, ty - y);
            let dist = dx.hypot(dy);
            if dist <= step.max(1.0) {
                self.pos = (tx, ty);
                self.target = None;
                self.set_pose(Pose::Sit, now);
                self.next_decision = now + self.secs(1.5, 5.0);
            } else {
                self.pos = (x + dx / dist * step, y + dy / dist * step);
            }
            moved = true;
        }

        if now >= self.next_decision {
            self.decide(now, i, area, size, dpi);
        }
        moved
    }

    pub fn bubble(&self, i: &Inputs) -> Option<Bubble> {
        if self.pose == Pose::Held {
            None
        } else if i.waiting {
            Some(Bubble::Ask)
        } else if i.unread {
            Some(Bubble::Alert)
        } else if i.busy {
            Some(Bubble::Dots)
        } else {
            None
        }
    }

    pub fn view(&self, now: Instant, i: &Inputs) -> View {
        let since = |t: Instant| now.saturating_duration_since(t).as_millis() as u64;
        let frame = |id: AnimId, from: Instant, looped: bool| -> usize {
            let a = anim(id);
            let n = a.frames.len().max(1);
            if a.frame_ms == 0 {
                return 0;
            }
            let k = (since(from) / a.frame_ms as u64) as usize;
            if looped {
                k % n
            } else {
                k.min(n - 1)
            }
        };
        let (anim_id, index) = match self.pose {
            Pose::Walk => (AnimId::Walk, frame(AnimId::Walk, self.pose_since, true)),
            Pose::Held => (AnimId::Held, frame(AnimId::Held, self.pose_since, true)),
            Pose::Sleep => (AnimId::Sleep, frame(AnimId::Sleep, self.pose_since, true)),
            Pose::Sit => {
                if let Some(t) = self.flick_since {
                    (AnimId::Flick, frame(AnimId::Flick, t, false))
                } else if self.blink_until.is_some() {
                    (AnimId::Blink, 0)
                } else {
                    (AnimId::Sit, 0)
                }
            }
        };
        let bubble = self.bubble(i).map(|b| {
            let a = bubble_anim(b);
            let n = a.frames.len().max(1);
            (b, ((since(self.epoch) / a.frame_ms.max(1) as u64) as usize) % n)
        });
        let hop = match self.hop_since {
            Some(t) => {
                let ms = since(t) as f64;
                let k = if ms < 180.0 { ms / 180.0 } else { (1.0 - (ms - 180.0) / 270.0).max(0.0) };
                (14.0 * k).round() as i32
            }
            None => 0,
        };
        let hearts = self
            .hearts
            .iter()
            .map(|(t, x)| {
                let p = (since(*t) as f64 / HEART_LEN.as_millis() as f64).min(1.0);
                let alpha = if p < 0.2 { p / 0.2 } else { 1.0 - (p - 0.2) / 0.8 };
                (*x, (40.0 * p).round() as i32, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
            })
            .collect();
        View { anim: anim_id, index, left: self.left, bubble, hop, hearts }
    }

    /// How long the window can sleep before something on screen needs to change.
    pub fn next_wake(&self, now: Instant, i: &Inputs) -> Duration {
        let ms = |d: u64| Duration::from_millis(d);
        if self.target.is_some() || self.hop_since.is_some() || self.pose == Pose::Held {
            return ms(33);
        }
        if !self.hearts.is_empty() {
            return ms(50);
        }
        if self.flick_since.is_some() || self.bubble(i).is_some() {
            return ms(100);
        }
        if self.pose == Pose::Sleep {
            return ms(anim(AnimId::Sleep).frame_ms as u64);
        }
        let mut next = self.next_decision.min(self.next_blink).min(self.next_flick);
        if let Some(b) = self.blink_until {
            next = next.min(b);
        }
        if self.hovering {
            next = next.min(self.next_heart);
        }
        next.saturating_duration_since(now).clamp(ms(30), ms(5000))
    }
}

// ---------- images ----------

/// Decode a PNG into premultiplied BGRA pixels (as u32), scaled to `w`×`h` with a box filter.
pub fn decode_scaled(png_bytes: &[u8], w: usize, h: usize) -> Option<Vec<u32>> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(png_bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (sw, sh) = (info.width as usize, info.height as usize);
    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        _ => return None,
    };
    // premultiplied RGBA as f32 for filtering
    let mut src = vec![[0f32; 4]; sw * sh];
    for (k, px) in buf[..sw * sh * channels].chunks_exact(channels).enumerate() {
        let (r, g, b, a) = match channels {
            4 => (px[0], px[1], px[2], px[3]),
            3 => (px[0], px[1], px[2], 255),
            2 => (px[0], px[0], px[0], px[1]),
            _ => (px[0], px[0], px[0], 255),
        };
        let af = a as f32 / 255.0;
        src[k] = [r as f32 * af, g as f32 * af, b as f32 * af, a as f32];
    }
    if w == 0 || h == 0 {
        return Some(vec![]);
    }
    let mut out = vec![0u32; w * h];
    let fx = sw as f64 / w as f64;
    let fy = sh as f64 / h as f64;
    for y in 0..h {
        let y0 = (y as f64 * fy).floor() as usize;
        let y1 = (((y + 1) as f64 * fy).ceil() as usize).clamp(y0 + 1, sh);
        for x in 0..w {
            let x0 = (x as f64 * fx).floor() as usize;
            let x1 = (((x + 1) as f64 * fx).ceil() as usize).clamp(x0 + 1, sw);
            let mut acc = [0f32; 4];
            for yy in y0..y1.min(sh) {
                for xx in x0..x1.min(sw) {
                    let p = src[yy * sw + xx];
                    acc[0] += p[0];
                    acc[1] += p[1];
                    acc[2] += p[2];
                    acc[3] += p[3];
                }
            }
            let n = ((y1 - y0) * (x1 - x0)).max(1) as f32;
            let r = (acc[0] / n).round() as u32;
            let g = (acc[1] / n).round() as u32;
            let b = (acc[2] / n).round() as u32;
            let a = (acc[3] / n).round() as u32;
            out[y * w + x] = (a.min(255) << 24) | (r.min(255) << 16) | (g.min(255) << 8) | b.min(255);
        }
    }
    Some(out)
}

/// Premultiplied "source over" of `src` (sw×sh) onto `dst` (dw×dh) at (ox, oy), with extra opacity.
pub fn blend(dst: &mut [u32], dw: usize, dh: usize, src: &[u32], sw: usize, sh: usize, ox: i32, oy: i32, opacity: u8, mirror: bool) {
    let op = opacity as u32;
    for sy in 0..sh {
        let dy = oy + sy as i32;
        if dy < 0 || dy >= dh as i32 {
            continue;
        }
        for sx in 0..sw {
            let dx = ox + sx as i32;
            if dx < 0 || dx >= dw as i32 {
                continue;
            }
            let s = src[sy * sw + if mirror { sw - 1 - sx } else { sx }];
            if s == 0 {
                continue;
            }
            let s = if op == 255 {
                s
            } else {
                let ch = |shift: u32| (((s >> shift) & 0xff) * op / 255) << shift;
                ch(24) | ch(16) | ch(8) | ch(0)
            };
            let sa = s >> 24;
            let d = &mut dst[dy as usize * dw + dx as usize];
            if sa == 255 || *d == 0 {
                *d = s;
                continue;
            }
            let inv = 255 - sa;
            let ch = |shift: u32| {
                let v = ((s >> shift) & 0xff) + ((*d >> shift) & 0xff) * inv / 255;
                v.min(255) << shift
            };
            *d = ch(24) | ch(16) | ch(8) | ch(0);
        }
    }
}

#[cfg(windows)]
pub use win::{start, Shared};

#[cfg(windows)]
mod win {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromPoint,
        MonitorFromWindow, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, KillTimer,
        LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW, SetCursor, SetTimer, ShowWindow,
        TranslateMessage, UpdateLayeredWindow, IDC_HAND, MA_NOACTIVATE, MSG, SW_SHOWNOACTIVATE, ULW_ALPHA,
        WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_SETCURSOR, WM_TIMER, WNDCLASSW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    /// Sent after TrackMouseEvent(TME_LEAVE) when the pointer leaves the window.
    const WM_MOUSELEAVE: u32 = 0x02A3;
    const BASE_W: f64 = 150.0;
    const BASE_H: f64 = 130.0;
    const TIMER_ID: usize = 1;

    /// Where the cat is, for placing the chat window and saving its spot.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct CatRect {
        pub x: i32,
        pub y: i32,
        pub w: i32,
        pub h: i32,
        pub work: (i32, i32, i32, i32),
        pub scale: f64,
    }

    enum Cmd {
        Home,
    }

    pub struct Shared {
        inputs: Mutex<Inputs>,
        hwnd: AtomicIsize,
        rect: Mutex<CatRect>,
        cmds: Mutex<Vec<Cmd>>,
    }

    impl Shared {
        /// Change what the cat knows (status, settings) and wake it up.
        pub fn update(&self, f: impl FnOnce(&mut Inputs)) {
            if let Ok(mut i) = self.inputs.lock() {
                f(&mut i);
            }
            self.wake();
        }
        pub fn go_home(&self) {
            if let Ok(mut c) = self.cmds.lock() {
                c.push(Cmd::Home);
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

    struct Callbacks {
        on_click: Box<dyn Fn() + Send + Sync>,
        on_dropped: Box<dyn Fn(i32, i32) + Send + Sync>,
    }

    struct Frames {
        size: (usize, usize),
        cat_id: Option<AnimId>,
        cat: Vec<Option<Vec<u32>>>,
        bubbles: HashMap<Bubble, Vec<Option<Vec<u32>>>>,
        bubble_size: (usize, usize),
        heart: Option<(Vec<u32>, usize, usize)>,
    }

    struct Surface {
        dc: HDC,
        bmp: HBITMAP,
        old: HGDIOBJ,
        bits: *mut u32,
        w: usize,
        h: usize,
    }

    struct State {
        shared: Arc<Shared>,
        cb: Arc<Callbacks>,
        hwnd: HWND,
        brain: Brain,
        inputs: Inputs,
        dpi: f64,
        scale: f64,
        size: (i32, i32),
        area: Area,
        frames: Frames,
        surface: Option<Surface>,
        last_view: Option<(View, (i32, i32), (i32, i32))>,
        pressed: Option<(POINT, (f64, f64))>,
        dragging: bool,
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

    fn work_area_of(hwnd: HWND) -> Area {
        unsafe {
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            rect_area(mi.rcWork)
        }
    }

    fn primary_work_area() -> Area {
        unsafe {
            let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            rect_area(mi.rcWork)
        }
    }

    fn rect_area(r: RECT) -> Area {
        Area { x: r.left as f64, y: r.top as f64, w: (r.right - r.left) as f64, h: (r.bottom - r.top) as f64 }
    }

    fn home_pos(size: (i32, i32), dpi: f64) -> (f64, f64) {
        let a = primary_work_area();
        (a.x + a.w - size.0 as f64 - 40.0 * dpi, a.y + a.h - size.1 as f64)
    }

    impl State {
        fn refresh_metrics(&mut self) {
            let dpi = unsafe { GetDpiForWindow(self.hwnd) };
            self.dpi = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
            self.scale = self.dpi * self.inputs.cat_scale.clamp(0.6, 1.8);
            let size = ((BASE_W * self.scale).round() as i32, (BASE_H * self.scale).round() as i32);
            if size != self.size {
                self.size = size;
                self.frames.size = (0, 0); // rebuild frames at the new size
            }
            self.area = work_area_of(self.hwnd);
        }

        fn ensure_frames(&mut self, view: &View) {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            if self.frames.size != (w, h) {
                self.frames.size = (w, h);
                self.frames.cat_id = None;
                self.frames.cat.clear();
                self.frames.bubbles.clear();
                self.frames.heart = None;
                self.frames.bubble_size = ((72.0 * self.scale).round() as usize, (40.0 * self.scale).round() as usize);
            }
            if self.frames.cat_id != Some(view.anim) {
                // Only the current animation is kept in memory.
                self.frames.cat_id = Some(view.anim);
                self.frames.cat = vec![None; anim(view.anim).frames.len()];
            }
            if self.frames.cat[view.index].is_none() {
                self.frames.cat[view.index] = decode_scaled(anim(view.anim).frames[view.index], w, h);
            }
            if let Some((b, k)) = view.bubble {
                let (bw, bh) = self.frames.bubble_size;
                // Keep only the bubble that's showing.
                self.frames.bubbles.retain(|key, _| *key == b);
                let list = self.frames.bubbles.entry(b).or_insert_with(|| vec![None; bubble_anim(b).frames.len()]);
                if list[k].is_none() {
                    list[k] = decode_scaled(bubble_anim(b).frames[k], bw, bh);
                }
            } else {
                self.frames.bubbles.clear();
            }
            if !view.hearts.is_empty() && self.frames.heart.is_none() {
                let (hw, hh) = ((14.0 * self.scale).round() as usize, (16.0 * self.scale).round() as usize);
                self.frames.heart = decode_scaled(sprites::HEART.frames[0], hw, hh).map(|p| (p, hw, hh));
            } else if view.hearts.is_empty() {
                self.frames.heart = None;
            }
        }

        fn ensure_surface(&mut self) -> bool {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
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
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down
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
                self.surface = Some(Surface { dc, bmp, old, bits: bits as *mut u32, w, h });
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

        /// Draw if anything visible changed; also moves the window.
        fn draw(&mut self, now: Instant) {
            let view = self.brain.view(now, &self.inputs);
            let pos = (self.brain.pos.0.round() as i32, self.brain.pos.1.round() as i32);
            let key = (view.clone(), pos, self.size);
            if self.last_view.as_ref() == Some(&key) {
                return;
            }
            self.ensure_frames(&view);
            if !self.ensure_surface() {
                return;
            }
            let s = self.surface.as_ref().unwrap();
            let (w, h) = (s.w, s.h);
            let buf = unsafe { std::slice::from_raw_parts_mut(s.bits, w * h) };
            buf.fill(0);
            if let Some(Some(cat)) = self.frames.cat.get(view.index) {
                let dy = -((view.hop as f64 * self.scale).round() as i32);
                blend(buf, w, h, cat, w, h, 0, dy, 255, view.left);
            }
            if let Some((b, k)) = view.bubble {
                let (bw, bh) = self.frames.bubble_size;
                if let Some(Some(px)) = self.frames.bubbles.get(&b).and_then(|l| l.get(k)) {
                    blend(buf, w, h, px, bw, bh, 0, 0, 255, false);
                }
            }
            if let Some((heart, hw, hh)) = &self.frames.heart {
                for (fx, rise, alpha) in &view.hearts {
                    let x = (fx * w as f64) as i32;
                    let y = (0.3 * h as f64) as i32 - (*rise as f64 * self.scale) as i32;
                    blend(buf, w, h, heart, *hw, *hh, x, y, *alpha, false);
                }
            }
            unsafe {
                let screen = GetDC(std::ptr::null_mut());
                let dst = POINT { x: pos.0, y: pos.1 };
                let size = SIZE { cx: w as i32, cy: h as i32 };
                let src = POINT { x: 0, y: 0 };
                let blendf = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(self.hwnd, screen, &dst, &size, s.dc, &src, 0, &blendf, ULW_ALPHA);
                ReleaseDC(std::ptr::null_mut(), screen);
            }
            if let Ok(mut r) = self.shared.rect.lock() {
                let a = self.area;
                *r = CatRect {
                    x: pos.0,
                    y: pos.1,
                    w: w as i32,
                    h: h as i32,
                    work: (a.x as i32, a.y as i32, a.w as i32, a.h as i32),
                    scale: self.dpi,
                };
            }
            self.last_view = Some(key);
        }

        fn schedule(&self, now: Instant) {
            let wait = self.brain.next_wake(now, &self.inputs);
            unsafe { SetTimer(self.hwnd, TIMER_ID, wait.as_millis().clamp(10, 60_000) as u32, None) };
        }

        fn step(&mut self, now: Instant) {
            let size = (self.size.0 as f64, self.size.1 as f64);
            let was_walking = self.brain.target.is_some();
            self.brain.tick(now, &self.inputs, &self.area, size, self.dpi);
            if !was_walking && self.brain.target.is_some() {
                self.area = work_area_of(self.hwnd);
            }
            self.draw(now);
            self.schedule(now);
        }

        fn take_inputs(&mut self, now: Instant) {
            let fresh = self.shared.inputs.lock().map(|i| *i).unwrap_or(self.inputs);
            let stays_before = Brain::stays(&self.inputs);
            let scale_changed = fresh.cat_scale != self.inputs.cat_scale;
            let wander_changed = fresh.wander != self.inputs.wander || fresh.floor != self.inputs.floor;
            self.inputs = fresh;
            if scale_changed {
                self.refresh_metrics();
            }
            if Brain::stays(&self.inputs) != stays_before || wander_changed {
                self.brain.decide_now(now);
            }
            let cmds: Vec<Cmd> = self.shared.cmds.lock().map(|mut c| c.drain(..).collect()).unwrap_or_default();
            for c in cmds {
                match c {
                    Cmd::Home => {
                        let p = home_pos(self.size, self.dpi);
                        self.brain.go_home(p, now);
                        let cb = self.cb.clone();
                        std::thread::spawn(move || (cb.on_dropped)(p.0 as i32, p.1 as i32));
                    }
                }
            }
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let now = Instant::now();
        match msg {
            WM_TIMER if wparam == TIMER_ID => {
                with_state(|s| s.step(now));
                0
            }
            WM_APP => {
                with_state(|s| {
                    s.take_inputs(now);
                    s.step(now);
                });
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
                });
                SetCapture(hwnd);
                0
            }
            WM_MOUSEMOVE => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let track = with_state(|s| {
                    if let Some((p0, w0)) = s.pressed {
                        let (dx, dy) = ((pt.x - p0.x) as f64, (pt.y - p0.y) as f64);
                        if !s.dragging && dx.abs() + dy.abs() >= 5.0 {
                            s.dragging = true;
                            s.brain.start_drag(now);
                        }
                        if s.dragging {
                            s.brain.pos = (w0.0 + dx, w0.1 + dy);
                            s.draw(now);
                            s.schedule(now);
                        }
                        false
                    } else if !s.brain.hovering {
                        s.brain.hovering = true;
                        s.schedule(now);
                        true
                    } else {
                        false
                    }
                });
                if track == Some(true) {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tme);
                }
                0
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                let action = with_state(|s| {
                    let Some(_) = s.pressed.take() else { return None };
                    if s.dragging {
                        s.dragging = false;
                        s.brain.end_drag(now);
                        s.area = work_area_of(s.hwnd);
                        s.draw(now);
                        s.schedule(now);
                        let p = (s.brain.pos.0 as i32, s.brain.pos.1 as i32);
                        Some((false, p, s.cb.clone()))
                    } else if msg == WM_LBUTTONUP {
                        s.brain.hop(now);
                        s.schedule(now);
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
                    // Never block the cat's message loop on the rest of the app.
                    std::thread::spawn(move || {
                        if clicked {
                            (cb.on_click)();
                        } else {
                            (cb.on_dropped)(p.0, p.1);
                        }
                    });
                }
                0
            }
            WM_MOUSELEAVE => {
                with_state(|s| s.brain.hovering = false);
                0
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE => {
                with_state(|s| {
                    s.refresh_metrics();
                    s.last_view = None;
                    s.step(now);
                });
                0
            }
            WM_DESTROY => {
                KillTimer(hwnd, TIMER_ID);
                with_state(|s| s.free_surface());
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    /// Create the cat window on its own thread. Returns an error if Windows refuses,
    /// in which case the caller falls back to the webview cat.
    pub fn start(
        start_pos: Option<(i32, i32)>,
        inputs: Inputs,
        on_click: impl Fn() + Send + Sync + 'static,
        on_dropped: impl Fn(i32, i32) + Send + Sync + 'static,
    ) -> Result<Arc<Shared>, String> {
        let shared = Arc::new(Shared {
            inputs: Mutex::new(inputs),
            hwnd: AtomicIsize::new(0),
            rect: Mutex::new(CatRect::default()),
            cmds: Mutex::new(vec![]),
        });
        let cb = Arc::new(Callbacks { on_click: Box::new(on_click), on_dropped: Box::new(on_dropped) });
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let sh = shared.clone();
        std::thread::Builder::new()
            .name("purrca-cat".into())
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(std::ptr::null());
                let class = wide("PurrcaCat");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(wndproc),
                    hInstance: hinst,
                    lpszClassName: class.as_ptr(),
                    hCursor: LoadCursorW(std::ptr::null_mut(), IDC_HAND),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&wc);
                let title = wide("Purrca");
                let hwnd = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                    class.as_ptr(),
                    title.as_ptr(),
                    WS_POPUP,
                    start_pos.map(|p| p.0).unwrap_or(0),
                    start_pos.map(|p| p.1).unwrap_or(0),
                    BASE_W as i32,
                    BASE_H as i32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    hinst,
                    std::ptr::null(),
                );
                if hwnd.is_null() {
                    let _ = tx.send(Err("Couldn't create the cat window".into()));
                    return;
                }
                sh.hwnd.store(hwnd as isize, Ordering::SeqCst);
                let now = Instant::now();
                let seed = now.elapsed().as_nanos() as u64 ^ (hwnd as u64) ^ std::process::id() as u64 ^ 0x9E37_79B9_7F4A_7C15;
                let mut state = State {
                    shared: sh.clone(),
                    cb,
                    hwnd,
                    brain: Brain::new((0.0, 0.0), now, seed),
                    inputs,
                    dpi: 1.0,
                    scale: 1.0,
                    size: (0, 0),
                    area: Area { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 },
                    frames: Frames {
                        size: (0, 0),
                        cat_id: None,
                        cat: vec![],
                        bubbles: HashMap::new(),
                        bubble_size: (0, 0),
                        heart: None,
                    },
                    surface: None,
                    last_view: None,
                    pressed: None,
                    dragging: false,
                };
                state.refresh_metrics();
                // Use the saved spot only if it's still on a connected screen.
                let on_screen = start_pos
                    .map(|(x, y)| !MonitorFromPoint(POINT { x: x + 20, y: y + 20 }, MONITOR_DEFAULTTONULL).is_null())
                    .unwrap_or(false);
                state.brain.pos = match (on_screen, start_pos) {
                    (true, Some((x, y))) => (x as f64, y as f64),
                    _ => home_pos(state.size, state.dpi),
                };
                state.draw(now);
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                state.schedule(now);
                STATE.with(|s| *s.borrow_mut() = Some(state));
                let _ = tx.send(Ok(()));

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                STATE.with(|s| *s.borrow_mut() = None);
                sh.hwnd.store(0, Ordering::SeqCst);
            })
            .map_err(|e| e.to_string())?;
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(shared),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("The cat window didn't start in time".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> Inputs {
        Inputs { busy: false, unread: false, waiting: false, chat_open: false, wander: true, floor: true, speed: 1.0, cat_scale: 1.0 }
    }

    #[test]
    fn frames_decode_and_scale() {
        for a in [&sprites::WALK, &sprites::SIT, &sprites::SLEEP, &sprites::HELD, &sprites::FLICK, &sprites::BLINK] {
            for f in a.frames {
                let px = decode_scaled(f, 150, 130).expect("decodes");
                assert_eq!(px.len(), 150 * 130);
            }
        }
        let sit = decode_scaled(sprites::SIT.frames[0], 150, 130).unwrap();
        // corners are transparent, the middle of the body is opaque fur
        assert_eq!(sit[0] >> 24, 0);
        assert_eq!(sit[100 * 150 + 75] >> 24, 255);
        // premultiplied: no channel brighter than alpha
        assert!(sit.iter().all(|p| {
            let a = p >> 24;
            (p >> 16 & 0xff) <= a && (p >> 8 & 0xff) <= a && (p & 0xff) <= a
        }));
    }

    #[test]
    fn wanders_along_the_floor_and_stays_on_screen() {
        let area = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 };
        let size = (150.0, 130.0);
        let t0 = Instant::now();
        let mut b = Brain::new((1700.0, 910.0), t0, 42);
        let i = inputs();
        let mut walked = false;
        for k in 0..20_000 {
            let now = t0 + Duration::from_millis(k * 33);
            b.tick(now, &i, &area, size, 1.0);
            if b.pose == Pose::Walk {
                walked = true;
            }
            assert!(b.pos.0 >= 0.0 && b.pos.0 <= 1920.0 - 150.0, "{:?}", b.pos);
            assert!((b.pos.1 - 910.0).abs() < 0.5, "should stay on the floor: {:?}", b.pos);
        }
        assert!(walked);
    }

    #[test]
    fn sits_with_a_bubble_while_the_agent_works() {
        let area = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1040.0 };
        let t0 = Instant::now();
        let mut b = Brain::new((1700.0, 910.0), t0, 7);
        let mut i = inputs();
        // get it walking
        let mut now = t0;
        while b.pose != Pose::Walk {
            now += Duration::from_millis(500);
            b.tick(now, &i, &area, (150.0, 130.0), 1.0);
        }
        i.busy = true;
        now += Duration::from_millis(33);
        b.tick(now, &i, &area, (150.0, 130.0), 1.0);
        assert_eq!(b.pose, Pose::Sit);
        assert!(b.target.is_none());
        assert_eq!(b.view(now, &i).bubble.map(|x| x.0), Some(Bubble::Dots));
        i.waiting = true;
        assert_eq!(b.view(now, &i).bubble.map(|x| x.0), Some(Bubble::Ask));
        // while sitting with nothing animating, it sleeps between frames
        i = inputs();
        i.chat_open = true;
        let wake = b.next_wake(now, &i);
        assert!(wake >= Duration::from_millis(30));
    }

    #[test]
    fn idle_cat_wakes_rarely() {
        let t0 = Instant::now();
        let b = Brain::new((0.0, 0.0), t0, 3);
        let mut i = inputs();
        i.wander = false;
        let wake = b.next_wake(t0, &i);
        assert!(wake >= Duration::from_millis(1000), "{wake:?}");
    }
}
