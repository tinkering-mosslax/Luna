//! The Win32 window: crisp whole-number pixel scaling, speech bubbles, vsync-paced motion
//! while moving, and a fully idle thread otherwise.

mod above;
mod draw;
mod input;
mod row;
mod shared;
mod system;

use above::*;
use input::wndproc;
pub use shared::*;
pub use system::*;
use super::fullscreen::{Hop, escape_screen};
use super::menu::*;
use super::presence::{row_tuck, Presence, Shown, ROW_TUCK};
use super::replies::{FinishedReply, ReplyNotices};
use super::speech::ReviewSpeech;
use super::summon::{Circle, SummonKey};
use super::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmFlush, DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW, DeleteDC, DeleteObject, DrawTextW, EnumDisplayMonitors, GetDC,
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA,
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
    GetAsyncKeyState, GetLastInputInfo, RegisterHotKey, UnregisterHotKey, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, ReleaseCapture, SetCapture, TrackMouseEvent, LASTINPUTINFO,
    MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClassNameW, GetCursorPos, GetForegroundWindow, IsIconic,
    GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, GWL_EXSTYLE, IsWindowVisible, IsZoomed, LoadCursorW,
    MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, PostQuitMessage,
    RegisterClassW, SetCursor, SetWindowPos, ShowWindow, SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, WM_HOTKEY, TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, IDC_HAND,
    MA_NOACTIVATE, MSG, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    PM_REMOVE, QS_ALLINPUT, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_QUIT,
    WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Sent after TrackMouseEvent(TME_LEAVE) when the pointer leaves the window.
const WM_MOUSELEAVE: u32 = 0x02A3;

/// The bubble (its kind and target) a widget notice came from.
pub type WidgetSource = (String, String);

/// Her poses, each decoded the first time it's drawn (so there's no list of them to keep).
type Frames = std::collections::HashMap<AnimId, Vec<(Vec<[u8; 4]>, usize, usize)>>;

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
    glass: GlassCache,
    bubble: Option<Bubble>,
    speech_epoch: u64,
    /// Rendered text (coverage mask) cache: (text, dpi) → (mask, w, h)
    glyph_cache: Vec<CachedGlyphs>,
    update_notice: crate::updates::Notice,
    last_key: Option<(View, String, i32, i32)>,
    /// Where the window's own corner was when last drawn or moved.
    drawn_at: (i32, i32),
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
    exclusive: Option<(Area, Instant)>,
    display_move: Option<DisplayMove>,
    game_home: Option<Area>, // stays here until you explicitly move or summon her
    fade_from: (f64, Instant),
    /// Foreground window and when it was last seen changing.
    fg_seen: Option<(Surface, Instant)>,
    cursor: Option<(f64, f64)>,
    /// Where the pointer was last seen, and since when it's been there (see `look_again`).
    pointer: ((i32, i32), Instant),
    circle: Circle,
    summon: Option<POINT>,
    registered_hotkey: Option<(i32, SummonKey)>,
    summon_in_flight: bool,
    popup_requested: Option<Instant>,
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
    /// How far what's over her head is out of her, by its side of her and which line it is.
    presence: Presence<(DotsSide, Option<Instant>)>,
    /// What it was when last drawn, and where she stood: it sinks in as that.
    last_over: Option<(BubbleShape, BubbleInk, (i32, i32))>,
    /// The side it takes, drawn or about to be (the row of her menu keeps clear).
    claim: Option<(DotsSide, f64)>,
    /// What she says when you rest the pointer on her (kept for the whole hover).
    hover_line: Option<String>,
    /// Her bubbles already came out for this visit of the pointer (they don't pop
    /// back out until you leave her and come back).
    hover_menu_shown: bool,
    /// When what's over her head (dots, "Reply", a message) was clicked: it's gone from then on,
    /// while the panel it opens takes over.
    status_clicked: Option<Instant>,
    /// A widget's words are waiting for a panel to be gone: their time stands still (since when).
    words_held: Option<Instant>,
    /// The panel's showing, and since when.
    panel_since: Option<(u64, Instant)>,
    /// The panel's side in the last frame, while what's over her head goes on her other side.
    was_beside: Option<bool>,
    /// The side the panel had when last known: it's still there while it closes.
    last_panel: Option<bool>,
    /// Since when the panel has been closing, and whether its side is the row's again already
    /// (see `TURN_BACK_AFTER`).
    tuck_since: Option<Instant>,
    panel_going: bool,
    /// Resting on "Review request" opens what's waiting: since when, and whether this visit of
    /// the pointer already opened it (closing it doesn't reopen it until you come back).
    ask_hover: Option<(Instant, bool)>,
    /// "Review request" opened its panel (when, and whether the panel has come out yet). The
    /// pill sinks into Luna as the panel grows out of her, and stays away until it closes.
    ask_panel: Option<(Instant, bool)>,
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

#[derive(Clone, Copy)]
enum DisplayMove {
    Packing,
    Hopping(Hop),
    Parked,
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
        let mut screens = self.screens;
        let mut n_screens = self.n_screens;
        let home = self.game_home.filter(|a| *a == self.area);
        if let Some(a) = home {
            screens[0] = a;
            n_screens = 1;
        } else if let Some((occupied, _)) = self.exclusive.filter(|(a, _)| *a != self.area) {
            n_screens = 0;
            for area in self.screens[..self.n_screens].iter().filter(|a| **a != occupied) {
                screens[n_screens] = *area;
                n_screens += 1;
            }
        }
        World {
            area: self.area,
            screens,
            n_screens,
            size: self.cat_size(),
            px: self.k as f64,
            dpi: self.dpi,
            fg: self.fg.filter(|f| self.exclusive.is_none() && home.is_none_or(|a| {
                let x = (f.left + f.right) / 2.0;
                x >= a.x && x < a.x + a.w && f.top >= a.y && f.top < a.y + a.h
            })),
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
        let foreground = unsafe { GetForegroundWindow() };
        if let Some(area) = exclusive_display(foreground) {
            self.exclusive = Some((area, now));
        } else if self.exclusive.is_some_and(|(_, since)| now - since >= Duration::from_millis(700)) {
            self.exclusive = None;
        }
        let fg = window_surface(foreground);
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
            if !self.hidden && !matches!(self.display_move, Some(DisplayMove::Parked)) {
                crate::widget_menu::while_closed(|| unsafe {
                    SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                });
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
        if crate::bubble::sprite_in_transit() { return None; }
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
        if self.shared.tuck_req.swap(false, Ordering::SeqCst) {
            self.close_menu(now);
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

    fn update_hotkey(&mut self) {
        let pending = self.shared.hotkey_request.lock().ok().and_then(|mut p| p.take());
        let Some((key, reply)) = pending else { return; };
        if self.registered_hotkey.is_some_and(|(_, current)| current == key) {
            let _ = reply.send(Ok(()));
            return;
        }
        let id = if self.registered_hotkey.is_some_and(|(id, _)| id == 1) { 2 } else { 1 };
        if unsafe { RegisterHotKey(self.hwnd, id, key.modifiers | MOD_NOREPEAT, key.key) } == 0 {
            let _ = reply.send(Err("Windows could not register that shortcut. Try a different combination.".into()));
            return;
        }
        if reply.send(Ok(())).is_err() {
            unsafe { UnregisterHotKey(self.hwnd, id); }
            return;
        }
        if let Some((old, _)) = self.registered_hotkey.replace((id, key)) {
            unsafe { UnregisterHotKey(self.hwnd, old); }
        }
        if let Ok(mut saved) = self.shared.hotkey.lock() { *saved = key; }
    }

    /// How soon to look at the pointer again. Closely while it moves, for the circle that summons
    /// her (sampled every CIRCLE_POLL); once it rests, only often enough to see it set off.
    fn look_again(&mut self, now: Instant) -> Duration {
        let mut point = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut point) } != 0 && (point.x, point.y) != self.pointer.0 {
            self.pointer = ((point.x, point.y), now);
        }
        match now.saturating_duration_since(self.pointer.1).as_secs() {
            0 => CIRCLE_POLL,
            1..60 => Duration::from_millis(50),
            _ => Duration::from_millis(100),
        }
    }

    fn cursor_summon(&mut self, now: Instant) -> bool {
        if self.summon_in_flight || self.display_move.is_some() { return false; }
        let circle_enabled = self.shared.inputs.lock().map(|i| i.mouse_summon).unwrap_or(false);
        let mut requested = self.summon.take();
        let buttons_down = circle_enabled && [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter()
            .any(|v| unsafe { GetAsyncKeyState(v as i32) } < 0);
        if !circle_enabled || buttons_down || self.dragging || self.hidden || self.leaving.is_some() {
            self.circle.reset();
        } else if requested.is_none() {
            let mut point = POINT { x: 0, y: 0 };
            if unsafe { GetCursorPos(&mut point) } != 0 {
                let ms = now.duration_since(self.epoch).as_millis() as u64;
                if self.circle.sample(ms, point.x as f64 / self.dpi, point.y as f64 / self.dpi) {
                    requested = Some(point);
                }
            }
        }
        let Some(point) = requested else { return false; };
        if self.hidden || self.dragging || self.leaving.is_some() { return false; }
        let area = monitor_area(unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) });
        if self.exclusive.is_some_and(|(occupied, _)| occupied == area) { return false; }
        self.game_home = None;
        crate::bubble::SUMMON_TRANSIT.store(true, Ordering::Release);
        self.close_menu(now);
        self.brain.set_hover(false, now);
        let (w, h) = self.cat_size();
        let (x, y) = (point.x as f64, point.y as f64);
        let gap = 18.0 * self.dpi;
        let next_x = if x + gap + w <= area.x + area.w { x + gap } else { x - gap - w };
        let target = (next_x.clamp(area.x, (area.x + area.w - w).max(area.x)),
            (y - h / 2.0).clamp(area.y, (area.y + area.h - h).max(area.y)));
        if !self.reduced_motion && self.brain.leap_to_pointer(target, now, self.dpi) {
            self.summon_in_flight = true;
            self.circle.reset();
            return false;
        }
        self.brain.go_home(target, now);
        self.refresh_metrics();
        true
    }

    fn block_display_input(&self, block: bool) {
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let flag = WS_EX_TRANSPARENT as isize;
            let next = if block { style | flag } else { style & !flag };
            if next != style { SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next); }
        }
    }

    /// This is choreography only: it never changes `inputs.busy` or the agent.
    fn step_display_move(&mut self, now: Instant) -> bool {
        if self.leaving.is_some() {
            if self.display_move.take().is_some() {
                crate::bubble::DISPLAY_TRANSIT.store(false, Ordering::Release);
                self.block_display_input(false);
                if self.window_hidden {
                    self.hidden = true;
                    self.fade_from = (0.0, now - Duration::from_secs(1));
                }
            }
            return false;
        }
        if self.display_move.is_none() {
            if self.dragging || self.pressed.is_some() || self.exclusive.is_none_or(|(a, _)| a != self.area) { return false; }
            self.display_move = Some(DisplayMove::Packing);
            self.menu = None;
            self.menu_hits.clear();
            if let Ok(mut hits) = self.shared.menu_spots.lock() { hits.clear(); }
            self.popup_requested = None;
            self.status_pressed = None;
            self.status_hover = None;
            self.brain.go_home(self.brain.pos, now);
            self.brain.set_hover(false, now);
            self.circle.reset();
            self.block_display_input(true);
            crate::bubble::DISPLAY_TRANSIT.store(true, Ordering::Release);
        }
        self.summon = None;
        self.last_key = None;
        if let Some(DisplayMove::Hopping(hop)) = self.display_move {
            let (pos, _, done) = hop.frame(now);
            self.brain.go_home(pos, now);
            self.area = hop.area;
            if done {
                self.display_move = None;
                self.game_home = Some(hop.area);
                self.block_display_input(false);
                self.draw(now);
                self.place_panel_after_travel();
                crate::bubble::DISPLAY_TRANSIT.store(false, Ordering::Release);
                let cb = self.cb.clone();
                std::thread::spawn(move || (cb.on_dropped)(pos.0.round() as i32, pos.1.round() as i32));
            } else {
                self.draw(now);
            }
            return true;
        }
        if !self.brain.pack_laptop(now, self.reduced_motion) {
            self.draw(now);
            return true;
        }
        if let Some((occupied, _)) = self.exclusive.filter(|(a, _)| *a == self.area) {
            if let Some(other) = escape_screen(occupied, &self.screens[..self.n_screens], self.brain.pos, self.cat_size()) {
                let hop = Hop::new(occupied, other, self.brain.pos, self.cat_size(), self.dpi, now, self.reduced_motion);
                self.display_move = Some(DisplayMove::Hopping(hop));
                if let Some(left) = hop.facing_left() { self.brain.left = left; }
                self.brain.go_home(hop.frame(now).0, now);
                self.area = other;
                self.draw(now); // draw the transparent first frame before showing a parked window
                if self.window_hidden { unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); } }
                self.window_hidden = false;
            } else {
                self.display_move = Some(DisplayMove::Parked);
                if !self.window_hidden { unsafe { ShowWindow(self.hwnd, SW_HIDE); } }
                self.window_hidden = true;
            }
        } else {
            self.display_move = None;
            if self.window_hidden {
                self.fade_from = (0.0, now);
                self.draw(now);
                unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); }
                self.window_hidden = false;
            }
            self.block_display_input(false);
            self.place_panel_after_travel();
            crate::bubble::DISPLAY_TRANSIT.store(false, Ordering::Release);
        }
        true
    }

    fn place_panel_after_travel(&self) {
        if self.shared.chat_attached.load(Ordering::SeqCst) {
            let a = self.area;
            let up = crate::util::chat_side(self.cat_box, (a.x as i32, a.y as i32, a.w as i32, a.h as i32), crate::util::system_scale(), None);
            crate::util::CHAT_PLACE.lock().unwrap_or_else(|e| e.into_inner()).up = Some(up);
        }
    }

    /// One step of life; returns moments for Luna to talk about.
    fn step(&mut self, now: Instant) -> Vec<Moment> {
        self.poll_environment(now, false);
        if self.step_display_move(now) { return vec![]; }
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
        // (her chat or a page being open too: she's always the way to everything. But not while
        // one is on its way in: the row would only have to go again)
        let arriving = self.was_beside.is_some() && !self.inputs.chat_open;
        if self.menu.is_none() && !arriving && rested && !self.hover_menu_shown && !self.dragging && self.pressed.is_none() && self.leaving.is_none() {
            self.hover_menu_shown = true;
            self.open_menu(now);
            if let Some(m) = self.menu.as_mut() {
                m.by_hover = true;
            }
        }
        let popup_open = crate::widget_menu::is_open();
        if popup_open { self.popup_requested = None; }
        let keep_row = popup_open || self.popup_requested.is_some_and(|t| now - t < Duration::from_secs(2));
        if !keep_row && self.menu.as_ref().is_some_and(|m| m.closing.is_none() &&
            self.shared.shortcuts.lock().is_ok_and(|s| s.len() != m.extra.len())) {
            self.close_menu(now);
        }
        if keep_row {
            if let Some(m) = self.menu.as_mut() {
                m.away_since = None;
                m.last_active = now;
            }
        }
        // ...and tuck away once the pointer has been off her and them for a moment (the
        // space between her and the row counts as hers, so moving down to one is fine)
        if !keep_row && self.menu.as_ref().map(|m| m.by_hover && m.closing.is_none() && m.drag.is_none()).unwrap_or(false) {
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
                if !keep_row && (idle || clicked_elsewhere || self.dragging) {
                    self.close_menu(now);
                }
            } else if m.closing.map(|c| now - c >= ROW_TUCK).unwrap_or(false) {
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
        if self.summon_in_flight {
            self.brain.set_hover(false, now); // crossing the pointer must not stop the crouch
            inputs.chat_open = true; // no roaming/pouncing on the arrival frame
        }
        let said = self.brain.tick(now, &inputs, &w);
        self.hold_words(now);
        if self.bubble.as_ref().map(|b| now > b.until + Duration::from_millis(250)).unwrap_or(false) {
            self.bubble = None;
        }
        self.draw(now);
        said
    }

    fn animating(&self, now: Instant) -> bool {
        if let Some(movement) = self.display_move { return !matches!(movement, DisplayMove::Parked); }
        self.leaving.is_some() || self.bed_since.is_some()
            || self.fading(now)
            || !self.hidden
            && (self.dragging
                || self.brain.animating(now)
                || self.status_visual.as_ref().is_some_and(|v| v.morph.is_some())
                || self.presence.moving(now)
                || self.ask_hover.is_some_and(|(since, opened)| !opened && self.ask_resting()
                    && now.duration_since(since).as_secs_f64() < ASK_HOVER_LIFT + 0.05)
                || self.update_notice.animating(now)
                || self.bubble.as_ref().filter(|_| self.words_held.is_none()).is_some_and(|b| {
                    now < b.speech_at(self.reduced_motion) + Duration::from_millis(700) || now > b.until
                })
                || self.label.as_ref().map(|(_, t)| now - *t < Duration::from_millis(600)).unwrap_or(false)
                || self.menu.as_ref().map(|m| now - m.since < Duration::from_millis(700) || m.turning.is_some() || m.closing.is_some() || !m.settled || self.pointer_near_menu()).unwrap_or(false))
    }

    /// Nothing is due yet. Look only at what can't wait for it: the pointer drawing a circle
    /// (sampled every CIRCLE_POLL), and the window she sits on being moved. Some(arrived) if
    /// there's more to do after all.
    fn glance(&mut self, now: Instant) -> Option<bool> {
        self.update_hotkey();
        let arrived = self.cursor_summon(now);
        let carried_off = self.brain.perched().is_some_and(|on| window_surface(on.id as HWND) != self.perch_now);
        (arrived || self.summon_in_flight || carried_off).then_some(arrived)
    }

    /// How long until the next full step, if nothing wakes her before.
    fn next_wait(&self, now: Instant) -> Duration {
        if matches!(self.display_move, Some(DisplayMove::Parked)) { return Duration::from_millis(250); }
        if self.hidden {
            return Duration::from_millis(1000);
        }
        let mut d = self.brain.next_event(now, &self.inputs)
            // (nothing about her surroundings changes fast while the pointer rests)
            .min(Duration::from_millis(if now.saturating_duration_since(self.pointer.1) < Duration::from_secs(2) { 100 } else { 250 }));
        if let Some(w) = self.ask_hover_wait(now) {
            d = d.min(w);
        }
        if let Some(b) = &self.bubble {
            d = d.min(b.until.saturating_duration_since(now).max(Duration::from_millis(15)));
        }
        // the working dots breathe smoothly (25 fps is plenty for that, and cheap)
        // (and her keystrokes at the laptop keep that time too, rather than add frames of their own)
        if self.status_target == Some(Status::Dots) && d > Duration::from_millis(16) {
            d = Duration::from_millis(40);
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

thread_local! {
    /// Something panicked while handling a window message.
    static BROKEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Create Luna's window on its own thread. Returns an error if Windows refuses.
pub(crate) fn start(start_pos: Option<(i32, i32)>, inputs: Inputs, hotkey: SummonKey, handlers: Handlers) -> Result<Arc<Shared>, String> {
    let shared = Arc::new(Shared {
        inputs: Mutex::new(inputs),
        hotkey: Mutex::new(hotkey),
        hotkey_request: Mutex::new(None),
        hwnd: AtomicIsize::new(0),
        rect: Mutex::new(CatRect::default()),
        home: Mutex::new(false),
        speech: Mutex::new(ReviewSpeech::default()),
        update_request: Mutex::new(None),
        agent: Mutex::new(String::new()),
        hover_lines: Mutex::new(Vec::new()),
        replies: Mutex::new(ReplyNotices::default()),
        widget_replies: Mutex::new(Default::default()),
        notification_hit: Mutex::new(None),
        message: Mutex::new(None),
        frantic_req: Mutex::new(None),
        hop_req: Mutex::new(false),
        farewell_req: Mutex::new(None),
        shortcuts: Mutex::new(Vec::new()),
        left: Mutex::new(Vec::new()),
        menu_order: Mutex::new(Vec::new()),
        gone: std::sync::atomic::AtomicBool::new(false),
        menu_req: Mutex::new(false),
        tuck_req: std::sync::atomic::AtomicBool::new(false),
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
    crate::bubble::DISPLAY_TRANSIT.store(false, Ordering::Release);
    let key = sh.hotkey.lock().map(|k| *k).unwrap_or(SummonKey::DEFAULT);
    let registered_hotkey = (RegisterHotKey(hwnd, 1, key.modifiers | MOD_NOREPEAT, key.key) != 0).then_some((1, key));
    if registered_hotkey.is_none() {
        crate::util::log(&format!("Couldn't register Luna's summon shortcut: {}", std::io::Error::last_os_error()));
    }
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
        glass: GlassCache::default(),
        bubble: None,
        speech_epoch: 0,
        glyph_cache: Vec::new(),
        update_notice: crate::updates::Notice::default(),
        last_key: None,
        drawn_at: (0, 0),
        pressed: None,
        dragging: false,
        fg: None,
        perch_now: None,
        user_idle: 0.0,
        last_env: now - Duration::from_secs(1),
        last_quiet: now - Duration::from_secs(3),
        hidden: false,
        window_hidden: false,
        exclusive: None,
        display_move: None,
        game_home: None,
        fade_from: (0.0, now),
        fg_seen: None,
        cursor: None,
        pointer: ((0, 0), now),
        circle: Circle::default(),
        summon: None,
        registered_hotkey,
        summon_in_flight: false,
        popup_requested: None,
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
        presence: Presence::new(now),
        last_over: None,
        claim: None,
        hover_line: None,
        hover_menu_shown: false,
        status_clicked: None,
        words_held: None,
        panel_since: None,
        was_beside: None,
        last_panel: None,
        tuck_since: None,
        panel_going: false,
        ask_hover: None,
        ask_panel: None,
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
    let mut due = Instant::now();
    loop {
        let mut woken = false;
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            woken = true;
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
        let mut arrived = false;
        if !woken && now < due {
            match with_state(|s| s.glance(now)).flatten() {
                Some(a) => arrived = a,
                None => {
                    MsgWaitForMultipleObjects(0, std::ptr::null(), 0, (due - now).min(with_state(|s| s.look_again(now)).unwrap_or(CIRCLE_POLL)).as_millis().max(1) as u32, QS_ALLINPUT);
                    continue;
                }
            }
        }
        let said = with_state(|s| {
            s.update_hotkey();
            arrived |= s.cursor_summon(now);
            let mut said = s.step(now);
            let ended = s.summon_in_flight && (s.hidden || s.leaving.is_some() || s.dragging || !s.brain.leaping());
            if ended {
                s.summon_in_flight = false;
                s.summon = None;
                if !s.hidden && !s.dragging && s.leaving.is_none() {
                    s.refresh_metrics();
                    s.draw(now);
                    said.retain(|m| !matches!(m, Moment::Landed));
                }
            }
            if arrived || ended {
                // Her chat, faded while she leapt, comes back on the side that suits where
                // she landed (decided before its window moves there, out of sight).
                s.place_panel_after_travel();
                crate::bubble::SUMMON_TRANSIT.store(false, Ordering::Release);
            }
            said
        }).unwrap_or_default();
        fire(said);
        let (animating, wait, circle) = with_state(|s| (s.animating(now), s.next_wait(now), s.inputs.mouse_summon && !s.hidden))
            .unwrap_or((false, Duration::from_millis(500), false));
        due = now;
        if animating {
            // Wait for the next screen refresh so motion lines up with vsync.
            if DwmFlush() != 0 {
                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 16, QS_ALLINPUT);
            }
        } else {
            due = now + wait;
            let wait = if circle || with_state(|s| s.brain.perched().is_some()).unwrap_or(false) { wait.min(with_state(|s| s.look_again(now)).unwrap_or(CIRCLE_POLL)) } else { wait };
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, wait.as_millis().clamp(1, 1000) as u32, QS_ALLINPUT);
        }
    }
}

/// How often the pointer is sampled for the circle that summons her.
const CIRCLE_POLL: Duration = Duration::from_millis(12);
