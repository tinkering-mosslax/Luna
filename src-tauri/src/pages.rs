//! Luna's web pages while nobody is looking at them. A hidden window doesn't tell its page so:
//! left alone, the page would go on drawing and keep all its memory. So a page out of use first
//! rests (it draws nothing, and a website gives back the memory it can; its scripts still run), and one
//! with nothing to do meanwhile then sleeps (nothing in it runs, until it's woken).
//!
//! Whoever is about to use a page calls `wake`, before showing its window or talking to it.
//! `tidy` does the rest, from Luna's regular tick (background.rs).
//!
//! Making a page holds up every window of Luna's for a moment, and loading it keeps the computer
//! busy. So the ones made ahead of time wait their turn for a moment you aren't using her (`calm`).

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Webview};

/// When you last used her menu or a panel, and when a page was last made ahead of time.
struct Hands {
    used: Instant,
    made: Option<Instant>,
}
static HANDS: Mutex<Option<Hands>> = Mutex::new(None);

fn hands<T>(with: impl FnOnce(&mut Hands) -> T) -> T {
    let mut hands = HANDS.lock().unwrap_or_else(|e| e.into_inner());
    with(hands.get_or_insert_with(|| Hands { used: Instant::now(), made: None }))
}

/// You're using her: her menu, or a panel opening or closing. (Starting counts too.)
pub(crate) fn in_hand() { hands(|h| h.used = Instant::now()); }

/// Between two pages made ahead of time, so their work doesn't pile up.
const ONE_AT_A_TIME: Duration = Duration::from_millis(1500);

fn calm_now(h: &Hands, calm: Duration) -> bool {
    h.used.elapsed() >= calm && h.made.is_none_or(|t| t.elapsed() >= ONE_AT_A_TIME)
}

/// Wait to make a page ahead of time: until you've left her alone for `calm`, and it's this one's
/// turn. Never longer than `most`.
pub(crate) fn calm(calm: Duration, most: Duration) {
    let began = Instant::now();
    while began.elapsed() < most {
        if hands(|h| { let now = calm_now(h, calm); if now { h.made = Some(Instant::now()); } now }) { return; }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
#[test]
fn pages_made_ahead_wait_until_you_leave_her_alone_and_take_turns() {
    let Some(past) = Instant::now().checked_sub(Duration::from_secs(5)) else { return };
    let calm = Duration::from_secs(3);
    assert!(calm_now(&Hands { used: past, made: None }, calm));
    assert!(!calm_now(&Hands { used: Instant::now(), made: None }, calm));
    assert!(!calm_now(&Hands { used: past, made: Some(Instant::now()) }, calm));
    assert!(calm_now(&Hands { used: past, made: Some(past) }, calm));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Awake,
    Resting,
    Asleep,
}

struct Page {
    state: State,
    used: Instant,
    /// When something last played there, for a website.
    played: Instant,
}
impl Page {
    fn new() -> Self {
        let now = Instant::now();
        Self { state: State::Awake, used: now, played: now }
    }
}

fn is_site(label: &str) -> bool { label.starts_with("web-") && !label.ends_with("-bar") }

/// How long after its last use a page rests, and a website sleeps once nothing has played there.
/// (Counted from the last sound: a song's end, a slow connection or a quiet passage is no reason.)
const REST_AFTER: Duration = Duration::from_secs(20);
const SITE_SLEEPS_AFTER: Duration = Duration::from_secs(120);

/// By the page's label. Held while a change is handed to the window's own thread (which never
/// waits here for one), so changes arrive in the order they were decided.
static PAGES: Mutex<Option<HashMap<String, Page>>> = Mutex::new(None);

fn pages() -> MutexGuard<'static, Option<HashMap<String, Page>>> {
    PAGES.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a page unused for `idle` should be doing. `silent`: how long nothing has played there.
fn wanted(label: &str, idle: Duration, silent: Duration) -> State {
    if idle < REST_AFTER {
        return State::Awake;
    }
    match label {
        // The chat goes on receiving replies; widgets' background pages go on working.
        "chat" | "worker" => State::Resting,
        // A website may be playing: it's listened to all the while (see `tidy`).
        site if is_site(site) => if idle.min(silent) < SITE_SLEEPS_AFTER { State::Resting } else { State::Asleep },
        _ => State::Asleep,
    }
}

/// The page is about to be used, or just was.
pub(crate) fn wake(page: &Webview) {
    let mut all = pages();
    let entry = all.get_or_insert_with(HashMap::new).entry(page.label().to_owned())
        .or_insert_with(Page::new);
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
    // (what a site says it plays counts while it's loading the next bit, too)
    let playing: Vec<_> = webviews.keys().filter(|label| is_site(label) && crate::widget_host::says_it_plays(label)).collect();
    let mut all = pages();
    let all = all.get_or_insert_with(HashMap::new);
    all.retain(|label, _| webviews.contains_key(label));
    for (label, webview) in &webviews {
        let page = all.entry(label.clone()).or_insert_with(Page::new);
        if page.state == State::Resting && is_site(label) {
            if playing.contains(&label) { page.played = Instant::now(); } else { listen(webview); }
        }
        let state = wanted(label, page.used.elapsed(), page.played.elapsed());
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
    use webview2_com::{TrySuspendCompletedHandler, Microsoft::Web::WebView2::Win32::{ICoreWebView2_19, ICoreWebView2_3,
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
                    // (the computer itself may have slept since the last look)
                    if audible(&core) {
                        std::thread::spawn(move || heard(&label));
                        return Ok(());
                    }
                    return sleeper.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
                }
                sleeper.Resume()?;
                // Only a website gives its memory back. Luna's own pages share one process with her
                // panel: emptied, it has to gather everything again while you watch it open.
                if !is_site(&label) { return Ok(()); }
                let level = if state == State::Awake { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW };
                core.cast::<ICoreWebView2_19>()?.SetMemoryUsageTargetLevel(level)
            }
        };
        let _ = change();
    });
}

#[cfg(windows)]
fn audible(core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2) -> bool {
    use windows_core::Interface;
    let mut playing = Default::default();
    let asked = unsafe { core.cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8>().and_then(|c| c.IsDocumentPlayingAudio(&mut playing)) };
    asked.is_ok() && playing.as_bool()
}

/// Can it be heard at this moment?
#[cfg(windows)]
fn listen(page: &Webview) {
    let label = page.label().to_owned();
    let _ = page.with_webview(move |webview| {
        if unsafe { webview.controller().CoreWebView2() }.is_ok_and(|core| audible(&core)) {
            std::thread::spawn(move || heard(&label));
        }
    });
}

#[cfg(not(windows))]
fn listen(_page: &Webview) {}
#[cfg(not(windows))]
fn apply(_page: &Webview, _state: State) {}

/// It can be heard: that's use too. (Not from the window's own thread: `PAGES` may be held.)
#[cfg(windows)]
fn heard(label: &str) {
    if let Some(page) = pages().as_mut().and_then(|all| all.get_mut(label)) {
        page.played = Instant::now();
        if page.state == State::Asleep { page.state = State::Resting; }
    }
}

#[cfg(test)]
#[test]
fn only_pages_with_nothing_to_do_sleep() {
    let secs = Duration::from_secs;
    for label in ["chat", "worker", "approval", "widget-menu-1", "web-1f", "web-1f-bar"] {
        assert_eq!(wanted(label, secs(5), secs(5)), State::Awake, "{label}");
    }
    for label in ["chat", "worker"] {
        assert_eq!(wanted(label, secs(9999), secs(9999)), State::Resting, "{label} keeps working");
    }
    for label in ["approval", "widget-menu-1", "web-1f-bar"] {
        assert_eq!(wanted(label, secs(30), secs(30)), State::Asleep, "{label}");
    }
    assert_eq!(wanted("web-1f", secs(30), secs(30)), State::Resting);
    // hours of music, and a moment of silence between two songs: it goes on
    for silent in [0, 2, 60] { assert_eq!(wanted("web-1f", secs(9999), secs(silent)), State::Resting, "{silent}"); }
    assert_eq!(wanted("web-1f", secs(300), secs(300)), State::Asleep);
}
