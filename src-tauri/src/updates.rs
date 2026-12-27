//! "A new version is out": once in a while Luna looks at her GitHub Releases and, when a
//! newer one is there, says so once and shows it in Settings. Nothing is downloaded or
//! installed by itself, and nothing about you is sent (a plain request for the latest).

use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;

/// Where her releases are published.
const LATEST: &str = "https://api.github.com/repos/tinkering-mosslax/Luna/releases/latest";
/// Not right at sign-in (the network may not be up yet), then once a day.
const FIRST_LOOK: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// The version running now.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    /// The release's page (its notes and the zip).
    pub url: String,
}

/// A notice can wait behind panels or chat activity without counting as announced.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(crate) struct Notice {
    pending: Option<String>,
    since: Option<std::time::Instant>,
    /// The pointer is holding it at full strength (no repaint needed meanwhile).
    held: bool,
    /// Its fade began; it finishes even if the pointer arrives during it.
    fading: bool,
}

#[cfg(any(windows, test))]
impl Notice {
    pub(crate) const HOLD: Duration = Duration::from_secs(8);
    pub(crate) const FADE: Duration = Duration::from_millis(220);

    pub(crate) fn queue(&mut self, version: String) {
        self.pending = Some(version);
        self.dismiss();
    }

    /// `held`: the pointer is on the notice (or pressing it). It stays until let go,
    /// rather than fading out from under a click.
    pub(crate) fn advance(&mut self, now: std::time::Instant, clear: bool, held: bool) -> Option<Duration> {
        // Hold first, so a long gap between frames can't expire a notice under the pointer.
        if clear && held && !self.fading && self.since.is_some_and(|t| now - t > Self::HOLD) {
            self.since = Some(now - Self::HOLD);
        }
        if !clear || self.since.is_some_and(|t| now - t >= Self::HOLD + Self::FADE) {
            self.dismiss();
        }
        if !clear {
            return None;
        }
        if self.pending.is_some() && self.since.is_none() {
            self.since = Some(now);
        }
        if !held && self.since.is_some_and(|t| now - t >= Self::HOLD) {
            self.fading = true;
        }
        self.held = held && !self.fading;
        self.since.map(|t| now - t)
    }

    /// Called only after a visible paint (or a click on the visible notice).
    pub(crate) fn acknowledge(&mut self) -> Option<String> {
        if self.since.is_some() { self.pending.take() } else { None }
    }

    pub(crate) fn dismiss(&mut self) {
        self.since = None;
        self.held = false;
        self.fading = false;
    }

    pub(crate) fn animating(&self, now: std::time::Instant) -> bool {
        self.since.is_some_and(|t| now - t < Self::FADE || (now - t >= Self::HOLD && !self.held))
    }
}

#[cfg(test)]
#[test]
fn notice_waits_for_a_clear_frame_and_is_acknowledged_only_once() {
    use std::time::Instant;
    let mut notice = Notice::default();
    let now = Instant::now();
    notice.queue("1.2.3".into());
    assert_eq!(notice.advance(now, false, false), None);
    assert_eq!(notice.acknowledge(), None);
    let later = now + Duration::from_secs(60);
    assert_eq!(notice.advance(later, true, false), Some(Duration::ZERO));
    // Higher-priority work interrupts the entrance before a visible frame.
    assert_eq!(notice.advance(later + Duration::from_millis(50), false, false), None);
    assert_eq!(notice.acknowledge(), None);
    let clear = later + Duration::from_secs(10);
    assert_eq!(notice.advance(clear, true, false), Some(Duration::ZERO));
    assert!(notice.animating(clear));
    assert_eq!(notice.acknowledge().as_deref(), Some("1.2.3"));
    assert_eq!(notice.acknowledge(), None);
    assert!(notice.advance(clear + Duration::from_secs(1), true, false).is_some());
    assert_eq!(notice.advance(clear + Notice::HOLD + Notice::FADE, true, false), None);
    notice.dismiss();
    assert_eq!(notice.advance(clear + Duration::from_secs(20), true, false), None);
}

#[cfg(test)]
#[test]
fn a_hovered_update_notice_waits_for_the_pointer_but_a_started_fade_finishes() {
    use std::time::Instant;
    let start = Instant::now();
    let mut notice = Notice::default();
    notice.queue("1.2.3".into());
    assert_eq!(notice.advance(start, true, false), Some(Duration::ZERO));
    assert_eq!(notice.acknowledge().as_deref(), Some("1.2.3"));
    // Held past its time: it stays at full strength without repainting.
    let late = start + Notice::HOLD + Duration::from_secs(30);
    assert_eq!(notice.advance(late, true, true), Some(Notice::HOLD));
    assert!(!notice.animating(late));
    // Let go: the fade starts from there, and the pointer coming back doesn't undo it.
    let fade = late + Duration::from_millis(100);
    assert_eq!(notice.advance(late, true, false), Some(Notice::HOLD));
    assert_eq!(notice.advance(fade, true, true), Some(Notice::HOLD + Duration::from_millis(100)));
    assert!(notice.animating(fade));
    assert_eq!(notice.advance(late + Notice::FADE, true, true), None);
}

/// The newer release found last, if any.
static NEWER: Mutex<Option<Release>> = Mutex::new(None);

pub fn newer() -> Option<Release> {
    NEWER.lock().ok().and_then(|g| g.clone())
}

/// "v1.2.3" / "1.2" → [1, 2, 3] / [1, 2, 0]; anything that isn't a version → None.
fn parse(v: &str) -> Option<[u64; 3]> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    // "1.2.3-beta" and "1.2.3+build" compare as 1.2.3
    let core = v.split(['-', '+']).next()?;
    let mut out = [0; 3];
    let mut parts = core.split('.');
    for slot in &mut out {
        match parts.next() {
            Some(p) => *slot = p.parse().ok()?,
            None => break,
        }
    }
    if parts.next().is_some() {
        return None;
    }
    Some(out)
}

/// Is `latest` a newer version than `current`?
pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse(latest), parse(current)), (Some(l), Some(c)) if l > c)
}

/// The latest published release (drafts and pre-releases aren't "latest" on GitHub).
fn fetch() -> Option<Release> {
    let agent = ureq::AgentBuilder::new().try_proxy_from_env(true).timeout(Duration::from_secs(10)).user_agent("Luna").build();
    let r = agent
        .get(LATEST)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| crate::util::log(&format!("update check: {e}")))
        .ok()?;
    let v: serde_json::Value = serde_json::from_reader(std::io::Read::take(r.into_reader(), 1_000_000)).ok()?;
    let tag = v["tag_name"].as_str()?;
    Some(Release { version: tag.trim_start_matches(['v', 'V']).to_string(), url: v["html_url"].as_str()?.to_string() })
}

/// Look now and then; `found` hears about each newer release (once per version).
pub fn start(found: impl Fn(&Release) + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_LOOK);
        loop {
            if let Some(r) = fetch().filter(|r| is_newer(&r.version, CURRENT)) {
                let fresh = newer().as_ref() != Some(&r);
                if let Ok(mut g) = NEWER.lock() {
                    *g = Some(r.clone());
                }
                if fresh {
                    found(&r);
                }
            }
            std::thread::sleep(EVERY);
        }
    });
}
