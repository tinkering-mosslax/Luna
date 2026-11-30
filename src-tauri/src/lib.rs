mod agent;
mod companion;
#[cfg(any(windows, test))]
mod cat_native;
mod config;
mod projects;
mod sessions;
mod talk;
#[cfg_attr(not(windows), allow(dead_code))]
mod text;
#[cfg(any(windows, test))]
mod sprites;
mod util;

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
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

const CAT_W: f64 = 220.0;
const CAT_H: f64 = 140.0;

/// WebView2 switches shared by every Luna window (they must match, since all windows
/// share one WebView2 instance). Beyond Tauri's defaults they turn off background
/// services a local UI doesn't need: updates, sync, extensions, telemetry pings.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
--disable-background-networking --disable-component-update --disable-sync --disable-extensions \
--disable-default-apps --no-first-run --no-pings --disable-domain-reliability";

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
    let _ = w.set_position(Position::Physical(tauri::PhysicalPosition::new(x, y)));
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
                let _ = w.set_position(Position::Physical(tauri::PhysicalPosition::new(x, y)));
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
        let _ = win.set_position(Position::Physical(tauri::PhysicalPosition::new(x, y)));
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
        99 => prewarm_bubble(app),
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
        k => open_shortcut(app, k - 3),
    }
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
    let extra = lock(&agent.inner).cfg.extra_projects.clone();
    projects::list_projects(&extra)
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
    let mut v = serde_json::to_value(&g.cfg).unwrap_or(json!({}));
    v["autostart"] = json!(config::autostart_enabled());
    v["isWindows"] = json!(cfg!(windows));
    v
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
    if let Some(a) = settings.get("autostart").and_then(|v| v.as_bool()) {
        if a != config::autostart_enabled() {
            config::set_autostart(a)?;
        }
    }
    if let Some(cat) = app.get_webview_window("cat") {
        let (w, h) = cat_size(&lock(&agent.inner).cfg);
        let _ = cat.set_size(Size::Logical(tauri::LogicalSize::new(w, h)));
    }
    let _ = app.emit("settings-changed", get_settings(agent.clone()));
    sync_cat_settings(&app);
    sync_shortcuts(&app, &lock(&agent.inner).cfg.shortcuts);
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

/// What a bubble opens. An installed app wins when the bubble is named after it: a
/// "YouTube Music" bubble opens the YouTube Music app if you have it, else the website.
fn resolve_shortcut(sc: &config::Shortcut) -> TargetKind {
    let kind = target_kind(&sc.target);
    match kind {
        TargetKind::Web(_) | TargetKind::Other => {
            let by_target = (kind == TargetKind::Other).then(|| start_menu_app(&sc.target)).flatten();
            by_target.or_else(|| start_menu_app(&sc.name)).map(TargetKind::Installed).unwrap_or(kind)
        }
        k => k,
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
fn sync_shortcuts(app: &AppHandle, list: &[config::Shortcut]) {
    #[cfg(windows)]
    if let Some(n) = native_cat(app) {
        use cat_native::{Icon, ShortcutBubble};
        n.set_shortcuts(
            list.iter()
                .map(|s| match resolve_shortcut(s) {
                    // programs and installed apps show their own icon
                    TargetKind::App(p) | TargetKind::Installed(p) => ShortcutBubble { icon: Icon::Open, exe: Some(p) },
                    TargetKind::Folder => ShortcutBubble { icon: Icon::Folder, exe: None },
                    TargetKind::Web(_) => ShortcutBubble { icon: Icon::Globe, exe: None },
                    TargetKind::Other => ShortcutBubble { icon: Icon::Open, exe: None },
                })
                .collect(),
        );
    }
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
            if !cfg.classic_cat {
                let (h1, h2, h3) = (handle.clone(), handle.clone(), handle.clone());
                let start = cfg.cat_x.zip(cfg.cat_y);
                let voice = companion.clone();
                match cat_native::start(
                    start,
                    cat_inputs(&cfg),
                    move || toggle_chat_window(&h1),
                    move |x, y| save_cat_xy(&h2, x, y),
                    move |m| voice.moment(m),
                    move |i| menu_action(&h3, i),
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
                        sync_shortcuts(&handle, &cfg.shortcuts);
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
            quit_app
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

    #[test]
    fn a_youtube_music_bubble_opens_the_installed_app_or_else_the_website() {
        let menu = std::env::temp_dir().join(format!("luna-startmenu-{}", std::process::id()));
        std::fs::create_dir_all(menu.join("Chrome Apps")).unwrap();
        std::env::set_var("LUNA_START_MENU", &menu);
        let yt = Shortcut { name: "YouTube Music".into(), target: "music.youtube.com".into() };
        // not installed: the website
        assert_eq!(resolve_shortcut(&yt), TargetKind::Web("https://music.youtube.com".into()));
        // installed from the browser (a Start-menu shortcut): the app, with its icon
        let lnk = menu.join("Chrome Apps").join("YouTube Music.lnk");
        std::fs::write(&lnk, b"").unwrap();
        assert_eq!(resolve_shortcut(&yt), TargetKind::Installed(lnk.clone()));
        // or just its name as the target
        let by_name = Shortcut { name: "".into(), target: "youtube music".into() };
        assert_eq!(resolve_shortcut(&by_name), TargetKind::Installed(lnk));
        std::env::remove_var("LUNA_START_MENU");
        let _ = std::fs::remove_dir_all(&menu);
    }
}
