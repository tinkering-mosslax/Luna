mod agent;
mod companion;
#[cfg(any(windows, test))]
mod cat_native;
mod config;
mod projects;
mod sessions;
mod talk;
#[cfg(any(windows, test))]
mod text;
#[cfg(any(windows, test))]
mod sprites;
mod util;
mod setup;
mod widgets;

#[cfg(test)]
mod tests;

use agent::{lock, Agent, SharedAgent, Snapshot};
use config::{Config, Selection};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, Size, State, WebviewUrl,
    WebviewBuilder, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

const CAT_W: f64 = 220.0;
const CAT_H: f64 = 140.0;

/// WebView2 switches shared by every Luna window (they must match, since all windows
/// share one WebView2 instance). Beyond Tauri's defaults they turn off background
/// services a local UI doesn't need: updates, sync, extensions, telemetry pings.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
--disable-background-networking --disable-component-update --disable-sync --disable-extensions \
--disable-default-apps --no-first-run --no-pings --disable-domain-reliability \
--autoplay-policy=no-user-gesture-required";

// ---------- which cat is on screen ----------

/// The native cat (Windows only); empty when the webview cat is used instead.
#[cfg(windows)]
type NativeCat = Arc<cat_native::Shared>;
#[cfg(not(windows))]
type NativeCat = std::convert::Infallible;

struct NativeSlot(Arc<OnceLock<NativeCat>>);

/// Luna's voice: greetings, agent updates, gentle nudges.
struct CompanionState(Arc<companion::Companion>);

/// Show a speech bubble over whichever cat is on screen.
fn say(app: &AppHandle, slot: &OnceLock<NativeCat>, text: String, dur: Duration) {
    #[cfg(windows)]
    if let Some(n) = slot.get() {
        n.say(text, dur);
        return;
    }
    let _ = slot;
    let _ = app.emit_to("cat", "say", json!({ "text": text, "ms": dur.as_millis() as u64 }));
}

fn native_cat(app: &AppHandle) -> Option<NativeCat> {
    app.try_state::<NativeSlot>().and_then(|s| s.0.get().cloned())
}

#[cfg(windows)]
fn cat_inputs(cfg: &Config) -> cat_native::Inputs {
    cat_native::Inputs {
        busy: false,
        unread: false,
        waiting: false,
        chat_open: false,
        wander: cfg.wander,
        perch: cfg.perch,
        speed: cfg.speed,
        size: cfg.cat_scale,
    }
}

/// Pass the latest settings to the native cat.
fn sync_cat_settings(app: &AppHandle) {
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
        n.update(|i| {
            i.wander = cfg.wander;
            i.perch = cfg.perch;
            i.speed = cfg.speed;
            i.size = cfg.cat_scale;
        });
    }
    #[cfg(not(windows))]
    let _ = native_cat(app);
}

fn sync_cat_chat_open(app: &AppHandle, open: bool) {
    if let Some(c) = app.try_state::<CompanionState>() {
        c.0.set_chat_open(open);
    }
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        n.update(|i| i.chat_open = open);
    }
    #[cfg(not(windows))]
    let _ = (native_cat(app), open);
}

/// "Pi", "Claude", or a custom agent's name (its id is derived from the name).
#[cfg_attr(not(windows), allow(dead_code))]
fn agent_display_name(id: &str) -> String {
    match id {
        "pi" => "Pi".into(),
        "claude" => "Claude".into(),
        other => {
            let base = other.strip_prefix("custom:").unwrap_or(other).replace('-', " ");
            let mut c = base.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

#[cfg(windows)]
fn sync_cat_agent(n: &NativeCat, payload: &Value) {
    let id = payload["selection"]["agent"].as_str().or_else(|| payload["snapshot"]["selection"]["agent"].as_str());
    if let Some(id) = id {
        n.set_agent(&agent_display_name(id));
    }
}

/// Agent status → native cat (working dots, "Reply" and "Needs OK" bubbles).
#[cfg(windows)]
fn sync_cat_status(n: &NativeCat, payload: &Value) {
    let (busy, unread, waiting) = match payload["kind"].as_str() {
        Some("status") => (
            payload["busy"].as_bool().unwrap_or(false),
            payload["unread"].as_bool().unwrap_or(false),
            payload["waitingForYou"].as_bool().unwrap_or(false),
        ),
        Some("reset") => {
            let snap = &payload["snapshot"];
            let waiting = snap["items"]
                .as_array()
                .map(|a| a.iter().any(|i| i["role"] == "permission" && i["meta"]["status"] == "pending"))
                .unwrap_or(false);
            (snap["busy"].as_bool().unwrap_or(false), snap["unread"].as_bool().unwrap_or(false), waiting)
        }
        _ => return,
    };
    n.update(|i| {
        i.busy = busy;
        i.unread = unread;
        i.waiting = waiting;
    });
}

/// Where the cat is: (x, y, w, h, work area (x, y, w, h), scale), physical pixels.
type CatGeometry = (i32, i32, i32, i32, (i32, i32, i32, i32), f64);

fn cat_geometry(app: &AppHandle) -> Option<CatGeometry> {
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        let r = n.rect();
        if r.w > 0 {
            return Some((r.x, r.y, r.w, r.h, r.work, r.scale));
        }
    }
    let cat = app.get_webview_window("cat")?;
    let p = cat.outer_position().ok()?;
    let s = cat.outer_size().ok()?;
    let (wx, wy, ww, wh, scale) = work_area_for(&cat)?;
    Some((p.x, p.y, s.width as i32, s.height as i32, (wx, wy, ww, wh), scale))
}

fn create_webview_cat(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, "cat", WebviewUrl::App("cat.html".into()))
        .title("Luna")
        .inner_size(CAT_W, CAT_H)
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .focused(false)
        .visible(false)
        .additional_browser_args(BROWSER_ARGS)
        .build()
}

// ---------- the cat's walking engine ----------

#[derive(Default)]
struct WalkState {
    /// Target top-left corner of the cat window, in physical pixels.
    target: Option<(f64, f64)>,
    /// Logical pixels per second.
    speed: f64,
    /// Sub-pixel position so slow walking stays smooth.
    exact: Option<(f64, f64)>,
}

/// Shared between the UI commands and the walking thread. The thread sleeps on `wake`
/// while there is nowhere to go, so an idle cat costs no CPU.
#[derive(Default)]
struct WalkShared {
    state: Mutex<WalkState>,
    wake: Condvar,
}

impl WalkShared {
    fn set_target(&self, target: Option<(f64, f64)>, speed: Option<f64>) {
        if let Ok(mut s) = self.state.lock() {
            s.target = target;
            s.exact = None;
            if let Some(v) = speed {
                s.speed = v;
            }
        }
        self.wake.notify_all();
    }
}

struct Walker(Arc<WalkShared>);

fn start_walker(app: AppHandle, shared: Arc<WalkShared>) {
    std::thread::spawn(move || {
        let frame = Duration::from_millis(30);
        loop {
            // Sleep until there's a target.
            let (tx, ty) = {
                let Ok(mut st) = shared.state.lock() else { return };
                while st.target.is_none() {
                    st = match shared.wake.wait(st) {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                }
                st.target.unwrap()
            };
            std::thread::sleep(frame);
            let Some(win) = app.get_webview_window("cat") else { continue };
            let scale = win.scale_factor().unwrap_or(1.0);
            let Ok(mut st) = shared.state.lock() else { return };
            if st.target != Some((tx, ty)) {
                continue; // stopped or re-targeted meanwhile
            }
            let (cx, cy) = match st.exact {
                Some(p) => p,
                None => match win.outer_position() {
                    Ok(p) => (p.x as f64, p.y as f64),
                    Err(_) => continue,
                },
            };
            let step = st.speed * scale * frame.as_secs_f64();
            let (dx, dy) = (tx - cx, ty - cy);
            let dist = (dx * dx + dy * dy).sqrt();
            let (nx, ny, arrived) = if dist <= step.max(1.0) {
                (tx, ty, true)
            } else {
                (cx + dx / dist * step, cy + dy / dist * step, false)
            };
            st.exact = if arrived { None } else { Some((nx, ny)) };
            if arrived {
                st.target = None;
            }
            drop(st);
            let _ = win.set_position(Position::Physical(PhysicalPosition::new(nx.round() as i32, ny.round() as i32)));
            if arrived {
                let _ = app.emit_to("cat", "walk-done", ());
            }
        }
    });
}

// ---------- window helpers ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScreenInfo {
    work_x: i32,
    work_y: i32,
    work_w: i32,
    work_h: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: f64,
}

fn work_area_for(win: &WebviewWindow) -> Option<(i32, i32, i32, i32, f64)> {
    let mon = win.current_monitor().ok().flatten().or_else(|| win.primary_monitor().ok().flatten())?;
    let wa = mon.work_area();
    Some((wa.position.x, wa.position.y, wa.size.width as i32, wa.size.height as i32, mon.scale_factor()))
}

fn cat_size(cfg: &Config) -> (f64, f64) {
    let s = cfg.cat_scale.clamp(0.6, 1.8);
    (CAT_W * s, CAT_H * s)
}

fn place_cat_initially(app: &AppHandle, cfg: &Config) {
    let Some(win) = app.get_webview_window("cat") else { return };
    let (w, h) = cat_size(cfg);
    let _ = win.set_size(Size::Logical(tauri::LogicalSize::new(w, h)));
    // Use the saved spot if it's still on a connected screen.
    if let (Some(x), Some(y)) = (cfg.cat_x, cfg.cat_y) {
        let on_screen = win
            .available_monitors()
            .unwrap_or_default()
            .iter()
            .any(|m| {
                let p = m.position();
                let s = m.size();
                x >= p.x - 20 && y >= p.y - 20 && x < p.x + s.width as i32 - 40 && y < p.y + s.height as i32 - 40
            });
        if on_screen {
            // keep the whole window on screen (the saved spot may be from a different size)
            let (x, y) = match work_area_for(&win) {
                Some((wx, wy, ww, wh, scale)) => {
                    let (pw, ph) = ((w * scale) as i32, (h * scale) as i32);
                    (x.clamp(wx, (wx + ww - pw).max(wx)), y.clamp(wy, (wy + wh - ph).max(wy)))
                }
                None => (x, y),
            };
            let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, y)));
            return;
        }
    }
    bring_cat_home(&win);
}

/// Put the cat at the bottom-right corner of the main screen.
fn bring_cat_home(win: &WebviewWindow) {
    let mon = win.primary_monitor().ok().flatten();
    let Some(mon) = mon else { return };
    let wa = mon.work_area();
    // A hidden window can report a zero size, so work it out from the settings instead.
    let scale = mon.scale_factor();
    let cat_scale = win
        .app_handle()
        .try_state::<SharedAgent>()
        .map(|a| lock(&a.inner).cfg.clone())
        .map(|c| cat_size(&c))
        .unwrap_or((CAT_W, CAT_H));
    let mut size = win.outer_size().unwrap_or(PhysicalSize::new(0, 0));
    if size.width < 50 || size.height < 50 {
        size = PhysicalSize::new((cat_scale.0 * scale) as u32, (cat_scale.1 * scale) as u32);
    }
    let x = wa.position.x + wa.size.width as i32 - size.width as i32 - 40;
    let y = wa.position.y + wa.size.height as i32 - size.height as i32;
    let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, y)));
}

fn save_cat_position(app: &AppHandle) {
    if let Some((x, y, ..)) = cat_geometry(app) {
        save_cat_xy(app, x, y);
    }
}

fn save_cat_xy(app: &AppHandle, x: i32, y: i32) {
    follow_cat(app);
    let Some(agent) = app.try_state::<SharedAgent>() else { return };
    let mut g = lock(&agent.inner);
    if g.cfg.cat_x != Some(x) || g.cfg.cat_y != Some(y) {
        g.cfg.cat_x = Some(x);
        g.cfg.cat_y = Some(y);
        config::save(&g.cfg);
    }
}

/// The chat bubble's window (logical pixels). It's a transparent stage a little larger
/// than the bubble; only the bubble itself takes clicks (see `bubble_region`).
const BUBBLE_W: f64 = 380.0;
const BUBBLE_H: f64 = 520.0;

/// Which side of Luna the bubble is on, and where her head is (x in the window, logical).
#[derive(Clone, Copy, PartialEq, serde::Serialize)]
struct Anchor {
    side: &'static str,
    tail: f64,
}

static LAST_ANCHOR: Mutex<Option<(&'static str, i64)>> = Mutex::new(None);

/// Where the bubble window goes: its bottom edge on Luna's head so the tail touches her
/// (or hanging below her if there's no room above), kept on her monitor.
/// Returns the window's top-left in physical pixels (exact on any monitor, whatever its scaling).
fn bubble_placement(app: &AppHandle) -> Option<(i32, i32, Anchor)> {
    let (cx, cy, cw, ch, work, scale) = cat_geometry(app)?;
    let (x, y, above, tail) = util::bubble_spot((cx, cy, cw, ch), work, scale, BUBBLE_W * scale, BUBBLE_H * scale);
    Some((x, y, Anchor { side: if above { "above" } else { "below" }, tail }))
}

/// Keep the chat bubble the same size on every screen, like Luna: Windows rescales a
/// window for each screen's display scaling, so counter-zoom its page and hold its size in
/// real pixels to what your main display's scaling gives.
fn fit_bubble_scale(w: &WebviewWindow) {
    let sys = util::system_scale();
    let s = w.scale_factor().unwrap_or(sys);
    let _ = w.set_zoom(sys / s);
    let _ = w.set_size(tauri::Size::Physical(PhysicalSize::new((BUBBLE_W * sys).round() as u32, (BUBBLE_H * sys).round() as u32)));
}

/// The bubble's own rectangle inside its window (logical pixels), reported by the page.
static BUBBLE_HIT: Mutex<Option<(f64, f64, f64, f64)>> = Mutex::new(None);

/// Keep the bubble with Luna when she moves (carried, flicked, or riding a window).
fn follow_cat(app: &AppHandle) {
    let (Some(w), Some((x, y, _))) = (app.get_webview_window("chat"), bubble_placement(app)) else { return };
    let _ = w.set_position(Position::Physical(PhysicalPosition::new(x, y)));
    emit_anchor(app);
}

/// Tell the page which side of Luna it's on and where her head is (when that changes).
fn emit_anchor(app: &AppHandle) {
    let Some((_, _, a)) = bubble_placement(app) else { return };
    let key = (a.side, (a.tail * 2.0).round() as i64);
    let mut last = LAST_ANCHOR.lock().unwrap_or_else(|e| e.into_inner());
    if *last != Some(key) {
        *last = Some(key);
        let _ = app.emit_to("chat", "bubble-anchor", a);
    }
}

/// While the bubble is open: keep it on Luna, and let clicks fall through the see-through
/// part of its window (only the bubble itself takes the mouse).
fn start_follower(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut placed = None;
        let mut last_scale = 0.0;
        #[allow(unused_mut, unused_variables)]
        let mut ignoring = false;
        while let Some(w) = app.get_webview_window("chat") {
            if PREWARMED.load(std::sync::atomic::Ordering::SeqCst) {
                break; // hidden: nothing to follow (it restarts when shown)
            }
            // moved onto a screen with other scaling: keep the bubble exactly the same size
            let sc = w.scale_factor().unwrap_or(1.0);
            if (sc - last_scale).abs() > 0.001 {
                last_scale = sc;
                fit_bubble_scale(&w);
                placed = None;
            }
            let want = bubble_placement(&app).map(|(x, y, _)| (x, y));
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
            {
                let hit = *BUBBLE_HIT.lock().unwrap_or_else(|e| e.into_inner());
                if let (Some((rx, ry, rw, rh)), Some((px, py)), Some(c)) = (hit, actual, util::cursor_pos()) {
                    // the page's pixels are the main display's scale (see fit_bubble_scale)
                    let s = util::system_scale();
                    let (lx, ly) = ((c.0 - px) as f64 / s, (c.1 - py) as f64 / s);
                    let inside = lx >= rx && lx <= rx + rw && ly >= ry && ly <= ry + rh;
                    if inside == ignoring {
                        ignoring = !inside;
                        let _ = w.set_ignore_cursor_events(ignoring);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        *BUBBLE_HIT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    });
}

fn open_chat_window(app: &AppHandle) -> Result<(), String> {
    open_bubble(app, "chat")
}

/// Open Luna's bubble on the chat, or straight on Settings (from her menu).
/// The bubble window exists but is hidden, warmed up while Luna's menu is out so that
/// choosing Chat shows it instantly (a browser view takes a moment to start).
static PREWARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn open_bubble(app: &AppHandle, mode: &str) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("chat") {
        if PREWARMED.swap(false, std::sync::atomic::Ordering::SeqCst) {
            // the warmed-up bubble: put it on Luna, then let the page pop it in
            if let Some((x, y, a)) = bubble_placement(app) {
                let _ = w.set_position(Position::Physical(PhysicalPosition::new(x, y)));
                *LAST_ANCHOR.lock().unwrap_or_else(|e| e.into_inner()) = Some((a.side, (a.tail * 2.0).round() as i64));
                let _ = app.emit_to("chat", "bubble-show", json!({ "anchor": a, "mode": mode }));
            } else {
                let _ = app.emit_to("chat", "bubble-show", json!({ "mode": mode }));
            }
            let _ = w.show();
            let _ = w.set_focus();
            bubble_shown(app, &w);
            return Ok(());
        }
        follow_cat(app);
        let _ = w.show();
        let _ = w.set_focus();
        if mode == "settings" {
            let _ = app.emit_to("chat", "open-settings", ());
        }
        return Ok(());
    }
    let w = build_bubble(app, mode, true)?;
    bubble_shown(app, &w);
    Ok(())
}

/// Warm the bubble up, hidden, so it can appear the moment it's asked for.
fn prewarm_bubble(app: &AppHandle) {
    if app.get_webview_window("chat").is_some() {
        return;
    }
    if build_bubble(app, "chat", false).is_ok() {
        PREWARMED.store(true, std::sync::atomic::Ordering::SeqCst);
        free_unused_bubble_later(app);
    }
}

static PREWARM_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A hidden bubble that isn't wanted after all is freed after a while (it holds a browser view).
fn free_unused_bubble_later(app: &AppHandle) {
    let gen = PREWARM_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        if PREWARM_GEN.load(std::sync::atomic::Ordering::SeqCst) == gen && PREWARMED.swap(false, std::sync::atomic::Ordering::SeqCst) {
            if let Some(w) = app.get_webview_window("chat") {
                let _ = w.close();
            }
        }
    });
}

fn build_bubble(app: &AppHandle, mode: &str, visible: bool) -> Result<WebviewWindow, String> {
    let place = bubble_placement(app);
    *LAST_ANCHOR.lock().unwrap_or_else(|e| e.into_inner()) = place.map(|p| (p.2.side, (p.2.tail * 2.0).round() as i64));
    let anchor = place.map(|p| p.2).unwrap_or(Anchor { side: "above", tail: BUBBLE_W / 2.0 });
    let init = format!(
        "window.__LUNA_ANCHOR = {}; window.__LUNA_MODE = {}; window.__LUNA_HIDDEN = {};",
        serde_json::to_string(&anchor).unwrap_or_else(|_| "null".into()),
        serde_json::to_string(mode).unwrap_or_else(|_| "\"chat\"".into()),
        !visible
    );
    if let Some(walk) = app.try_state::<Walker>() {
        walk.0.set_target(None, None);
    }

    // The chat is Luna's speech bubble: a transparent stage with the bubble drawn in it,
    // no frame, no title bar, no taskbar button.
    let mut b = WebviewWindowBuilder::new(app, "chat", WebviewUrl::App("chat.html".into()))
        .title("Luna")
        .inner_size(BUBBLE_W, BUBBLE_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .initialization_script(&init)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(visible)
        .focused(visible)
        .additional_browser_args(BROWSER_ARGS);
    if let Some((x, y, _)) = place {
        // a first guess in logical pixels; corrected to exact physical pixels right below
        let sc = cat_geometry(app).map(|g| g.5).unwrap_or(1.0);
        b = b.position(x as f64 / sc, y as f64 / sc);
    }
    let win = b.build().map_err(|e| e.to_string())?;
    fit_bubble_scale(&win);
    if let Some((x, y, _)) = place {
        let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, y)));
    }
    let app2 = app.clone();
    win.on_window_event(move |e| {
        if let WindowEvent::Destroyed = e {
            PREWARMED.store(false, std::sync::atomic::Ordering::SeqCst);
            let agent = app2.state::<SharedAgent>();
            let mut g = lock(&agent.inner);
            let was_open = g.chat_open;
            g.chat_open = false;
            agent.emit_status(&g);
            drop(g);
            if was_open {
                sync_cat_chat_open(&app2, false);
            }
            #[cfg(windows)]
            if let Some(n) = native_cat(&app2) {
                n.attach_bubble(0, (0, 0));
            }
            let _ = app2.emit_to("cat", "chat-closed", ());
        }
    });
    Ok(win)
}

/// The bubble is now on screen: Luna carries it, and she knows the chat is open.
fn bubble_shown(app: &AppHandle, win: &WebviewWindow) {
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
        g.chat_open = true;
        g.unread = false;
        agent.emit_status(&g);
    }
    sync_cat_chat_open(app, true);
    let _ = app.emit_to("cat", "chat-opened", ());
}

/// Close the bubble with its little animation (the page plays it, then closes itself).
fn close_chat_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("chat") {
        if PREWARMED.swap(false, std::sync::atomic::Ordering::SeqCst) {
            let _ = w.close();
            return;
        }
        let _ = app.emit_to("chat", "bubble-close", ());
        // the page tucks itself away; if it doesn't answer (stuck), close it
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(900));
            if w.is_visible().unwrap_or(false) {
                let _ = w.close();
            }
        });
    }
}

/// Clicking Luna (or Ctrl+Alt+L) opens the bubble; if it's open but you were working
/// elsewhere it comes back into focus; otherwise it closes.
fn toggle_chat_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("chat").filter(|_| !PREWARMED.load(std::sync::atomic::Ordering::SeqCst)) {
        if !w.is_focused().unwrap_or(true) {
            let _ = w.set_focus();
            return;
        }
        close_chat_window(app);
    } else {
        let _ = open_chat_window(app);
    }
}

// ---------- commands called from the UI ----------

type R<T> = Result<T, String>;

/// Skills and commands for the "/" list in the chat.
#[tauri::command]
async fn list_commands(agent: State<'_, SharedAgent>) -> R<Vec<Value>> {
    let a = agent.inner().clone();
    tauri::async_runtime::spawn_blocking(move || a.commands()).await.map_err(|e| e.to_string())?
}

/// "Back" from the chat or Settings: the bubble (which has already tucked itself away)
/// is hidden, kept warm for coming back, and Luna's three bubbles return.
#[tauri::command]
fn back_to_menu(app: AppHandle) {
    tuck_away(app.clone(), false);
    #[cfg(windows)]
    if let Some(n) = native_cat(&app) {
        n.show_menu();
    }
}

/// You clicked outside the chat or Settings: it has tucked itself into Luna. Hide it (kept
/// warm, so it reopens at once; with a draft typed, it's kept until you come back).
#[tauri::command]
fn tuck_away(app: AppHandle, keep: bool) {
    let Some(w) = app.get_webview_window("chat") else { return };
    let _ = w.hide();
    let _ = w.set_ignore_cursor_events(false);
    if !PREWARMED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        let agent = app.state::<SharedAgent>();
        let mut g = lock(&agent.inner);
        g.chat_open = false;
        agent.emit_status(&g);
        drop(g);
        sync_cat_chat_open(&app, false);
        #[cfg(windows)]
        if let Some(n) = native_cat(&app) {
            n.attach_bubble(0, (0, 0));
        }
    }
    if keep {
        // a new generation cancels any pending "free it" timer
        PREWARM_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    } else {
        free_unused_bubble_later(&app);
    }
}

/// Bring Luna's three bubbles out (the chat is on its way back into her).
#[tauri::command]
fn show_luna_menu(app: AppHandle) {
    #[cfg(windows)]
    if let Some(n) = native_cat(&app) {
        n.show_menu();
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// One of the bubbles that pop out of Luna was clicked.
#[cfg_attr(not(windows), allow(dead_code))]
fn menu_action(app: &AppHandle, i: usize) {
    match i {
        99 => {
            prewarm_bubble(app);
            warm_site_pages(app);
        }
        0 => {
            let _ = open_bubble(app, "chat");
        }
        1 => {
            if let Err(e) = open_in_orca(app.clone()) {
                let slot = app.state::<NativeSlot>().0.clone();
                say(app, &slot, format!("I couldn't open Orca: {e}"), Duration::from_secs(5));
            }
        }
        2 => {
            let _ = open_bubble(app, "settings");
        }
        // your own bubbles: each one is a widget
        k => {
            let _ = open_bubble(app, &format!("widget:{}", k - 3));
            let wants_page = app.state::<SharedAgent>().inner.lock().ok().and_then(|g| g.cfg.shortcuts.get(k - 3).map(widget_of));
            if let Some(widgets::Widget::Web { url }) = wants_page {
                // start the site straight away (hidden), so it's ready by the time you look
                let name = shortcut_at(app, k - 3).map(|s| s.name).unwrap_or_default();
                let _ = web_window(app, &url, &name);
            }
        }
    }
}

/// The sites in your bubbles, loaded (hidden) ahead of time, so their widgets are ready,
/// signed-in state and all, the moment you open one.
fn warm_site_pages(app: &AppHandle) {
    let shortcuts = app.state::<SharedAgent>().inner.lock().map(|g| g.cfg.shortcuts.clone()).unwrap_or_default();
    for sc in shortcuts {
        if let widgets::Widget::Web { url } = widget_of(&sc) {
            let _ = web_window(app, &url, &sc.name);
        }
    }
}

/// You rearranged her bubbles: remember the order.
#[cfg_attr(not(windows), allow(dead_code))]
fn save_menu_order(app: &AppHandle, order: &[usize]) {
    let agent = app.state::<SharedAgent>();
    let mut g = lock(&agent.inner);
    g.cfg.menu_order = config::menu_order_keys(order, &g.cfg.shortcuts);
    config::save(&g.cfg);
}

/// Where the bubble is inside its window (logical pixels). Outside it the window lets the
/// mouse through to whatever is underneath.
#[tauri::command]
fn bubble_region(x: f64, y: f64, w: f64, h: f64) {
    *BUBBLE_HIT.lock().unwrap_or_else(|e| e.into_inner()) = Some((x, y, w, h));
}

#[tauri::command]
fn screen_info(app: AppHandle) -> R<ScreenInfo> {
    let win = app.get_webview_window("cat").ok_or("no cat")?;
    let p = win.outer_position().map_err(|e| e.to_string())?;
    let s = win.outer_size().map_err(|e| e.to_string())?;
    let (wx, wy, ww, wh, scale) = work_area_for(&win).ok_or("no monitor")?;
    Ok(ScreenInfo { work_x: wx, work_y: wy, work_w: ww, work_h: wh, x: p.x, y: p.y, w: s.width as i32, h: s.height as i32, scale })
}

#[tauri::command]
fn walk_to(walker: State<Walker>, app: AppHandle, x: f64, y: f64, speed: f64) {
    let factor = {
        let agent = app.state::<SharedAgent>();
        let g = lock(&agent.inner);
        g.cfg.speed.clamp(0.3, 3.0)
    };
    walker.0.set_target(Some((x, y)), Some(speed * factor));
}

#[tauri::command]
fn walk_stop(walker: State<Walker>) {
    walker.0.set_target(None, None);
}

#[tauri::command]
fn cat_dropped(app: AppHandle) {
    save_cat_position(&app);
}

#[tauri::command]
fn toggle_chat(app: AppHandle) {
    toggle_chat_window(&app);
}

#[tauri::command]
fn open_chat(app: AppHandle) -> R<()> {
    open_chat_window(&app)
}

#[tauri::command]
fn get_projects(agent: State<SharedAgent>) -> projects::ProjectList {
    let (extra, orca_path) = {
        let g = lock(&agent.inner);
        (g.cfg.extra_projects.clone(), g.cfg.orca_path.clone())
    };
    let mut list = projects::list_projects(&extra);
    list.orca_found = util::find_orca(&orca_path).0.is_some();
    list
}

/// Windows' own folder picker, for adding a project that isn't in Orca. None if cancelled.
#[tauri::command]
async fn pick_folder() -> Option<String> {
    #[cfg(windows)]
    {
        rfd::AsyncFileDialog::new().set_title("Add a project").pick_folder().await.map(|f| f.path().to_string_lossy().into_owned())
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[tauri::command]
fn get_worktrees(path: String) -> Vec<projects::Worktree> {
    projects::list_worktrees(&path)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentInfo {
    id: String,
    name: String,
    available: bool,
    path: String,
}

#[tauri::command]
fn get_agents(agent: State<SharedAgent>) -> Vec<AgentInfo> {
    let (cp, pp) = {
        let g = lock(&agent.inner);
        (g.cfg.claude_path.clone(), g.cfg.pi_path.clone())
    };
    let custom = lock(&agent.inner).cfg.custom_agents.clone();
    let mut list: Vec<AgentInfo> = [("pi", "Pi", pp), ("claude", "Claude Code", cp)]
        .into_iter()
        .map(|(id, name, o)| {
            let found = util::find_executable(id, &o);
            AgentInfo {
                id: id.into(),
                name: name.into(),
                available: found.is_some(),
                path: found.map(|p| p.display().to_string()).unwrap_or_default(),
            }
        })
        .collect();
    // agents you've added yourself
    for c in custom {
        let found = util::find_executable(&c.command, "")
            .or_else(|| Some(std::path::PathBuf::from(c.command.trim().trim_matches('"'))).filter(|p| p.is_file()));
        list.push(AgentInfo {
            id: format!("custom:{}", c.id),
            name: c.name.clone(),
            available: found.is_some(),
            path: found.map(|p| p.display().to_string()).unwrap_or_default(),
        });
    }
    list
}

#[tauri::command]
fn list_conversations(agent: String, cwd: String) -> Vec<sessions::Conversation> {
    sessions::list_conversations(&agent, &cwd)
}

/// Delete a conversation (to the Recycle Bin). Not the one she's busy answering in.
#[tauri::command]
fn delete_conversation(state: State<SharedAgent>, agent: String, cwd: String, id: String) -> R<()> {
    {
        let g = lock(&state.inner);
        if g.busy && g.sel.conversation == id {
            return Err("She's still answering in that one. Stop her first.".into());
        }
    }
    sessions::delete_conversation(&agent, &cwd, &id)
}

#[tauri::command]
fn select(agent: State<SharedAgent>, selection: Selection) -> Snapshot {
    agent.select(selection)
}

#[tauri::command]
fn get_snapshot(agent: State<SharedAgent>) -> Snapshot {
    agent.snapshot()
}

#[tauri::command]
fn send_message(agent: State<SharedAgent>, text: String) -> R<()> {
    agent.inner().send(text)
}

#[tauri::command]
fn stop_agent(agent: State<SharedAgent>) {
    agent.interrupt();
}

#[tauri::command]
fn answer_permission(agent: State<SharedAgent>, request_id: String, decision: String) -> R<()> {
    agent.answer_permission(&request_id, &decision)
}

#[tauri::command]
fn mark_read(agent: State<SharedAgent>) {
    agent.mark_read();
}

#[tauri::command]
fn get_settings(agent: State<SharedAgent>) -> Value {
    let g = lock(&agent.inner);
    serde_json::to_value(&g.cfg).unwrap_or(json!({}))
}

#[tauri::command]
fn save_settings(app: AppHandle, agent: State<SharedAgent>, settings: Value) -> R<()> {
    let restart_agent;
    {
        let mut g = lock(&agent.inner);
        let mut merged = serde_json::to_value(&g.cfg).map_err(|e| e.to_string())?;
        if let (Some(m), Some(s)) = (merged.as_object_mut(), settings.as_object()) {
            for (k, v) in s {
                if m.contains_key(k) && k != "last" {
                    m.insert(k.clone(), v.clone());
                }
            }
        }
        let mut new_cfg: Config = serde_json::from_value(merged).map_err(|e| e.to_string())?;
        new_cfg.shortcuts.retain(|s| !s.target.trim().is_empty());
        new_cfg.shortcuts.truncate(config::MAX_SHORTCUTS);
        restart_agent = new_cfg.claude_permission_mode != g.cfg.claude_permission_mode
            || new_cfg.claude_path != g.cfg.claude_path
            || new_cfg.pi_path != g.cfg.pi_path;
        g.cfg = new_cfg;
        config::save(&g.cfg);
    }
    if restart_agent {
        // New permission mode / program path takes effect on the next message.
        let sel = lock(&agent.inner).sel.clone();
        agent.select(sel);
    }
    if let Some(cat) = app.get_webview_window("cat") {
        let (w, h) = cat_size(&lock(&agent.inner).cfg);
        let _ = cat.set_size(Size::Logical(tauri::LogicalSize::new(w, h)));
    }
    let _ = app.emit("settings-changed", get_settings(agent.clone()));
    sync_cat_settings(&app);
    let cfg = lock(&agent.inner).cfg.clone();
    sync_shortcuts(&app, &cfg);
    Ok(())
}

/// What a bubble you added points at.
#[derive(PartialEq, Debug)]
enum TargetKind {
    /// A program (.exe).
    App(std::path::PathBuf),
    /// An app from the Start menu (a shortcut: installed web apps like YouTube Music, Store
    /// apps, anything with a Start-menu entry).
    Installed(std::path::PathBuf),
    Folder,
    Web(String),
    Other,
}

/// Where the Start menu's shortcuts live (yours, then everyone's).
fn start_menu_dirs() -> Vec<std::path::PathBuf> {
    if let Some(d) = std::env::var_os("LUNA_START_MENU") {
        return vec![d.into()]; // tests
    }
    let mut v = vec![];
    for var in ["APPDATA", "ProgramData"] {
        if let Some(base) = std::env::var_os(var) {
            v.push(std::path::PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
    }
    v
}

/// The Start-menu shortcut for an app called `name`, if it's installed.
fn start_menu_app(name: &str) -> Option<std::path::PathBuf> {
    let want = name.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    for root in start_menu_dirs() {
        let mut stack = vec![(root, 0)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if depth < 3 {
                        stack.push((p, depth + 1));
                    }
                } else if p.extension().map(|x| x.eq_ignore_ascii_case("lnk") || x.eq_ignore_ascii_case("url")).unwrap_or(false)
                    && p.file_stem().map(|s| s.to_string_lossy().to_lowercase() == want).unwrap_or(false)
                {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// What a bubble points at. A name ("YouTube Music") finds the app in the Start menu; an
/// app installed from a browser is really its website, which Luna runs herself.
fn resolve_shortcut(sc: &config::Shortcut) -> TargetKind {
    let kind = match target_kind(&sc.target) {
        TargetKind::Other => start_menu_app(&sc.target).or_else(|| start_menu_app(&sc.name)).map(TargetKind::Installed).unwrap_or(TargetKind::Other),
        k => k,
    };
    match kind {
        TargetKind::Installed(lnk) => widgets::web_app_url(&lnk).map(TargetKind::Web).unwrap_or(TargetKind::Installed(lnk)),
        k => k,
    }
}

/// The widget a bubble opens.
fn widget_of(sc: &config::Shortcut) -> widgets::Widget {
    use widgets::Widget;
    let t = sc.target.trim().trim_matches('"').to_string();
    match resolve_shortcut(sc) {
        TargetKind::Web(url) => Widget::Web { url },
        TargetKind::App(p) | TargetKind::Installed(p) => Widget::App { path: p.to_string_lossy().into_owned() },
        TargetKind::Folder => Widget::Folder { path: t },
        TargetKind::Other => Widget::File { path: t },
    }
}

fn target_kind(target: &str) -> TargetKind {
    let t = target.trim().trim_matches('"');
    let lower = t.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return TargetKind::Web(t.to_string());
    }
    if lower.starts_with("www.") || (!t.contains('\\') && !t.contains('/') && !t.contains(' ') && t.contains('.') && !lower.ends_with(".exe") && !lower.ends_with(".lnk")) {
        return TargetKind::Web(format!("https://{t}"));
    }
    let p = std::path::PathBuf::from(t);
    if p.is_dir() {
        return TargetKind::Folder;
    }
    if lower.ends_with(".exe") {
        return TargetKind::App(p);
    }
    if lower.ends_with(".lnk") || lower.ends_with(".url") {
        return TargetKind::Installed(p);
    }
    TargetKind::Other
}

/// Hand Luna the bubbles you added (and the apps whose icons to show on them).
#[allow(unused_variables)]
fn sync_shortcuts(app: &AppHandle, cfg: &Config) {
    let list = &cfg.shortcuts;
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        use cat_native::{Icon, ShortcutBubble};
        n.set_shortcuts(
            list.iter()
                .map(|s| match resolve_shortcut(s) {
                    // programs and installed apps show their own icon (in her line style)
                    TargetKind::App(p) | TargetKind::Installed(p) => ShortcutBubble { icon: Icon::Open, exe: Some(p), ..Default::default() },
                    TargetKind::Folder => ShortcutBubble { icon: Icon::Folder, ..Default::default() },
                    // a site: its own icon (fetched the first time), a globe until it arrives
                    TargetKind::Web(url) => {
                        let picture = widgets::icon_path(&url).filter(|p| p.is_file());
                        if picture.is_none() {
                            fetch_icon_later(app, &url);
                        }
                        ShortcutBubble { icon: Icon::Globe, picture, ..Default::default() }
                    }
                    TargetKind::Other => ShortcutBubble { icon: Icon::Open, ..Default::default() },
                })
                .collect(),
        );
        n.set_menu_order(config::menu_order_ids(&cfg.menu_order, list));
        n.set_hidden_bubbles(cfg.hidden_bubbles.iter().filter_map(|k| match k.as_str() { "chat" => Some(0), "orca" => Some(1), _ => None }).collect());
    }
}

/// Fetch a site's own icon in the background (once per site while Luna runs), then redraw
/// her bubbles with it.
#[cfg(windows)]
fn fetch_icon_later(app: &AppHandle, url: &str) {
    static TRIED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let site = widgets::site_of(url);
    {
        let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
        if tried.contains(&site) {
            return;
        }
        tried.push(site);
    }
    let (app, url) = (app.clone(), url.to_string());
    std::thread::spawn(move || {
        let (Some(png), Some(path)) = (widgets::fetch_site_icon(&url), widgets::icon_path(&url)) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(&path, png).is_ok() {
            let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
            sync_shortcuts(&app, &cfg);
        }
    });
}

/// Open one of the bubbles you added.
fn open_shortcut(app: &AppHandle, k: usize) {
    let Some(sc) = app.state::<SharedAgent>().inner.lock().ok().and_then(|g| g.cfg.shortcuts.get(k).cloned()) else { return };
    let t = sc.target.trim().trim_matches('"').to_string();
    let result = match resolve_shortcut(&sc) {
        TargetKind::App(exe) => {
            let mut c = std::process::Command::new(&exe);
            if let Some(dir) = exe.parent() {
                c.current_dir(dir);
            }
            c.spawn().map(|_| ())
        }
        // Explorer opens shortcuts, folders, files and web addresses the way Windows would
        TargetKind::Installed(lnk) => std::process::Command::new("explorer").arg(lnk).spawn().map(|_| ()),
        TargetKind::Web(url) => std::process::Command::new("explorer").arg(url).spawn().map(|_| ()),
        _ => std::process::Command::new("explorer").arg(&t).spawn().map(|_| ()),
    };
    if result.is_err() {
        let slot = app.state::<NativeSlot>().0.clone();
        let name = if sc.name.is_empty() { t.clone() } else { sc.name.clone() };
        say(app, &slot, format!("I couldn't open {name}."), Duration::from_secs(4));
    }
}

// ---------- widgets: every bubble you add ----------

/// A website widget's page: the size of the window it's shown in (logical px), and Luna's
/// Back bar across its top.
const PAGE_W: f64 = 420.0;
const PAGE_H: f64 = 620.0;
const PAGE_BAR: f64 = 44.0;

/// The last thing each site widget reported (title, what's playing), by window label.
static WIDGET_STATE: Mutex<Option<std::collections::HashMap<String, serde_json::Value>>> = Mutex::new(None);

fn shortcut_at(app: &AppHandle, k: usize) -> Option<config::Shortcut> {
    app.state::<SharedAgent>().inner.lock().ok().and_then(|g| g.cfg.shortcuts.get(k).cloned())
}

/// The window a site widget's page runs in, made (hidden) the first time it's needed and
/// kept while Luna runs, so music keeps playing while the widget is tucked away.
fn web_window(app: &AppHandle, url: &str, name: &str) -> Result<tauri::Window, String> {
    let label = widgets::web_label(url);
    if let Some(w) = app.get_window(&label) {
        return Ok(w);
    }
    let page: tauri::Url = url.parse().map_err(|_| "That address doesn't look right.".to_string())?;
    let win = tauri::window::WindowBuilder::new(app, &label)
        .title("Luna")
        .inner_size(PAGE_W, PAGE_H)
        .decorations(false)
        .shadow(true)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    let bar = format!("window.__LUNA_PAGE = {};", json!({ "label": label, "site": widgets::site_of(url), "name": name }));
    win.add_child(
        WebviewBuilder::new(format!("{label}-bar"), WebviewUrl::App("widgetbar.html".into()))
            .initialization_script(&bar)
            .additional_browser_args(BROWSER_ARGS),
        tauri::LogicalPosition::new(0.0, 0.0),
        tauri::LogicalSize::new(PAGE_W, PAGE_BAR),
    )
    .map_err(|e| e.to_string())?;
    win.add_child(
        WebviewBuilder::new(label.clone(), WebviewUrl::External(page))
            .initialization_script(widgets::bridge_for(&label))
            .additional_browser_args(BROWSER_ARGS),
        tauri::LogicalPosition::new(0.0, PAGE_BAR),
        tauri::LogicalSize::new(PAGE_W, PAGE_H - PAGE_BAR),
    )
    .map_err(|e| e.to_string())?;
    // softly rounded, with only a shadow like her other panels: no coloured outline
    // (Windows draws one in your accent colour around the window you're using)
    #[cfg(windows)]
    if let Ok(hwnd) = win.hwnd() {
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE};
        let round: u32 = 2; // DWMWCP_ROUND
        let no_border: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        unsafe {
            DwmSetWindowAttribute(hwnd.0 as _, DWMWA_WINDOW_CORNER_PREFERENCE as _, &round as *const u32 as *const _, 4);
            DwmSetWindowAttribute(hwnd.0 as _, DWMWA_BORDER_COLOR as _, &no_border as *const u32 as *const _, 4);
        }
    }
    // click anywhere else and the page tucks away (it keeps playing)
    let w2 = win.clone();
    win.on_window_event(move |e| {
        if let WindowEvent::Focused(false) = e {
            let w3 = w2.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                if !w3.is_focused().unwrap_or(false) && w3.is_visible().unwrap_or(false) {
                    let _ = w3.hide();
                    page_put_away(w3.app_handle(), &w3);
                }
            });
        }
    });
    Ok(win)
}

/// The page went somewhere else (a sign-in you didn't finish, a link): back to the site,
/// so the widget's search, player and sign-in work again.
fn bring_page_home(app: &AppHandle, url: &str) {
    let label = widgets::web_label(url);
    let Some(page) = app.get_window(&label).and_then(|w| w.get_webview(&label)) else { return };
    if let Ok(now) = page.url() {
        if !widgets::same_site(now.as_str(), url) {
            if let Ok(home) = url.parse() {
                let _ = page.navigate(home);
            }
        }
    }
}

/// What a widget shows: its name, what it is, and (for sites) what the page last reported.
#[tauri::command]
fn widget_info(app: AppHandle, index: usize) -> R<serde_json::Value> {
    let sc = shortcut_at(&app, index).ok_or("That bubble was removed.")?;
    let widget = widget_of(&sc);
    let mut v = json!({ "name": sc.name, "target": sc.target, "widget": widget });
    if let widgets::Widget::Web { url } = &widget {
        let label = widgets::web_label(url);
        // its page isn't on show: make sure it's on its own site
        if !app.get_window(&label).and_then(|w| w.is_visible().ok()).unwrap_or(false) {
            bring_page_home(&app, url);
        }
        let state = WIDGET_STATE.lock().ok().and_then(|m| m.as_ref().and_then(|m| m.get(&label).cloned()));
        v["label"] = json!(label);
        v["state"] = state.unwrap_or(serde_json::Value::Null);
        if sc.name.trim().is_empty() {
            v["name"] = json!(widgets::site_of(url));
        }
    }
    Ok(v)
}

/// Work a site widget's player: play, pause, next, prev, seek (s), volume (0..1); choose
/// what to play: suggest and search (`text`), pick (a result's number); or report (ask the
/// page for its state now).
#[tauri::command]
fn widget_act(app: AppHandle, index: usize, action: String, value: Option<f64>, text: Option<String>) -> R<()> {
    let sc = shortcut_at(&app, index).ok_or("That bubble was removed.")?;
    let widgets::Widget::Web { url } = widget_of(&sc) else { return Ok(()) };
    let win = web_window(&app, &url, &sc.name)?;
    let Some(page) = win.get_webview(&widgets::web_label(&url)) else { return Ok(()) };
    let js = match action.as_str() {
        "report" => "window.__luna && window.__luna.report(true)".to_string(),
        "search" | "suggest" => {
            let q = json!(text.unwrap_or_default().chars().take(200).collect::<String>());
            format!("window.__luna && window.__luna.{action}({q})")
        }
        "signin" => {
            watch_sign_in(&app, &widgets::web_label(&url));
            "window.__luna && window.__luna.signIn()".to_string()
        }
        "pick" => format!("window.__luna && window.__luna.pick({})", value.filter(|v| v.is_finite()).unwrap_or(0.0) as usize),
        "play" | "pause" | "next" | "prev" | "seek" | "volume" => {
            format!("window.__luna && window.__luna.act({}, {})", json!(action), value.filter(|v| v.is_finite()).unwrap_or(0.0))
        }
        _ => return Err("Unknown action".into()),
    };
    page.eval(&js).map_err(|e| e.to_string())
}

/// Show a site widget's whole page, by Luna, in place of the widget.
#[tauri::command]
fn widget_page(app: AppHandle, index: usize) -> R<()> {
    let sc = shortcut_at(&app, index).ok_or("That bubble was removed.")?;
    let widgets::Widget::Web { url } = widget_of(&sc) else { return Ok(()) };
    let win = web_window(&app, &url, &sc.name)?;
    if let Some((cx, cy, cw, ch, work, _)) = cat_geometry(&app) {
        let sys = util::system_scale();
        let (x, y, above, _) = util::bubble_spot((cx, cy, cw, ch), work, sys, PAGE_W * sys, PAGE_H * sys);
        // a little clear of her (the spot is for a bubble, whose tail reaches down to her)
        let gap = (8.0 * sys) as i32;
        let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, if above { y - gap } else { y + gap })));
    }
    // (the widget has already tucked itself away: see `openPage` in chat.js)
    // Luna carries the page like her chat (drag her and it comes along), and stays put
    #[cfg(windows)]
    if let (Some(n), Ok(h), Ok(sz)) = (native_cat(&app), win.hwnd(), win.outer_size()) {
        n.attach_window(h.0 as isize, (sz.width as i32, sz.height as i32), (8.0 * util::system_scale()) as i32);
    }
    sync_cat_chat_open(&app, true);
    let _ = win.show();
    let _ = win.set_focus();
    if let Some(page) = win.get_webview(&widgets::web_label(&url)) {
        let _ = page.set_focus();
    }
    Ok(())
}

/// A site's page went away: Luna no longer carries it, and she's free to wander again
/// (unless the chat has taken its place meanwhile: then that stays as it is).
fn page_put_away(app: &AppHandle, page: &tauri::Window) {
    #[cfg(windows)]
    if let (Some(n), Ok(h)) = (native_cat(app), page.hwnd()) {
        if n.attached() != h.0 as isize {
            return;
        }
        n.attach_bubble(0, (0, 0));
    }
    #[cfg(not(windows))]
    let _ = page;
    sync_cat_chat_open(app, false);
}

/// Back, from a site's page (its bar): the page tucks away and the widget comes back.
#[tauri::command]
fn widget_back(app: AppHandle, label: String) -> R<()> {
    if let Some(w) = app.get_window(&label) {
        let _ = w.hide();
        page_put_away(&app, &w);
    }
    // you came back without finishing: stop waiting for it
    SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner()).retain(|(l, _)| *l != label);
    let shortcuts = app.state::<SharedAgent>().inner.lock().map(|g| g.cfg.shortcuts.clone()).unwrap_or_default();
    let k = shortcuts.iter().position(|s| matches!(widget_of(s), widgets::Widget::Web { url } if widgets::web_label(&url) == label));
    if let Some(widgets::Widget::Web { url }) = k.and_then(|k| shortcuts.get(k)).map(widget_of) {
        bring_page_home(&app, &url);
    }
    match k {
        Some(k) => open_bubble(&app, &format!("widget:{k}")),
        None => Ok(()),
    }
}

/// Sign-ins under way: the site's page label, and how many reports in a row (from its own
/// site) haven't offered "Sign in" any more.
static SIGNING_IN: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

/// You pressed Sign in: watch for it to finish (the page asks itself once a second; it
/// can't be relied on to say so by itself while Google's pages come and go).
fn watch_sign_in(app: &AppHandle, label: &str) {
    {
        let mut s = SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner());
        s.retain(|(l, _)| l != label);
        s.push((label.to_string(), 0));
    }
    let (app, label) = (app.clone(), label.to_string());
    std::thread::spawn(move || {
        for _ in 0..900 {
            std::thread::sleep(Duration::from_secs(1));
            if !SIGNING_IN.lock().map(|s| s.iter().any(|(l, _)| *l == label)).unwrap_or(false) {
                return;
            }
            if let Some(page) = app.get_window(&label).and_then(|w| w.get_webview(&label)) {
                let _ = page.eval("window.__luna && window.__luna.report(true)");
            }
        }
        SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner()).retain(|(l, _)| *l != label);
    });
}

/// One report from a site being signed in to: true once it's gone three in a row without
/// offering "Sign in" (and then it's no longer being watched).
fn sign_in_tick(watching: &mut Vec<(String, u32)>, label: &str, signed_out: bool) -> bool {
    let Some(entry) = watching.iter_mut().find(|(l, _)| l == label) else { return false };
    entry.1 = if signed_out { 0 } else { entry.1 + 1 };
    let done = entry.1 >= 3;
    if done {
        watching.retain(|(l, _)| l != label);
    }
    done
}

/// Back on its own site, and three reports in a row without "Sign in": you're signed in.
/// The page closes and the widget comes back, saying so.
fn sign_in_progress(app: &AppHandle, label: &str, signed_out: bool) {
    let done = sign_in_tick(&mut SIGNING_IN.lock().unwrap_or_else(|e| e.into_inner()), label, signed_out);
    if !done {
        return;
    }
    if let Some(w) = app.get_window(label) {
        let _ = w.hide();
        page_put_away(app, &w);
    }
    let shortcuts = app.state::<SharedAgent>().inner.lock().map(|g| g.cfg.shortcuts.clone()).unwrap_or_default();
    let k = shortcuts.iter().position(|s| matches!(widget_of(s), widgets::Widget::Web { url } if widgets::web_label(&url) == label));
    if let Some(k) = k {
        let _ = open_bubble(app, &format!("widget:{k}:signed-in"));
    }
}

/// A site's page reporting what it shows and plays (from the bridge in `widgets`).
#[tauri::command]
fn widget_state(app: AppHandle, label: String, state: serde_json::Value) {
    // while the page is on another site (a sign-in), keep what its own site last said
    let shortcuts = app.state::<SharedAgent>().inner.lock().map(|g| g.cfg.shortcuts.clone()).unwrap_or_default();
    let home = shortcuts.iter().find_map(|s| match widget_of(s) {
        widgets::Widget::Web { url } if widgets::web_label(&url) == label => Some(url),
        _ => None,
    });
    let site = state.get("site").and_then(|s| s.as_str()).unwrap_or("");
    if let Some(home) = &home {
        if !site.is_empty() && !widgets::same_site(&format!("https://{site}/"), home) {
            return;
        }
    }
    if let Ok(mut m) = WIDGET_STATE.lock() {
        m.get_or_insert_with(Default::default).insert(label.clone(), state.clone());
    }
    let _ = app.emit_to("chat", "widget-state", json!({ "label": label, "state": state }));
    // only the site's own address counts (not, say, a consent page on the same domain)
    let exact = home.as_deref().map(|h| site.trim_start_matches("www.") == widgets::site_of(h).trim_start_matches("www.")).unwrap_or(false);
    if exact {
        sign_in_progress(&app, &label, state.get("signIn").and_then(|v| v.as_bool()).unwrap_or(false));
    }
}

/// A site's own icon (PNG), kept for its bubble in Luna's menu.
#[tauri::command]
fn widget_icon(app: AppHandle, label: String, png: String) {
    use base64::Engine;
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(png.as_bytes()) else { return };
    if bytes.len() > 256 * 1024 || !bytes.starts_with(b"\x89PNG") || !label.starts_with("web-") || !label[4..].chars().all(|c| c.is_ascii_hexdigit()) {
        return;
    }
    let Some(dir) = config::config_dir().map(|d| d.join("icons")) else { return };
    let path = dir.join(format!("{label}.png"));
    if path.is_file() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    if std::fs::write(&path, bytes).is_ok() {
        let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
        sync_shortcuts(&app, &cfg);
    }
}

/// A folder widget's contents, newest first.
#[tauri::command]
fn widget_folder(app: AppHandle, index: usize) -> R<Vec<widgets::Entry>> {
    let sc = shortcut_at(&app, index).ok_or("That bubble was removed.")?;
    match widget_of(&sc) {
        widgets::Widget::Folder { path } => Ok(widgets::folder_entries(std::path::Path::new(&path), 14)),
        _ => Ok(vec![]),
    }
}

/// Open something from a folder widget (only things inside that folder).
#[tauri::command]
fn widget_open_item(app: AppHandle, index: usize, path: String) -> R<()> {
    let sc = shortcut_at(&app, index).ok_or("That bubble was removed.")?;
    let widgets::Widget::Folder { path: dir } = widget_of(&sc) else { return Err("Not a folder".into()) };
    let p = std::path::Path::new(&path);
    if p.parent() != Some(std::path::Path::new(&dir)) {
        return Err("Not in that folder".into());
    }
    std::process::Command::new("explorer").arg(p).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Open what a widget points at the usual way (a program, a file, the folder itself).
#[tauri::command]
fn widget_launch(app: AppHandle, index: usize) {
    open_shortcut(&app, index);
}

// ---------- getting an agent you added ready ----------

fn custom_agent(app: &AppHandle, id: &str) -> Option<config::CustomAgent> {
    let id = id.strip_prefix("custom:").unwrap_or(id);
    lock(&app.state::<SharedAgent>().inner).cfg.custom_agents.iter().find(|a| a.id == id).cloned()
}

/// Is an agent you added installed and signed in?
#[tauri::command]
async fn agent_status(app: AppHandle, id: String) -> R<setup::Readiness> {
    let agent = custom_agent(&app, &id).ok_or("That agent was removed.")?;
    tauri::async_runtime::spawn_blocking(move || setup::readiness(&agent)).await.map_err(|e| e.to_string())
}

/// Install an agent you added, or sign it in: a terminal window runs the tool's own step;
/// when you close it, the chat and Settings check again ("agents-changed").
#[tauri::command]
fn agent_setup(app: AppHandle, id: String, step: String) -> R<()> {
    let agent = custom_agent(&app, &id).ok_or("That agent was removed.")?;
    if step == "prereq" {
        // what installing it needs first: its download page, in your browser
        let url = match setup::readiness(&agent).needs.as_deref() {
            Some("Node.js") => "https://nodejs.org/en/download",
            Some("Python") => "https://www.python.org/downloads/",
            _ => return Ok(()),
        };
        return std::process::Command::new("explorer").arg(url).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    let app2 = app.clone();
    setup::open_window(&agent, &step, move || {
        let _ = app2.emit("agents-changed", ());
    })
}

/// Hand the current chat over to Orca: open Orca on the same worktree, step Luna's agent
/// aside so the two never write to the same conversation, and tuck the bubble away.
#[tauri::command]
fn open_in_orca(app: AppHandle) -> R<()> {
    let agent = app.state::<SharedAgent>();
    let (sel, orca_path) = {
        let g = lock(&agent.inner);
        (g.sel.clone(), g.cfg.orca_path.clone())
    };
    let (exe, cli) = util::find_orca(&orca_path);
    // Orca opens on the same worktree, in a chat with the same agent (Pi or Claude Code)
    let orca_agent = matches!(sel.agent.as_str(), "pi" | "claude").then(|| sel.agent.clone());
    util::open_in_orca(exe, cli, sel.worktree.clone(), orca_agent)?;
    // Re-selecting closes Luna's agent process; the conversation is saved and Orca picks it up.
    agent.select(sel);
    close_chat_window(&app);
    let slot = app.state::<NativeSlot>().0.clone();
    say(&app, &slot, "See you in Orca!".into(), Duration::from_millis(2600));
    Ok(())
}

/// The webview cat reports its little moments (picked up, petted, landed).
#[tauri::command]
fn cat_moment(app: AppHandle, name: String) {
    let m = match name.as_str() {
        "picked" => talk::Moment::PickedUp,
        "purr" => talk::Moment::Purr,
        "landed" => talk::Moment::Landed,
        _ => return,
    };
    if let Some(c) = app.try_state::<CompanionState>() {
        c.0.moment(m);
    }
}

#[tauri::command]
fn bring_cat_back(app: AppHandle) {
    #[cfg(windows)]
    if let Some(n) = native_cat(&app) {
        n.go_home();
        return;
    }
    if let Some(w) = app.get_webview_window("cat") {
        bring_cat_home(&w);
        save_cat_position(&app);
    }
}

static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Quit Luna: she says goodbye and walks off first (about three seconds), then the app closes.
#[tauri::command]
fn quit_app(app: AppHandle) {
    if QUITTING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    save_cat_position(&app);
    close_chat_window(&app);
    #[cfg(windows)]
    if let Some(n) = native_cat(&app) {
        n.say(farewell_line(), Duration::from_millis(2600));
        n.farewell();
        std::thread::spawn(move || {
            // wait for her to finish leaving (never longer than a few seconds)
            for _ in 0..90 {
                if n.gone() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            finish_quit(&app);
        });
        return;
    }
    finish_quit(&app);
}

fn finish_quit(app: &AppHandle) {
    app.state::<SharedAgent>().shutdown();
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        n.close();
    }
    app.exit(0);
}

/// What she says as she leaves, for the time of day.
#[cfg_attr(not(windows), allow(dead_code))]
fn farewell_line() -> String {
    use chrono::Timelike;
    let h = chrono::Local::now().hour();
    let n = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0) / 1000) as usize;
    let lines: &[&str] = match h {
        22..=23 | 0..=4 => &["Good night!", "Sleep well. Bye!", "Night night!"],
        18..=21 => &["Have a lovely evening!", "Bye! See you tomorrow?", "Off I go. Bye!"],
        _ => &["Bye! See you soon", "Off for a nap. Bye!", "See you later!"],
    };
    lines[n % lines.len()].to_string()
}


// ---------- tray ----------

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
    let open = MenuItem::with_id(app, "open", "Open chat", true, None::<&str>)?;
    let orca = MenuItem::with_id(app, "orca", "Open Orca", true, None::<&str>)?;
    let roam = CheckMenuItem::with_id(app, "roam", "Let Luna roam", true, cfg.wander, None::<&str>)?;
    let home = MenuItem::with_id(app, "home", "Bring Luna back", true, None::<&str>)?;
    let auto = CheckMenuItem::with_id(app, "autostart", "Start with Windows", cfg!(windows), config::autostart_enabled(), None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Luna", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &orca, &roam, &home, &auto, &sep, &quit])?;

    let roam2 = roam.clone();
    let auto2 = auto.clone();
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Luna")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id.as_ref() {
            "open" => {
                let _ = open_chat_window(app);
            }
            "orca" => {
                let _ = open_in_orca(app.clone());
            }
            "roam" => {
                let agent = app.state::<SharedAgent>();
                let on = {
                    let mut g = lock(&agent.inner);
                    g.cfg.wander = !g.cfg.wander;
                    config::save(&g.cfg);
                    g.cfg.wander
                };
                let _ = roam2.set_checked(on);
                let _ = app.emit("settings-changed", get_settings(agent));
                sync_cat_settings(app);
            }
            "home" => bring_cat_back(app.clone()),
            "autostart" => {
                let want = !config::autostart_enabled();
                let _ = config::set_autostart(want);
                let _ = auto2.set_checked(config::autostart_enabled());
            }
            "quit" => quit_app(app.clone()),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                toggle_chat_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    util::log(&format!("Luna {} starting", env!("CARGO_PKG_VERSION")));
    // a crash leaves a note in the log instead of vanishing silently
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        util::log(&format!("crashed: {info}"));
        default_hook(info);
    }));
    let walk_state = Arc::new(WalkShared::default());
    walk_state.set_target(None, Some(60.0));
    let walk_for_setup = walk_state.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // started again by hand: bring up the chat (but not when Windows starts it)
            if !args.iter().any(|a| a == "--autostart") {
                let _ = open_chat_window(app);
            }
        }))
        .manage(Walker(walk_state))
        .setup(move |app| {
            let handle = app.handle().clone();
            let cfg = config::load();
            // checking/updating "start with Windows" can take a moment: never make her wait
            std::thread::spawn(|| config::ensure_autostart(&mut config::load()));
            let slot: Arc<OnceLock<NativeCat>> = Arc::new(OnceLock::new());
            app.manage(NativeSlot(slot.clone()));
            // Luna's voice
            let (say_app, say_slot, prefs_app) = (handle.clone(), slot.clone(), handle.clone());
            let companion = companion::Companion::new(
                Box::new(move |text, dur| say(&say_app, &say_slot, text, dur)),
                Box::new(move || {
                    let cfg = prefs_app
                        .try_state::<SharedAgent>()
                        .map(|a| lock(&a.inner).cfg.clone())
                        .unwrap_or_default();
                    companion::Prefs { greetings: cfg.talk_greetings, agent: cfg.talk_agent, wellbeing: cfg.talk_wellbeing }
                }),
                Box::new(util::user_idle_secs),
                Box::new(util::quiet_mode),
                {
                    let slot = slot.clone();
                    Box::new(move |lines| {
                        #[cfg(windows)]
                        if let Some(n) = slot.get() {
                            n.set_hover_lines(lines);
                        }
                        #[cfg(not(windows))]
                        let _ = (&slot, lines);
                    })
                },
                {
                    let slot = slot.clone();
                    Box::new(move || {
                        #[cfg(windows)]
                        if let Some(n) = slot.get() {
                            n.hop();
                        }
                        #[cfg(not(windows))]
                        let _ = &slot;
                    })
                },
            );
            app.manage(CompanionState(companion.clone()));

            let emitter = handle.clone();
            #[cfg(windows)]
            let cat_slot = slot.clone();
            let voice = companion.clone();
            let agent = Agent::new(
                Box::new(move |event, payload| {
                    if event == "chat" {
                        #[cfg(windows)]
                        if let Some(n) = cat_slot.get() {
                            sync_cat_status(n, &payload);
                            sync_cat_agent(n, &payload);
                        }
                        voice.on_chat_event(&payload);
                    }
                    let _ = emitter.emit(event, payload);
                }),
                cfg.clone(),
            );
            app.manage(agent);

            // On Windows the cat is drawn natively (a few MB). The webview cat is the
            // fallback, and the only option elsewhere.
            #[allow(unused_mut)]
            let mut native_started = false;
            #[cfg(windows)]
            {
                let (h1, h2, h3, h4) = (handle.clone(), handle.clone(), handle.clone(), handle.clone());
                let start = cfg.cat_x.zip(cfg.cat_y);
                let voice = companion.clone();
                match cat_native::start(
                    start,
                    cat_inputs(&cfg),
                    move || toggle_chat_window(&h1),
                    move |x, y| save_cat_xy(&h2, x, y),
                    move |m| voice.moment(m),
                    move |i| menu_action(&h3, i),
                    move |order| save_menu_order(&h4, &order),
                ) {
                    Ok(n) => {
                        n.set_agent(&agent_display_name(&cfg.last.agent));
                        // Orca's own icon for the middle bubble (looked up off the main thread)
                        let (n2, orca_path) = (n.clone(), cfg.orca_path.clone());
                        std::thread::spawn(move || {
                            if let (Some(exe), _) = util::find_orca(&orca_path) {
                                n2.set_orca_exe(exe);
                            }
                        });
                        let _ = slot.set(n);
                        sync_shortcuts(&handle, &cfg);
                        // the sites in your bubbles load (hidden) once she's settled in, so
                        // their widgets are ready the first time you open one
                        let h5 = handle.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs(6));
                            warm_site_pages(&h5);
                        });
                        native_started = true;
                    }
                    Err(e) => util::log(&format!("native cat unavailable ({e}); using the classic cat")),
                }
            }
            if !native_started {
                create_webview_cat(&handle)?;
                place_cat_initially(&handle, &cfg);
                if let Some(cat) = handle.get_webview_window("cat") {
                    let _ = cat.show();
                    // Some window systems resize a window when it first appears; once it
                    // has its real size, make sure all of it is on screen.
                    let cat2 = cat.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(400));
                        if let (Ok(p), Ok(sz), Some((wx, wy, ww, wh, _))) = (cat2.outer_position(), cat2.outer_size(), work_area_for(&cat2)) {
                            let x = p.x.clamp(wx, (wx + ww - sz.width as i32).max(wx));
                            let y = p.y.clamp(wy, (wy + wh - sz.height as i32).max(wy));
                            if (x, y) != (p.x, p.y) {
                                let _ = cat2.set_position(Position::Physical(PhysicalPosition::new(x, y)));
                            }
                        }
                    });
                }
                start_walker(handle.clone(), walk_for_setup.clone());
            }
            // At sign-in Windows starts Luna before the taskbar is ready, so adding the tray
            // icon can fail at first. That must never stop her: keep trying in the background.
            if let Err(e) = build_tray(&handle) {
                util::log(&format!("tray icon not ready yet ({e}); retrying"));
                let h = handle.clone();
                std::thread::spawn(move || {
                    for attempt in 1..=90 {
                        std::thread::sleep(Duration::from_secs(2));
                        let (tx, rx) = std::sync::mpsc::channel();
                        let h2 = h.clone();
                        let _ = h.run_on_main_thread(move || {
                            let _ = tx.send(build_tray(&h2).map_err(|e| e.to_string()));
                        });
                        match rx.recv_timeout(Duration::from_secs(5)) {
                            Ok(Ok(())) => {
                                util::log(&format!("tray icon added (attempt {attempt})"));
                                return;
                            }
                            Ok(Err(e)) if attempt == 90 => util::log(&format!("tray icon gave up: {e}")),
                            _ => {}
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bubble_region,
            list_commands,
            back_to_menu,
            show_luna_menu,
            tuck_away,
            screen_info,
            walk_to,
            walk_stop,
            cat_dropped,
            toggle_chat,
            open_chat,
            get_projects,
            get_worktrees,
            get_agents,
            list_conversations,
            select,
            get_snapshot,
            send_message,
            stop_agent,
            answer_permission,
            mark_read,
            get_settings,
            save_settings,
            bring_cat_back,
            cat_moment,
            open_in_orca,
            quit_app,
            widget_info,
            widget_act,
            widget_page,
            widget_back,
            widget_state,
            widget_icon,
            widget_folder,
            widget_open_item,
            widget_launch,
            pick_folder,
            delete_conversation,
            agent_status,
            agent_setup
        ])
        .build(tauri::generate_context!())
        .expect("error while starting Luna")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
                // Closing the chat window must not quit the app; only "Quit" does.
                if code.is_none() {
                    api.prevent_exit();
                }
            }
            if let tauri::RunEvent::Exit = event {
                save_cat_position(app);
                #[cfg(windows)]
                if let Some(n) = native_cat(app) {
                    n.close();
                }
                if let Some(a) = app.try_state::<SharedAgent>() {
                    a.shutdown();
                }
            }
        });
}

#[cfg(test)]
mod shortcut_tests {
    use super::{resolve_shortcut, target_kind, TargetKind};
    use crate::config::Shortcut;

    #[test]
    fn recognises_apps_folders_and_websites() {
        assert_eq!(target_kind("https://github.com"), TargetKind::Web("https://github.com".into()));
        assert_eq!(target_kind("github.com"), TargetKind::Web("https://github.com".into()));
        assert_eq!(target_kind("music.youtube.com"), TargetKind::Web("https://music.youtube.com".into()));
        assert_eq!(target_kind("www.example.org/x"), TargetKind::Web("https://www.example.org/x".into()));
        assert_eq!(target_kind("\"C:\\Apps\\Tool.exe\""), TargetKind::App("C:\\Apps\\Tool.exe".into()));
        let dir = std::env::temp_dir();
        assert_eq!(target_kind(&dir.to_string_lossy()), TargetKind::Folder);
        assert_eq!(target_kind("C:\\Notes\\todo.txt"), TargetKind::Other);
    }

    /// A .lnk holding just these arguments (Unicode), like a browser's web-app shortcut.
    fn web_app_lnk(args: &str) -> Vec<u8> {
        let mut b = vec![0u8; 0x4C];
        b[0] = 0x4C;
        b[20..24].copy_from_slice(&((1u32 << 5) | (1 << 7)).to_le_bytes());
        let w: Vec<u16> = args.encode_utf16().collect();
        b.extend_from_slice(&(w.len() as u16).to_le_bytes());
        for c in w {
            b.extend_from_slice(&c.to_le_bytes());
        }
        b
    }

    #[test]
    fn web_apps_and_websites_stay_in_luna_other_apps_open_as_apps() {
        let _env = crate::tests::env_lock();
        let menu = std::env::temp_dir().join(format!("luna-startmenu-{}", std::process::id()));
        std::fs::create_dir_all(menu.join("Chrome Apps")).unwrap();
        std::env::set_var("LUNA_START_MENU", &menu);
        // a website is a website, installed or not
        let yt = Shortcut { name: "YouTube Music".into(), target: "music.youtube.com".into() };
        assert_eq!(resolve_shortcut(&yt), TargetKind::Web("https://music.youtube.com".into()));
        // an app installed from the browser, added by its name: its website
        let lnk = menu.join("Chrome Apps").join("YouTube Music.lnk");
        std::fs::write(&lnk, web_app_lnk("--profile-directory=Default --app-id=x --app-url=https://music.youtube.com/")).unwrap();
        let by_name = Shortcut { name: "".into(), target: "youtube music".into() };
        assert_eq!(resolve_shortcut(&by_name), TargetKind::Web("https://music.youtube.com/".into()));
        // an ordinary app from the Start menu stays an app
        let tool = menu.join("Tool.lnk");
        std::fs::write(&tool, web_app_lnk("--safe-mode")).unwrap();
        let t = Shortcut { name: "".into(), target: "tool".into() };
        assert_eq!(resolve_shortcut(&t), TargetKind::Installed(tool));
        std::env::remove_var("LUNA_START_MENU");
        let _ = std::fs::remove_dir_all(&menu);
    }
}

#[cfg(test)]
mod permission_tests {
    /// Every command must be listed in build.rs and granted to Luna's windows, or her pages
    /// can't call it (listing some gates them all).
    #[test]
    fn every_command_is_listed_and_granted() {
        let src = include_str!("lib.rs");
        let block = &src[src.find("tauri::generate_handler![").unwrap()..];
        let block = &block[block.find('[').unwrap() + 1..block.find("])").unwrap()];
        let handled: Vec<&str> = block.split(',').map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
        let build = include_str!("../build.rs");
        let granted = include_str!("../capabilities/default.json");
        let remote = include_str!("../capabilities/widgets.json");
        for c in &handled {
            assert!(build.contains(&format!("\"{c}\"")), "{c} is missing from build.rs");
            let perm = format!("\"allow-{}\"", c.replace('_', "-"));
            assert!(granted.contains(&perm) || remote.contains(&perm), "{c} isn't granted");
        }
        // websites only ever get the two reporting commands
        assert_eq!(remote.matches("\"allow-").count(), 2);
    }
}

#[cfg(test)]
mod sign_in_tests {
    use super::sign_in_tick;

    #[test]
    fn signed_in_only_after_the_site_stops_offering_sign_in_for_a_while() {
        let mut w = vec![("web-1".to_string(), 0)];
        // the page loads back on the site: not drawn yet, then "Sign in" still there
        assert!(!sign_in_tick(&mut w, "web-1", false));
        assert!(!sign_in_tick(&mut w, "web-1", true));
        // three in a row without it: done, and no longer watched
        assert!(!sign_in_tick(&mut w, "web-1", false));
        assert!(!sign_in_tick(&mut w, "web-1", false));
        assert!(sign_in_tick(&mut w, "web-1", false));
        assert!(w.is_empty());
        // a page nobody's signing in to is ignored
        assert!(!sign_in_tick(&mut w, "web-2", false));
    }
}
