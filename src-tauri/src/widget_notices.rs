//! Optional desktop notices for installed widgets. A local producer supplies data,
//! never code. Luna does not run producers, know their domains, or write their files.
use serde::Deserialize;
use std::collections::HashSet;

const MAX_EVENTS: usize = 24;
const MAX_AGE_MS: i64 = 30_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    notices: Vec<Notice>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Notice {
    id: String,
    issued_at: i64,
    text: String,
    animation: Option<String>,
}

/// Whether notices are in the form Luna reads (a background page's, before they're saved).
pub fn well_formed(raw: &[u8]) -> bool {
    serde_json::from_slice::<Snapshot>(raw).is_ok_and(|s| s.version == 1 && s.notices.len() <= MAX_EVENTS
        && s.notices.iter().all(|n| crate::kinds::valid_id(&n.id) && !n.text.trim().is_empty() && n.text.chars().count() <= 120
            && !n.text.chars().any(char::is_control) && n.animation.as_deref().is_none_or(crate::kinds::valid_id)))
}

struct Inbox {
    after: i64,
    seen: HashSet<(String, i64)>,
}

impl Inbox {
    fn new(after: i64) -> Self { Self { after, seen: HashSet::new() } }

    fn read(&mut self, raw: &[u8], now: i64) -> Vec<Notice> {
        let Ok(snapshot) = serde_json::from_slice::<Snapshot>(raw) else { return vec![]; };
        if snapshot.version != 1 || snapshot.notices.len() > MAX_EVENTS { return vec![]; }
        if now.saturating_add(1_000) < self.after {
            *self = Self::new(now);
            return vec![];
        }
        let oldest = now.saturating_sub(MAX_AGE_MS).max(self.after);
        self.seen.retain(|(_, t)| *t >= oldest);
        let mut notices = snapshot.notices;
        notices.sort_by_key(|n| n.issued_at);
        notices.retain(|n| {
            n.issued_at > oldest && n.issued_at <= now
                && crate::kinds::valid_id(&n.id)
                && !n.text.trim().is_empty() && n.text.chars().count() <= 120
                && !n.text.chars().any(char::is_control)
                && n.animation.as_deref().is_none_or(crate::kinds::valid_id)
                && self.seen.insert((n.id.clone(), n.issued_at))
        });
        notices
    }
}

#[cfg(windows)]
pub fn start(app: &tauri::AppHandle) {
    use std::{collections::{HashMap, VecDeque}, io::Read, time::{Duration, Instant}};
    use tauri::Manager;
    let app = app.clone();
    // Even if the file already exists, notices from before startup are never replayed.
    let started = chrono::Utc::now().timestamp_millis();
    std::thread::spawn(move || {
        let mut sources: HashMap<(String, String), (Inbox, u64)> = HashMap::new();
        let mut initial = true;
        let mut queue = VecDeque::<((String, String), Notice)>::new();
        let mut next = Instant::now();
        let mut active = HashSet::new();
        let mut known = None::<(Vec<crate::config::Shortcut>, Instant)>;
        loop {
            let now = chrono::Utc::now().timestamp_millis();
            let shortcuts = app.try_state::<crate::SharedAgent>().and_then(|g| g.inner.lock().ok().map(|g| g.cfg.shortcuts.clone())).unwrap_or_default();
            // (whether a widget may leave notices is in its files: read again now and then)
            if known.as_ref().is_none_or(|(of, at)| *of != shortcuts || at.elapsed() >= Duration::from_secs(20)) {
                active = shortcuts.iter().filter(|s| crate::kinds::find(&s.kind).is_some_and(|k| k.desktop_notices))
                    .map(|s| (s.kind.clone(), s.target.clone())).collect::<HashSet<_>>();
                known = Some((shortcuts, Instant::now()));
            }
            sources.retain(|key, _| active.contains(key));
            for key in &active {
                sources.entry(key.clone()).or_insert_with(|| (Inbox::new(if initial { started } else { now }), 0));
            }
            queue.retain(|(key, n)| active.contains(key) && (0..=MAX_AGE_MS).contains(&now.saturating_sub(n.issued_at)));
            if let Some(dir) = crate::config::config_dir().filter(|_| !active.is_empty()).and_then(|root| {
                let root = root.canonicalize().ok()?;
                let dir = root.join("widget-notices");
                (dir.canonicalize().ok()? == dir).then_some(dir)
            }) {
                for key in &active {
                    let Some(name) = crate::kinds::identity_key(&key.0, &key.1).ok() else { continue; };
                    let Some((inbox, stamp)) = sources.get_mut(key) else { continue; };
                    let path = dir.join(format!("{name}.json"));
                    let s = crate::kinds::stamp(&path);
                    if s == 0 || s == *stamp { continue; }
                    const LIMIT: u64 = 16 * 1024;
                    if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= LIMIT)
                        || path.canonicalize().ok().as_ref() != Some(&path) { continue; }
                    let Ok(file) = std::fs::File::open(&path) else { continue; };
                    let mut bytes = Vec::new();
                    if file.take(LIMIT + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > LIMIT { continue; }
                    *stamp = s;
                    for n in inbox.read(&bytes, chrono::Utc::now().timestamp_millis()) {
                        if queue.len() < 12 { queue.push_back((key.clone(), n)); }
                    }
                }
            }
            initial = false;
            if Instant::now() >= next {
                if let Some(cat) = crate::native_cat(&app) {
                    if let Some((source, notice)) = queue.pop_front() {
                        let clip = notice.animation.as_deref().and_then(|name| crate::kind_animation::load(&crate::kinds::dir(), &source.0, name));
                        let shown = clip.as_ref().map_or(Duration::ZERO, |c| c.duration()) + Duration::from_millis(4600);
                        cat.say_widget_notice(notice.text, Duration::from_millis(4400), clip, source);
                        next = Instant::now() + shown;
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg(test)]
#[test]
fn only_well_formed_notices_are_saved() {
    assert!(well_formed(br#"{"version":1,"notices":[{"id":"goal-1","issuedAt":1,"text":"Goal!","animation":"sample-kick"}]}"#));
    assert!(well_formed(br#"{"version":1,"notices":[]}"#));
    assert!(!well_formed(br#"{"version":1,"notices":[{"id":"Goal","issuedAt":1,"text":"x"}]}"#));
    assert!(!well_formed(br#"{"version":1,"notices":[{"id":"g","issuedAt":1,"text":"x","extra":1}]}"#));
    assert!(!well_formed(br#"{"version":2,"notices":[]}"#));
}

#[cfg(test)]
#[test]
fn notices_ignore_old_future_duplicate_and_invalid_data() {
    let mut inbox = Inbox::new(100_000);
    let raw = br#"{"version":1,"notices":[{"id":"old","issuedAt":100000,"text":"Old"},{"id":"new","issuedAt":100001,"text":"New","animation":"blink"},{"id":"future","issuedAt":100050,"text":"Future"},{"id":"bad","issuedAt":100001,"text":"Bad","animation":"../outside"}]}"#;
    let fresh = inbox.read(raw, 100_010);
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].text, "New");
    assert_eq!(fresh[0].animation.as_deref(), Some("blink"));
    assert!(inbox.read(raw, 100_011).is_empty());
    assert!(inbox.read(raw, 140_000).is_empty());
}
