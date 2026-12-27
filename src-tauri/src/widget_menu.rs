//! A small, themed menu attached to a native widget icon. No Chat or widget content.
//!
//! One window does for every bubble. It stays loaded, hidden and see-through between
//! openings, so a right-click never waits for a WebView to start, and right-clicking another
//! bubble moves it there. The page (`ui/widget-menu.js`) animates its own surface; Luna only
//! places, shows and hides the window. Each opening has a number, and whatever the page says
//! names the opening it's about, so a late answer can't touch a newer one.
use super::*;

/// The menu itself, and the clear room around it for its shadow: less towards the bubble,
/// so the window never lies over the row (see `widget-menu.css`).
#[cfg(any(windows, test))]
const MENU: (f64, f64) = (210.0, 100.0);
#[cfg(any(windows, test))]
const SIDE: f64 = 14.0;
#[cfg(any(windows, test))]
const NEAR: f64 = 6.0;
#[cfg(any(windows, test))]
const FAR: f64 = 18.0;
#[cfg(windows)]
const WINDOW: (f64, f64) = (MENU.0 + 2.0 * SIDE, MENU.1 + NEAR + FAR);

/// Where the window goes, and whether the menu is over its bubble (no room under it).
#[cfg(any(windows, test))]
fn position(anchor: &cat_native::WidgetMenuAnchor, scale: f64) -> (i32, i32, bool) {
    let px = |v: f64| (v * scale).round() as i32;
    let (x, y, _, h) = anchor.button;
    let (l, t, w, work_h) = anchor.work;
    let (mw, mh, edge, gap) = (px(MENU.0), px(MENU.1), px(5.0), px(11.0));
    let below = y + h + gap;
    let up = below + mh + edge > t + work_h && y - gap - mh >= t;
    let top = if up { y - gap - mh } else { below.min(t + work_h - mh - edge).max(t) };
    let left = x.min(l + w - mw - edge).max(l + edge);
    (left - px(SIDE), top - px(if up { FAR } else { NEAR }), up)
}

#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
struct Opening {
    token: u64,
    widget: config::Shortcut,
    anchor: cat_native::WidgetMenuAnchor,
    /// On its bubble and shown (or about to be).
    placed: bool,
    /// Going away: a click outside, or Luna is moving.
    leaving: bool,
}

/// Take the opening `token` names, once.
#[cfg(any(windows, test))]
fn take_for(entry: &mut Option<Opening>, token: u64) -> Option<config::Shortcut> {
    if entry.as_ref().is_some_and(|o| o.token == token) { entry.take().map(|o| o.widget) } else { None }
}

#[cfg(windows)]
mod live {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

    const LABEL: &str = "widget-menu-1";
    /// The menu that's open. Never call a window (move, show, ask its scale...) while holding
    /// this: such a call waits for the main thread, which may itself be waiting for Luna's
    /// own window, on her drawing thread. That thread never takes it: it reads OPEN.
    static ACTIVE: Mutex<Option<Opening>> = Mutex::new(None);
    static OPEN: AtomicBool = AtomicBool::new(false);
    /// Hiding for a menu that's done: Luna doesn't raise herself over it meanwhile.
    static RETIRING: AtomicUsize = AtomicUsize::new(0);
    static SHOWN: AtomicBool = AtomicBool::new(false);
    /// The opening whose menu is fading while the panel it opened comes in. Like ACTIVE, never
    /// held across a window call.
    static FADING: Mutex<Option<(u64, Retiring)>> = Mutex::new(None);
    static NEXT: AtomicU64 = AtomicU64::new(1);

    /// Read or change the open menu. The lock ends with `f`, which only touches the record.
    fn active<R>(f: impl FnOnce(&mut Option<Opening>) -> R) -> R {
        let mut state = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        let r = f(&mut state);
        OPEN.store(state.is_some(), Ordering::SeqCst);
        r
    }

    struct Retiring;
    impl Drop for Retiring {
        fn drop(&mut self) { RETIRING.fetch_sub(1, Ordering::Release); }
    }
    fn retire(token: u64) -> Option<(config::Shortcut, Retiring)> {
        active(|state| {
            let widget = take_for(state, token)?;
            RETIRING.fetch_add(1, Ordering::Release);
            Some((widget, Retiring))
        })
    }

    pub(crate) fn is_open() -> bool { OPEN.load(Ordering::SeqCst) }

    /// Luna's periodic z-order upkeep, only while no menu is open or on its way out. (A menu
    /// is recorded well before its window shows, on top, so one opening just now is fine.)
    pub(crate) fn while_closed(raise_sprite: impl FnOnce()) {
        if !is_open() && RETIRING.load(Ordering::Acquire) == 0 { raise_sprite(); }
    }

    /// The menu's window while a menu is open.
    pub(crate) fn open_window(app: &AppHandle) -> Option<WebviewWindow> {
        is_open().then(|| app.get_webview_window(LABEL)).flatten()
    }

    /// The one window, made the first time (or if it was lost).
    fn window(app: &AppHandle) -> R<WebviewWindow> {
        static BUILDING: Mutex<()> = Mutex::new(());
        let _one = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = app.get_webview_window(LABEL) { return Ok(w); }
        let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("widget-menu.html".into()))
            .title("Widget actions").inner_size(WINDOW.0, WINDOW.1)
            .decorations(false).transparent(true).shadow(false).resizable(false).skip_taskbar(true)
            .always_on_top(true).visible(false).focused(false)
            .additional_browser_args(BROWSER_ARGS).build().map_err(|e| e.to_string())?;
        bubble::without_native_frame(&w);
        let handle = app.clone();
        w.on_window_event(move |event| if let WindowEvent::Destroyed = event {
            SHOWN.store(false, Ordering::SeqCst);
            if active(|o| o.take()).is_some() { let _ = handle.emit_to("chat", "widget-popup-active", false); }
        });
        Ok(w)
    }

    /// Have it ready before the first right-click.
    pub(crate) fn prewarm(app: &AppHandle) {
        if app.get_webview_window(LABEL).is_some() { return; }
        let app = app.clone();
        std::thread::spawn(move || if let Err(e) = window(&app) { util::log(&format!("Widget menu isn't ready: {e}")); });
    }

    pub(crate) fn open(app: &AppHandle, widget: config::Shortcut, anchor: cat_native::WidgetMenuAnchor) -> R<()> {
        let opened = active(|state| {
            if state.as_ref().is_some_and(|o| !o.leaving && o.widget == widget && o.anchor.button == anchor.button) {
                return None; // already there, or on its way
            }
            let token = NEXT.fetch_add(1, Ordering::Relaxed);
            *state = Some(Opening { token, widget, anchor, placed: false, leaving: false });
            Some(token)
        });
        let Some(token) = opened else { return Ok(()) };
        let _ = app.emit_to("chat", "widget-popup-active", true);
        let w = match window(app) {
            Ok(w) => w,
            Err(e) => { dismiss(app); return Err(e); }
        };
        crate::pages::wake(w.as_ref());
        PANELS.nudge();
        if !SHOWN.load(Ordering::SeqCst) {
            place(app, token);
            return Ok(());
        }
        // On another bubble: it lets go there first, then says it can be moved. If the page
        // doesn't answer, it's moved anyway.
        let _ = w.eval(format!("window.__lunaMenu?.move({token})"));
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(260));
            place(&app, token);
        });
        Ok(())
    }

    /// Put the window on opening `token`'s bubble and let its page come in.
    fn place(app: &AppHandle, token: u64) {
        let anchor = active(|state| {
            let o = state.as_mut().filter(|o| o.token == token && !o.placed)?;
            o.placed = true;
            Some(o.anchor.clone())
        });
        let Some(anchor) = anchor else { return };
        let Some(w) = app.get_webview_window(LABEL) else { return };
        // Owned by Luna's window, so it stays above her (she also holds back meanwhile).
        if let Ok(hwnd) = w.hwnd() {
            use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowLongPtrW, GWLP_HWNDPARENT};
            unsafe { SetWindowLongPtrW(hwnd.0 as _, GWLP_HWNDPARENT, anchor.owner); }
        }
        // twice: crossing to a screen with another scale resizes it after the first move
        for _ in 0..2 {
            let (x, y, _) = position(&anchor, w.scale_factor().unwrap_or_else(|_| util::system_scale()));
            let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
        }
        let _ = w.set_ignore_cursor_events(false);
        SHOWN.store(true, Ordering::SeqCst);
        if let Err(e) = w.show() {
            util::log(&format!("Widget menu could not show: {e}"));
            return dismiss(app);
        }
        // Arrow keys and Esc work at once, without a click into the popup.
        focus_bubble_input(&w);
        enter(app, &w);
        if !is_open() { let _ = w.hide(); SHOWN.store(false, Ordering::SeqCst); } // dismissed meanwhile
    }

    /// Tell the page which opening it is now showing.
    fn enter(app: &AppHandle, w: &WebviewWindow) {
        let now = active(|state| state.as_ref().filter(|o| o.placed && !o.leaving)
            .map(|o| (o.token, !o.widget.kind.is_empty(), o.anchor.clone())));
        let Some((token, package, anchor)) = now else { return };
        let up = position(&anchor, w.scale_factor().unwrap_or(1.0)).2;
        let dark = lock(&app.state::<SharedAgent>().inner).cfg.dark();
        let _ = w.eval(format!("window.__lunaMenu?.enter({})", json!({ "token": token, "dark": dark, "package": package, "up": up })));
    }

    /// Let an ordinary outside click dismiss the visible surface without intercepting
    /// clicks during its exit. Forced teardown still uses `dismiss` directly.
    pub(crate) fn request_dismiss(window: &WebviewWindow) {
        let app = window.app_handle();
        let going = active(|state| {
            let o = state.as_mut().filter(|o| !o.leaving)?;
            o.leaving = true;
            Some(o.token)
        });
        let Some(token) = going else { return };
        if window.set_ignore_cursor_events(true).is_err() || window.eval(format!("window.__lunaMenu?.leave({token})")).is_err() {
            return finish(app, token, None);
        }
        // The page may be unready or suspended. Normally it answers itself.
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(350));
            finish(&app, token, None);
        });
    }

    pub(crate) fn dismiss(app: &AppHandle) {
        if let Some(token) = active(|state| state.as_ref().map(|o| o.token)) { finish(app, token, None); }
    }

    fn finish(app: &AppHandle, token: u64, action: Option<cat_native::WidgetMenuAction>) {
        let Some((widget, retiring)) = retire(token) else { return };
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.hide();
            // (if this wasn't the page's own doing, it's still drawn: clear it for next time)
            let _ = w.eval("window.__lunaMenu?.park()");
        }
        SHOWN.store(false, Ordering::SeqCst);
        drop(retiring);
        let _ = app.emit_to("chat", "widget-popup-active", false);
        if let Some(action) = action { native_widget_action(app, widget, action); }
    }

    /// Widget Settings: it opens at once, the same way as any panel. The menu's window goes
    /// afterwards. (Hiding it first moved the focus twice and held the panel back.)
    fn open_settings(app: &AppHandle, window: &WebviewWindow, token: u64) {
        let Some((widget, retiring)) = retire(token) else { return };
        *FADING.lock().unwrap_or_else(|e| e.into_inner()) = Some((token, retiring));
        let _ = app.emit_to("chat", "widget-popup-active", false);
        if let Some(n) = native_cat(app) { n.tuck_menu(); }
        native_widget_action(app, widget, cat_native::WidgetMenuAction::Settings);
        let _ = window.set_ignore_cursor_events(true);
        // The page says when it's clear. If it doesn't, the window still goes.
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            faded(&app, token);
        });
    }

    /// The menu of opening `token` has faded: hide its window, unless another has it by now.
    fn faded(app: &AppHandle, token: u64) {
        let ours = {
            let mut fading = FADING.lock().unwrap_or_else(|e| e.into_inner());
            if fading.as_ref().is_some_and(|(t, _)| *t == token) { fading.take() } else { None }
        };
        if ours.is_none() || is_open() { return; }
        let Some(w) = app.get_webview_window(LABEL) else { return };
        let _ = w.hide();
        // (right-clicked again just now: that one is on this window)
        if active(|o| o.as_ref().is_some_and(|o| o.placed)) { let _ = w.show(); } else if !is_open() { SHOWN.store(false, Ordering::SeqCst); }
    }

    pub(super) fn choose(window: &WebviewWindow, action: &str, token: u64) -> R<()> {
        use cat_native::WidgetMenuAction::*;
        let app = window.app_handle();
        let action = match action {
            // the page has loaded: if a menu is already waiting for it, it comes in now
            "ready" => { enter(app, window); return Ok(()); }
            "moved" => { place(app, token); return Ok(()); }
            "settings" => { open_settings(app, window, token); return Ok(()); }
            "gone" => { faded(app, token); return Ok(()); }
            "archive" => Some(Archive), "delete" => Some(Delete), "dismiss" => None,
            _ => return Err("Unknown widget action.".into()),
        };
        finish(app, token, action);
        Ok(())
    }

    /// Only in a `crash-drill` build run with --menu-drill: right-clicks two made-up bubbles
    /// in turn, without the mouse, with Luna's row and chat out as they would be, and logs
    /// what's open, where, and whether Luna still answers.
    #[cfg(feature = "crash-drill")]
    pub(crate) fn drill(app: &AppHandle) {
        if !std::env::args().any(|a| a == "--menu-drill") { return; }
        let app = app.clone();
        std::thread::spawn(move || {
            let owner = native_cat(&app).map(|n| n.window()).unwrap_or(0);
            let at = |x: i32| cat_native::WidgetMenuAnchor { owner, button: (x, 300, 38, 38), work: (0, 0, 1600, 900) };
            let widget = |n: &str| config::Shortcut { name: n.into(), target: format!("{n}.md"), ..Default::default() };
            let start = std::time::Instant::now();
            // (asked from another thread: every one of these can block if Luna hangs)
            let answers = |app: &AppHandle| {
                let (tx, rx) = std::sync::mpsc::channel();
                let main = tx.clone();
                let _ = app.run_on_main_thread(move || { let _ = main.send(()); });
                let ok = rx.recv_timeout(Duration::from_secs(3)).is_ok();
                if !ok { util::log(&format!("menu drill {:>5} ms HUNG: Luna's main thread doesn't answer", start.elapsed().as_millis())); }
                ok
            };
            let say = |app: &AppHandle, what: &str, want: Option<i32>| {
                if !answers(app) { return false; }
                let w = app.get_webview_window(LABEL);
                let x = w.as_ref().and_then(|w| w.outer_position().ok()).map(|p| p.x);
                let seen = w.as_ref().is_some_and(|w| w.is_visible().unwrap_or(false));
                let ok = match want { Some(x0) => seen && is_open() && x.is_some_and(|x| (x - x0).abs() < 40), None => !seen && !is_open() };
                util::log(&format!("menu drill {:>5} ms {} {what}: open={} visible={seen} x={x:?}", start.elapsed().as_millis(), if ok { "ok" } else { "WRONG" }, is_open()));
                true
            };
            let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
            let right_click = |app: &AppHandle, n: &str, x: i32| {
                let (app, widget, anchor) = (app.clone(), widget(n), at(x));
                std::thread::spawn(move || if let Err(e) = open(&app, widget, anchor) { util::log(&format!("menu drill: {e}")); });
            };
            let outside = |app: &AppHandle| {
                let app = app.clone();
                std::thread::spawn(move || if let Some(w) = open_window(&app) { request_dismiss(&w); });
            };
            wait(4000);
            for round in 0..12u64 {
                if round == 9 { wait(45_000); } // (its page has gone to sleep: see pages.rs)
                if round == 6 { let _ = open_bubble(&app, "chat"); wait(1500); }
                right_click(&app, "A", 300);
                wait(450);
                if !say(&app, "A", Some(290)) { return; }
                right_click(&app, "B", 420); // straight to another bubble
                wait(450);
                if !say(&app, "B after A", Some(410)) { return; }
                outside(&app); // an outside press...
                wait(25 * round);
                right_click(&app, "A", 300); // ...and a right-click during its exit
                wait(550);
                if !say(&app, "A during exit", Some(290)) { return; }
                for x in [420, 300, 420, 300, 420] { right_click(&app, if x == 300 { "A" } else { "B" }, x); wait(60); } // impatient
                wait(450);
                if !say(&app, "B after five quick ones", Some(410)) { return; }
                outside(&app);
                wait(450);
                if !say(&app, "closed", None) { return; }
            }
            util::log("menu drill finished");
        });
    }
}
#[cfg(all(windows, feature = "crash-drill"))]
pub(crate) use live::drill;
#[cfg(windows)]
pub(crate) use live::{dismiss, is_open, open, open_window, prewarm, request_dismiss, while_closed};

/// The menu can pick one action, not name a different widget or call general app commands.
#[tauri::command]
pub(crate) async fn choose_widget_menu(window: WebviewWindow, action: &str, token: Option<u64>) -> R<()> {
    #[cfg(windows)]
    return live::choose(&window, action, token.unwrap_or(0));
    #[cfg(not(windows))]
    {
        let _ = (window, action, token);
        Ok(())
    }
}

#[test]
fn only_the_current_opening_can_consume_its_widget_once() {
    let widget = config::Shortcut { kind: "todo".into(), target: "To-do.md".into(), name: "To-do".into(), ..Default::default() };
    let anchor = cat_native::WidgetMenuAnchor { owner: 0, button: (0, 0, 38, 38), work: (0, 0, 1000, 600) };
    let mut entry = Some(Opening { token: 2, widget: widget.clone(), anchor, placed: true, leaving: false });
    assert!(take_for(&mut entry, 1).is_none(), "an earlier opening's late answer");
    assert_eq!(take_for(&mut entry, 2), Some(widget));
    assert!(take_for(&mut entry, 2).is_none());
}

#[test]
fn menu_stays_on_the_widgets_monitor_and_off_its_bubble() {
    let work = (-1000, 30, 1000, 600);
    let at = |button, scale| position(&cat_native::WidgetMenuAnchor { owner: 0, button, work }, scale);
    // the menu under its bubble, 11 px clear; the window's own edge stays off the row too
    assert_eq!(at((-800, 80, 38, 38), 1.0), (-814, 123, false));
    let (x, y, up) = at((-42, 560, 38, 38), 1.25);
    let s = |v: f64| (v * 1.25_f64).round() as i32;
    assert!(up);
    assert_eq!(x + s(SIDE) + s(MENU.0), -s(5.0), "at the screen's edge");
    assert!(y >= 30 && y + s(FAR) + s(MENU.1) + s(NEAR) < 560);
}
