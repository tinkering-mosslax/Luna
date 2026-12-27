//! Luna's web pages while nobody is looking at them. A hidden window doesn't tell its page so:
//! left alone, the page would go on drawing and keep all its memory. So a page out of use first
//! rests (it draws nothing and gives back the memory it can; its scripts still run), and one
//! with nothing to do meanwhile then sleeps (nothing in it runs, until it's woken).
//!
//! Whoever is about to use a page calls `wake`, before showing its window or talking to it.
//! `tidy` does the rest, from Luna's regular tick (background.rs).

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Webview};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Awake,
    Resting,
    Asleep,
}

struct Page {
    state: State,
    used: Instant,
}

/// How long after its last use a page rests, and a website that isn't playing sleeps.
const REST_AFTER: Duration = Duration::from_secs(20);
const SITE_SLEEPS_AFTER: Duration = Duration::from_secs(120);

/// By the page's label. Held while a change is handed to the window's own thread (which never
/// waits here for one), so changes arrive in the order they were decided.
static PAGES: Mutex<Option<HashMap<String, Page>>> = Mutex::new(None);

fn pages() -> MutexGuard<'static, Option<HashMap<String, Page>>> {
    PAGES.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a page unused for `idle` should be doing.
fn wanted(label: &str, idle: Duration) -> State {
    if idle < REST_AFTER {
        return State::Awake;
    }
    match label {
        // The chat goes on receiving replies; widgets' background pages go on working.
        "chat" | "worker" => State::Resting,
        // A website may be playing; it's asked before it sleeps (see `apply`).
        site if site.starts_with("web-") && !site.ends_with("-bar") => if idle < SITE_SLEEPS_AFTER { State::Resting } else { State::Asleep },
        _ => State::Asleep,
    }
}

/// The page is about to be used, or just was.
pub(crate) fn wake(page: &Webview) {
    let mut all = pages();
    let entry = all.get_or_insert_with(HashMap::new).entry(page.label().to_owned())
        .or_insert(Page { state: State::Awake, used: Instant::now() });
    entry.used = Instant::now();
    if entry.state != State::Awake {
        entry.state = State::Awake;
        apply(page, State::Awake);
    }
}

/// Let the pages nobody uses rest or sleep.
pub(crate) fn tidy(app: &AppHandle) {
    let webviews = app.webviews();
    // (asks the windows, so before taking the lock)
    let in_use: Vec<_> = webviews.values().filter(|w| in_use(app, w)).map(|w| w.label().to_owned()).collect();
    for page in in_use.iter().filter_map(|label| webviews.get(label)) {
        wake(page);
    }
    let mut all = pages();
    let all = all.get_or_insert_with(HashMap::new);
    all.retain(|label, _| webviews.contains_key(label));
    for (label, webview) in &webviews {
        let page = all.entry(label.clone()).or_insert(Page { state: State::Awake, used: Instant::now() });
        let state = wanted(label, page.used.elapsed());
        if state != page.state {
            page.state = state;
            apply(webview, state);
        }
    }
}

/// On screen, or on its way there.
#[cfg_attr(not(windows), allow(unused_variables))]
fn in_use(app: &AppHandle, page: &Webview) -> bool {
    match page.label() {
        "chat" => !crate::bubble::PREWARMED.load(std::sync::atomic::Ordering::SeqCst),
        "worker" => false,
        "approval" => crate::approval::busy(),
        #[cfg(windows)]
        label if label.starts_with("widget-menu") => crate::widget_menu::open_window(app).is_some(),
        _ => page.window().is_visible().unwrap_or(true),
    }
}

#[cfg(windows)]
fn apply(page: &Webview, state: State) {
    use webview2_com::{TrySuspendCompletedHandler, Microsoft::Web::WebView2::Win32::{ICoreWebView2_19, ICoreWebView2_3, ICoreWebView2_8,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL}};
    use windows_core::Interface;
    let label = page.label().to_owned();
    let _ = page.with_webview(move |webview| {
        let controller = webview.controller();
        let change = || -> windows_core::Result<()> {
            unsafe {
                let core = controller.CoreWebView2()?;
                controller.SetIsVisible(state == State::Awake)?;
                // (each of these came with a later WebView2 than the one before: an older one
                // just does less)
                let sleeper = core.cast::<ICoreWebView2_3>()?;
                if state == State::Asleep {
                    let mut playing = Default::default();
                    if core.cast::<ICoreWebView2_8>().and_then(|c| c.IsDocumentPlayingAudio(&mut playing)).is_ok() && playing.as_bool() {
                        std::thread::spawn(move || still_playing(&label));
                        return Ok(());
                    }
                    return sleeper.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
                }
                sleeper.Resume()?;
                let level = if state == State::Awake { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW };
                core.cast::<ICoreWebView2_19>()?.SetMemoryUsageTargetLevel(level)
            }
        };
        let _ = change();
    });
}

#[cfg(not(windows))]
fn apply(_page: &Webview, _state: State) {}

/// It can be heard: that's use too. (Not from the window's own thread: `PAGES` may be held.)
#[cfg(windows)]
fn still_playing(label: &str) {
    if let Some(page) = pages().as_mut().and_then(|all| all.get_mut(label)).filter(|p| p.state == State::Asleep) {
        *page = Page { state: State::Resting, used: Instant::now() };
    }
}

#[cfg(test)]
#[test]
fn only_pages_with_nothing_to_do_sleep() {
    let secs = Duration::from_secs;
    for label in ["chat", "worker", "approval", "widget-menu-1", "web-1f", "web-1f-bar"] {
        assert_eq!(wanted(label, secs(5)), State::Awake, "{label}");
    }
    for label in ["chat", "worker"] {
        assert_eq!(wanted(label, secs(9999)), State::Resting, "{label} keeps working");
    }
    for label in ["approval", "widget-menu-1", "web-1f-bar"] {
        assert_eq!(wanted(label, secs(30)), State::Asleep, "{label}");
    }
    assert_eq!(wanted("web-1f", secs(30)), State::Resting);
    assert_eq!(wanted("web-1f", secs(300)), State::Asleep);
}
