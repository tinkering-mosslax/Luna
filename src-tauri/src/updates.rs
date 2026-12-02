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
