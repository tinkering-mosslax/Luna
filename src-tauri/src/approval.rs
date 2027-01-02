//! Independent Review request window. It reads pending cards for one chat without selecting it.
use super::*;

const LABEL: &str = "approval";
const EDGE: f64 = 8.0; // room for the glass shadow
const TAIL_GAP: f64 = 12.0; // the existing bubble CSS offsets the glass this far
const INSET: f64 = EDGE + TAIL_GAP;
#[cfg(any(windows, test))]
const DEFAULT_WIDTH: f64 = 340.0;
const MIN_WIDTH: f64 = 120.0;
const MAX_WIDTH: f64 = CHAT_W - 40.0;

#[cfg(any(windows, test))]
fn review_width(saved: f64, work_width: f64) -> f64 {
    let preferred = if saved.is_finite() && saved > 0.0 { saved } else { DEFAULT_WIDTH };
    preferred.min(work_width - 2.0 * EDGE).clamp(MIN_WIDTH, MAX_WIDTH)
}

#[derive(Clone, Copy)]
struct Layout {
    up: bool,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, PartialEq, Serialize)]
pub(crate) struct Frame {
    side: &'static str,
    tail: f64, // panel-local, independent of WebView resize timing
    height: f64,
    left: f64,
    top: f64,
}

#[derive(Clone, Copy)]
struct Placement {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    frame: Frame,
}

struct Panel {
    id: u64,
    chat: u64,
    hiding: bool,
    pill_up: bool,
    opened_at: std::time::Instant,
    source: &'static str,
    #[cfg(windows)]
    trigger: Option<(i32, i32)>,
    layout: Option<Layout>,
    placed: Option<Placement>,
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);

#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
struct OpenRequest {
    pill_up: bool,
    opened_at: std::time::Instant,
    trigger: Option<(i32, i32)>,
}

// Main-thread lifecycle: a request never enters a renderer before it is ready.
// Recovering holds a queued request until the failed window has been destroyed.
#[cfg(any(windows, test))]
#[derive(Default)]
enum Warmup {
    #[default]
    Off,
    Loading(Option<OpenRequest>),
    Ready,
    Recovering(Option<OpenRequest>),
}

#[cfg(any(windows, test))]
impl Warmup {
    fn queue(&mut self, request: OpenRequest) -> bool {
        match self {
            Self::Loading(queued) | Self::Recovering(queued) => {
                queued.get_or_insert(request);
                true
            }
            _ => false,
        }
    }

    fn ready(&mut self) -> Option<OpenRequest> {
        let Self::Loading(queued) = self else { return None };
        let queued = queued.take();
        *self = Self::Ready;
        queued
    }

    fn recover(&mut self) -> bool {
        let Self::Loading(queued) = self else { return false };
        *self = Self::Recovering(queued.take());
        true
    }

    fn reset(&mut self) -> Option<OpenRequest> {
        match std::mem::take(self) {
            Self::Loading(queued) | Self::Recovering(queued) => queued,
            _ => None,
        }
    }
}

#[cfg(windows)]
static WARMUP: Mutex<Warmup> = Mutex::new(Warmup::Off);

fn guard<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|e| e.into_inner())
}

/// Prefer the pill's side, then try the other. Never pick an occupied side when a
/// free side fits. If the chat is in the way, wait for it to tuck before choosing again.
fn choose_side(pill_up: bool, (above, below): (f64, f64), height: f64, occupied: Option<bool>) -> Option<bool> {
    let fits = |up| if up { above >= height } else { below >= height };
    [pill_up, !pill_up].into_iter().find(|&up| occupied != Some(up) && fits(up))
        .or_else(|| occupied.is_none().then_some(above >= below))
}

#[cfg(windows)]
fn update_presence(app: &AppHandle, open: bool) {
    if let Some(n) = native_cat(app) {
        n.set_approving(open);
    }
    let _ = app.emit_to("chat", "approval-active", open);
}

/// Its window is loading, or a review is open, opening or closing.
pub(crate) fn busy() -> bool {
    #[cfg(windows)]
    if matches!(*guard(&WARMUP), Warmup::Loading(_) | Warmup::Recovering(_)) { return true; }
    guard(&PANEL).is_some()
}

pub(crate) fn active_id() -> Option<u64> {
    guard(&PANEL).as_ref().filter(|p| !p.hiding).map(|p| p.id)
}

#[cfg(windows)]
pub(crate) fn request(app: &AppHandle, pill_up: bool) {
    schedule_open(app, OpenRequest {
        pill_up, opened_at: std::time::Instant::now(), trigger: util::cursor_pos(),
    });
}

#[cfg(windows)]
fn schedule_open(app: &AppHandle, request: OpenRequest) {
    let ui = app.clone();
    let _ = app.run_on_main_thread(move || open_logged(&ui, request));
}

#[cfg(windows)]
fn open_logged(app: &AppHandle, request: OpenRequest) {
    if let Err(e) = open(app, request) {
        util::log(&format!("Opening Review request: {e}"));
    }
}

/// An agent works while the chat is away: it may ask something soon, so have the panel for that
/// ready. Until then there's none: it's a page as large as the chat's.
#[cfg(windows)]
pub(crate) fn warm_for_work(app: &AppHandle) {
    let away = bubble::PREWARMED.load(std::sync::atomic::Ordering::SeqCst);
    if !away || QUITTING.load(std::sync::atomic::Ordering::SeqCst) || app.get_webview_window(LABEL).is_some()
        || active_id().is_some() || app.state::<SharedAgent>().working_chat().is_none() { return; }
    {
        let mut warmup = guard(&WARMUP);
        if matches!(*warmup, Warmup::Loading(_) | Warmup::Recovering(_)) { return; }
        *warmup = Warmup::Loading(None);
    }
    let handle = app.clone();
    // (Tauri makes it on its UI thread)
    std::thread::spawn(move || {
        match build_window(&handle, "window.__LUNA_APPROVAL_WARM = true;".into(), DEFAULT_WIDTH) {
            Ok(w) => {
                std::thread::sleep(Duration::from_secs(4));
                if !matches!(*guard(&WARMUP), Warmup::Loading(_)) { return; }
                let window = w.clone();
                let _ = w.run_on_main_thread(move || {
                    if guard(&WARMUP).recover() {
                        util::log("Review request warmup timed out; using on-demand opening");
                        if window.close().is_err() {
                            let _ = window.destroy();
                        }
                    }
                });
            }
            Err(e) => {
                util::log(&format!("Preparing Review request: {e}"));
                let ui = handle.clone();
                let _ = handle.run_on_main_thread(move || {
                    let queued = guard(&WARMUP).reset();
                    if let Some(request) = queued { open_logged(&ui, request); }
                });
            }
        }
    });
}

#[tauri::command]
pub(crate) fn approval_ready(app: AppHandle, window: WebviewWindow) -> R<()> {
    if window.label() != LABEL { return Err("Not the approval window.".into()); }
    #[cfg(windows)]
    {
        let ui = app.clone();
        app.run_on_main_thread(move || {
            let queued = guard(&WARMUP).ready();
            if let Some(request) = queued { open_logged(&ui, request); }
        }).map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    let _ = app;
    Ok(())
}

#[cfg(windows)]
fn open(app: &AppHandle, request: OpenRequest) -> R<()> {
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    if QUITTING.load(SeqCst) || guard(&PANEL).is_some() {
        return Ok(());
    }
    if guard(&WARMUP).queue(request) { return Ok(()); }
    let OpenRequest { pill_up, opened_at, trigger } = request;
    let agent = app.state::<SharedAgent>();
    let data = agent.approval_snapshot(None);
    let Some(chat) = data["chat"].as_u64().filter(|_| has_cards(&data)) else { return Ok(()) };
    let s = util::system_scale();
    let work_width = cat_geometry(app).map(|g| g.4.2 as f64 / s).unwrap_or(CHAT_W);
    // Match the old inline review's width without opening or resizing Chat.
    let width = review_width(lock(&agent.inner).cfg.chat_width, work_width);
    // The panel needs only these pending cards. Include them at startup instead of
    // dispatching a second request before the first layout. Layout still revalidates.
    let id = NEXT.fetch_add(1, SeqCst);
    let start = json!({ "id": id, "width": width, "snapshot": data });
    let existing = app.get_webview_window(LABEL);
    let source = if existing.is_none() { "first open" }
        else if matches!(std::mem::take(&mut *guard(&WARMUP)), Warmup::Ready) { "ready ahead" }
        else { "reused" };
    *guard(&PANEL) = Some(Panel { id, chat, hiding: false, pill_up, opened_at, source, trigger, layout: None, placed: None });
    update_presence(app, true);
    if let Some(w) = existing {
        crate::pages::wake(w.as_ref());
        if let Err(e) = w.emit("approval-reopen", &start) {
            let _ = w.close();
            *guard(&PANEL) = None;
            update_presence(app, false);
            return Err(e.to_string());
        }
        watch_open(&w, id);
        return Ok(());
    }
    let init = format!("window.__LUNA_APPROVAL_START = {start};");
    let w = match build_window(app, init, width) {
        Ok(w) => w,
        Err(e) => {
            *guard(&PANEL) = None;
            update_presence(app, false);
            return Err(e);
        }
    };
    watch_open(&w, id);
    Ok(())
}

#[cfg(windows)]
fn build_window(app: &AppHandle, init: String, width: f64) -> R<WebviewWindow> {
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("chat.html".into()))
        .title("Luna — Review request")
        .inner_size(width + 2.0 * EDGE, 488.0 + INSET)
        .decorations(false).transparent(true).shadow(false).resizable(false)
        .skip_taskbar(true).always_on_top(true).visible(false).focused(false)
        .initialization_script(init).additional_browser_args(BROWSER_ARGS);
    if let Some((x, y, _, _, _, scale)) = cat_geometry(app) {
        builder = builder.position(x as f64 / scale, y as f64 / scale);
    }
    let w = builder.build().map_err(|e| e.to_string())?;
    bubble::without_native_frame(&w);
    let app = app.clone();
    w.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            let queued = guard(&WARMUP).reset();
            if guard(&PANEL).take().is_some() { update_presence(&app, false); }
            if let Some(request) = queued { schedule_open(&app, request); }
        }
    });
    Ok(w)
}

#[cfg(windows)]
fn watch_open(w: &WebviewWindow, id: u64) {
    // If the renderer never finishes opening, let the pill come back. Keep the
    // generation check and any native close on the same thread as new requests.
    let w = w.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8));
        if !is_active(id) { return; }
        let window = w.clone();
        let _ = w.run_on_main_thread(move || {
            if is_active(id) && window.is_visible().ok() == Some(false) {
                let _ = window.close();
            }
        });
    });
}

fn has_cards(data: &Value) -> bool {
    data["items"].as_array().is_some_and(|items| !items.is_empty())
}

fn is_active(id: u64) -> bool {
    active_id() == Some(id)
}

fn target(id: u64) -> R<u64> {
    guard(&PANEL).as_ref().filter(|p| p.id == id && !p.hiding).map(|p| p.chat)
        .ok_or_else(|| "The approval panel is closed.".into())
}

/// The request is now visible inline. Dismiss only the showing pinned to it.
pub(crate) fn transcript_shown(app: &AppHandle, transcript: Option<u64>) {
    let id = guard(&PANEL).as_ref()
        .filter(|p| Some(p.chat) == transcript && !p.hiding).map(|p| p.id);
    if let (Some(id), Some(w)) = (id, app.get_webview_window(LABEL)) {
        let _ = w.emit("approval-inline", id);
    }
}

#[tauri::command]
pub(crate) fn approval_snapshot(agent: State<SharedAgent>, id: u64) -> R<Value> {
    let snapshot = agent.approval_snapshot(Some(target(id)?));
    Ok(if snapshot.is_null() { json!({ "items": [] }) } else { snapshot })
}

fn visible_chat(app: &AppHandle) -> bool {
    app.get_webview_window("chat").is_some_and(|w| w.is_visible().unwrap_or(false))
}

/// Fit the whole compact surface, including the original tail and shadow, in the
/// work area. The glass and native click region use the same fitted placement.
fn geometry(cat: (i32, i32, i32, i32), work: (i32, i32, i32, i32), s: f64, layout: Layout) -> Placement {
    let (cx, cy, cw, ch) = cat;
    let (wx, wy, ww, wh) = work;
    let (above, below) = util::chat_rooms(cat, work, s);
    let room = if layout.up { above } else { below };
    // If even the smallest panel doesn't fit alongside Luna, prefer keeping
    // the controls on the monitor to anchoring the tail exactly at her feet.
    let available = (room - INSET).max(46.0).min((wh as f64 / s - INSET).max(1.0));
    let height = layout.height.min(available);
    let w = ((layout.width + 2.0 * EDGE) * s).ceil().min(ww as f64).max(1.0) as u32;
    let h = ((height + INSET) * s).ceil().min(wh as f64).max(1.0) as u32;
    let head = cx as f64 + cw as f64 / 2.0;
    let x = ((head - w as f64 / 2.0).round() as i32).clamp(wx, (wx + ww - w as i32).max(wx));
    let attached_y = if layout.up { cy as f64 + 2.0 * s - h as f64 } else { (cy + ch) as f64 - 2.0 * s };
    let y = (attached_y.round() as i32).clamp(wy, (wy + wh - h as i32).max(wy));
    let side = if layout.up { "above" } else { "below" };
    let tail = ((head - x as f64) / s - EDGE).clamp(16.0, layout.width - 16.0);
    let top = if layout.up { EDGE } else { TAIL_GAP };
    Placement { x, y, w, h, frame: Frame { side, tail, height, left: EDGE, top } }
}

fn place(app: &AppHandle, w: &WebviewWindow, layout: Layout, last_scale: &mut Option<f64>) -> R<Placement> {
    let (cx, cy, cw, ch, work, _) = cat_geometry(app).ok_or("Luna isn't on screen.")?;
    let s = util::system_scale();
    let placed = geometry((cx, cy, cw, ch), work, s, layout);
    let pos = PhysicalPosition::new(placed.x, placed.y);
    if w.outer_position().ok() != Some(pos) {
        w.set_position(Position::Physical(pos)).map_err(|e| e.to_string())?;
    }
    let scale = w.scale_factor().unwrap_or(s);
    if *last_scale != Some(scale) {
        w.set_zoom(s / scale).map_err(|e| e.to_string())?;
        *last_scale = Some(scale);
    }
    let size = PhysicalSize::new(placed.w, placed.h);
    if w.inner_size().ok() != Some(size) {
        w.set_size(tauri::Size::Physical(size)).map_err(|e| e.to_string())?;
        w.set_position(Position::Physical(pos)).map_err(|e| e.to_string())?;
    }
    Ok(placed)
}

/// Measure the original panel while transparent. If the chat occupies the only suitable
/// side, let it finish sinking before placing the approval. A newer showing wins.
#[tauri::command]
pub(crate) async fn approval_layout(app: AppHandle, window: WebviewWindow, id: u64, width: f64, height: f64) -> R<Frame> {
    if window.label() != LABEL || !width.is_finite() || !height.is_finite() {
        return Err("Invalid approval layout.".into());
    }
    let width = width.clamp(MIN_WIDTH, MAX_WIDTH);
    let height = height.clamp(46.0, 488.0);
    tauri::async_runtime::spawn_blocking(move || {
        let (pill_up, existing) = guard(&PANEL).as_ref().filter(|p| p.id == id && !p.hiding)
            .map(|p| (p.pill_up, p.layout)).ok_or("The approval panel is closed.")?;
        let mut waited = false;
        loop {
            let (x, y, w, h, work, _) = cat_geometry(&app).ok_or("Luna isn't on screen.")?;
            let dimensions = util::chat_rooms((x, y, w, h), work, util::system_scale());
            let occupied = if visible_chat(&app) { chat_placement(&app, false).map(|(_, _, a)| a.is_above()) } else { None };
            let up = if let Some(existing) = existing {
                // A later card update can resize or scroll; don't navigate or flip a visible panel.
                Some(existing.up)
            } else { choose_side(pill_up, dimensions, height + INSET, occupied) };
            if let Some(up) = up {
                if !has_cards(&app.state::<SharedAgent>().approval_snapshot(Some(target(id)?))) {
                    return Err("Nothing is waiting for approval.".into());
                }
                let layout = Layout { up, width, height };
                let placed = place(&app, &window, layout, &mut None)?;
                let mut panel = guard(&PANEL);
                let current = panel.as_mut().filter(|p| p.id == id && !p.hiding).ok_or("The approval panel is closed.")?;
                current.layout = Some(layout);
                current.placed = Some(placed);
                return Ok(placed.frame);
            }
            if waited { return Err("The chat did not close.".into()); }
            waited = true;
            let showing = current_showing();
            let _ = app.emit_to("chat", "bubble-close", json!({ "showing": showing }));
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while visible_chat(&app) {
                if current_showing() != showing || std::time::Instant::now() >= deadline || !is_active(id) {
                    return Err("The chat did not close.".into());
                }
                std::thread::sleep(Duration::from_millis(16));
            }
            if current_showing() != showing { return Err("A newer chat opened.".into()); }
        }
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) fn approval_show(app: AppHandle, window: WebviewWindow, id: u64) -> R<()> {
    if window.label() != LABEL || !has_cards(&app.state::<SharedAgent>().approval_snapshot(Some(target(id)?))) {
        return Err("Nothing is waiting for approval.".into());
    }
    #[cfg(windows)]
    {
        let layout = guard(&PANEL).as_ref().and_then(|p| p.layout); // (the lock ends here)
        if let (Some(n), Some(layout)) = (native_cat(&app), layout) {
            n.set_approval_side(layout.up);
        }
    }
    window.show().map_err(|e| e.to_string())?;
    PANELS.nudge();
    #[cfg(windows)]
    if let Some(c) = util::cursor_pos() {
        let _ = window.set_ignore_cursor_events(!on_panel(&window, c));
    }
    focus_bubble_input(&window);
    let timing = guard(&PANEL).as_ref().map(|p| (p.opened_at, p.source));
    if let Some((opened_at, source)) = timing {
        util::log(&format!("approval window shown ({source}): {} ms from native open request", opened_at.elapsed().as_millis()));
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn approval_hide(app: AppHandle, window: WebviewWindow, id: u64) -> R<()> {
    {
        let mut panel = guard(&PANEL);
        let Some(p) = panel.as_mut().filter(|p| p.id == id && !p.hiding && window.label() == LABEL) else { return Ok(()) };
        p.hiding = true;
    }
    if let Err(e) = window.hide() {
        let _ = window.close();
        return Err(e.to_string());
    }
    let _ = window.set_ignore_cursor_events(false);
    *guard(&PANEL) = None;
    #[cfg(windows)]
    update_presence(&app, false);
    #[cfg(not(windows))]
    let _ = app;
    Ok(())
}

#[cfg(windows)]
pub(crate) fn on_panel(w: &WebviewWindow, c: (i32, i32)) -> bool {
    let Some((layout, frame)) = guard(&PANEL).as_ref().and_then(|p| Some((p.layout?, p.placed?.frame))) else { return false };
    let Ok(pos) = w.outer_position() else { return false };
    let s = util::system_scale();
    let (x, y) = ((c.0 - pos.x) as f64 / s, (c.1 - pos.y) as f64 / s);
    x >= frame.left && x <= frame.left + layout.width && y >= frame.top && y <= frame.top + frame.height
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct HoverExit {
    entered: bool,
    outside: Option<std::time::Instant>,
    sent: bool,
}

#[cfg(any(windows, test))]
impl HoverExit {
    fn left(&mut self, now: std::time::Instant, on_panel: bool, near_trigger: bool) -> bool {
        if self.sent { return false; }
        self.entered |= on_panel;
        if on_panel || (!self.entered && near_trigger) {
            self.outside = None;
            return false;
        }
        // More time on the initial path from pill to panel, which can cross Luna.
        let grace = Duration::from_millis(if self.entered { 85 } else { 320 });
        if now.duration_since(*self.outside.get_or_insert(now)) < grace { return false; }
        self.sent = true;
        true
    }
}

#[cfg(windows)]
pub(crate) fn follow(app: &AppHandle, w: Option<&WebviewWindow>) {
    // The approval isn't the carried chat. Track its own geometry and transparent margins.
    #[derive(Default)]
    struct Follow {
        id: u64,
        placed: Option<(Frame, bool)>,
        collision: bool,
        scale: Option<f64>,
        hover: HoverExit,
    }
    static LAST: Mutex<Follow> = Mutex::new(Follow {
        id: 0, placed: None, collision: false, scale: None,
        hover: HoverExit { entered: false, outside: None, sent: false },
    });
    let mut last = guard(&LAST);
    let Some(w) = w else { *last = Follow::default(); return };
    let Some((id, layout, trigger)) = guard(&PANEL).as_ref().and_then(|p| (!p.hiding).then_some((p.id, p.layout?, p.trigger))) else { return };
    if last.id != id { *last = Follow { id, ..Follow::default() }; }
    // If a chat reopens onto this side, it wins. Don't let two panes cover one
    // another, or relocate the chat simply because the approval was open first.
    if visible_chat(app) && chat_placement(app, false).is_some_and(|(_, _, a)| a.is_above() == layout.up) {
        if !last.collision { let _ = w.emit("approval-close", id); }
        last.collision = true;
        return;
    }
    last.collision = false;
    if let Ok(placed) = place(app, w, layout, &mut last.scale) {
        if let Some(panel) = guard(&PANEL).as_mut().filter(|p| p.id == id && !p.hiding) {
            panel.placed = Some(placed);
        } else { return; }
        let cursor = util::cursor_pos();
        let ignoring = cursor.is_some_and(|c| !on_panel(w, c));
        if let Some((x, y)) = cursor {
            let margin = 12.0 * util::system_scale();
            let near_trigger = trigger.is_some_and(|(tx, ty)| f64::from(x.abs_diff(tx).max(y.abs_diff(ty))) <= margin);
            if last.hover.left(std::time::Instant::now(), !ignoring, near_trigger) {
                let _ = w.emit("approval-pointer-left", id);
            }
        }
        if last.placed.is_none_or(|(a, _)| a != placed.frame) { let _ = w.emit("approval-anchor", (id, placed.frame)); }
        if last.placed.is_none_or(|(_, old)| old != ignoring) { let _ = w.set_ignore_cursor_events(ignoring); }
        last.placed = Some((placed.frame, ignoring));
    }
}

#[cfg(test)]
mod tests {
    use super::{choose_side, geometry, review_width, HoverExit, Layout, OpenRequest, Warmup, EDGE, INSET};
    use std::time::{Duration, Instant};

    #[test]
    fn startup_review_releases_one_request_only_after_ready_or_destroyed() {
        let first = OpenRequest { pill_up: true, opened_at: Instant::now(), trigger: Some((5, 10)) };
        let second = OpenRequest { pill_up: false, opened_at: first.opened_at, trigger: None };
        let mut warmup = Warmup::Loading(None);
        assert!(warmup.queue(first));
        assert!(warmup.queue(second));
        let released = warmup.ready().unwrap();
        assert!(released.pill_up);
        assert_eq!(released.trigger, first.trigger);
        assert_eq!(released.opened_at, first.opened_at);
        assert!(warmup.ready().is_none());
        assert!(!warmup.queue(second));

        let mut warmup = Warmup::Loading(None);
        assert!(warmup.recover());
        assert!(warmup.queue(second)); // even during timed-out window destruction
        assert!(warmup.ready().is_none()); // late ready cannot race the recovery
        assert!(!warmup.reset().unwrap().pill_up);
        assert!(!warmup.queue(first)); // next opening can build on demand
    }

    #[test]
    fn approval_allows_travel_from_pill_but_dismisses_after_leaving_the_panel() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut hover = HoverExit::default();
        assert!(!hover.left(at(0), false, true));
        assert!(!hover.left(at(500), false, true)); // still on the trigger
        assert!(!hover.left(at(510), false, false));
        assert!(!hover.left(at(780), true, false)); // crossed to the panel
        assert!(!hover.left(at(820), false, false));
        assert!(!hover.left(at(850), true, false)); // brief edge overshoot
        assert!(!hover.left(at(870), false, true)); // even returning to the pill
        assert!(hover.left(at(955), false, true));
        assert!(!hover.left(at(970), false, false)); // notify only once

        let mut abandoned = HoverExit::default();
        assert!(!abandoned.left(at(0), false, true));
        assert!(!abandoned.left(at(20), false, false));
        assert!(abandoned.left(at(340), false, false)); // never entered the panel
    }

    #[test]
    fn approval_fit_uses_pill_side_then_other_side() {
        assert_eq!(choose_side(false, (320.0, 320.0), 200.0, None), Some(false));
        assert_eq!(choose_side(true, (80.0, 320.0), 200.0, None), Some(false));
        assert_eq!(choose_side(true, (320.0, 80.0), 200.0, None), Some(true));
    }

    #[test]
    fn review_matches_saved_chat_width_within_the_work_area() {
        assert_eq!(review_width(0.0, 1920.0), 340.0);
        assert_eq!(review_width(640.0, 1920.0), 640.0);
        assert_eq!(review_width(640.0, 480.0), 464.0);
        assert_eq!(review_width(900.0, 1920.0), 640.0);
    }

    #[test]
    fn compact_geometry_keeps_the_whole_panel_on_screen_at_different_scales() {
        let work = (-1280, 40, 1280, 820);
        for s in [1.0, 1.25, 1.5] {
            for up in [false, true] {
                let cat = (-720, if up { 218 } else { 690 }, 64, 48);
                let layout = Layout { up, width: 340.0, height: 234.0 };
                let p = geometry(cat, work, s, layout);
                assert_eq!(p.w, ((layout.width + 2.0 * EDGE) * s).ceil() as u32);
                assert_eq!(p.h, ((p.frame.height + INSET) * s).ceil() as u32);
                assert!(p.y >= work.1 && p.y + p.h as i32 <= work.1 + work.3);
                assert!(p.frame.height < layout.height);
                let tail_x = p.x as f64 + (p.frame.left + p.frame.tail) * s;
                assert!((tail_x - (cat.0 + cat.2 / 2) as f64).abs() <= 1.0);
            }
        }
    }

    #[test]
    fn approval_yields_to_open_chat_and_waits_if_it_blocks_the_only_fit() {
        assert_eq!(choose_side(true, (320.0, 320.0), 200.0, Some(true)), Some(false));
        assert_eq!(choose_side(true, (80.0, 320.0), 200.0, Some(false)), None);
        assert_eq!(choose_side(true, (80.0, 320.0), 200.0, None), Some(false));
    }
}
