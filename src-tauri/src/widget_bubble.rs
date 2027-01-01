//! Messages widgets put over Luna's head ("Due", "2 goals"), with `luna.bubble` in the kit.
//! The widget says what and when; Luna draws it, and keeps it while the widget is closed.
//!
//! - A widget needs `"bubble": true` in its kind.json, and reaches only its own messages:
//!   Luna works out whose page is asking.
//! - One shows at a time: the newest whose widget isn't open. Requests for your OK, replies
//!   and Luna's working dots come first (see `Brain::status`).
//! - They go when the widget is archived, deleted or turned off (it has a background page
//!   that isn't allowed to run, so nothing could take a stale message away), and aren't kept through a restart (a background page sets them again).
//!
//! Luna's own "Due", for a checklist whose widget doesn't mind its times itself, is one of
//! these too (see reminders.rs).

use crate::agent::{lock, SharedAgent};
use crate::config::Config;
use crate::{kinds, native_cat};
use serde::Deserialize;
use serde_json::Value;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Window};

/// The bubble (its kind and target) a message is from.
type Source = (String, String);

const TEXT_MAX: usize = 24;
const DETAIL_MAX: usize = 120;
/// How many messages one widget may have at once.
const PER_WIDGET: usize = 3;
const LONGEST: u64 = 24 * 60 * 60;
/// A page may change its messages this often: more would only flicker.
const CHANGES: (usize, Duration) = (20, Duration::from_secs(10));
/// Luna's own message about a list (a widget's ids can't begin like this).
const DUE: &str = "luna-due";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Clear {
    /// Only when the widget clears it.
    Widget,
    /// When its widget opens.
    Open,
    After(u64),
}

#[derive(Clone, Debug, PartialEq)]
struct Message {
    id: String,
    text: String,
    /// Said in place of `text` with the pointer on it.
    detail: String,
    stay: bool,
    clear: Clear,
}

/// What Luna's window draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// This message's own number, so a click on it can't open another widget.
    pub serial: u64,
    pub text: String,
    pub detail: String,
    /// Stays with the pointer on Luna (otherwise it makes way until the pointer leaves).
    pub stay: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asked {
    id: String,
    text: String,
    #[serde(default)]
    detail: String,
    #[serde(default = "yes")]
    stay_on_hover: bool,
    #[serde(default)]
    clear: Value,
}
fn yes() -> bool { true }

/// Plain words on one line, `max` characters at most.
fn plain(what: &str, text: &str, max: usize) -> Result<String, String> {
    let text = text.trim();
    if text.chars().any(|c| c.is_control() || crate::titles::invisible(c)) {
        return Err(format!("A message's {what} is one line of plain text."));
    }
    if text.chars().count() > max {
        return Err(format!("A message's {what} can be at most {max} characters."));
    }
    Ok(text.to_string())
}

fn message(asked: Value) -> Result<Message, String> {
    let a: Asked = serde_json::from_value(asked).map_err(|e| format!("That message isn't in the expected form: {e}"))?;
    if !kinds::valid_id(&a.id) || a.id.starts_with("luna-") {
        return Err("A message's id is lowercase letters, digits and dashes, and can't begin with \"luna-\".".into());
    }
    let text = plain("text", &a.text, TEXT_MAX)?;
    if text.is_empty() { return Err("A message needs some text.".into()); }
    let clear = match &a.clear {
        Value::Null => Clear::Widget,
        Value::String(s) if s == "widget" => Clear::Widget,
        Value::String(s) if s == "open" => Clear::Open,
        Value::Object(o) => o.get("after").and_then(Value::as_u64).filter(|s| (1..=LONGEST).contains(s)).map(Clear::After)
            .ok_or_else(|| format!("`clear: {{ after }}` is a whole number of seconds, 1 to {LONGEST}."))?,
        _ => return Err("`clear` is \"widget\", \"open\" or { after: seconds }.".into()),
    };
    Ok(Message { id: a.id, text, detail: plain("detail", &a.detail, DETAIL_MAX)?, stay: a.stay_on_hover, clear })
}

struct Held {
    serial: u64,
    source: Source,
    message: Message,
    until: Option<Instant>,
}

struct Board {
    held: Vec<Held>,
    /// The widget on screen now: its messages wait until it's put away.
    open: Option<Source>,
    changes: Vec<(Source, Instant)>,
    next: u64,
}

impl Board {
    const fn new() -> Board {
        Board { held: Vec::new(), open: None, changes: Vec::new(), next: 1 }
    }

    /// Too many changes at once from one widget?
    fn hurried(&mut self, source: &Source, now: Instant) -> bool {
        self.changes.retain(|(_, at)| now.duration_since(*at) < CHANGES.1);
        if self.changes.iter().filter(|(s, _)| s == source).count() >= CHANGES.0 { return true; }
        self.changes.push((source.clone(), now));
        false
    }

    fn set(&mut self, source: &Source, message: Message, now: Instant) -> Result<(), String> {
        if message.clear == Clear::Open && self.open.as_ref() == Some(source) {
            self.clear(source, Some(&message.id)); // (it's open already)
            return Ok(());
        }
        let until = match message.clear { Clear::After(s) => Some(now + Duration::from_secs(s)), _ => None };
        if let Some(h) = self.held.iter_mut().find(|h| h.source == *source && h.message.id == message.id) {
            (h.message, h.until) = (message, until);
            return Ok(());
        }
        if self.held.iter().filter(|h| h.source == *source && h.message.id != DUE).count() >= PER_WIDGET {
            return Err(format!("A widget can have {PER_WIDGET} messages at once. Clear one first."));
        }
        self.held.push(Held { serial: self.next, source: source.clone(), message, until });
        self.next += 1;
        Ok(())
    }

    /// Clear one of a widget's own messages, or (None) all of them. Never Luna's own.
    fn clear(&mut self, source: &Source, id: Option<&str>) {
        self.held.retain(|h| h.source != *source || h.message.id == DUE || id.is_some_and(|id| id != h.message.id));
    }

    fn open(&mut self, source: Option<Source>) {
        if let Some(s) = &source {
            self.held.retain(|h| h.source != *s || h.message.clear != Clear::Open);
        }
        self.open = source;
    }

    /// Only these bubbles are on Luna (`own`: and may still have messages of their own).
    fn keep(&mut self, active: &[(Source, bool)]) {
        self.held.retain(|h| active.iter().any(|(s, own)| *s == h.source && (*own || h.message.id == DUE)));
    }

    /// Luna's own "Due": about this list, or (None) nothing.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn due(&mut self, due: Option<(Source, String)>, now: Instant) {
        self.held.retain(|h| h.message.id != DUE || due.as_ref().is_some_and(|(s, _)| *s == h.source));
        if let Some((source, detail)) = due {
            let _ = self.set(&source, Message { id: DUE.into(), text: "Due".into(), detail, stay: true, clear: Clear::Widget }, now);
        }
    }

    fn expire(&mut self, now: Instant) {
        self.held.retain(|h| h.until.is_none_or(|t| t > now));
    }

    fn next_expiry(&self) -> Option<Instant> {
        self.held.iter().filter_map(|h| h.until).min()
    }

    fn top(&self) -> Option<Shown> {
        self.held.iter().filter(|h| self.open.as_ref() != Some(&h.source)).max_by_key(|h| h.serial).map(|h| Shown {
            serial: h.serial,
            text: h.message.text.clone(),
            detail: if h.message.detail.is_empty() { h.message.text.clone() } else { h.message.detail.clone() },
            stay: h.message.stay,
        })
    }
}

static BOARD: Mutex<Board> = Mutex::new(Board::new());
static CHANGED: Condvar = Condvar::new();

fn board() -> MutexGuard<'static, Board> {
    BOARD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Change the board and show what's on top now. (One at a time, so an older look at it can't
/// be shown over a newer one. Luna's window only takes a copy: it never waits for this.)
fn change<R>(app: &AppHandle, f: impl FnOnce(&mut Board) -> R) -> R {
    static SHOWING: Mutex<()> = Mutex::new(());
    let _one = SHOWING.lock().unwrap_or_else(|e| e.into_inner());
    let (result, top) = {
        let mut b = board();
        (f(&mut b), b.top())
    };
    CHANGED.notify_all();
    #[cfg(windows)]
    if let Some(n) = native_cat(app) { n.set_message(top); }
    #[cfg(not(windows))]
    let _ = (native_cat(app), top);
    result
}

/// Takes messages away when their time is up.
pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        {
            let b = board();
            let wait = b.next_expiry().map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(Instant::now()));
            if !wait.is_zero() {
                drop(CHANGED.wait_timeout(b, wait));
                continue;
            }
        }
        change(&app, |b| b.expire(Instant::now()));
    });
}

/// Whether a widget may have messages: it asks to, and isn't turned off.
fn may_speak(cfg: &Config, id: &str) -> bool {
    kinds::find(id).is_some_and(|k| k.bubble && (kinds::background_page(&k).is_none() || cfg.widget_background.contains(&k.id)))
}

/// Luna's bubbles, or what they may do, changed: messages from any that's gone go too.
pub(crate) fn sync(app: &AppHandle, cfg: &Config) {
    let active: Vec<_> = cfg.shortcuts.iter().filter(|s| !s.kind.is_empty())
        .map(|s| ((s.kind.clone(), s.target.clone()), may_speak(cfg, &s.kind))).collect();
    change(app, |b| b.keep(&active));
}

/// Luna minds this list herself, and something on it is due (None: nothing is).
#[cfg(windows)]
pub(crate) fn set_due(app: &AppHandle, due: Option<(Source, String)>) {
    change(app, |b| b.due(due, Instant::now()));
}

/// No widget is on screen (Luna put the panel away).
pub(crate) fn put_away(app: &AppHandle) {
    change(app, |b| b.open(None));
}

/// A message was clicked: its widget opens.
#[cfg(windows)]
pub(crate) fn open(app: &AppHandle, serial: u64) {
    let Some(source) = board().held.iter().find(|h| h.serial == serial).map(|h| h.source.clone()) else { return };
    let index = lock(&app.state::<SharedAgent>().inner).cfg.shortcuts.iter()
        .position(|s| s.kind == source.0 && s.target == source.1);
    if let Some(i) = index { let _ = crate::open_bubble(app, &format!("widget:{i}")); }
}

/// A widget's page (open, or its background page) setting or clearing its own message.
#[tauri::command]
pub(crate) async fn widget_bubble(window: Window, app: AppHandle, kind: String, target: String, op: String,
    message: Option<Value>, id: Option<String>) -> Result<(), String> {
    crate::background::check_shared_access(&window, &app, &kind, &target)?;
    crate::widget_host::may_leave_things(&kind)?;
    let cfg = lock(&app.state::<SharedAgent>().inner).cfg.clone();
    if !cfg.shortcuts.iter().any(|s| s.kind == kind && s.target == target) { return Err("That bubble was removed.".into()); }
    if !may_speak(&cfg, &kind) {
        return Err("This widget can't show messages: it needs `bubble` in kind.json, and its background page allowed.".into());
    }
    let source = (kind, target);
    let asked = match op.as_str() {
        "set" => Some(self::message(message.ok_or("What should it say?")?)?),
        "clear" => None,
        _ => return Err("Unknown message request.".into()),
    };
    let now = Instant::now();
    change(&app, |b| {
        if b.hurried(&source, now) { return Err("Too many message changes. Try again in a moment.".to_string()); }
        match asked {
            Some(m) => b.set(&source, m, now),
            None => { b.clear(&source, id.as_deref()); Ok(()) }
        }
    })
}

/// Which widget's page you're looking at (None: none), said by Luna's panel.
#[tauri::command]
pub(crate) async fn widget_opened(app: AppHandle, kind: Option<String>, target: Option<String>) {
    change(&app, |b| b.open(kind.zip(target)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn from(name: &str) -> Source { (name.into(), format!("{name}.md")) }
    fn ask(v: Value) -> Message { message(v).unwrap() }
    fn top(b: &Board) -> Option<String> { b.top().map(|s| s.text) }

    #[test]
    fn messages_are_short_plain_text() {
        let m = ask(json!({ "id": "due", "text": " Due ", "detail": "Renew passport", "clear": { "after": 60 } }));
        assert_eq!((m.text.as_str(), m.stay, m.clear), ("Due", true, Clear::After(60)));
        assert_eq!(ask(json!({ "id": "a", "text": "<b>Hi</b>" })).text, "<b>Hi</b>", "words, never markup");
        for bad in [json!({ "id": "due", "text": "" }), json!({ "id": "due", "text": "x".repeat(25) }), json!({ "id": "due", "text": "a\nb" }),
            json!({ "id": "due", "text": "a\u{202e}b" }), json!({ "id": "due", "text": "a", "detail": "x".repeat(121) }), json!({ "id": "Due", "text": "a" }),
            json!({ "id": "luna-due", "text": "a" }), json!({ "id": "a", "text": "a", "clear": { "after": 0 } }), json!({ "id": "a", "text": "a", "clear": "never" }), json!("a")] {
            assert!(message(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_widget_changes_only_its_own_and_the_newest_shows() {
        let (mut b, now, todo, goals) = (Board::new(), Instant::now(), from("todo"), from("goals"));
        b.set(&todo, ask(json!({ "id": "due", "text": "Due" })), now).unwrap();
        b.set(&goals, ask(json!({ "id": "due", "text": "Goal" })), now).unwrap();
        assert_eq!(top(&b).as_deref(), Some("Goal"));
        let serial = b.held[0].serial;
        b.set(&todo, ask(json!({ "id": "due", "text": "2 due" })), now).unwrap();
        assert_eq!((b.held.len(), b.held[0].serial, top(&b).as_deref()), (2, serial, Some("Goal")), "an update keeps its place");
        b.clear(&goals, None);
        assert_eq!(top(&b).as_deref(), Some("2 due"), "the other widget's stays");
        b.clear(&todo, Some("other"));
        assert!(b.top().is_some());
        for id in ["b", "c"] { b.set(&todo, ask(json!({ "id": id, "text": id })), now).unwrap(); }
        assert!(b.set(&todo, ask(json!({ "id": "d", "text": "d" })), now).is_err(), "three at once");
        assert!((0..20).all(|_| !b.hurried(&todo, now)) && b.hurried(&todo, now) && !b.hurried(&goals, now));
        assert!(!b.hurried(&todo, now + CHANGES.1));
    }

    #[test]
    fn a_message_waits_while_its_widget_is_open_and_goes_when_asked() {
        let (mut b, now, todo) = (Board::new(), Instant::now(), from("todo"));
        b.set(&todo, ask(json!({ "id": "due", "text": "Due" })), now).unwrap();
        b.open(Some(from("goals")));
        assert!(b.top().is_some(), "another widget being open changes nothing");
        b.open(Some(todo.clone()));
        assert!(b.top().is_none());
        b.open(None);
        assert_eq!(top(&b).as_deref(), Some("Due"), "still due: back once it's closed");
        b.set(&todo, ask(json!({ "id": "news", "text": "News", "clear": "open" })), now).unwrap();
        assert_eq!(top(&b).as_deref(), Some("News"));
        b.open(Some(todo.clone()));
        b.set(&todo, ask(json!({ "id": "news", "text": "News", "clear": "open" })), now).unwrap();
        b.open(None);
        assert_eq!(top(&b).as_deref(), Some("Due"), "seen, so gone");
        b.set(&todo, ask(json!({ "id": "soon", "text": "Soon", "clear": { "after": 5 } })), now).unwrap();
        b.expire(now + Duration::from_secs(4));
        assert_eq!(top(&b).as_deref(), Some("Soon"));
        assert_eq!(b.next_expiry(), Some(now + Duration::from_secs(5)));
        b.expire(now + Duration::from_secs(5));
        assert_eq!(top(&b).as_deref(), Some("Due"));
    }

    #[test]
    fn messages_go_with_their_widget_and_lunas_own_due_is_out_of_reach() {
        let (mut b, now, todo, old) = (Board::new(), Instant::now(), from("todo"), from("old"));
        b.set(&todo, ask(json!({ "id": "due", "text": "Mine" })), now).unwrap();
        b.due(Some((old.clone(), "Call Sam was due at 5pm".into())), now);
        assert_eq!(b.top().map(|s| (s.text, s.detail)), Some(("Due".into(), "Call Sam was due at 5pm".into())));
        b.clear(&old, None);
        b.keep(&[(todo.clone(), true), (old.clone(), false)]);
        assert_eq!(b.held.len(), 2, "an older checklist can't clear Luna's, nor needs `bubble`");
        b.keep(&[(todo.clone(), false), (old.clone(), false)]);
        assert_eq!(b.held.len(), 1, "an update that no longer asks loses its own");
        b.due(None, now);
        assert!(b.held.is_empty(), "done: gone");
        b.set(&todo, ask(json!({ "id": "due", "text": "Mine" })), now).unwrap();
        b.keep(&[(old, false)]);
        assert!(b.held.is_empty(), "archived or deleted");
    }
}
