//! The song YouTube Music last showed, kept in Luna's profile. Its website takes seconds to load
//! after Luna starts; its widget shows this at once, paused, until the website says what it has.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a website that is up may take to bring its song back. Then what it says counts.
pub(crate) const COMES_BACK: Duration = Duration::from_secs(20);
/// The position is written this often while it plays; another song, or a pause, at once.
const WRITE_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Song {
    media: Value,
    /// When the website said so (ms). Its widget can tell from this that it's an old report.
    at: u64,
}

/// What happened with one website since Luna started.
#[derive(Default)]
struct Since {
    /// The website itself counts now; the kept song is only for the next start.
    settled: bool,
    /// What it last said while its song wasn't back yet, and since when it has been talking.
    said: Option<Value>,
    talking: Option<Instant>,
    /// You pressed Play on the kept song: it plays once the website has it.
    play: bool,
    written: Option<Instant>,
}

#[derive(Default)]
struct Memory {
    songs: BTreeMap<String, Song>,
    since: BTreeMap<String, Since>,
}

/// What to do with a report from the website.
#[derive(Debug, PartialEq)]
pub(crate) struct Heard {
    pub(crate) show: Value,
    /// Press Play there now, as you did before it was ready.
    pub(crate) play: bool,
    /// The first report without its song: look again after `COMES_BACK`.
    pub(crate) first: bool,
}

fn title(state: &Value) -> &str { state["media"]["title"].as_str().unwrap_or("") }

/// Only what the widget shows of a song, and never more than that from a website.
fn song(state: &Value, now: u64) -> Option<Song> {
    let m = &state["media"];
    if title(state).is_empty() || m["timingPending"] == true { return None; }
    let text = |key: &str| m[key].as_str().unwrap_or("").chars().take(300).collect::<String>();
    let number = |key: &str, or: f64| m[key].as_f64().filter(|n| n.is_finite() && *n >= 0.0).unwrap_or(or);
    let art = m["art"].as_str().filter(|a| a.starts_with("https://") && a.len() <= 2048).unwrap_or("");
    Some(Song { at: now, media: json!({
        "title": text("title"), "artist": text("artist"), "album": text("album"), "art": art,
        "t": number("t", 0.0), "dur": number("dur", 0.0), "volume": number("volume", 1.0).min(1.0),
        "rate": 1, "playing": false, "advancing": false, "canPrev": false, "canNext": false,
    }) })
}

impl Memory {
    /// `state` with the kept song in it (None: nothing kept, or the website counts by now).
    fn kept(&self, label: &str, mut state: Value) -> Option<Value> {
        let song = self.songs.get(label)?;
        let since = self.since.get(label);
        if since.is_some_and(|s| s.settled) { return None; }
        state["media"] = song.media.clone();
        state["media"]["playing"] = json!(since.is_some_and(|s| s.play));
        state["sampledAt"] = json!(song.at);
        Some(state)
    }

    fn before(&self, label: &str) -> Option<Value> {
        let said = self.since.get(label).and_then(|s| s.said.clone());
        self.kept(label, said.unwrap_or_else(|| json!({ "site": "music.youtube.com", "signIn": null, "signedIn": false })))
    }

    /// Also says whether the songs have to be written.
    fn heard(&mut self, label: &str, mut state: Value, now: u64) -> (Heard, bool) {
        let old = self.songs.get(label).map(|s| s.media.clone());
        let since = self.since.entry(label.to_owned()).or_default();
        let same = old.as_ref().is_some_and(|m| m["title"] == state["media"]["title"]);
        let mut play = false;
        if !since.settled {
            let back = !title(&state).is_empty() && !(same && state["media"]["timingPending"] == true);
            // (signed out, with nothing to play: that song was the account's)
            let left = state["signIn"] == true && title(&state).is_empty();
            if old.is_some() && !back && !left {
                since.said = Some(state.clone());
                let first = since.talking.is_none();
                since.talking.get_or_insert_with(Instant::now);
                let show = self.kept(label, state).unwrap_or_default();
                return (Heard { show, play: false, first }, false);
            }
            since.settled = true;
            since.said = None;
            play = std::mem::take(&mut since.play) && back && same && state["media"]["playing"] != true;
            if left && self.songs.remove(label).is_some() {
                return (Heard { show: state, play: false, first: false }, true);
            }
        }
        let mut write = false;
        if let Some(song) = song(&state, now) {
            let paused = state["media"]["playing"] != true;
            let moved = old.as_ref().is_none_or(|m| m["t"] != song.media["t"] || m["volume"] != song.media["volume"]);
            write = !same || moved && (paused || since.written.is_none_or(|t| t.elapsed() >= WRITE_EVERY));
            if write { since.written = Some(Instant::now()); }
            self.songs.insert(label.to_owned(), song);
        }
        // (the button you pressed stays pressed; the website says how it went a moment later)
        if play { state["media"]["playing"] = json!(true); }
        (Heard { show: state, play, first: false }, write)
    }

    /// Play or Pause, pressed on the kept song.
    fn press(&mut self, label: &str, play: bool) -> bool {
        if self.before(label).is_none() { return false; }
        self.since.entry(label.to_owned()).or_default().play = play;
        true
    }

    /// A while later: if its song still isn't back, say what is so. None: it's fine.
    fn give_up(&mut self, label: &str, waited: Duration) -> Option<Value> {
        let since = self.since.get_mut(label).filter(|s| !s.settled)?;
        let pressed = std::mem::take(&mut since.play);
        if since.talking.is_some_and(|t| t.elapsed() >= waited) {
            since.settled = true;
            return since.said.take();
        }
        if pressed { self.before(label) } else { None }
    }
}

static MEMORY: Mutex<Option<Memory>> = Mutex::new(None);

fn file() -> Option<std::path::PathBuf> { Some(crate::config::config_dir()?.join("last-song.json")) }

fn with<T>(act: impl FnOnce(&mut Memory) -> T) -> T {
    let mut memory: MutexGuard<Option<Memory>> = MEMORY.lock().unwrap_or_else(|e| e.into_inner());
    act(memory.get_or_insert_with(|| {
        let songs = file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok());
        Memory { songs: songs.unwrap_or_default(), since: BTreeMap::new() }
    }))
}

/// Written on a thread of its own: reports arrive on the main thread.
fn write() {
    std::thread::spawn(|| {
        static WRITING: Mutex<()> = Mutex::new(());
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let Some((file, bytes)) = file().zip(with(|m| serde_json::to_vec(&m.songs).ok())) else { return };
        if let Err(e) = crate::util::write_atomic(&file, &bytes) {
            crate::util::log(&format!("The last song wasn't kept: {e}"));
        }
    });
}

/// What its widget can show before the website counts.
pub(crate) fn before(label: &str) -> Option<Value> { with(|m| m.before(label)) }

pub(crate) fn heard(label: &str, state: Value) -> Heard {
    let (heard, changed) = with(|m| m.heard(label, state, crate::util::now_ms()));
    if changed { write(); }
    heard
}

pub(crate) fn press(label: &str, play: bool) -> bool { with(|m| m.press(label, play)) }

pub(crate) fn give_up(label: &str) -> Option<Value> { with(|m| m.give_up(label, COMES_BACK)) }

/// Signed out, or its bubble is gone: nothing of it stays.
pub(crate) fn keep_only(wanted: impl Fn(&str) -> bool) {
    let changed = with(|m| {
        let had = m.songs.len();
        m.songs.retain(|label, _| wanted(label));
        m.since.retain(|label, _| wanted(label));
        m.songs.len() != had
    });
    if changed { write(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "web-1";
    fn plays(title: &str, t: f64) -> Value {
        json!({ "site": "music.youtube.com", "signIn": false, "signedIn": true, "sampledAt": 5, "found": { "q": "private" },
            "media": { "title": title, "artist": "Band", "art": "https://lh3.googleusercontent.com/a", "playing": false, "t": t, "dur": 200.0, "volume": 0.4, "canNext": true } })
    }
    fn loading() -> Value { json!({ "site": "music.youtube.com", "signIn": null, "media": null }) }
    /// As after a restart: only what was written is left.
    fn restarted(songs: &BTreeMap<String, Song>) -> Memory {
        Memory { songs: serde_json::from_slice(&serde_json::to_vec(songs).unwrap()).unwrap(), since: BTreeMap::new() }
    }
    fn kept() -> Memory {
        let mut m = Memory::default();
        assert!(m.before(W).is_none());
        assert!(m.heard(W, plays("Song", 42.0), 1000).1, "a new song is written at once");
        restarted(&m.songs)
    }

    #[test]
    fn the_last_song_is_there_before_the_website_and_until_it_has_its_own() {
        let mut m = kept();
        let first = m.before(W).unwrap();
        assert_eq!((title(&first), &first["media"]["t"], &first["media"]["playing"], &first["sampledAt"]), ("Song", &json!(42.0), &json!(false), &json!(1000)));
        assert!(first["signIn"].is_null() && first.get("found").is_none(), "only the song is kept, never an account or a search");
        // the page loads: no "Nothing playing" in between, but what it knows already goes through
        let (heard, write) = m.heard(W, json!({ "site": "music.youtube.com", "signIn": false, "media": null }), 2000);
        assert!(heard.first && !write && title(&heard.show) == "Song" && heard.show["signIn"] == false);
        let mut pending = plays("Song", 0.0);
        pending["media"]["timingPending"] = json!(true);
        let (heard, _) = m.heard(W, pending, 2500);
        assert_eq!((heard.first, &heard.show["media"]["t"]), (false, &json!(42.0)), "no empty clock in between");
        let (heard, _) = m.heard(W, plays("Song", 43.0), 3000);
        assert_eq!((heard.show, heard.play), (plays("Song", 43.0), false));
        assert!(m.before(W).is_none());
        assert_eq!(m.heard(W, loading(), 4000).0.show, loading(), "from then on it's the website's word");
    }

    #[test]
    fn another_song_or_no_song_replaces_it() {
        let mut m = kept();
        assert_eq!(title(&m.heard(W, plays("Other", 0.0), 2000).0.show), "Other");
        let mut m = kept();
        m.heard(W, loading(), 2000);
        assert_eq!(m.give_up(W, COMES_BACK), None, "still coming");
        assert_eq!(m.give_up(W, Duration::ZERO), Some(loading()), "nothing came back: it says so");
        assert!(m.before(W).is_none());
        // signed out: the account's song goes
        let mut m = kept();
        let out = json!({ "site": "music.youtube.com", "signIn": true, "media": null });
        assert_eq!(m.heard(W, out.clone(), 2000), (Heard { show: out, play: false, first: false }, true));
        assert!(m.songs.is_empty());
    }

    #[test]
    fn play_pressed_early_plays_once_when_that_song_is_back() {
        let mut m = kept();
        assert!(m.press(W, true));
        assert_eq!(m.before(W).unwrap()["media"]["playing"], true, "the button stays pressed");
        assert_eq!(m.heard(W, loading(), 2000).0.show["media"]["playing"], true);
        let (heard, _) = m.heard(W, plays("Song", 42.0), 3000);
        assert!(heard.play && heard.show["media"]["playing"] == true);
        assert!(!m.heard(W, plays("Song", 42.0), 4000).0.play, "once");
        assert!(!m.press(W, true), "the website answers for itself now");

        let mut m = kept();
        m.press(W, true);
        m.press(W, false);
        assert!(!m.heard(W, plays("Song", 42.0), 3000).0.play, "you changed your mind");
        let mut m = kept();
        m.press(W, true);
        assert!(!m.heard(W, plays("Other", 0.0), 3000).0.play, "never a song you didn't choose");
        let mut m = kept();
        m.press(W, true);
        assert_eq!(m.give_up(W, COMES_BACK).unwrap()["media"]["playing"], false, "no website: the button comes back up");
    }

    #[test]
    fn it_is_written_now_and_then_and_holds_no_more_than_the_widget_shows() {
        let mut m = Memory::default();
        let playing = |title: &str, t: f64| { let mut s = plays(title, t); s["media"]["playing"] = json!(true); s };
        assert!(m.heard(W, playing("Song", 1.0), 1).1);
        assert!(!m.heard(W, playing("Song", 2.0), 2).1, "not every second");
        assert!(m.heard(W, plays("Song", 3.0), 3).1, "where you paused");
        assert!(!m.heard(W, plays("Song", 3.0), 4).1);
        assert!(m.heard(W, playing("Next", 0.0), 5).1);
        let odd = json!({ "media": { "title": "x".repeat(900), "art": "http://example.invalid/a", "t": -4, "volume": 9, "secret": "s" } });
        let song = song(&odd, 1).unwrap().media;
        assert_eq!((song["title"].as_str().unwrap().len(), &song["art"], &song["t"], &song["volume"], song.get("secret")), (300, &json!(""), &json!(0.0), &json!(1.0), None));
    }
}
