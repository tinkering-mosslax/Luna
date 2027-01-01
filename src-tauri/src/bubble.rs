//! The chat bubble's window: where it sits beside Luna and which side of her, following
//! her when she moves, the clicks that land outside it, and opening, prewarming and closing it.

use super::*;

pub(crate) fn save_cat_position(app: &AppHandle) {
    if let Some((x, y, ..)) = cat_geometry(app) {
        save_cat_xy(app, x, y);
    }
}

pub(crate) fn save_cat_xy(app: &AppHandle, x: i32, y: i32) {
    follow_cat(app);
    let Some(agent) = app.try_state::<SharedAgent>() else { return };
    let mut g = lock(&agent.inner);
    if g.cfg.cat_x != Some(x) || g.cfg.cat_y != Some(y) {
        g.cfg.cat_x = Some(x);
        g.cfg.cat_y = Some(y);
        config::save(&g.cfg);
    }
}

/// The chat bubble's window (logical pixels): a see-through stage big enough for the largest
/// chat you can drag it to. Only the bubble itself takes clicks (see `bubble_region`).
pub(crate) const CHAT_W: f64 = 680.0;
pub(crate) const CHAT_H: f64 = 900.0;

/// Which side of Luna the bubble is on, where her head is (x in the window), and how much
/// room the chat has on that side of her (logical px).
#[derive(Clone, Copy, PartialEq, serde::Serialize)]
pub(crate) struct Anchor {
    side: &'static str,
    tail: f64,
    room: f64,
}

impl Anchor {
    pub(crate) fn is_above(self) -> bool {
        self.side == "above"
    }

    /// What the page needs to hear about again (room in steps, not every pixel she moves).
    fn key(&self) -> (&'static str, i64, i64) {
        (self.side, (self.tail * 2.0).round() as i64, (self.room / 8.0).round() as i64)
    }
}

pub(crate) static LAST_ANCHOR: Mutex<Option<(&'static str, i64, i64)>> = Mutex::new(None);
/// During summon, the native sprite moves first. Neither follower may move the old
/// panel to the new position until the summon sets its new anchor and geometry.
#[cfg(windows)]
pub(crate) static SUMMON_TRANSIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub(crate) static DISPLAY_TRANSIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub(crate) fn sprite_in_transit() -> bool {
    use std::sync::atomic::Ordering::Acquire;
    SUMMON_TRANSIT.load(Acquire) || DISPLAY_TRANSIT.load(Acquire)
}

/// Where the chat's window goes (its top-left, physical pixels) and what its page needs to
/// know, on the side of Luna its page is laid out for.
pub(crate) fn bubble_placement(app: &AppHandle) -> Option<(i32, i32, Anchor)> {
    chat_placement(app, false)
}

/// The same, on the side it belongs on now (`want`: see `util::chat_side`).
pub(crate) fn chat_placement(app: &AppHandle, want: bool) -> Option<(i32, i32, Anchor)> {
    let (cx, cy, cw, ch, work, _) = cat_geometry(app)?;
    let cat = (cx, cy, cw, ch);
    // the page's pixels are the main display's (see fit_if_rescaled)
    let s = util::system_scale();
    let place = util::chat_place();
    let up = match (want, place.up) {
        (false, Some(up)) => up,
        _ => util::chat_side(cat, work, s, place.up),
    };
    let (x, y, tail, room) = util::chat_spot(cat, work, s, (CHAT_W * s, CHAT_H * s), place.bubble_w, up);
    Some((x, y, Anchor { side: if up { "above" } else { "below" }, tail, room }))
}

/// A new showing of the chat: it takes whichever side suits her now.
pub(crate) fn place_chat_afresh() {
    util::CHAT_PLACE.lock().unwrap_or_else(|e| e.into_inner()).up = None;
}

/// The scaling the bubble was last fitted to, in thousandths.
static FITTED_SCALE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The bubble's own rectangle inside its window (logical pixels), reported by the page.
pub(crate) static BUBBLE_HIT: Mutex<Option<(f64, f64, f64, f64)>> = Mutex::new(None);

/// Keep the same physical size on each monitor by counter-zooming the page. Windows
/// can change the window size independently, even when the cached zoom already matches.
fn fit_if_rescaled(w: &WebviewWindow) -> bool {
    let sys = util::system_scale();
    let scale = w.scale_factor().unwrap_or(sys);
    let key = (scale * 1000.0).round() as u64;
    if FITTED_SCALE.swap(key, std::sync::atomic::Ordering::SeqCst) != key {
        let _ = w.set_zoom(sys / scale);
    }
    let size = PhysicalSize::new((CHAT_W * sys).round() as u32, (CHAT_H * sys).round() as u32);
    if w.inner_size().ok() == Some(size) {
        return false;
    }
    let _ = w.set_size(tauri::Size::Physical(size));
    true
}

/// Move first: the builder's logical position may have put the window on a monitor
/// with different scaling. Apply that actual monitor's zoom before the page is shown.
fn place_and_fit(w: &WebviewWindow, place: Option<(i32, i32, Anchor)>) {
    let position = || {
        if let Some((x, y, _)) = place {
            let target = PhysicalPosition::new(x, y);
            if w.outer_position().ok() != Some(target) {
                let _ = w.set_position(Position::Physical(target));
            }
        }
    };
    position();
    if fit_if_rescaled(w) {
        position(); // a Windows DPI resize can also change the position
    }
}

/// Keep the bubble with Luna when she moves (carried, flicked, or riding a window).
pub(crate) fn follow_cat(app: &AppHandle) {
    let (Some(w), Some((x, y, _))) = (app.get_webview_window("chat"), bubble_placement(app)) else { return };
    let _ = w.set_position(Position::Physical(PhysicalPosition::new(x, y)));
    emit_anchor(app);
}

/// Tell the page which side of Luna it belongs on, where her head is and how much room it
/// has (when that changes). If she's been carried where its side has no room, that's her
/// other side: it moves there itself, out of sight, and says so with `bubble_region`.
pub(crate) fn emit_anchor(app: &AppHandle) {
    let Some((_, _, a)) = chat_placement(app, true) else { return };
    let key = a.key();
    let mut last = LAST_ANCHOR.lock().unwrap_or_else(|e| e.into_inner());
    if *last != Some(key) {
        *last = Some(key);
        let _ = app.emit_to("chat", "bubble-anchor", a);
    }
}

/// The chat's window as Windows knows it. The loops below look at it 60 times a second while
/// it's open: asking Tauri instead would wake Luna's main thread for every answer.
#[cfg(windows)]
mod chat_native {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::{Foundation::{HWND, RECT}, UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::{GetWindowRect, IsWindowVisible}}};

    static CHAT: AtomicIsize = AtomicIsize::new(0);
    static OPENING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    /// Held while the panel is being opened, before its window shows.
    pub(super) struct OpeningCall;
    impl OpeningCall {
        pub(super) fn begin() -> Self {
            OPENING.fetch_add(1, Ordering::SeqCst);
            Self
        }
    }
    impl Drop for OpeningCall {
        fn drop(&mut self) { OPENING.fetch_sub(1, Ordering::SeqCst); }
    }

    pub(super) fn opening() -> bool { OPENING.load(Ordering::SeqCst) != 0 }

    /// 0: it's gone.
    pub(super) fn set(hwnd: isize) {
        CHAT.store(hwnd, Ordering::SeqCst);
    }
    fn get() -> HWND {
        CHAT.load(Ordering::SeqCst) as HWND
    }
    pub(super) fn visible() -> bool {
        unsafe { IsWindowVisible(get()) != 0 }
    }
    pub(super) fn position() -> Option<(i32, i32)> {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        (unsafe { GetWindowRect(get(), &mut r) } != 0).then_some((r.left, r.top))
    }
    pub(super) fn scale() -> Option<f64> {
        let dpi = unsafe { GetDpiForWindow(get()) };
        (dpi > 0).then(|| dpi as f64 / 96.0)
    }
}

/// A panel, a site's page or a menu is coming out: the watchers below look again at once.
/// (With nothing out they only look now and then.)
pub(crate) static PANELS: util::Nudge = util::Nudge::new();
const NOTHING_OUT: Duration = Duration::from_secs(1);

/// While the bubble is open: keep it on Luna, and let clicks fall through the see-through
/// part of its window (only the bubble itself takes the mouse).
fn start_follower(app: &AppHandle) {
    static FOLLOWER: std::sync::Once = std::sync::Once::new();
    let app = app.clone();
    FOLLOWER.call_once(move || { std::thread::spawn(move || {
        let mut nudges = 0;
        let mut placed = None;
        let mut last_scale = 0.0;
        #[allow(unused_mut, unused_variables)]
        let mut ignoring = false;
        let mut last_showing = None;
        #[cfg(windows)]
        let mut summoning = false;
        #[cfg(windows)]
        let mut display_blocked = false;
        while !QUITTING.load(std::sync::atomic::Ordering::SeqCst) {
            // A summon: the chat fades out where it is as she leaps, and fades back in
            // on her side once she has landed and its window has moved, out of sight.
            #[cfg(windows)]
            {
                let display = DISPLAY_TRANSIT.load(std::sync::atomic::Ordering::Acquire);
                if display != display_blocked {
                    display_blocked = display;
                    if display {
                        crate::widget_menu::dismiss(&app);
                    }
                    if let Some(w) = app.get_webview_window("chat").filter(|_| !PREWARMED.load(std::sync::atomic::Ordering::Acquire)) {
                        let _ = w.set_ignore_cursor_events(display);
                        ignoring = display;
                    }
                }
                let transit = sprite_in_transit();
                if transit != summoning {
                    summoning = transit;
                    if transit {
                        let _ = app.emit_to("chat", "bubble-summon", serde_json::json!({ "phase": "leave" }));
                    } else {
                        *LAST_ANCHOR.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        let anchor = chat_placement(&app, false).map(|(_, _, a)| a);
                        if let Some(a) = &anchor { *LAST_ANCHOR.lock().unwrap_or_else(|e| e.into_inner()) = Some(a.key()); }
                        let _ = app.emit_to("chat", "bubble-summon", serde_json::json!({ "phase": "land", "anchor": anchor }));
                    }
                }
                if transit {
                    std::thread::sleep(Duration::from_millis(16));
                    continue;
                }
            }
            let Some(w) = app.get_webview_window("chat").filter(|_| !PREWARMED.load(std::sync::atomic::Ordering::SeqCst)) else {
                PANELS.wait(&mut nudges, NOTHING_OUT);
                continue;
            };
            let showing = current_showing();
            if last_showing != Some(showing) {
                last_showing = Some(showing);
                placed = None;
                last_scale = 0.0;
                // Tucking restores normal mouse input; reconcile even if the tuck
                // and reopen both happened between follower polls.
                #[cfg(windows)]
                {
                    if ignoring {
                        let _ = w.set_ignore_cursor_events(false);
                    }
                    ignoring = false;
                }
            }
            // moved onto a screen with other scaling: keep the bubble exactly the same size
            #[cfg(windows)]
            let sc = chat_native::scale().unwrap_or(1.0);
            #[cfg(not(windows))]
            let sc = w.scale_factor().unwrap_or(1.0);
            if (sc - last_scale).abs() > 0.001 {
                last_scale = sc;
                fit_if_rescaled(&w);
                placed = None;
            }
            let want = bubble_placement(&app).map(|(x, y, _)| (x, y));
            #[cfg(windows)]
            let actual = chat_native::position();
            #[cfg(not(windows))]
            let actual = w.outer_position().ok().map(|p| (p.x, p.y));
            if want.is_some() && (want != placed || actual != want) {
                #[cfg(windows)]
                if let (Some(n), Ok(h), Ok(sz)) = (native_cat(&app), w.hwnd(), w.outer_size()) {
                    // Luna carries the window in the same frame she moves; here we only
                    // keep its size current and tell the page where her head is.
                    n.attach_bubble(h.0 as isize, (sz.width as i32, sz.height as i32));
                    emit_anchor(&app);
                    placed = want;
                    std::thread::sleep(Duration::from_millis(16));
                    continue;
                }
                follow_cat(&app);
                placed = want;
            }
            #[cfg(windows)]
            if let (Some(pos), Some(c)) = (actual, util::cursor_pos()) {
                if let Some(inside) = on_bubble(pos, c) {
                    if inside == ignoring {
                        ignoring = !inside;
                        let _ = w.set_ignore_cursor_events(ignoring);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        });
    });
}

/// Is the screen point `c` on the bubble itself (not the clear space around it), for the
/// chat window at `pos`? None until the page has said where its bubble is.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn on_bubble(pos: (i32, i32), c: (i32, i32)) -> Option<bool> {
    let (rx, ry, rw, rh) = (*BUBBLE_HIT.lock().unwrap_or_else(|e| e.into_inner()))?;
    // the page's pixels are the main display's scale (see fit_if_rescaled)
    let s = util::system_scale();
    let (lx, ly) = ((c.0 - pos.0) as f64 / s, (c.1 - pos.1) as f64 / s);
    Some(lx >= rx && lx <= rx + rw && ly >= ry && ly <= ry + rh)
}

/// Every panel of Luna's closes when you click anywhere else. Normally the panel notices
/// it has lost the focus, but Windows doesn't always give a newly shown window the focus
/// (when another app is in front), and then that never comes. So Luna also watches the
/// mouse buttons herself: a press that's not on the panel, and not on her, closes it.
#[cfg(windows)]
pub(crate) fn watch_outside_clicks(app: &AppHandle) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
    let app = app.clone();
    std::thread::spawn(move || {
        let (mut was_down, mut nudges) = (false, 0);
        let visible_pages = || -> Vec<tauri::Window> {
            app.windows().into_iter().filter(|(l, w)| l.starts_with("web-") && w.is_visible().unwrap_or(false)).map(|(_, w)| w).collect()
        };
        let (mut pages_open, mut pages_seen) = (false, None::<std::time::Instant>);
        loop {
            let chat_open = !PREWARMED.load(std::sync::atomic::Ordering::SeqCst) && chat_native::visible();
            let approval_id = crate::approval::active_id();
            let approval = approval_id.and_then(|_| app.get_webview_window("approval"))
                .filter(|w| w.is_visible().unwrap_or(false));
            crate::approval::follow(&app, approval.as_ref());
            // (a site's page is asked about less often: that answer comes from the main thread)
            if pages_seen.is_none_or(|t| t.elapsed() >= Duration::from_millis(80)) {
                pages_open = !visible_pages().is_empty();
                pages_seen = Some(std::time::Instant::now());
            }
            let popup = crate::widget_menu::open_window(&app);
            if !chat_open && approval.is_none() && !pages_open && popup.is_none() {
                was_down = false;
                PANELS.wait(&mut nudges, NOTHING_OUT);
                pages_seen = None;
                continue;
            }
            let down = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|&k| unsafe { GetAsyncKeyState(k as i32) } < 0);
            if down && !was_down {
                if let Some(c) = util::cursor_pos() {
                    let within = |x: i32, y: i32, w: i32, h: i32| c.0 >= x && c.0 < x + w && c.1 >= y && c.1 < y + h;
                    // (right-clicking another of her bubbles moves the menu there: it isn't closed
                    // here, or the two would race)
                    let moves = unsafe { GetAsyncKeyState(VK_RBUTTON as i32) } < 0 && native_cat(&app).is_some_and(|n| n.on_menu(c.0, c.1));
                    if !moves {
                        if let Some(menu) = popup.filter(|w| w.is_visible().unwrap_or(false)) {
                            let inside = menu.outer_position().ok().zip(menu.outer_size().ok()).is_some_and(|(p, s)|
                                within(p.x, p.y, s.width as i32, s.height as i32));
                            if inside {
                                // A press on a menu action is never a desktop outside press.
                                was_down = true;
                                std::thread::sleep(Duration::from_millis(16));
                                continue;
                            }
                            crate::widget_menu::request_dismiss(&menu);
                            // Hit-test the same press against Chat and the other panels.
                        }
                    }
                    // (her menu's bubbles are hers too: choosing one doesn't close the chat first)
                    let on_luna = cat_geometry(&app).map(|(x, y, w, h, ..)| within(x, y, w, h)).unwrap_or(false) || native_cat(&app).map(|n| n.on_menu(c.0, c.1) || n.on_notification(c.0, c.1)).unwrap_or(false);
                    let on_approval = approval.as_ref().is_some_and(|w| crate::approval::on_panel(w, c));
                    let on_chat = if chat_open { chat_native::position().and_then(|p| on_bubble(p, c)) } else { None };
                    if !on_luna {
                        if let (Some(id), Some(w)) = (approval_id, approval.as_ref().filter(|_| !on_approval && on_chat != Some(true))) {
                            let _ = w.emit("approval-close", id);
                        }
                        if !on_approval && on_chat == Some(false) {
                            // (`outside`: the page may know it was a click on its own
                            // right-click menu, which sits outside the bubble)
                            let _ = app.emit_to("chat", "bubble-close", json!({ "outside": true }));
                        }
                        for p in &visible_pages() {
                            let (Ok(pos), Ok(size)) = (p.outer_position(), p.outer_size()) else { continue };
                            if !within(pos.x, pos.y, size.width as i32, size.height as i32) {
                                let _ = p.hide();
                                widget_host::page_put_away(&app, p);
                            }
                        }
                    }
                }
            }
            was_down = down;
            std::thread::sleep(Duration::from_millis(16));
        }
    });
}

pub(crate) fn open_chat_window(app: &AppHandle) -> Result<(), String> {
    open_bubble(app, "chat")
}

/// A previously shown bubble can be tucked away and reused when Luna's menu is used again.
pub(crate) static PREWARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Which showing of the bubble is the latest, and what was last asked for (and when). Every
/// showing gets the next number, and the page closes under the number it was shown with: a
/// close that was already on its way when a newer showing began is let go, so it can never
/// hide the bubble you just opened. Held only while deciding (never across a window call:
/// `tuck_away` runs on the main thread, which a window call from here waits on).
struct Panel {
    showing: u64,
    last_open: Option<(String, std::time::Instant)>,
}
static PANEL: Mutex<Panel> = Mutex::new(Panel { showing: 0, last_open: None });

fn panel() -> std::sync::MutexGuard<'static, Panel> {
    PANEL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Two requests for the same thing this close together are one click (a double click, a
/// status bubble and her menu at once): the second would only make it pop twice.
const SAME_CLICK: Duration = Duration::from_millis(400);

/// What `open_bubble` decided, under the lock: whether to show it at all, this showing's
/// number, and whether it was tucked away (so it's put on Luna afresh).
#[derive(Debug, PartialEq)]
pub(crate) enum Opening {
    Repeat,
    Show { showing: u64, was_tucked: bool },
}

fn begin_opening(mode: &str, now: std::time::Instant) -> Opening {
    let mut p = panel();
    let tucked = PREWARMED.load(std::sync::atomic::Ordering::SeqCst);
    if !tucked && p.last_open.as_ref().is_some_and(|(m, at)| m == mode && now.duration_since(*at) < SAME_CLICK) {
        return Opening::Repeat;
    }
    p.last_open = Some((mode.to_owned(), now));
    p.showing += 1;
    PREWARMED.store(false, std::sync::atomic::Ordering::SeqCst);
    Opening::Show { showing: p.showing, was_tucked: tucked }
}

/// The page finished closing the showing numbered `showing` (None: from Luna herself, always
/// current). None if a newer showing has begun meanwhile (then nothing changes); otherwise
/// it's tucked away now, and Some(true) if it was out until now.
pub(crate) fn end_showing(showing: Option<u64>) -> Option<bool> {
    let p = panel();
    if showing.is_some_and(|n| n != p.showing) {
        return None;
    }
    Some(!PREWARMED.swap(true, std::sync::atomic::Ordering::SeqCst))
}

/// The latest showing's number (for a close that waits to see if it still applies).
pub(crate) fn current_showing() -> u64 {
    panel().showing
}

/// A display report may clear a tucked bubble, but only for the newest showing.
pub(crate) fn is_current_showing(showing: u64) -> bool {
    current_showing() == showing
}

/// A notice may select a chat only for the live native showing that requested it.
pub(crate) fn is_live_showing(showing: u64) -> bool {
    let p = panel();
    p.showing == showing && !PREWARMED.load(std::sync::atomic::Ordering::SeqCst)
}

/// What the page needs to show `mode` at once, gathered here rather than asked for after it
/// arrives, so every panel opens the same quick way: a widget's details, or the settings.
fn prepared(app: &AppHandle, mode: &str) -> serde_json::Value {
    if let Some(index) = mode.strip_prefix("widget:").and_then(|r| r.split(':').next()).and_then(|n| n.parse::<usize>().ok()) {
        return match widget_host::widget_info(app.clone(), index) {
            // (its Settings show Luna's settings too)
            Ok(info) if mode.ends_with(":settings") => json!({ "widget": info, "settings": app.try_state::<SharedAgent>().map(get_settings) }),
            Ok(info) => json!({ "widget": info }),
            Err(e) => json!({ "widgetError": e }),
        };
    }
    // One of a widget's chats ("...", a reply): its widget comes with it.
    if let Some(chat) = mode.strip_prefix("working:").or(mode.strip_prefix("reply:")).and_then(|n| n.parse::<u64>().ok()) {
        let index = app.try_state::<SharedAgent>().and_then(|agent| agent.widget_of_chat(chat));
        return index.map_or(serde_json::Value::Null, |i| prepared(app, &format!("widget:{i}:settings")));
    }
    if mode.starts_with("settings") {
        if let Some(agent) = app.try_state::<SharedAgent>() {
            return json!({ "settings": get_settings(agent) });
        }
    }
    serde_json::Value::Null
}

/// The panel is on its way, on screen, or still closing: until Windows has hidden its window.
#[cfg(windows)]
pub(crate) fn panel_out() -> bool {
    chat_native::opening() || chat_native::visible()
        || matches!(&*first_bubble(), FirstBubble::Warming { requested: Some(_) })
}

/// The latest showing's number, and whether it was asked to show a chat (which one is known
/// once the page says so) rather than a widget or Settings.
#[cfg(windows)]
pub(crate) fn showing_a_chat() -> (u64, bool) {
    let p = panel();
    (p.showing, p.last_open.as_ref().is_some_and(|(mode, _)| opens_a_chat(mode)))
}

#[cfg(any(windows, test))]
fn opens_a_chat(mode: &str) -> bool {
    mode == "chat" || mode.starts_with("reply") || mode.starts_with("working:")
}

#[cfg(test)]
#[test]
fn widgets_and_settings_do_not_open_on_a_chat() {
    for mode in ["chat", "reply", "reply:3", "working:3"] { assert!(opens_a_chat(mode), "{mode}"); }
    for mode in ["settings", "settings:update", "widget:0", "widget:1:settings", "widget-draft"] { assert!(!opens_a_chat(mode), "{mode}"); }
}

// Only the first hidden load needs a handshake. Tucked-away views are already listening.
#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))] // warmed only by the Windows startup path
enum FirstBubble {
    #[default]
    Idle,
    Warming { requested: Option<(String, u64)> },
}
static FIRST_BUBBLE: std::sync::Mutex<FirstBubble> = std::sync::Mutex::new(FirstBubble::Idle);

fn first_bubble() -> std::sync::MutexGuard<'static, FirstBubble> {
    FIRST_BUBBLE.lock().unwrap_or_else(|e| e.into_inner())
}

fn finish_first_warmup(app: &AppHandle) {
    // Finalize the hidden window after DPI notifications from its initial move,
    // and before releasing a queued click. The renderer is listening by now.
    let warming = matches!(&*first_bubble(), FirstBubble::Warming { .. });
    if warming {
        if let Some(w) = app.get_webview_window("chat") {
            place_and_fit(&w, bubble_placement(app));
        }
    }
    let state = std::mem::take(&mut *first_bubble());
    if let FirstBubble::Warming { requested: Some((mode, at)) } = state {
        if let Err(e) = open_bubble_at(app, &mode, at) {
            util::log(&format!("Opening Luna's first bubble: {e}"));
        }
    }
}

/// Pay for the shared WebView once, ahead of the first click, without taking focus.
#[cfg(windows)]
pub(crate) fn warm_first_bubble(app: &AppHandle) {
    use tauri::Listener;
    let handle = app.clone();
    app.listen("bubble-ready", move |_| {
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let warming = matches!(&*first_bubble(), FirstBubble::Warming { .. });
            finish_first_warmup(&app);
            if warming { crate::approval::warm_at_startup(&app); }
        });
    });
    if app.get_webview_window("chat").is_some() {
        return;
    }
    *first_bubble() = FirstBubble::Warming { requested: None };
    PREWARMED.store(true, std::sync::atomic::Ordering::SeqCst);
    if let Err(e) = build_bubble(app, "chat", false, None) {
        PREWARMED.store(false, std::sync::atomic::Ordering::SeqCst);
        util::log(&format!("Warming Luna's bubble: {e}"));
        finish_first_warmup(app);
    }
}

pub(crate) fn open_bubble(app: &AppHandle, mode: &str) -> Result<(), String> {
    open_bubble_at(app, mode, util::now_ms())
}


/// An explicit open must activate the top-level window and hand keyboard input
/// to its embedded WebView2. Focusing an HTML element alone does neither.
/// Every Luna window that takes the keyboard (Chat, approvals, widget menus) uses this.
pub(crate) fn focus_bubble_input(w: &WebviewWindow) {
    let _ = w.set_focus();
    #[cfg(windows)]
    let _ = w.as_ref().set_focus();
}

/// Windows runs the browser's drawing process above every ordinary program. Luna draws in
/// software, so her opening and closing would push a video or game aside: below them instead.
/// (Said again whenever the browser's processes change: a crashed one is started afresh.)
#[cfg(windows)]
fn yield_to_other_programs(win: &WebviewWindow) {
    use webview2_com::{ProcessInfosChangedEventHandler,
        Microsoft::Web::WebView2::Win32::{ICoreWebView2Environment8, COREWEBVIEW2_PROCESS_KIND_GPU}};
    use windows_core::Interface;
    use windows_sys::Win32::{Foundation::CloseHandle,
        System::Threading::{OpenProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, PROCESS_SET_INFORMATION}};
    fn lower(env: &ICoreWebView2Environment8) -> windows_core::Result<()> {
        unsafe {
            let all = env.GetProcessInfos()?;
            let mut count = 0;
            all.Count(&mut count)?;
            for i in 0..count {
                let info = all.GetValueAtIndex(i)?;
                let (mut kind, mut pid) = (Default::default(), 0);
                info.Kind(&mut kind)?;
                info.ProcessId(&mut pid)?;
                if kind != COREWEBVIEW2_PROCESS_KIND_GPU { continue; }
                let process = OpenProcess(PROCESS_SET_INFORMATION, 0, pid as u32);
                if !process.is_null() {
                    SetPriorityClass(process, BELOW_NORMAL_PRIORITY_CLASS);
                    CloseHandle(process);
                }
            }
        }
        Ok(())
    }
    let _ = win.with_webview(|webview| {
        let Ok(env) = webview.environment().cast::<ICoreWebView2Environment8>() else { return };
        let _ = lower(&env);
        let handler = ProcessInfosChangedEventHandler::create(Box::new(|sender, _| {
            if let Some(env) = sender.and_then(|s| s.cast::<ICoreWebView2Environment8>().ok()) { let _ = lower(&env); }
            Ok(())
        }));
        let _ = unsafe { env.add_ProcessInfosChanged(&handler, &mut 0) };
    });
}

/// Forward just Find's shortcuts to the Chat document instead of WebView2's
/// page finder (which can only see mounted messages). Keep other accelerators.
#[cfg(windows)]
fn forward_chat_find(win: &WebviewWindow) {
    use webview2_com::{AcceleratorKeyPressedEventHandler,
        Microsoft::Web::WebView2::Win32::ICoreWebView2AcceleratorKeyPressedEventArgs2};
    use windows_core::Interface;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_F, VK_F3, VK_MENU};
    let _ = win.with_webview(|webview| {
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                let mut key = 0;
                unsafe {
                    args.VirtualKey(&mut key)?;
                    let find = GetKeyState(i32::from(VK_MENU)) >= 0 && (key == u32::from(VK_F3) ||
                        key == u32::from(VK_F) && GetKeyState(i32::from(VK_CONTROL)) < 0);
                    if find {
                        if let Ok(args) = args.cast::<ICoreWebView2AcceleratorKeyPressedEventArgs2>() {
                            args.SetIsBrowserAcceleratorKeyEnabled(false)?;
                        }
                    }
                }
            }
            Ok(())
        }));
        // The controller owns the callback for the lifetime of this Chat window.
        let _ = unsafe { webview.controller().add_AcceleratorKeyPressed(&handler, &mut 0) };
    });
}

fn open_bubble_at(app: &AppHandle, mode: &str, at: u64) -> Result<(), String> {
    if QUITTING.load(std::sync::atomic::Ordering::SeqCst) {
        return Ok(());
    }
    if let FirstBubble::Warming { requested } = &mut *first_bubble() {
        if requested.replace((mode.to_owned(), at)).is_none() {
            give_up_warming_later(app);
        }
        return Ok(());
    }
    let asked = std::time::Instant::now();
    if let Some(w) = app.get_webview_window("chat") {
        let (showing, was_tucked) = match begin_opening(mode, asked) {
            Opening::Repeat => return Ok(()),
            Opening::Show { showing, was_tucked } => (showing, was_tucked),
        };
        crate::pages::wake(w.as_ref());
        // (on its way from here, before its window shows: see `panel_out`)
        #[cfg(windows)]
        let _opening = chat_native::OpeningCall::begin();
        #[cfg(windows)]
        if let Some(n) = native_cat(app) { n.chat_moved(); } // (she makes room at once)
        let ready = prepared(app, mode);
        if was_tucked {
            // the warmed-up bubble: put it on Luna (at this screen's scaling, before it shows,
            // so it never appears at the wrong size), then let the page pop it in
            place_chat_afresh();
            let place = bubble_placement(app);
            place_and_fit(&w, place);
            let anchor = place.map(|(.., a)| {
                *LAST_ANCHOR.lock().unwrap_or_else(|e| e.into_inner()) = Some(a.key());
                a
            });
            // Show the transparent window before starting the entrance. Tell the
            // renderer first so the focus handoff doesn't delay its opening.
            let _ = w.show();
            let _ = app.emit_to("chat", "bubble-show", json!({ "anchor": anchor, "mode": mode, "showing": showing, "at": at, "ready": ready }));
            focus_bubble_input(&w);
            bubble_shown(app, &w);
            return Ok(());
        }
        follow_cat(app);
        let _ = w.show();
        let _ = app.emit_to("chat", "bubble-show", json!({ "mode": mode, "showing": showing, "at": at, "ready": ready }));
        focus_bubble_input(&w);
        return Ok(());
    }
    // Cold fallback (for example, after the idle view has been freed).
    #[cfg(windows)]
    let _opening = chat_native::OpeningCall::begin();
    let w = build_bubble(app, mode, true, Some(at))?;
    bubble_shown(app, &w);
    Ok(())
}

/// WebView transparency doesn't prevent DWM from adding a border on Windows 11.
/// The transparent rectangle is a stage, not the rounded panel drawn inside it.
pub(crate) fn without_native_frame(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR,
            DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE};
        let square = 1u32; // DWMWCP_DONOTROUND: the WebView draws its own corners
        let no_border = 0xFFFF_FFFEu32; // DWMWA_COLOR_NONE
        // The page animates its own entrance and exit. With Windows' Animation effects on,
        // DWM would also zoom-fade the window the first time it's shown, so the panel
        // appeared to open twice. (With them off, DWM skips its own; the page follows the
        // same setting through prefers-reduced-motion.)
        let no_transitions = 1u32;
        unsafe {
            for (attribute, value) in [(DWMWA_WINDOW_CORNER_PREFERENCE, square), (DWMWA_BORDER_COLOR, no_border),
                (DWMWA_TRANSITIONS_FORCEDISABLED, no_transitions)] {
                DwmSetWindowAttribute(hwnd.0 as _, attribute as _, &value as *const u32 as *const _, 4);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// A click is waiting on the hidden first bubble. If its page still hasn't said it's ready
/// after a few seconds, close it: the window's `Destroyed` handler then opens the click's
/// panel the ordinary way, so a stuck page never keeps you waiting.
fn give_up_warming_later(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let stuck = matches!(&*first_bubble(), FirstBubble::Warming { requested: Some(_) });
            if let (true, Some(w)) = (stuck, handle.get_webview_window("chat")) {
                util::log("Luna's first bubble didn't get ready in time; opening it afresh");
                PREWARMED.store(false, std::sync::atomic::Ordering::SeqCst);
                let _ = w.close();
            }
        });
    });
}

fn build_bubble(app: &AppHandle, mode: &str, visible: bool, at: Option<u64>) -> Result<WebviewWindow, String> {
    place_chat_afresh();
    let place = bubble_placement(app);
    *LAST_ANCHOR.lock().unwrap_or_else(|e| e.into_inner()) = place.map(|p| p.2.key());
    let anchor = place.map(|p| p.2).unwrap_or(Anchor { side: "above", tail: CHAT_W / 2.0, room: CHAT_H });
    // a bubble built on screen is a showing of its own (a warmed-up one is shown later)
    let showing = if visible {
        let mut p = panel();
        p.showing += 1;
        p.last_open = Some((mode.to_owned(), std::time::Instant::now()));
        p.showing
    } else {
        current_showing()
    };
    let init = format!(
        "window.__LUNA_ANCHOR = {}; window.__LUNA_MODE = {}; window.__LUNA_PREWARM = {}; window.__LUNA_SHOWING = {}; window.__LUNA_ASKED_AT = {};",
        serde_json::to_string(&anchor).unwrap_or_else(|_| "null".into()),
        serde_json::to_string(mode).unwrap_or_else(|_| "\"chat\"".into()),
        !visible,
        showing,
        at.map_or_else(|| "null".into(), |ms| ms.to_string()),
    );
    // The chat is Luna's speech bubble: a transparent stage with the bubble drawn in it,
    // no frame, no title bar, no taskbar button.
    let mut b = WebviewWindowBuilder::new(app, "chat", WebviewUrl::App("chat.html".into()))
        .title("Luna")
        .inner_size(CHAT_W, CHAT_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .initialization_script(&init)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .focused(false)
        .on_page_load(|_, load| {
            if load.event() == tauri::webview::PageLoadEvent::Finished { crate::accounts::page::page_gone(); }
        })
        .additional_browser_args(BROWSER_ARGS);
    if let Some((x, y, _)) = place {
        // a first guess in logical pixels; corrected to exact physical pixels right below
        let sc = cat_geometry(app).map(|g| g.5).unwrap_or(1.0);
        b = b.position(x as f64 / sc, y as f64 / sc);
    }
    let win = b.build().map_err(|e| e.to_string())?;
    without_native_frame(&win);
    #[cfg(windows)]
    {
        chat_native::set(win.hwnd().map_or(0, |h| h.0 as isize));
        forward_chat_find(&win);
        yield_to_other_programs(&win);
    }
    FITTED_SCALE.store(0, std::sync::atomic::Ordering::SeqCst);
    place_and_fit(&win, place);
    let app2 = app.clone();
    win.on_window_event(move |e| {
        if let WindowEvent::Focused(false) = e {
            app2.state::<SharedAgent>().clear_read_focus();
        }
        if let WindowEvent::Destroyed = e {
            #[cfg(windows)]
            chat_native::set(0);
            PREWARMED.store(false, std::sync::atomic::Ordering::SeqCst);
            crate::accounts::page::page_gone();
            let agent = app2.state::<SharedAgent>();
            let mut g = lock(&agent.inner);
            let was_open = g.chat_open;
            g.chat_open = false;
            g.visible_chat = None;
            g.transcript_chat = None;
            agent.emit_status(&g);
            drop(g);
            crate::widget_bubble::put_away(&app2);
            if was_open {
                sync_cat_chat_open(&app2, false);
            }
            #[cfg(windows)]
            if let Some(n) = native_cat(&app2) {
                n.attach_bubble(0, (0, 0));
            }
            let h = app2.clone();
            let _ = app2.run_on_main_thread(move || finish_first_warmup(&h));
        }
    });
    if visible {
        win.show().map_err(|e| e.to_string())?;
        focus_bubble_input(&win);
    }
    Ok(win)
}

/// The bubble is now on screen: Luna carries it, and she knows the chat is open.
pub(crate) fn bubble_shown(app: &AppHandle, win: &WebviewWindow) {
    #[cfg(windows)]
    if let (Some(n), Ok(h), Ok(sz)) = (native_cat(app), win.hwnd(), win.outer_size()) {
        n.attach_bubble(h.0 as isize, (sz.width as i32, sz.height as i32));
    }
    #[cfg(not(windows))]
    let _ = win;
    start_follower(app);
    {
        let agent = app.state::<SharedAgent>();
        let mut g = lock(&agent.inner);
        // The page marks the chat read once the chat itself (not Settings) is on screen.
        g.chat_open = true;
        agent.emit_status(&g);
    }
    sync_cat_chat_open(app, true);
    PANELS.nudge();
}

/// Close the bubble with its little animation (the page plays it, then hides itself).
/// Already tucked away, it stays as it is: kept ready for the next opening.
pub(crate) fn close_chat_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("chat") {
        if PREWARMED.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let showing = current_showing();
        let _ = app.emit_to("chat", "bubble-close", ());
        // the page tucks itself away; if it doesn't answer (stuck), close it. Not if it was
        // opened again meanwhile: that newer showing is yours.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(900));
            let still = current_showing() == showing && !PREWARMED.load(std::sync::atomic::Ordering::SeqCst);
            if still && w.is_visible().unwrap_or(false) {
                util::log("Luna's bubble didn't tuck itself away; closing it");
                let _ = w.close();
            }
        });
    }
}

/// Clicking Luna with her chat open: it comes back to front and stays open.
#[cfg(windows)]
pub(crate) fn focus_chat_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("chat").filter(|_| !PREWARMED.load(std::sync::atomic::Ordering::SeqCst)) {
        focus_bubble_input(&w);
    }
}

/// The tray icon toggles the current bubble; if it's open but you were working
/// elsewhere it comes back into focus. The global shortcut opens Chat directly.
pub(crate) fn toggle_chat_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("chat").filter(|_| !PREWARMED.load(std::sync::atomic::Ordering::SeqCst)) {
        if !w.is_focused().unwrap_or(true) {
            focus_bubble_input(&w);
            return;
        }
        close_chat_window(app);
    } else {
        let _ = open_chat_window(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_close_from_before_a_newer_showing_never_hides_it() {
        let _env = crate::tests::env_lock();
        PREWARMED.store(true, std::sync::atomic::Ordering::SeqCst);
        let t = std::time::Instant::now();
        let Opening::Show { showing: first, was_tucked: true } = begin_opening("settings", t) else { panic!("first opening") };
        // closing it, while the next click opens it again: that close is let go
        let Opening::Show { showing: second, was_tucked: false } = begin_opening("chat", t) else { panic!("second opening") };
        assert!(second > first);
        assert!(!is_current_showing(first));
        assert!(is_current_showing(second));
        assert!(!is_live_showing(first));
        assert!(is_live_showing(second));
        assert_eq!(end_showing(Some(first)), None, "a stale close is ignored");
        assert!(!PREWARMED.load(std::sync::atomic::Ordering::SeqCst), "the newer showing stays out");
        // the latest one's own close tucks it away
        assert_eq!(end_showing(Some(second)), Some(true));
        assert!(is_current_showing(second)); // it can still report its transcript cleared
        assert!(!is_live_showing(second));
        assert!(PREWARMED.load(std::sync::atomic::Ordering::SeqCst));
        // and a close Luna asks for herself always counts (once)
        assert_eq!(end_showing(None), Some(false));
    }

    #[test]
    fn the_same_request_twice_at_once_is_one_opening() {
        let _env = crate::tests::env_lock();
        PREWARMED.store(true, std::sync::atomic::Ordering::SeqCst);
        let t = std::time::Instant::now();
        assert!(matches!(begin_opening("widget:0", t), Opening::Show { was_tucked: true, .. }));
        assert_eq!(begin_opening("widget:0", t + Duration::from_millis(120)), Opening::Repeat);
        // another panel, or the same one a moment later, is a real opening
        assert!(matches!(begin_opening("settings", t + Duration::from_millis(150)), Opening::Show { .. }));
        assert!(matches!(begin_opening("settings", t + Duration::from_millis(700)), Opening::Show { .. }));
        // tucked away again: opening it is never mistaken for a repeat
        PREWARMED.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(matches!(begin_opening("settings", t + Duration::from_millis(710)), Opening::Show { was_tucked: true, .. }));
    }
}
