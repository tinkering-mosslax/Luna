//! What the rest of Luna may ask of her window: a handle any thread can use. Each request is
//! left in `Shared` and picked up on her own thread (`take_inputs`).
use super::*;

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

pub(super) struct Speech {
    pub(super) text: String,
    pub(super) dur: Duration,
    /// Set for a widget's notice: it can be cut short when that bubble goes.
    pub(super) source: Option<WidgetSource>,
    pub(super) clip: Option<crate::kind_animation::Clip>,
}

pub(super) fn reply_teaser(agent: &str, preview: Option<&str>) -> String {
    match preview {
        Some(text) => format!("{agent}: {text}"),
        None => format!("{agent} replied · click me"),
    }
}

pub struct Shared {
    pub(super) inputs: Mutex<Inputs>,
    pub(super) hotkey: Mutex<SummonKey>,
    pub(super) hotkey_request: Mutex<Option<(SummonKey, mpsc::SyncSender<Result<(), String>>)>>,
    pub(super) hwnd: AtomicIsize,
    pub(super) rect: Mutex<CatRect>,
    pub(super) home: Mutex<bool>,
    pub(super) speech: Mutex<ReviewSpeech<Speech>>,
    pub(super) update_request: Mutex<Option<String>>,
    /// The selected agent's name, a fallback for status words.
    pub(super) agent: Mutex<String>,
    /// Things she might say when you rest the pointer on her (from the companion).
    pub(super) hover_lines: Mutex<Vec<String>>,
    pub(super) replies: Mutex<ReplyNotices>,
    pub(super) widget_replies: Mutex<std::collections::HashSet<String>>,
    pub(super) notification_hit: Mutex<Option<(f64, f64, f64, f64)>>,
    /// A widget's message for over her head.
    pub(super) message: Mutex<Option<crate::widget_bubble::Shown>>,
    /// Frantic about something due, or calm again (asked from elsewhere: see `set_frantic`).
    pub(super) frantic_req: Mutex<Option<bool>>,
    pub(super) hop_req: Mutex<bool>,
    pub(super) farewell_req: Mutex<Option<String>>,
    /// Extra bubbles you added in Settings (after Chat and Settings).
    pub(super) shortcuts: Mutex<Vec<ShortcutBubble>>,
    /// How many are left to do on each of yours that keeps a list (0: none, or no list).
    pub(super) left: Mutex<Vec<u32>>,
    /// The order her menu bubbles sit in (yours, saved).
    pub(super) menu_order: Mutex<Vec<usize>>,
    /// Her goodbye has finished (she's walked off and faded out).
    pub(super) gone: std::sync::atomic::AtomicBool,
    /// Ask Luna to show her three-bubble menu (e.g. "back" from the chat).
    pub(super) menu_req: Mutex<bool>,
    /// ...or to put it away: one of its bubbles is opening something.
    pub(super) tuck_req: std::sync::atomic::AtomicBool,
    /// The chat bubble's window and size (physical px): Luna moves it with her, in the
    /// same frame, so it never lags behind while she's carried.
    pub(super) bubble_hwnd: AtomicIsize,
    pub(super) bubble_size: Mutex<(i32, i32, i32)>,
    /// The window she carries is her chat (not a site's page).
    pub(super) chat_attached: std::sync::atomic::AtomicBool,
    pub(super) approving: std::sync::atomic::AtomicBool,
    pub(super) chat_tucking: std::sync::atomic::AtomicBool,
    pub(super) approval_side: std::sync::atomic::AtomicI8,
    /// Light or dark as you chose in Settings: 0 as Windows is set, 1 light, 2 dark.
    pub(super) theme: AtomicU8,
    /// Where her menu's bubbles are while it's out (centre and radius, screen px).
    pub(super) menu_spots: Mutex<Vec<(f64, f64, f64)>>,
    /// The widget bubbles that still exist: notices from any other stop at once.
    pub(super) widget_sources: Mutex<Option<Vec<WidgetSource>>>,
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
    pub(crate) fn set_summon_hotkey(&self, key: SummonKey) -> Result<(), String> {
        let (tx, rx) = mpsc::sync_channel(0);
        {
            let mut pending = self.hotkey_request.lock().map_err(|_| "Shortcut service unavailable.")?;
            if pending.is_some() { return Err("A shortcut change is already pending.".into()); }
            *pending = Some((key, tx));
        }
        self.wake();
        rx.recv_timeout(Duration::from_secs(1)).map_err(|_| "Luna could not update the shortcut in time.".to_string())?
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

    pub(super) fn queue_speech(&self, text: String, dur: Duration, source: Option<WidgetSource>, clip: Option<crate::kind_animation::Clip>) {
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
    /// Put her menu away, as clicking one of its bubbles does.
    pub fn tuck_menu(&self) {
        self.tuck_req.store(true, Ordering::SeqCst);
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
    pub fn sync_unread(&self, unread: Vec<u64>, on_screen: Option<u64>, widgets: std::collections::HashSet<String>) {
        if let Ok(mut replies) = self.replies.lock() {
            replies.sync_unread(unread, on_screen);
        }
        if let Ok(mut scopes) = self.widget_replies.lock() { *scopes = widgets; }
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
    /// A widget's message over her head (None: none), with its `detail` when you point at it.
    pub fn set_message(&self, message: Option<crate::widget_bubble::Shown>) {
        let serial = message.as_ref().map(|m| m.serial);
        let Ok(mut m) = self.message.lock() else { return };
        if *m == message { return; }
        *m = message;
        drop(m);
        self.update(|i| i.message = serial);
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
    pub(super) fn dark(&self) -> bool {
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
    #[cfg(feature = "crash-drill")]
    pub fn window(&self) -> isize { self.hwnd.load(Ordering::SeqCst) }
    pub fn close(&self) {
        let h = self.hwnd.load(Ordering::SeqCst);
        if h != 0 {
            unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) };
        }
    }
    pub(super) fn wake(&self) {
        let h = self.hwnd.load(Ordering::SeqCst);
        if h != 0 {
            unsafe { PostMessageW(h as HWND, WM_APP, 0, 0) };
        }
    }
}

/// What Luna tells the app.
pub struct Handlers {
    /// Clicked her while her chat is open: bring it to the front (never close it).
    pub on_focus_chat: Box<dyn Fn() + Send + Sync>,
    /// Put down somewhere after being carried: where.
    pub on_dropped: Box<dyn Fn(i32, i32) + Send + Sync>,
    pub on_moment: Box<dyn Fn(Moment) + Send + Sync>,
    /// A bubble in her menu was clicked: 0 chat, 1 settings.
    pub on_menu: Box<dyn Fn(MenuAction) + Send + Sync>,
    /// The menu bubbles were rearranged: their new order, left to right.
    pub on_reorder: Box<dyn Fn(Vec<usize>) + Send + Sync>,
    /// Her status bubble was clicked.
    pub on_status: Box<dyn Fn(Status, bool) + Send + Sync>,
    /// She was clicked while frantic about something due.
    pub on_frantic: Box<dyn Fn() + Send + Sync>,
    pub on_update_shown: Box<dyn Fn(String) + Send + Sync>,
    /// Files dropped on her: their paths.
    pub on_files: Box<dyn Fn(Vec<String>) + Send + Sync>,
}

/// A bubble you added. Its picture, in Luna's line style: the program's own icon (apps),
/// a website's own icon (`picture`, PNG), else `icon`.
#[derive(Clone, Debug, Default)]
pub struct ShortcutBubble {
    pub icon: Icon,
    pub widget: Option<crate::config::Shortcut>,
    pub exe: Option<std::path::PathBuf>,
    pub picture: Option<std::path::PathBuf>,
}
