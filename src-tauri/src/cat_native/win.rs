//! The Win32 window: crisp whole-number pixel scaling, speech bubbles, vsync-paced motion
//! while moving, and a fully idle thread otherwise.

use super::menu::*;
use super::replies::{FinishedReply, ReplyNotices};
use super::speech::ReviewSpeech;
use super::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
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
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClassNameW, GetCursorPos, GetForegroundWindow, IsIconic,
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

/// The bubble (its kind and target) a widget notice came from.
pub type WidgetSource = (String, String);

struct Speech {
    text: String,
    dur: Duration,
    /// Set for a widget's notice: it can be cut short when that bubble goes.
    source: Option<WidgetSource>,
    clip: Option<crate::kind_animation::Clip>,
}

fn reply_teaser(agent: &str, preview: Option<&str>) -> String {
    match preview {
        Some(text) => format!("{agent}: {text}"),
        None => format!("{agent} replied · click me"),
    }
}

pub struct Shared {
    inputs: Mutex<Inputs>,
    hwnd: AtomicIsize,
    rect: Mutex<CatRect>,
    home: Mutex<bool>,
    speech: Mutex<ReviewSpeech<Speech>>,
    update_request: Mutex<Option<String>>,
    /// The selected agent's name, a fallback for status words.
    agent: Mutex<String>,
    /// Things she might say when you rest the pointer on her (from the companion).
    hover_lines: Mutex<Vec<String>>,
    replies: Mutex<ReplyNotices>,
    notification_hit: Mutex<Option<(f64, f64, f64, f64)>>,
    /// What's due, said when you point at her "Due" bubble.
    due: Mutex<Option<String>>,
    /// Frantic about something due, or calm again (asked from elsewhere: see `set_frantic`).
    frantic_req: Mutex<Option<bool>>,
    hop_req: Mutex<bool>,
    farewell_req: Mutex<Option<String>>,
    /// Extra bubbles you added in Settings (after Chat and Settings).
    shortcuts: Mutex<Vec<ShortcutBubble>>,
    /// How many are left to do on each of yours that keeps a list (0: none, or no list).
    left: Mutex<Vec<u32>>,
    /// The order her menu bubbles sit in (yours, saved).
    menu_order: Mutex<Vec<usize>>,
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
    approving: std::sync::atomic::AtomicBool,
    chat_tucking: std::sync::atomic::AtomicBool,
    approval_side: std::sync::atomic::AtomicI8,
    /// Light or dark as you chose in Settings: 0 as Windows is set, 1 light, 2 dark.
    theme: AtomicU8,
    /// Where her menu's bubbles are while it's out (centre and radius, screen px).
    menu_spots: Mutex<Vec<(f64, f64, f64)>>,
    /// The widget bubbles that still exist: notices from any other stop at once.
    widget_sources: Mutex<Option<Vec<WidgetSource>>>,
}

impl Shared {
    pub fn update(&self, f: impl FnOnce(&mut Inputs)) {
        if let Ok(mut i) = self.inputs.lock() {
            f(&mut i);
            if let Ok(mut speech) = self.speech.lock() {
                speech.set_waiting(i.waiting);
            }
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
        self.queue_speech(text, dur, None, None);
    }

    /// A widget's notice: its optional animation plays on Luna herself, then its words
    /// (if any) appear. It can appear beside Chat, but never beside Review request.
    pub fn say_widget_notice(&self, text: String, dur: Duration, clip: Option<crate::kind_animation::Clip>, source: WidgetSource) {
        self.queue_speech(text, dur, Some(source), clip);
    }

    /// Only these widget bubbles remain: drop and stop notices from any other.
    pub fn keep_widget_sources(&self, active: Vec<WidgetSource>) {
        if let Ok(mut pending) = self.speech.lock() {
            pending.discard_if(|notice| notice.source.as_ref().is_some_and(|s| !active.contains(s)));
        }
        if let Ok(mut keep) = self.widget_sources.lock() {
            *keep = Some(active);
        }
        self.wake();
    }

    fn queue_speech(&self, text: String, dur: Duration, source: Option<WidgetSource>, clip: Option<crate::kind_animation::Clip>) {
        if let Ok(mut pending) = self.speech.lock() {
            // Don't lose a widget's notice and its clip to ordinary speech before the UI reads them.
            let widget = source.is_some();
            if !pending.offer(Speech { text, dur, source, clip }, |old| widget || old.source.is_none()) {
                return;
            }
        }
        self.wake();
    }
    pub fn announce_update(&self, version: String) {
        if let Ok(mut request) = self.update_request.lock() {
            *request = Some(version);
        }
        self.wake();
    }
    /// Show the Chat / Settings and local bubbles around Luna.
    pub fn show_menu(&self) {
        if let Ok(mut m) = self.menu_req.lock() {
            *m = true;
        }
        self.wake();
    }
    /// Her chat's page changed side or size: she carries its window anew at once.
    pub fn chat_moved(&self) {
        self.wake();
    }
    /// Carry her chat's window (0 to stop), placed by `chat_spot`.
    pub fn attach_bubble(&self, hwnd: isize, size: (i32, i32)) {
        self.attach_window(hwnd, size, 0);
        self.chat_attached.store(hwnd != 0, Ordering::SeqCst);
        if hwnd == 0 {
            self.set_chat_tucking(false);
        }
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
    pub fn sync_unread(&self, unread: Vec<u64>) {
        if let Ok(mut replies) = self.replies.lock() {
            replies.sync_unread(unread);
        }
        self.wake();
    }
    /// The approval panel is on screen (the "Review request" pill has gone into it meanwhile).
    pub fn set_approving(&self, on: bool) {
        if !on { self.approval_side.store(0, Ordering::SeqCst); }
        let changed = if let Ok(mut speech) = self.speech.lock() {
            speech.set_panel_open(on);
            self.approving.swap(on, Ordering::SeqCst) != on
        } else {
            self.approving.swap(on, Ordering::SeqCst) != on
        };
        if changed { self.wake(); }
    }
    pub fn set_approval_side(&self, up: bool) {
        self.approval_side.store(if up { 1 } else { -1 }, Ordering::SeqCst);
        self.wake();
    }
    pub fn set_chat_tucking(&self, on: bool) {
        if self.chat_tucking.swap(on, Ordering::SeqCst) != on {
            self.wake();
        }
    }
    pub fn notify_finished(&self, chat: u64, agent: &str, preview: Option<&str>) {
        if let Ok(mut replies) = self.replies.lock() {
            replies.push(FinishedReply { chat, teaser: reply_teaser(agent, preview) });
        }
        self.wake();
    }
    pub fn on_notification(&self, x: i32, y: i32) -> bool {
        self.notification_hit.lock().ok().and_then(|r| *r).is_some_and(|(l, t, w, h)| {
            let (x, y) = (x as f64, y as f64);
            x >= l && x <= l + w && y >= t && y <= t + h
        })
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
    /// How many are left on each of your bubbles' lists: shown on her menu bubble.
    pub fn set_left(&self, left: Vec<u32>) {
        let changed = self.left.lock().map(|mut l| std::mem::replace(&mut *l, left.clone()) != left).unwrap_or(false);
        if changed {
            self.wake();
        }
    }
    pub fn set_menu_order(&self, order: Vec<usize>) {
        if let Ok(mut o) = self.menu_order.lock() {
            *o = order;
        }
    }
    /// Luna is quitting: she waves goodbye and walks off. `gone()` turns true when done.
    pub fn farewell(&self, text: String) {
        if let Ok(mut f) = self.farewell_req.lock() {
            *f = Some(text);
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
    /// Something's nearly due or past due, not done: she leaps at the pointer and swats at
    /// it until it's done (`false`: calm again).
    pub fn set_frantic(&self, on: bool) {
        if let Ok(mut f) = self.frantic_req.lock() {
            *f = Some(on);
        }
        self.wake();
    }
    /// A happy little hop (e.g. when a long task is done).
    /// Light or dark as you chose (None: as Windows is set).
    pub fn set_theme(&self, dark: Option<bool>) {
        self.theme.store(match dark { None => 0, Some(false) => 1, Some(true) => 2 }, Ordering::SeqCst);
        self.wake();
    }
    fn dark(&self) -> bool {
        match self.theme.load(Ordering::SeqCst) {
            1 => false,
            2 => true,
            _ => theme_is_dark(),
        }
    }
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

/// Her poses, each decoded the first time it's drawn (so there's no list of them to keep).
type Frames = std::collections::HashMap<AnimId, Vec<(Vec<[u8; 4]>, usize, usize)>>;

/// What Luna tells the app.
pub struct Handlers {
    /// Ctrl+Alt+L: open or close the chat.
    pub on_click: Box<dyn Fn() + Send + Sync>,
    /// Clicked her while her chat is open: bring it to the front (never close it).
    pub on_focus_chat: Box<dyn Fn() + Send + Sync>,
    /// Put down somewhere after being carried: where.
    pub on_dropped: Box<dyn Fn(i32, i32) + Send + Sync>,
    pub on_moment: Box<dyn Fn(Moment) + Send + Sync>,
    /// A bubble in her menu was clicked: 0 chat, 1 settings.
    pub on_menu: Box<dyn Fn(usize) + Send + Sync>,
    /// The menu bubbles were rearranged: their new order, left to right.
    pub on_reorder: Box<dyn Fn(Vec<usize>) + Send + Sync>,
    /// Her status bubble was clicked (or her, while she's frantic about something due).
    pub on_status: Box<dyn Fn(Status, bool) + Send + Sync>,
    pub on_update_shown: Box<dyn Fn(String) + Send + Sync>,
    /// Files dropped on her: their paths.
    pub on_files: Box<dyn Fn(Vec<String>) + Send + Sync>,
}

/// The menu bubbles that pop out of Luna when you click her.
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
    source: Option<WidgetSource>,
    clip: Option<crate::kind_animation::Clip>,
}

impl Bubble {
    fn widget_notice(&self) -> bool {
        self.source.is_some()
    }

    fn speech_at(&self, reduced_motion: bool) -> Instant {
        self.since + self.clip.as_ref().filter(|_| !reduced_motion)
            .map_or(Duration::ZERO, |clip| clip.duration())
    }
}

const STATUS_MORPH_TIME: f64 = 0.22;

#[derive(Clone, PartialEq)]
enum BubbleInk {
    Dots,
    Words(String),
    Pill(String),
}

impl BubbleInk {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Dots => None,
            Self::Words(text) | Self::Pill(text) => Some(text),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&self, cv: &mut Canvas, shape: &BubbleShape, mask: Option<&(Vec<u8>, i32, i32)>, theme: &BubbleTheme, phase: f64, hovered: bool, boost: bool) {
        let dpi = shape.dpi;
        if shape.opacity <= 0.0 {
            return;
        }
        if *self == Self::Dots {
            for i in 0..3 {
                let wave = 0.5 + 0.5 * (std::f64::consts::TAU * (phase / 1.2) - i as f64 * 0.9).sin();
                let r = 2.6 * dpi * (0.85 + 0.15 * wave);
                let (px, py) = shape.working_dot_center(i);
                let (ink, alpha) = if hovered { (theme.ink, 0.75 + 0.25 * wave) }
                    else { (theme.muted, 0.35 + 0.65 * wave) };
                paint_dot(cv, px, py, r, ink, alpha * shape.opacity);
            }
        } else if let Some((cov, tw, th)) = mask {
            let marker = if matches!(self, Self::Pill(_)) { 12.0 * dpi } else { 0.0 };
            let x = (shape.x + (shape.w - *tw as f64 - marker) / 2.0).round();
            let y = (shape.y + (shape.h - *th as f64) / 2.0).round();
            if marker > 0.0 {
                let (px, py) = shape.map(x + 3.5 * dpi, shape.y + shape.h / 2.0);
                paint_dot(cv, px, py, 3.5 * dpi, theme.ink, shape.opacity);
            }
            paint_text(cv, shape, cov, *tw, *th, x + marker.round(), y, theme.ink, boost);
        }
    }
}

struct StatusMorph {
    from: BubbleShape,
    ink: BubbleInk,
    since: Instant,
}
struct StatusVisual {
    shape: BubbleShape,
    ink: BubbleInk,
    morph: Option<StatusMorph>,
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
    speech_epoch: u64,
    /// Rendered text (coverage mask) cache: (text, dpi) → (mask, w, h)
    glyph_cache: Vec<CachedGlyphs>,
    update_notice: crate::updates::Notice,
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
    /// The status bubble over her (working dots, "Reply", "Review request"): x, y, w, h. A
    /// click on it opens the chat.
    status_hit: Option<(f64, f64, f64, f64)>,
    status_target: Option<Status>,
    status_visual: Option<StatusVisual>,
    /// It's being pressed (it dips a little, like her menu bubbles).
    status_pressed: Option<Status>,
    status_press_at: (i32, i32),
    /// The pointer is on it: where it came in (a preview fits to that point once per hover).
    status_hover: Option<(f64, f64)>,
    /// Where Luna was drawn (x, y, w, h), for telling her apart from her menu.
    cat_box: (i32, i32, i32, i32),
    /// The mouse is being tracked for WM_MOUSELEAVE.
    tracking: bool,
    bubble_last: (i32, i32, isize),
    /// Which side of her the window she carries (her chat, a site's page) is on, if any:
    /// her menu comes out on the other side, so it never covers it.
    carried_above: Option<bool>,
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
    /// Resting on "Review request" opens what's waiting: since when, and whether this visit of
    /// the pointer already opened it (closing it doesn't reopen it until you come back).
    ask_hover: Option<(Instant, bool)>,
    /// "Review request" opened its panel (when, and whether the panel has come out yet). The
    /// pill sinks into Luna as the panel grows out of her, and stays away until it closes.
    ask_panel: Option<(Instant, bool)>,
    /// The pill sinking into Luna: its last shape and words, and since when.
    status_exit: Option<(BubbleShape, BubbleInk, Instant)>,
}

/// How long the pointer rests on "Review request" before the approval panel opens by itself:
/// long enough that passing over it doesn't open anything.
const ASK_HOVER_OPEN: Duration = Duration::from_millis(35);
/// The pill lifts toward you over this long while the pointer rests on it.
const ASK_HOVER_LIFT: f64 = 0.035;
/// How long the pill takes to sink into Luna (exits accelerate and are quicker).
const STATUS_EXIT_TIME: f64 = 0.09;
/// A panel that was asked for but never came out gives the pill back after this long.
const ASK_PANEL_WAIT: Duration = Duration::from_secs(5);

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
static MANROPE: &[u8] = include_bytes!("../../fonts/LunaManrope.ttf");
fn load_fonts() {
    use windows_sys::Win32::Graphics::Gdi::AddFontMemResourceEx;
    let n = 0u32;
    unsafe { AddFontMemResourceEx(MANROPE.as_ptr() as *const _, MANROPE.len() as u32, std::ptr::null(), &n) };
}

/// A bubble's own icon (its site's, its app's, its kind's), redrawn in her line style:
/// white marks on clear. The same in her menu and in Settings.
pub fn glyph_of(b: &ShortcutBubble) -> Option<Image> {
    match (&b.picture, &b.exe) {
        (Some(pic), _) => glyph_of_png(&std::fs::read(pic).ok()?),
        (None, Some(exe)) => app_icon(exe).map(|(px, w, h)| (themed_glyph(&px, w, h), w, h)),
        _ => None,
    }
}

/// A picture (PNG bytes) in her line style, as `glyph_of` draws a bubble's.
pub fn glyph_of_png(bytes: &[u8]) -> Option<Image> {
    let (px, w, h) = decode_rgba(bytes)?;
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
                if self.hidden && self.leaving.is_none() {
                    let opacity = self.fade_value(now);
                    self.hidden = false;
                    self.fade_from = (opacity, now);
                    unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
                }
            }
            let dark = self.shared.dark();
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
    fn carry(&mut self, base_x: i32, base_y: i32, cw: i32, ch: i32) -> Option<(f64, f64, f64, f64)> {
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
                    crate::util::bubble_spot(cat, work, self.dpi, bw_ as f64, bh_ as f64, self.carried_above)
                };
                self.carried_above = Some(above);
                let y = if above { y - gap } else { y + gap };
                if (x, y, bh) != self.bubble_last {
                    self.bubble_last = (x, y, bh);
                    unsafe {
                        SetWindowPos(bh as HWND, std::ptr::null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                    }
                }
                return Some((x as f64, y as f64, bw_ as f64, bh_ as f64));
            }
        }
        None
    }

    fn fading(&self, now: Instant) -> bool {
        now - self.fade_from.1 < Duration::from_millis(if self.leaving.is_some() { 720 } else { 320 })
    }

    /// Which side of her the menu's row goes on: the other side of her from her open chat
    /// (or a site's page), never over it, or either side of her when there's no room
    /// there; otherwise under her, or over her when there's no room under her.
    fn menu_side(&self, shown: usize, dots: Option<(DotsSide, f64)>) -> MenuSide {
        let (cx, cy, cw, ch) = self.cat_box;
        let (ui, a) = (self.ui(), self.area);
        let d = MENU_D * ui;
        let room_below = (cy + ch) as f64 + 10.0 * ui + d + 20.0 * ui <= a.y + a.h;
        let room_above = cy as f64 - 8.0 * ui - d - 20.0 * ui >= a.y;
        let panel = self.carried_above.filter(|_| self.inputs.chat_open);
        let approval = match self.shared.approval_side.load(Ordering::SeqCst) {
            1 => Some(DotsSide::Above),
            -1 => Some(DotsSide::Below),
            _ => None,
        };
        let (above, beside_her) = match (panel, approval.or_else(|| dots.map(|p| p.0))) {
            // The panel and dots have already claimed the two vertical positions.
            (Some(_), Some(DotsSide::Above | DotsSide::Below)) => (false, true),
            (Some(true), _) | (None, Some(DotsSide::Above)) => (false, !room_below),
            (Some(false), _) | (None, Some(DotsSide::Below)) => (true, !room_above),
            (None, _) => (!room_below, false),
        };
        let cat = Self::menu_span(cx as f64, cw as f64, dots);
        let beside = beside_her.then(|| menu_left_count(shown, cat, (a.x, a.w), d, 10.0 * ui));
        MenuSide { above, beside }
    }

    /// The side a reply or "Review request" pill takes (as last drawn): her menu row
    /// keeps clear of it, as it does of the working dots.
    fn notice_claim(&self) -> Option<(DotsSide, f64)> {
        if !matches!(self.status_target, Some(Status::Ask | Status::Finished(_) | Status::Alert)) {
            return None;
        }
        let (x, _, w, _) = self.status_hit?;
        let (cx, _, cw, _) = self.cat_box;
        let pad = w + 6.0 * self.ui();
        Some(if x + w <= cx as f64 { (DotsSide::Left, pad) }
            else if x >= (cx + cw) as f64 { (DotsSide::Right, pad) }
            else { (if self.notice_above() { DotsSide::Above } else { DotsSide::Below }, 0.0) })
    }

    fn notice_above(&self) -> bool {
        self.status_hit.is_none_or(|(_, by, _, bh)| by + bh <= self.cat_box.1 as f64 + self.ui())
    }

    fn menu_span(x: f64, w: f64, dots: Option<(DotsSide, f64)>) -> (f64, f64) {
        match dots {
            Some((DotsSide::Left, pad)) => (x - pad, w + pad),
            Some((DotsSide::Right, pad)) => (x, w + pad),
            _ => (x, w),
        }
    }

    fn open_menu(&mut self, now: Instant) {
        if self.menu.as_ref().map(|m| m.closing.is_none()).unwrap_or(false) {
            return;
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
        let n = 2 + extra.len();
        let saved = self.shared.menu_order.lock().map(|o| o.clone()).unwrap_or_default();
        let order = menu_order(&saved, n);
        let mut slot = vec![0.0; n];
        for (place, &item) in order.iter().enumerate() {
            slot[item] = place as f64;
        }
        let dots = if self.status_target == Some(Status::Dots) {
            let (x, y, w, h) = self.cat_box;
            let dpi = self.ui();
            let (shape, side) = working_dots_shape((x as f64, y as f64, w as f64, h as f64),
                x as f64 + w as f64 / 2.0, self.area, dpi, self.carried_above);
            Some((side, shape.w + 6.0 * dpi))
        } else { self.notice_claim() };
        let side = self.menu_side(order.len(), dots);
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
        self.menu_hits.iter().position(|(cx, cy, r)| has_geometry(*cx, *cy, *r) && (x as f64 - cx).hypot(y as f64 - cy) <= r + 2.0)
    }

    fn update_shown(&mut self) {
        if let Some(version) = self.update_notice.acknowledge() {
            let cb = self.cb.clone();
            std::thread::spawn(move || (cb.on_update_shown)(version));
        }
    }

    // Run at paint time too: the agent can signal a request between the input
    // tick and painting the layered window, and some speech is made by paint.
    fn silence_for_review(&mut self) -> bool {
        let (muted, epoch) = self.shared.speech.lock().map(|speech| speech.state()).unwrap_or((true, self.speech_epoch));
        if epoch != self.speech_epoch {
            self.speech_epoch = epoch;
            self.bubble = None;
            self.label = None;
            self.hover_line = None;
            // A previous hover teaser must not blend into the Review request pill.
            if self.status_visual.as_ref().is_some_and(|visual| matches!(visual.ink, BubbleInk::Words(_))) {
                self.status_visual = None;
            }
            self.last_key = None;
        }
        muted
    }

    fn take_inputs(&mut self, now: Instant) {
        let review_silent = self.silence_for_review();
        if self.leaving.is_some() {
            return;
        }
        let farewell = self.shared.farewell_req.lock().ok().and_then(|mut request| request.take());
        if let Some(text) = farewell {
            self.leaving = Some((now, false));
            self.close_menu(now);
            self.dragging = false;
            self.pressed = None;
            self.status_pressed = None;
            self.status_hover = None;
            self.status_hit = None;
            self.status_target = None;
            if let Ok(mut replies) = self.shared.replies.lock() {
                replies.clear_timed();
            }
            self.brain.begin_farewell(now, !self.reduced_motion);
            self.bubble = (!review_silent).then(|| Bubble { text, since: now, until: now + Duration::from_millis(2600), source: None, clip: None });
            self.last_key = None;
            return;
        }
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
        if let Some(on) = self.shared.frantic_req.lock().ok().and_then(|mut f| f.take()) {
            self.brain.set_frantic(on);
        }
        if self.shared.hop_req.lock().map(|mut m| std::mem::replace(&mut *m, false)).unwrap_or(false) && !Brain::working(&self.inputs) {
            let _ = self.brain.hop(now);
        }
        if self.shared.menu_req.lock().map(|mut m| std::mem::replace(&mut *m, false)).unwrap_or(false) {
            self.open_menu(now);
        }
        if self.inputs.chat_open && !self.was_chat_open {
            self.close_menu(now); // the chat just opened: the menu has done its job
            // Conversation fades away when Chat opens; a widget's notice is separate.
            if let Some(b) = self.bubble.as_mut().filter(|b| !b.widget_notice()) {
                b.until = b.until.min(now);
            }
        }
        self.was_chat_open = self.inputs.chat_open;
        if let Some(version) = self.shared.update_request.lock().ok().and_then(|mut request| request.take()) {
            self.update_notice.queue(version);
        }
        if let Some(sp) = self.shared.speech.lock().ok().and_then(|mut pending| pending.take()) {
            // Ordinary speech stays out of Chat and does not cut a widget's notice short.
            let widget_notice_showing = self.bubble.as_ref().is_some_and(|b| b.widget_notice() && now < b.until);
            if !self.hidden && (sp.source.is_some() || (!self.inputs.chat_open && !widget_notice_showing)) {
                let mut b = Bubble { text: sp.text, since: now, until: now, source: sp.source, clip: sp.clip };
                // An animation alone ends with its last frame; words stay for their time.
                b.until = b.speech_at(self.reduced_motion) + if b.text.is_empty() { Duration::ZERO } else { sp.dur };
                self.bubble = Some(b);
            }
        }
        // A widget bubble was removed or its widget deleted: its notice stops now.
        if let Some(active) = self.shared.widget_sources.lock().ok().and_then(|mut keep| keep.take()) {
            if self.bubble.as_ref().is_some_and(|b| b.source.as_ref().is_some_and(|s| !active.contains(s))) {
                self.bubble = None;
                self.last_key = None;
            }
        }
    }

    /// One step of life; returns moments for Luna to talk about.
    /// Rest the pointer on "Review request" and its panel opens, as a click on it would.
    /// Not while she's carried, pressed or leaving, nor over a panel that's already open.
    fn open_ask_on_hover(&mut self, now: Instant) {
        // The panel "Review request" opened: the pill stays away until the page leaves its
        // approval view (closed, or back to a chat), the request is answered, or the panel
        // never came out.
        let approving = self.shared.approving.load(Ordering::SeqCst);
        if let Some((asked, seen)) = self.ask_panel {
            let left = seen && !approving;
            if !self.inputs.waiting || left || (!seen && now.duration_since(asked) >= ASK_PANEL_WAIT) {
                self.ask_panel = None;
                self.last_key = None;
            } else if approving {
                self.ask_panel = Some((asked, true));
            }
        }
        if self.ask_panel.is_some() || approving {
            // The pill coming back under a resting pointer must not open it all over again.
            self.ask_hover = Some((now, true));
            return;
        }
        let mut pt = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut pt) };
        if !(self.status_target == Some(Status::Ask) && self.on_status(pt.x, pt.y)) {
            // Only a pointer that's really off a pill on screen lets it open again.
            if self.status_hit.is_some() {
                self.ask_hover = None;
            }
            return;
        }
        let resting = self.ask_resting();
        let (since, opened) = self.ask_hover.get_or_insert((now, false));
        if !resting {
            *since = now; // the wait starts over once it's possible
            return;
        }
        if !*opened && now.duration_since(*since) >= ASK_HOVER_OPEN {
            *opened = true;
            self.ask_panel = Some((now, false));
            self.last_key = None;
            let cb = self.cb.clone();
            let pill_up = self.notice_above();
            std::thread::spawn(move || (cb.on_status)(Status::Ask, pill_up));
        }
    }

    /// The pointer rests on "Review request" and nothing else is going on with her.
    fn ask_resting(&self) -> bool {
        self.inputs.waiting_elsewhere && self.status_target == Some(Status::Ask)
            && self.status_hover.is_some() && self.leaving.is_none()
            && !self.dragging && self.pressed.is_none() && self.status_pressed.is_none()
            && self.ask_panel.is_none() && !self.shared.approving.load(Ordering::SeqCst)
            && !self.shared.chat_tucking.load(Ordering::SeqCst)
    }

    fn ask_hover_wait(&self, now: Instant) -> Option<Duration> {
        let (since, opened) = self.ask_hover?;
        (!opened && self.ask_resting())
            .then(|| (since + ASK_HOVER_OPEN).saturating_duration_since(now).max(Duration::from_millis(1)))
    }

    /// 0..1: how far the resting pointer has lifted "Review request" toward you.
    fn ask_lift(&self, now: Instant) -> f64 {
        match self.ask_hover {
            Some((since, false)) if self.ask_resting() => {
                if self.reduced_motion { 1.0 } else { smoothstep(now.duration_since(since).as_secs_f64() / ASK_HOVER_LIFT) }
            }
            _ => 0.0,
        }
    }

    fn step(&mut self, now: Instant) -> Vec<Moment> {
        self.poll_environment(now, false);
        if self.hidden {
            if self.fading(now) {
                self.last_key = None;
                self.draw(now);
            } else {
                if !self.window_hidden {
                    self.window_hidden = true;
                    unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                }
                if self.leaving.is_some() {
                    self.shared.gone.store(true, Ordering::SeqCst);
                }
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
        self.open_ask_on_hover(now);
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
                if has_geometry(*cx, *cy, *rad) {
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
                let mine = self.menu_hit(pt.x, pt.y).is_some()
                    || (self.status_target == Some(Status::Dots) && self.on_status(pt.x, pt.y)) || {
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
            if fade_now {
                let opacity = self.fade_value(now);
                self.hidden = true;
                self.fade_from = (opacity, now);
            }
            inputs.wander = false;
        }
        inputs.menu_open = self.menu.is_some();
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
                || self.status_visual.as_ref().is_some_and(|v| v.morph.is_some())
                || self.status_exit.is_some()
                || self.ask_hover.is_some_and(|(since, opened)| !opened && self.ask_resting()
                    && now.duration_since(since).as_secs_f64() < ASK_HOVER_LIFT + 0.05)
                || self.update_notice.animating(now)
                || self.bubble.as_ref().is_some_and(|b| {
                    now < b.speech_at(self.reduced_motion) + Duration::from_millis(700) || now > b.until
                })
                || self.label.as_ref().map(|(_, t)| now - *t < Duration::from_millis(600)).unwrap_or(false)
                || self.status_since.map(|(_, t)| now - t < Duration::from_millis(350)).unwrap_or(false)
                || self.menu.as_ref().map(|m| now - m.since < Duration::from_millis(700) || m.closing.is_some() || !m.settled || self.pointer_near_menu()).unwrap_or(false))
    }

    fn next_wait(&self, now: Instant) -> Duration {
        if self.hidden {
            return Duration::from_millis(1000);
        }
        let mut d = self.brain.next_event(now, &self.inputs).min(Duration::from_millis(250));
        if let Some(w) = self.ask_hover_wait(now) {
            d = d.min(w);
        }
        if let Some(b) = &self.bubble {
            d = d.min(b.until.saturating_duration_since(now).max(Duration::from_millis(15)));
        }
        // the working dots breathe smoothly (25 fps is plenty for that, and cheap)
        if self.status_target == Some(Status::Dots) {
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

    fn frame(&mut self, id: AnimId, index: usize) -> Option<&(Vec<[u8; 4]>, usize, usize)> {
        let f = self.frames.entry(id).or_insert_with(|| anim(id).frames.iter().filter_map(|f| decode_rgba(f)).collect());
        f.get(index.min(f.len().saturating_sub(1)))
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
        let review_silent = self.silence_for_review();
        let w = self.world();
        let mut view = self.brain.view(now, &self.inputs, &w);
        if self.reduced_motion && view.laptop.is_some() {
            let working = Brain::working(&self.inputs);
            view.anim = if working { AnimId::Reach } else { AnimId::Sit };
            view.index = 0;
            view.laptop = working.then_some(2);
        }
        let k = self.k;
        let (cw, ch) = (SPRITE_W as i32 * k, SPRITE_H as i32 * k);
        // where she stands; her hops, squishes and wiggles are drawn on top of this, so
        // the things attached to her (words, chat) stay still while she moves
        let base_x = self.brain.pos.0.round() as i32;
        let cx = base_x + view.dx;
        let base_y = self.brain.pos.1.round() as i32;
        let cy = base_y + view.dy;
        let panel = self.carry(base_x, base_y, cw, ch);
        // The widget's strip takes the place of this very sprite, not a second Luna.
        let clip_frame = if self.reduced_motion || self.leaving.is_some() { None } else {
            self.bubble.as_ref().and_then(|b| {
                let clip = b.clip.as_ref()?;
                let frame = clip.frame(now.saturating_duration_since(b.since))?;
                let spot = clip.place((base_x, base_y), k, view.left, self.area, panel);
                Some((frame, spot, clip.width, clip.height, clip.body(spot)))
            })
        };

        // What appears above her head: something she says, a hover hint, or her status.
        let dpi = self.ui();
        let (reply, unread, grouped) = self.shared.replies.lock().map(|mut replies| {
            let count = replies.unread_count();
            let reply = if self.leaving.is_none() {
                replies.advance(now, review_silent, self.status_hover.is_some(), self.status_pressed.is_some()).cloned()
            } else { None };
            (reply, count, replies.grouped())
        }).unwrap_or_default();
        let reply = reply.as_ref();
        let show_status = self.leaving.is_none() && !self.brain.is_held();
        // While the panel "Review request" opened is out, the pill has gone into it.
        let ask_tucked = self.ask_panel.is_some() || self.shared.approving.load(Ordering::SeqCst);
        let priority = show_status && self.inputs.waiting_elsewhere && !ask_tucked;
        let chat_tucking = self.shared.chat_tucking.load(Ordering::SeqCst);
        let had_ask = self.status_target == Some(Status::Ask);
        let previous_ask_side = had_ask.then(|| {
            self.status_visual.as_ref().map(|v| {
                let sh = &v.shape;
                if sh.tail_w == 0.0 {
                    if sh.x < base_x as f64 { DotsSide::Left } else { DotsSide::Right }
                } else if sh.tip.1 < sh.y { DotsSide::Below } else { DotsSide::Above }
            })
        }).flatten();
        let status = if approval_pill_visible(priority, chat_tucking, had_ask) { Some(Status::Ask) } else if ask_tucked || (self.inputs.waiting && chat_tucking) { None } else {
            reply.map(|r| Status::Finished(r.chat))
                .or_else(|| (grouped && show_status).then_some(Status::Alert))
                .or_else(|| view.status.map(|(st, _)| st).filter(|st| *st != Status::Ask))
        };
        // Use the same visible status for every painting branch, including the
        // animation before the score appears. Agent work itself is untouched.
        let (status, widget_notice_active) = status_during_widget_notice(status, self.bubble.as_ref().is_some_and(Bubble::widget_notice));
        let notification = matches!(status, Some(Status::Ask | Status::Finished(_) | Status::Alert));
        let working_dots = status == Some(Status::Dots);
        // Anchor to her resting position, not the animated head.
        let head_x = (base_x + cw / 2) as f64;
        let dots_shape = working_dots.then(|| working_dots_shape(
            (base_x as f64, base_y as f64, cw as f64, ch as f64), head_x, self.area, dpi, self.carried_above));
        let dots = dots_shape.map(|(shape, side)| (side, shape.w + 6.0 * dpi));
        let reply_label = if unread > 1 { format!("{unread} replies") } else { "Reply".into() };
        let update_age = self.update_notice.advance(now, !review_silent && show_status && !self.hidden
            && !self.inputs.chat_open && !Brain::working(&self.inputs)
            && status.is_none() && !widget_notice_active && self.menu.is_none() && !self.dragging);
        let spoken = self.bubble.as_ref().filter(|b| !review_silent && !b.text.is_empty() && !working_dots && !notification && now >= b.speech_at(self.reduced_motion));
        let is_spoken = update_age.is_some() || spoken.is_some();
        let widget_notice_spoken = spoken.is_some_and(Bubble::widget_notice);
        let target = if update_age.is_some() { Some(Status::Update) } else { status };
        let on_status = self.status_hover.is_some() && target.is_some();
        // (never over her open chat)
        let hover_ok = !widget_notice_active && self.leaving.is_none() && self.brain.hovering && !self.dragging && self.menu.is_none() && !self.inputs.chat_open && self.brain.hover_since.map(|t| now - t > Duration::from_millis(350)).unwrap_or(false);
        let agent = self.shared.agent.lock().map(|a| a.clone()).unwrap_or_default();
        let agent = if agent.is_empty() { "your agent".to_string() } else { agent };
        enum Over {
            // `rise`: whole pixels it still has to travel as it appears (never scaled, so
            // the words are drawn pixel-exact in every frame: no shimmer). One voice:
            // hover lines look exactly like everything else she says.
            Words { text: String, rise: f64, opacity: f64 },
            Dots,
            Pill { status: Status, text: String },
        }
        let over = if let Some(age) = update_age {
            let t = age.as_secs_f64();
            let fade = age.saturating_sub(crate::updates::Notice::HOLD).as_secs_f64()
                / crate::updates::Notice::FADE.as_secs_f64();
            let (rise, opacity) = if self.reduced_motion { (0.0, 1.0) }
                else { (((1.0 - settle(t, 0.3)) * 6.0 * dpi).round(), smoothstep(t / 0.16) * (1.0 - smoothstep(fade))) };
            Some(Over::Words { text: "A new version of me is out. Click for Settings.".into(), rise, opacity })
        } else if working_dots {
            // The shortcut is a real click target, not an ambient hover line.
            self.label = None;
            self.hover_line = None;
            Some(Over::Dots)
        } else if let Some(b) = spoken {
            let t = now.saturating_duration_since(b.speech_at(self.reduced_motion)).as_secs_f64();
            let e = if now > b.until { smoothstep((now - b.until).as_secs_f64() / 0.22) } else { 0.0 };
            let (rise, fade_in) = if self.reduced_motion { (0.0, 1.0) } else { ((1.0 - settle(t, 0.3)) * 6.0 * dpi + e * 3.0 * dpi, smoothstep(t / 0.16)) };
            Some(Over::Words { text: b.text.clone(), rise: rise.round(), opacity: fade_in * (1.0 - e) })
        // Resting on "Review request" opens its panel; it keeps its own words meanwhile.
        } else if !review_silent && status != Some(Status::Ask) && (hover_ok || (on_status && (notification || self.menu.is_none()))) {
            let text = match status {
                Some(Status::Dots | Status::Update) => unreachable!("dots and updates have their own presentation"),
                // what it said, so you know whether to open it now
                Some(Status::Alert) if unread > 1 => format!("{unread} unread chats — choose a reply"),
                Some(Status::Alert) => "Open the unread reply".into(),
                Some(Status::Finished(_)) => reply.map(|r| r.teaser.clone()).unwrap_or_else(|| reply_teaser(&agent, None)),
                Some(Status::Ask) => "Review request".into(),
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
            // Fading a hovered layered window to zero drops the mouse hit and flips
            // back to the pill. Keep status text solid; only animate ambient hover lines.
            let (rise, opacity) = if self.reduced_motion || on_status { (0.0, 1.0) } else { ((1.0 - settle(t, 0.26)) * 4.0 * dpi, smoothstep(t / 0.14)) };
            Some(Over::Words { text, rise: rise.round(), opacity })
        } else if self.menu.is_some() && !notification {
            self.label = None;
            self.hover_line = None;
            None
        } else {
            self.label = None;
            self.hover_line = None;
            match status {
                Some(Status::Dots | Status::Update) => unreachable!("dots and updates have their own presentation"),
                Some(Status::Alert) => Some(Over::Pill { status: Status::Alert, text: reply_label }),
                Some(status @ Status::Finished(_)) => Some(Over::Pill { status, text: "Reply".into() }),
                Some(Status::Ask) => Some(Over::Pill { status: Status::Ask, text: "Review request".into() }),
                Some(Status::Due) => Some(Over::Pill { status: Status::Due, text: "Due".into() }),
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
            Some(Over::Dots) => format!("dots|{}|{:?}|{on_status}", (phase * 25.0) as i64, dots.map(|p| p.0)),
            Some(Over::Pill { status, text }) => format!("{status:?}|{text}"),
            None => String::new(),
        };
        // the row's side follows her chat opening or closing: it turns round her to it
        if let Some(shown) = self.menu.as_ref().filter(|m| m.closing.is_none() && m.drag.is_none()).map(|m| m.order.len()) {
            let want = self.menu_side(shown, dots.or_else(|| self.notice_claim()));
            if let Some(m) = self.menu.as_mut().filter(|m| m.side != want) {
                m.turning = Some((m.side, now));
                m.side = want;
            }
        }
        let to_do = self.shared.left.lock().map(|l| l.clone()).unwrap_or_default();
        let menu_sig = self.menu.as_ref().map(|m| {
            format!(
                "{}|{:?}|{:?}|{:?}|{}|{to_do:?}",
                ((now - m.since).as_secs_f64() * 120.0).min(200.0) as i32,
                m.closing.map(|c| ((now - c).as_secs_f64() * 120.0) as i32),
                m.hover.map(|(i, t)| (i, ((now - t).as_secs_f64() * 120.0).min(80.0) as i32)),
                (m.pressed, m.hov.iter().chain(&m.slot).map(|h| (h * 200.0) as i32).collect::<Vec<_>>(), m.drag.as_ref().map(|g| (g.at.0 as i32, g.at.1 as i32)), m.side, m.turning.map(|(_, t)| ((now - t).as_secs_f64() * 120.0) as i32)),
                self.inputs.unread as u8 + 2 * self.inputs.waiting as u8
            )
        });
        // a status pill fading in changes every frame for a moment
        let status_fade = self.status_since.map(|(_, t)| ((now - t).as_secs_f64() * 60.0).min(30.0) as i32).unwrap_or(30);
        let ask_lift = if on_status && status == Some(Status::Ask) { self.ask_lift(now) } else { 0.0 };
        let exit_age = self.status_exit.as_ref().map(|(.., since)| ((now - *since).as_secs_f64() * 120.0) as i32);
        let key = (view.clone(), format!("{sig}|{target:?}|{status_fade}|{}|{:?}|{menu_sig:?}|{clip_frame:?}|{panel:?}|{}|{exit_age:?}|{ask_tucked}", self.dark, self.status_pressed, (ask_lift * 40.0) as i32), cx, cy);
        let moving_status = self.status_visual.as_ref().is_some_and(|v| v.morph.is_some());
        if !moving_status && self.last_key.as_ref() == Some(&key) {
            return;
        }
        let theme = BubbleTheme::new(self.dark);

        let ink = over.as_ref().map(|o| match o {
            Over::Dots => BubbleInk::Dots,
            Over::Words { text, .. } => BubbleInk::Words(text.clone()),
            Over::Pill { text, .. } => BubbleInk::Pill(text.clone()),
        });
        // The pill "Review request" sinks into Luna (smaller, fading, toward her head) as its
        // panel grows out of her: only if it was on screen in the last frame.
        if ink.is_some() {
            self.status_exit = None;
        } else if ask_tucked && self.status_exit.is_none() && !self.reduced_motion
            && self.status_hit.is_some() && self.status_target == Some(Status::Ask)
        {
            if let Some(previous) = self.status_visual.take().filter(|v| matches!(v.ink, BubbleInk::Pill(_))) {
                self.status_exit = Some((previous.shape, previous.ink, now));
            }
        }
        let exit = self.status_exit.as_ref().and_then(|(sh, ink, since)| {
            let t = (now - *since).as_secs_f64() / STATUS_EXIT_TIME;
            (t < 1.0).then(|| {
                let e = t * t;
                (BubbleShape { opacity: sh.opacity * (1.0 - e), scale: 1.0 - 0.35 * e, lift: sh.lift * (1.0 - e), ..*sh }, ink.clone())
            })
        });
        if exit.is_none() {
            self.status_exit = None;
        }
        let exit_mask = exit.as_ref().and_then(|(_, ink)| ink.text().map(str::to_owned)).and_then(|t| self.glyphs(&t, 13.0, 400));
        let mut morph = None;
        let transitionable = !review_silent && target.is_some() && !is_spoken;
        if let (Some(next), Some(previous)) = (ink.as_ref(), self.status_visual.take()) {
            if transitionable && !self.reduced_motion && previous.shape.dpi == dpi {
                morph = if next == &previous.ink {
                    previous.morph
                } else {
                    // If interrupted, start at the last painted size with whichever
                    // label was most visible, not from a stale endpoint.
                    let old_ink = previous.morph.filter(|m| now - m.since < Duration::from_secs_f64(STATUS_MORPH_TIME / 2.0))
                        .map(|m| m.ink).unwrap_or(previous.ink);
                    Some(StatusMorph { from: previous.shape, ink: old_ink, since: now })
                };
            }
        }

        let text_mask = ink.as_ref().and_then(BubbleInk::text).and_then(|text| self.glyphs(text, 13.0, 400));
        let (tw, th) = text_mask.as_ref().map(|g| (g.1 as f64, g.2 as f64)).unwrap_or((1.0, 1.0));
        // Fit to the point where hover began, not to each subsequent pointer move.
        let hover_anchor = self.status_hover.filter(|_| on_status && !is_spoken && matches!(ink, Some(BubbleInk::Words(_))));
        let mut shape = over.as_ref().map(|o| {
            let (rise, opacity) = match o {
                _ if morph.is_some() => (0.0, 1.0),
                Over::Words { rise, opacity, .. } => (*rise, *opacity),
                // the status pill/dots: a quick fade and two-pixel rise when it changes
                _ => {
                    let age = self.status_since.map(|(_, t)| (now - t).as_secs_f64()).unwrap_or(1.0);
                    if self.reduced_motion { (0.0, 1.0) } else { (((1.0 - settle(age, 0.22)) * 2.0 * dpi).round(), smoothstep(age / 0.14)) }
                }
            };
            // pressed, the status bubble dips a pixel toward her (whole pixels: crisp)
            let press = if self.status_pressed.is_some() && !matches!(o, Over::Words { .. }) { dpi.round().max(1.0) } else { 0.0 };
            let mut sh = if let Some((mut shape, side)) = dots_shape {
                shape.opacity = opacity;
                if matches!(side, DotsSide::Left | DotsSide::Right) { return shape; }
                shape
            } else {
                let (width, pad) = if matches!(o, Over::Pill { .. }) { (tw + 12.0 * dpi, 11.0) } else { (tw, 12.0) };
                speech_bubble((width, th), ((pad * dpi).round(), (7.0 * dpi).round()), head_x, base_y as f64, ch as f64, self.area, dpi, 1.0, opacity)
            };
            // Find the free side of any carried panel, not just Chat.
            if widget_notice_spoken {
                if let (Some(panel), Some(above)) = (panel, self.carried_above) {
                    sh = widget_notice_spot(sh, (base_x as f64, base_y as f64, cw as f64, ch as f64), self.area, panel, above);
                }
            } else if status == Some(Status::Ask) {
                sh = approval_pill_spot(sh, (base_x as f64, base_y as f64, cw as f64, ch as f64),
                    self.area, self.carried_above, previous_ask_side);
            } else if notification && self.carried_above == Some(true) {
                let tip = (base_y as f64 + ch as f64 + 2.0 * dpi).round();
                let below = tip + (6.0 * dpi).round();
                if below + sh.h <= self.area.y + self.area.h {
                    sh.y = below;
                    sh.tip.1 = tip;
                }
            }
            // it rises toward its place from Luna's side (from below if it's above her)
            let toward = if sh.tip.1 < sh.y { -1.0 } else { 1.0 };
            sh.y += toward * (rise - press);
            sh.tip.1 += toward * (rise - press);
            if let Some(point) = hover_anchor { sh.keep_pointer_inside(point, self.area); }
            if matches!(o, Over::Pill { status: Status::Ask, .. }) {
                sh.lift = ask_lift;
            }
            sh
        });
        let mut mix = 1.0;
        if let (Some(sh), Some(m)) = (shape.as_mut(), morph.as_ref()) {
            let progress = (now - m.since).as_secs_f64() / STATUS_MORPH_TIME;
            if progress < 1.0 {
                (*sh, mix) = m.from.status_morph(*sh, progress, self.area);
            } else {
                morph = None;
            }
        }
        let old_mask = morph.as_ref().filter(|_| mix < 1.0).and_then(|m| m.ink.text())
            .and_then(|text| self.glyphs(text, 13.0, 400));
        self.status_hit = shape.filter(|_| target.is_some()).map(|sh| (sh.x, sh.y, sh.w, sh.h));
        self.status_target = target.filter(|_| self.status_hit.is_some());
        if let Ok(mut hit) = self.shared.notification_hit.lock() {
            *hit = if notification || working_dots || target == Some(Status::Update) { self.status_hit } else { None };
        }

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
                    (Some(&(cx_, cy_, r)), None) if has_geometry(cx_, cy_, r) => {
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
                let Some(place) = m.order.iter().position(|&x| x == i).map(|p| p as f64) else { continue; };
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
            let span = Self::menu_span(cx as f64, cw as f64, dots);
            m.places = (0..shown)
                .map(|p| match m.side.beside {
                    Some(left) => beside_x(p as f64, left, span, d, gap),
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
                    Some(left) => (beside_x(s, left, span, d, gap), cy as f64 + ch as f64 * 0.55),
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
                    // not in her order (the set changed while the menu was out): nowhere, so it
                    // can't be seen, clicked or widen the window (see `has_geometry`)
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
        // her laptop lifts toward her chest as she takes it out or tucks it away
        let laptop = view.laptop.filter(|_| clip_frame.is_none()).and_then(|n| {
            let at = laptop_origin(n);
            self.frame(AnimId::Laptop, n).cloned().map(|(lp, lw, lh)| {
                let col = if view.left { SPRITE_W as i32 - at.0 - lw as i32 } else { at.0 };
                (lp, lw, lh, base_x + col * k, base_y + at.1 * k)
            })
        });
        if let Some((_, lw, _, lx, _)) = &laptop {
            left = left.min(*lx - u);
            right = right.max(*lx + *lw as i32 * k + u);
        }
        if let Some((_, spot, w, h, _)) = clip_frame {
            left = left.min(spot.x);
            top = top.min(spot.y);
            right = right.max(spot.x + w as i32 * spot.scale);
            bottom = bottom.max(spot.y + h as i32 * spot.scale);
        }
        if let Some(b) = self.brain.bed {
            left = left.min(b.0.round() as i32 - 3 * k);
            right = right.max(b.0.round() as i32 + cw + 3 * k);
            bottom = bottom.max(b.1.round() as i32 + ch + 3 * k);
        }
        if !btns.is_empty() {
            let m = 16.0 * dpi;
            let label_room = 34.0 * dpi;
            for b in btns.iter().filter(|b| has_geometry(b.cx, b.cy, b.r)) {
                let r = b.r * 1.1;
                left = left.min((b.cx - r - m - 30.0 * dpi).floor() as i32);
                right = right.max((b.cx + r + m + 30.0 * dpi).ceil() as i32);
                top = top.min((b.cy - r - m - label_room).floor() as i32);
                bottom = bottom.max((b.cy + r + m + label_room).ceil() as i32);
            }
        }
        for sh in shape.iter().chain(exit.as_ref().map(|(sh, _)| sh)) {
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
        // behind her, so her paws are over its keys
        if let Some((lp, lw, lh, lx, ly)) = &laptop {
            cv.sprite(lp, *lw, *lh, lx - left, ly - top, k, view.left, 255);
        }
        if let (Some((frame, spot, w, h, _)), Some(clip)) = (clip_frame, self.bubble.as_ref().and_then(|b| b.clip.as_ref())) {
            cv.sprite(clip.pixels_of(frame), w, h, spot.x - left, spot.y - top, spot.scale, spot.mirrored, 255);
        } else if let Some((sp, sw, sh)) = self.frame(view.anim, view.index) {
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
        if let (Some(mut sh), Some(ink)) = (shape, ink) {
            let (dx, dy) = (left as f64, top as f64);
            sh.x -= dx;
            sh.y -= dy;
            sh.tip = (sh.tip.0 - dx, sh.tip.1 - dy);
            sh.paint(&mut cv, &theme);
            if let Some(previous) = morph.as_ref() {
                let outgoing = BubbleShape { opacity: sh.opacity * (1.0 - mix), ..sh };
                previous.ink.paint(&mut cv, &outgoing, old_mask.as_ref(), &theme, phase, on_status, !self.dark);
            }
            let incoming = BubbleShape { opacity: sh.opacity * mix, ..sh };
            ink.paint(&mut cv, &incoming, text_mask.as_ref(), &theme, phase, on_status, !self.dark);
            if transitionable {
                self.status_visual = shape.map(|shape| StatusVisual { shape, ink, morph });
            }
        }
        if let Some((mut sh, ink)) = exit {
            let (dx, dy) = (left as f64, top as f64);
            sh.x -= dx;
            sh.y -= dy;
            sh.tip = (sh.tip.0 - dx, sh.tip.1 - dy);
            sh.paint(&mut cv, &theme);
            ink.paint(&mut cv, &sh, exit_mask.as_ref(), &theme, phase, false, !self.dark);
        }

        // the menu bubbles: glass circles with an icon, a badge on Chat when there's news, and
        // on a list how many are left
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
                let extra = self.menu.as_ref().and_then(|m| m.extra.get(i.wrapping_sub(2))).cloned();
                let icon = match i {
                    0 => Icon::Chat,
                    1 => Icon::Settings,
                    _ => extra.as_ref().map(|e| e.icon).unwrap_or(Icon::Open),
                };
                let own = |p: &std::path::PathBuf| self.app_icons.iter().find(|(x, _)| x == p).and_then(|(_, i)| i.as_ref());
                let image = extra.as_ref().and_then(|e| e.picture.as_ref().and_then(own).or_else(|| e.exe.as_ref().and_then(own)));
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
                if let Some(n) = i.checked_sub(2).and_then(|k| to_do.get(k)).copied().filter(|&n| n > 0) {
                    let h = 11.0 * dpi * b.scale;
                    let label = if n > 9 { "9+".to_string() } else { n.to_string() };
                    if let Some(m) = crate::text::render(&label, h * 0.74, 100.0 * dpi) {
                        let (bx, by) = sh.map(sh.x + 1.72 * r, sh.y + 0.28 * r);
                        paint_badge(&mut cv, bx, by, &m, h, &theme, b.opacity);
                    }
                }
            }
        }
        self.cat_box = clip_frame.map_or((cx, cy, cw, ch), |(_, _, _, _, body)| body);

        let fade_value = self.fade_value(now);
        let painted = unsafe {
            let s = self.surface.as_ref().unwrap();
            let screen = GetDC(std::ptr::null_mut());
            let dst = POINT { x: left, y: top };
            let size = SIZE { cx: ww, cy: wh };
            let src = POINT { x: 0, y: 0 };
            let fade = (fade_value * 255.0).round().clamp(0.0, 255.0) as u8;
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: fade, AlphaFormat: AC_SRC_ALPHA as u8 };
            let ok = UpdateLayeredWindow(self.hwnd, screen, &dst, &size, s.dc, &src, 0, &blend, ULW_ALPHA) != 0;
            ReleaseDC(std::ptr::null_mut(), screen);
            ok
        };
        if painted && !self.window_hidden && target == Some(Status::Update)
            && text_mask.is_some() && shape.is_some_and(|sh| sh.opacity * fade_value >= 0.5) {
            self.update_shown();
        }
        if let Ok(mut r) = self.shared.rect.lock() {
            let a = self.area;
            *r = CatRect { x: base_x, y: base_y, w: cw, h: ch, work: (a.x as i32, a.y as i32, a.w as i32, a.h as i32), scale: self.dpi };
        }
        self.last_key = painted.then_some(key);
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

/// A panic must never unwind out of the window procedure (that would end the whole app):
/// note it, and the loop puts Luna back together (see `start`).
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe { handle_message(hwnd, msg, wparam, lparam) })) {
        Ok(r) => r,
        Err(_) => {
            BROKEN.with(|b| b.set(true));
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

thread_local! {
    /// Something panicked while handling a window message.
    static BROKEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

unsafe fn handle_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let now = Instant::now();
    match msg {
        WM_APP => {
            #[cfg(feature = "crash-drill")]
            drill::in_a_message();
            with_state(|s| s.take_inputs(now));
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
            1
        }
        WM_LBUTTONDOWN => {
            if with_state(|s| s.leaving.is_some()).unwrap_or(false) {
                return 0;
            }
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            with_state(|s| {
                let shortcut_hit = matches!(s.status_target, Some(Status::Dots | Status::Update)) && s.on_status(pt.x, pt.y);
                if let Some(i) = (!shortcut_hit).then(|| s.menu_hit(pt.x, pt.y)).flatten() {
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
                    s.status_pressed = s.status_target;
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
            if with_state(|s| s.leaving.is_some()).unwrap_or(false) {
                return 0;
            }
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
                    if on_status != s.status_hover.is_some() {
                        s.status_hover = on_status.then_some((pt.x as f64, pt.y as f64));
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
            if with_state(|s| s.leaving.is_some()).unwrap_or(false) {
                if msg == WM_LBUTTONUP {
                    ReleaseCapture();
                }
                return 0;
            }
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
                        // her order from now on: the next time her bubbles come out too
                        // (the ones taken out of her menu keep their places after it)
                        let mut order = m.order.clone();
                        order.extend(s.shared.menu_order.lock().map(|o| o.clone()).unwrap_or_default().into_iter().filter(|i| !m.order.contains(i)));
                        s.shared.set_menu_order(order);
                        reordered = Some((m.order.clone(), s.cb.clone()));
                        s.last_key = None;
                        return None;
                    }
                    if msg == WM_LBUTTONUP {
                        m.drag = None;
                    }
                }
                // the status bubble: let go on it and the chat opens, straight to the reply
                if let Some(target) = s.status_pressed.take() {
                    s.last_key = None;
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    // (it may have changed shape under the pointer meanwhile: a click that
                    // barely moved still counts)
                    let (px, py) = s.status_press_at;
                    let still = ((pt.x - px) as f64).hypot((pt.y - py) as f64) < 6.0 * s.ui();
                    if msg == WM_LBUTTONUP && (still || s.on_status(pt.x, pt.y)) {
                        // Don't reinterpret a click if the notice changed under the pointer.
                        if let Status::Finished(chat) = target {
                            if let Ok(mut replies) = s.shared.replies.lock() { replies.dismiss(chat); }
                        }
                        if target == Status::Update && s.status_target == Some(Status::Update) {
                            s.update_shown();
                            s.update_notice.dismiss();
                        }
                        if target == Status::Ask {
                            s.ask_panel = Some((now, false));
                        }
                        if !s.inputs.waiting || !matches!(target, Status::Alert | Status::Finished(_)) {
                            status_click = Some((target, s.notice_above(), s.cb.clone()));
                        }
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
                    if s.brain.is_frantic() && !Brain::working(&s.inputs) {
                        // frantic about something due: clicking her opens it (she pauses
                        // while it's open, and carries on if it's still not done)
                        status_click = Some((Status::Due, true, s.cb.clone()));
                        None
                    } else if !Brain::working(&s.inputs) && s.brain.hop(now) {
                        // she was napping: this click wakes her (the next one opens her bubbles)
                        woke = true;
                        None
                    } else if s.inputs.chat_open {
                        // the chat is open: clicking her brings it back to front, never closes it
                        Some((true, (0, 0), s.cb.clone()))
                    } else {
                        // otherwise her menu bubbles pop out (or tuck away)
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
            if let Some((status, pill_up, cb)) = status_click {
                std::thread::spawn(move || (cb.on_status)(status, pill_up));
            }
            if let Some((clicked, p, cb)) = action {
                std::thread::spawn(move || if clicked { (cb.on_focus_chat)() } else { (cb.on_dropped)(p.0, p.1) });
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
            if let Some(cb) = with_state(|s| s.leaving.is_none().then(|| s.cb.clone())).flatten() {
                std::thread::spawn(move || (cb.on_click)());
            }
            0
        }
        WM_MOUSELEAVE => {
            with_state(|s| {
                s.tracking = false;
                s.status_hover = None;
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
        speech: Mutex::new(ReviewSpeech::default()),
        update_request: Mutex::new(None),
        agent: Mutex::new(String::new()),
        hover_lines: Mutex::new(Vec::new()),
        replies: Mutex::new(ReplyNotices::default()),
        notification_hit: Mutex::new(None),
        due: Mutex::new(None),
        frantic_req: Mutex::new(None),
        hop_req: Mutex::new(false),
        farewell_req: Mutex::new(None),
        shortcuts: Mutex::new(Vec::new()),
        left: Mutex::new(Vec::new()),
        menu_order: Mutex::new(Vec::new()),
        gone: std::sync::atomic::AtomicBool::new(false),
        menu_req: Mutex::new(false),
        bubble_hwnd: AtomicIsize::new(0),
        bubble_size: Mutex::new((0, 0, 0)),
        chat_attached: std::sync::atomic::AtomicBool::new(false),
        approving: std::sync::atomic::AtomicBool::new(false),
        chat_tucking: std::sync::atomic::AtomicBool::new(false),
        approval_side: std::sync::atomic::AtomicI8::new(0),
        theme: AtomicU8::new(0),
        menu_spots: Mutex::new(vec![]),
        widget_sources: Mutex::new(None),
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
            let (mut start_pos, mut inputs, mut tx) = (start_pos, inputs, Some(tx));
            let mut restarts: Vec<Instant> = Vec::new();
            loop {
                let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    create_window(&sh, &cb, hinst, &class, start_pos, inputs)
                })).unwrap_or_else(|_| Err("Luna's window didn't start".into()));
                if let Some(tx) = tx.take() {
                    let failed = made.is_err();
                    let _ = tx.send(made);
                    if failed {
                        return;
                    }
                } else if let Err(e) = made {
                    crate::util::log(&format!("Luna's window couldn't be put back: {e}"));
                    return;
                }
                // Ok: she was asked to quit. Otherwise something broke: put her back together.
                if matches!(std::panic::catch_unwind(|| run_window(&sh)), Ok(true)) {
                    return;
                }
                let hwnd = sh.hwnd.swap(0, Ordering::SeqCst) as HWND;
                STATE.with(|s| if let Ok(mut g) = s.try_borrow_mut() { *g = None });
                BROKEN.with(|b| b.set(false));
                if !hwnd.is_null() {
                    DestroyWindow(hwnd);
                }
                // (destroying her window asks to quit: that request isn't meant)
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), WM_QUIT, WM_QUIT, PM_REMOVE) != 0 {}
                let now = Instant::now();
                restarts.retain(|t| now - *t < RESTART_WINDOW);
                restarts.push(now);
                if restarts.len() > MAX_RESTARTS {
                    crate::util::log("Luna's window keeps stopping; she stays away until Luna is restarted");
                    return;
                }
                crate::util::log("Luna's window stopped unexpectedly; putting her back");
                let r = sh.rect.lock().map(|r| *r).unwrap_or_default();
                start_pos = (r.w > 0).then_some((r.x, r.y));
                inputs = sh.inputs.lock().map(|i| *i).unwrap_or(inputs);
                std::thread::sleep(Duration::from_millis(300));
                sh.say("Something went wrong for a moment. I'm back.".into(), Duration::from_secs(5));
            }
        })
        .map_err(|e| e.to_string())?;
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(shared),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("Luna's window didn't start in time".into()),
    }
}

/// Put back together at most this many times a minute; after that she stays away (logged).
const MAX_RESTARTS: usize = 3;
const RESTART_WINDOW: Duration = Duration::from_secs(60);

/// Make her window and everything she knows, on this thread.
unsafe fn create_window(sh: &Arc<Shared>, cb: &Arc<Handlers>, hinst: windows_sys::Win32::Foundation::HINSTANCE, class: &[u16], start_pos: Option<(i32, i32)>, inputs: Inputs) -> Result<(), String> {
    let sh = sh.clone();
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
        return Err("Couldn't create Luna's window".into());
    }
    sh.hwnd.store(hwnd as isize, Ordering::SeqCst);
    // Ctrl+Alt+L toggles the chat bubble (ignored if another app already owns it)
    RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'L' as u32);
    // files dropped on her go with your next message
    windows_sys::Win32::UI::Shell::DragAcceptFiles(hwnd, 1);
    let now = Instant::now();
    let frames = Frames::new();
    let seed = (hwnd as u64) ^ (std::process::id() as u64).rotate_left(17) ^ 0x9E37_79B9_7F4A_7C15 ^ (GetTickCount() as u64);
    let mut state = State {
        shared: sh.clone(),
        cb: cb.clone(),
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
        speech_epoch: 0,
        glyph_cache: Vec::new(),
        update_notice: crate::updates::Notice::default(),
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
        dark: sh.dark(),
        label: None,
        epoch: now,
        menu: None,
        menu_hits: Vec::new(),
        status_hit: None,
        status_target: None,
        status_visual: None,
        status_pressed: None,
        status_press_at: (0, 0),
        status_hover: None,
        cat_box: (0, 0, 0, 0),
        tracking: false,
        bubble_last: (0, 0, 0),
        carried_above: None,
        app_icons: Vec::new(),
        was_chat_open: false,
        leaving: None,
        bed_since: None,
        status_since: None,
        hover_line: None,
        hover_menu_shown: false,
        ask_hover: None,
        ask_panel: None,
        status_exit: None,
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
    Ok(())
}

/// A drill for the recovery above, only in a build with the `crash-drill` feature and run
/// with --crash-drill: her loop breaks after 5 s, then a window message after 12 s.
#[cfg(feature = "crash-drill")]
mod drill {
    use super::*;

    thread_local! {
        static STEP: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    }

    pub(super) fn in_the_loop(sh: &Arc<Shared>) {
        if !std::env::args().any(|a| a == "--crash-drill") {
            return;
        }
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let age = START.get_or_init(Instant::now).elapsed();
        match STEP.with(|d| d.get()) {
            0 if age > Duration::from_secs(5) => {
                STEP.with(|d| d.set(1));
                panic!("crash drill: her loop");
            }
            1 if age > Duration::from_secs(12) => {
                STEP.with(|d| d.set(2));
                unsafe { PostMessageW(sh.hwnd.load(Ordering::SeqCst) as HWND, WM_APP, 0, 0) };
            }
            _ => {}
        }
    }

    pub(super) fn in_a_message() {
        if STEP.with(|d| d.get()) == 2 {
            STEP.with(|d| d.set(3));
            panic!("crash drill: a window message");
        }
    }
}

/// Her message loop. True: she was asked to quit; false: handling a message broke.
unsafe fn run_window(sh: &Arc<Shared>) -> bool {
    // The loop: vsync-paced while something moves, fully asleep otherwise.
    let mut msg: MSG = std::mem::zeroed();
    loop {
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                STATE.with(|s| *s.borrow_mut() = None);
                sh.hwnd.store(0, Ordering::SeqCst);
                return true;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if BROKEN.with(|b| b.get()) {
                return false;
            }
        }
        #[cfg(feature = "crash-drill")]
        drill::in_the_loop(sh);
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
}
