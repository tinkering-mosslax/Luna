//! Every bubble you add is a widget, worked out from what it points at, with nothing
//! written for any particular app:
//!
//! - a website, or a web app installed from a browser (YouTube Music, Spotify, ...): Luna
//!   runs the site herself, hidden, signed in as you. Her widget shows what it's playing
//!   from the standard media information every site gives Windows for its media keys, so
//!   any player works the same way; "Open" shows the whole site inside Luna.
//! - a folder: what's in it, newest first.
//! - a program or file: open it.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// What a bubble's widget is built around.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Widget {
    Web { url: String },
    Folder { path: String },
    App { path: String },
    File { path: String },
}

/// The window a website widget's page lives in (one per site, kept while Luna runs).
pub fn web_label(url: &str) -> String {
    // FNV-1a: stable across runs, so the label (and the site's sign-in) never changes
    let mut h: u64 = 0xcbf29ce484222325;
    for b in site_of(url).bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("web-{h:016x}")
}

/// "https://music.youtube.com/?x=1" -> "music.youtube.com".
pub fn site_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split(['/', '?', '#']).next().unwrap_or(rest).to_lowercase()
}

/// The web address behind a Start-menu shortcut, if it's a web app (installed from Edge or
/// Chrome: `--app-url=...`) or an internet shortcut (.url: `URL=...`).
pub fn web_app_url(shortcut: &Path) -> Option<String> {
    let bytes = std::fs::read(shortcut).ok()?;
    let ext = shortcut.extension()?.to_string_lossy().to_lowercase();
    if ext == "url" {
        let text = String::from_utf8_lossy(&bytes);
        return text.lines().find_map(|l| l.trim().strip_prefix("URL=")).map(|u| u.trim().to_string()).filter(|u| u.starts_with("http"));
    }
    let args = lnk_arguments(&bytes)?;
    args.split_whitespace()
        .find_map(|a| a.trim_matches('"').strip_prefix("--app-url="))
        .map(|u| u.trim_matches('"').to_string())
        .filter(|u| u.starts_with("http"))
}

/// The command-line arguments stored in a Windows shortcut (.lnk), per [MS-SHLLINK].
pub fn lnk_arguments(b: &[u8]) -> Option<String> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    if u32_at(0)? != 0x4C {
        return None;
    }
    let flags = u32_at(20)?;
    let has = |bit: usize| flags & (1 << bit) != 0;
    let unicode = has(7);
    let mut o = 0x4C;
    if has(0) {
        o += 2 + u16_at(o)?; // LinkTargetIDList
    }
    if has(1) {
        o += u32_at(o)?; // LinkInfo
    }
    // StringData, in order: name, relative path, working dir, arguments, icon location
    for bit in [2, 3, 4, 5] {
        if !has(bit) {
            continue;
        }
        let n = u16_at(o)?;
        let len = if unicode { n * 2 } else { n };
        let data = b.get(o + 2..o + 2 + len)?;
        if bit == 5 {
            return Some(if unicode {
                String::from_utf16_lossy(&data.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
            } else {
                String::from_utf8_lossy(data).into_owned()
            });
        }
        o += 2 + len;
    }
    None
}

/// One thing in a folder widget.
#[derive(Serialize, Debug)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub dir: bool,
    /// Seconds since 1970.
    pub modified: u64,
}

/// What's in a folder, newest first (hidden files left out).
pub fn folder_entries(dir: &Path, max: usize) -> Vec<Entry> {
    let mut v: Vec<Entry> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.') && !is_hidden(&e.path()))
                .map(|e| {
                    let md = e.metadata().ok();
                    Entry {
                        name: e.file_name().to_string_lossy().into_owned(),
                        path: e.path().to_string_lossy().into_owned(),
                        dir: md.as_ref().map(|m| m.is_dir()).unwrap_or(false),
                        modified: md
                            .and_then(|m| m.modified().ok())
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs())
                            .unwrap_or(0),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    v.truncate(max);
    v
}

#[cfg(windows)]
fn is_hidden(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::metadata(p).map(|m| m.file_attributes() & 0x6 != 0).unwrap_or(false) // hidden | system
}
#[cfg(not(windows))]
fn is_hidden(_: &Path) -> bool {
    false
}

/// Where a site's icon is kept once Luna has seen it (for its menu bubble).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn icon_path(url: &str) -> Option<PathBuf> {
    Some(crate::config::config_dir()?.join("icons").join(format!("{}.png", web_label(url))))
}

/// Runs inside every website widget's page. It reports the page's title, icon and what it's
/// playing, from the standard media information (navigator.mediaSession) and the page's
/// audio or video, and works the player the same way the media keys do. Nothing in it is
/// specific to any site.
pub const BRIDGE: &str = r#"
(() => {
  if (window.top !== window || window.__luna) return;
  const ID = "__LUNA_ID__";
  const invoke = (cmd, args) => window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke(cmd, args).catch(() => {});
  // the page's own media-key handlers (play, next track, ...), kept so Luna can use them
  const handlers = {};
  try {
    const ms = navigator.mediaSession, set = ms.setActionHandler.bind(ms);
    ms.setActionHandler = (action, fn) => { handlers[action] = fn; return set(action, fn); };
  } catch (_) {}
  const media = () => {
    const all = [...document.querySelectorAll("video, audio")];
    return all.find((m) => !m.paused) || all.find((m) => m.currentSrc && m.duration) || null;
  };
  const biggest = (art) => (art || []).slice().sort((a, b) => parseInt(b.sizes || 0) - parseInt(a.sizes || 0))[0];
  const icon = () => {
    const links = [...document.querySelectorAll('link[rel~="icon"], link[rel="apple-touch-icon"]')];
    const best = links.sort((a, b) => parseInt((b.sizes && b.sizes.value) || 0) - parseInt((a.sizes && a.sizes.value) || 0))[0];
    return best ? best.href : location.origin + "/favicon.ico";
  };
  function state() {
    const m = media();
    const md = navigator.mediaSession && navigator.mediaSession.metadata;
    const playing = m ? !m.paused : navigator.mediaSession && navigator.mediaSession.playbackState === "playing";
    const has = !!(md && md.title) || !!m;
    return {
      title: document.title,
      site: location.hostname,
      media: has ? {
        title: (md && md.title) || "",
        artist: (md && md.artist) || "",
        album: (md && md.album) || "",
        art: md && biggest(md.artwork) ? biggest(md.artwork).src : "",
        playing: !!playing,
        t: m ? m.currentTime : 0,
        dur: m && isFinite(m.duration) ? m.duration : 0,
        volume: m ? (m.muted ? 0 : m.volume) : 1,
        canPrev: !!handlers.previoustrack,
        canNext: !!handlers.nexttrack,
      } : null,
    };
  }
  let last = "";
  function report(force) {
    const s = state();
    const key = JSON.stringify(s);
    if (!force && key === last) return;
    last = key;
    invoke("widget_state", { label: ID, state: s });
  }
  function act(action, value) {
    const m = media();
    const call = (name, extra) => handlers[name] && (handlers[name]({ action: name, ...extra }), true);
    if (action === "play") call("play") || (m && m.play());
    else if (action === "pause") call("pause") || (m && m.pause());
    else if (action === "next") call("nexttrack");
    else if (action === "prev") call("previoustrack");
    else if (action === "seek") call("seekto", { seekTime: value }) || (m && (m.currentTime = value));
    else if (action === "volume" && m) { m.volume = Math.max(0, Math.min(1, value)); m.muted = value === 0; }
    setTimeout(() => report(true), 120);
    setTimeout(() => report(true), 600);
  }
  // search, the way you would: type into the site's own search box and press Enter (the
  // page shows its results; you pick from them). Sites without one: their OpenSearch link.
  async function search(q) {
    const visible = (el) => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== "hidden"; };
    const boxes = [...document.querySelectorAll('input[type="search"], input[role="combobox"], input[role="searchbox"], input[name="q"], input[name="search"], input[aria-label*="earch" i], input[placeholder*="earch" i]')];
    const box = boxes.find(visible) || boxes[0];
    if (box) {
      box.focus();
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(box, q);
      box.dispatchEvent(new Event("input", { bubbles: true }));
      for (const t of ["keydown", "keypress", "keyup"]) box.dispatchEvent(new KeyboardEvent(t, { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true }));
      if (box.form && !box.form.hasAttribute("data-luna")) box.form.requestSubmit ? box.form.requestSubmit() : box.form.submit();
      return;
    }
    const os = document.querySelector('link[rel="search"][type="application/opensearchdescription+xml"]');
    if (!os) return;
    try {
      const xml = new DOMParser().parseFromString(await (await fetch(os.href)).text(), "text/xml");
      const url = [...xml.querySelectorAll("Url")].find((u) => (u.getAttribute("type") || "").includes("html"));
      if (url) location.href = url.getAttribute("template").replace("{searchTerms}", encodeURIComponent(q)).replace(/\{[^}]*\?\}/g, "");
    } catch (_) {}
  }
  // its icon, once, for the bubble in Luna's menu (drawn in her style there)
  let iconSent = false;
  async function sendIcon() {
    if (iconSent) return;
    iconSent = true;
    try {
      const blob = await (await fetch(icon(), { credentials: "omit" })).blob();
      const bmp = await createImageBitmap(blob);
      const c = document.createElement("canvas");
      c.width = c.height = 64;
      c.getContext("2d").drawImage(bmp, 0, 0, 64, 64);
      invoke("widget_icon", { label: ID, png: c.toDataURL("image/png").split(",")[1] });
    } catch (_) {}
  }
  for (const ev of ["play", "pause", "ended", "loadedmetadata", "volumechange", "seeked"]) {
    document.addEventListener(ev, () => report(), true);
  }
  addEventListener("load", () => { report(true); setTimeout(sendIcon, 1500); });
  window.__luna = { act, report, search };
})();
"#;

/// The bridge for one widget's page.
pub fn bridge_for(label: &str) -> String {
    BRIDGE.replace("__LUNA_ID__", label)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal .lnk with Unicode strings: arguments only.
    fn lnk_with_args(args: &str) -> Vec<u8> {
        let mut b = vec![0u8; 0x4C];
        b[0] = 0x4C;
        let flags: u32 = (1 << 5) | (1 << 7); // HasArguments | IsUnicode
        b[20..24].copy_from_slice(&flags.to_le_bytes());
        let w: Vec<u16> = args.encode_utf16().collect();
        b.extend_from_slice(&(w.len() as u16).to_le_bytes());
        for c in w {
            b.extend_from_slice(&c.to_le_bytes());
        }
        b
    }

    #[test]
    fn reads_a_web_apps_address_from_its_shortcut() {
        let b = lnk_with_args("--profile-directory=Default --app-id=abc --app-url=https://music.youtube.com/?source=pwa");
        assert_eq!(lnk_arguments(&b).unwrap(), "--profile-directory=Default --app-id=abc --app-url=https://music.youtube.com/?source=pwa");
        let dir = std::env::temp_dir().join(format!("luna-lnk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("YouTube Music.lnk");
        std::fs::write(&p, &b).unwrap();
        assert_eq!(web_app_url(&p).as_deref(), Some("https://music.youtube.com/?source=pwa"));
        let u = dir.join("Docs.url");
        std::fs::write(&u, "[InternetShortcut]\r\nURL=https://example.org/docs\r\n").unwrap();
        assert_eq!(web_app_url(&u).as_deref(), Some("https://example.org/docs"));
        // an ordinary program's shortcut isn't a web app
        let plain = dir.join("Tool.lnk");
        std::fs::write(&plain, lnk_with_args("--safe-mode")).unwrap();
        assert_eq!(web_app_url(&plain), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_site_keeps_one_window_whatever_page_it_was_added_as() {
        assert_eq!(web_label("https://music.youtube.com/"), web_label("https://music.youtube.com/watch?v=1"));
        assert_ne!(web_label("https://music.youtube.com"), web_label("https://open.spotify.com"));
        assert_eq!(site_of("https://Music.YouTube.com/x?y#z"), "music.youtube.com");
    }

    #[test]
    fn folders_list_newest_first_without_hidden_files() {
        let dir = std::env::temp_dir().join(format!("luna-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("old.txt"), "a").unwrap();
        std::fs::write(dir.join(".secret"), "a").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(dir.join("new.txt"), "b").unwrap();
        let names: Vec<String> = folder_entries(&dir, 10).into_iter().map(|e| e.name).collect();
        assert_eq!(names.first().map(|s| s.as_str()), Some("new.txt"));
        assert!(!names.iter().any(|n| n == ".secret"));
        assert!(names.contains(&"sub".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
