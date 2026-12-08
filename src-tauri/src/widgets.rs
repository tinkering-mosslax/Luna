//! Every bubble you add is a widget, worked out from what it points at, with nothing
//! written for any particular app:
//!
//! - YouTube Music (music.youtube.com, or its installed web app): Luna runs the site
//!   herself, hidden, signed in as you. Her widget shows what it's playing from the
//!   standard media information sites give Windows for its media keys; "Open" shows the
//!   whole site inside Luna.
//! - any other website: a link, opened in your browser.
//! - a program, file or folder: open it.
//!
//! A bubble can also be a kind (a to-do list, or one you made): its own page, keeping a
//! file (see kinds.rs). Other sites and apps get custom behaviour only as a kind.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// What a bubble's widget is built around.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Widget {
    /// An ordinary website, opened in the user's browser.
    Link { url: String },
    /// A website with a dedicated in-Luna experience.
    Web { url: String },
    App { path: String },
    File { path: String },
    /// A kind of bubble: its page (`url`) and the file it keeps.
    Kind { id: String, path: String, url: String },
}

// ---------- what a bubble points at ----------

/// What a bubble you added points at.
#[derive(PartialEq, Debug)]
pub(crate) enum TargetKind {
    /// A program (.exe).
    App(std::path::PathBuf),
    /// An app from the Start menu (a shortcut: installed web apps like YouTube Music, Store
    /// apps, anything with a Start-menu entry).
    Installed(std::path::PathBuf),
    Web(String),
    Other,
}

/// Where the Start menu's shortcuts live (yours, then everyone's).
fn start_menu_dirs() -> Vec<std::path::PathBuf> {
    if let Some(d) = std::env::var_os("LUNA_START_MENU") {
        return vec![d.into()]; // tests
    }
    let mut v = vec![];
    for var in ["APPDATA", "ProgramData"] {
        if let Some(base) = std::env::var_os(var) {
            v.push(std::path::PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
    }
    v
}

/// The Start-menu shortcut for an app called `name`, if it's installed.
pub(crate) fn start_menu_app(name: &str) -> Option<std::path::PathBuf> {
    let want = name.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    for root in start_menu_dirs() {
        let mut stack = vec![(root, 0)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if depth < 3 {
                        stack.push((p, depth + 1));
                    }
                } else if p.extension().map(|x| x.eq_ignore_ascii_case("lnk") || x.eq_ignore_ascii_case("url")).unwrap_or(false)
                    && p.file_stem().map(|s| s.to_string_lossy().to_lowercase() == want).unwrap_or(false)
                {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Validate an App entry without launching anything. URLs and other file types
/// belong to other shortcut flows, not the App picker.
pub(crate) fn find_app(input: &str) -> Option<PathBuf> {
    let input = input.trim().trim_matches('"');
    let path = Path::new(input);
    let app_file = |p: &Path| {
        p.is_absolute() && p.is_file() && p.extension().is_some_and(|ext|
            ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("lnk"))
    };
    if app_file(path) {
        return Some(path.to_path_buf());
    }
    if input.contains(['/', '\\', ':']) {
        return None;
    }
    start_menu_app(input).filter(|p| app_file(p))
}

/// What a bubble points at. A name ("YouTube Music") finds the app in the Start menu; an
/// app installed from a browser is really its website (see `widget_of` for what opens it).
pub(crate) fn resolve_shortcut(sc: &crate::config::Shortcut) -> TargetKind {
    let kind = match target_kind(&sc.target) {
        TargetKind::Other => start_menu_app(&sc.target).or_else(|| start_menu_app(&sc.name)).map(TargetKind::Installed).unwrap_or(TargetKind::Other),
        k => k,
    };
    match kind {
        TargetKind::Installed(lnk) => web_app_url(&lnk).map(TargetKind::Web).unwrap_or(TargetKind::Installed(lnk)),
        k => k,
    }
}

/// The widget a bubble opens.
pub(crate) fn widget_of(sc: &crate::config::Shortcut) -> Widget {
    let t = sc.target.trim().trim_matches('"').to_string();
    if !sc.kind.is_empty() {
        return Widget::Kind { id: sc.kind.clone(), path: t, url: crate::kinds::page_url(&sc.kind) };
    }
    match resolve_shortcut(sc) {
        TargetKind::Web(url) if is_music_site(&url) => Widget::Web { url },
        TargetKind::Web(url) => Widget::Link { url },
        TargetKind::App(p) | TargetKind::Installed(p) => Widget::App { path: p.to_string_lossy().into_owned() },
        TargetKind::Other => Widget::File { path: t },
    }
}

/// Only YouTube Music gets Luna's embedded player; the address must really be its host.
fn is_music_site(url: &str) -> bool {
    tauri::Url::parse(url).is_ok_and(|url| {
        matches!(url.scheme(), "https" | "http") && url.host_str() == Some("music.youtube.com")
    })
}

pub(crate) fn target_kind(target: &str) -> TargetKind {
    let t = target.trim().trim_matches('"');
    let lower = t.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return TargetKind::Web(t.to_string());
    }
    if lower.starts_with("www.") || (!t.contains('\\') && !t.contains('/') && !t.contains(' ') && t.contains('.') && !lower.ends_with(".exe") && !lower.ends_with(".lnk")) {
        return TargetKind::Web(format!("https://{t}"));
    }
    let p = std::path::PathBuf::from(t);
    if lower.ends_with(".exe") {
        return TargetKind::App(p);
    }
    if lower.ends_with(".lnk") || lower.ends_with(".url") {
        return TargetKind::Installed(p);
    }
    TargetKind::Other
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

/// The last two parts of a site's name: "music.youtube.com" -> "youtube.com".
pub fn site_tail(url: &str) -> String {
    let host = site_of(url);
    let parts: Vec<&str> = host.rsplit('.').take(2).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join(".")
}

/// Is `url` on the same site as the widget's (music.youtube.com and www.youtube.com are;
/// accounts.google.com isn't)?
pub fn same_site(url: &str, home: &str) -> bool {
    site_tail(url) == site_tail(home)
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

/// The text a Windows shortcut (.lnk) stores, per [MS-SHLLINK]: [name, relative path,
/// working folder, arguments, icon location], and the icon's index in its file.
fn lnk_strings(b: &[u8]) -> Option<([Option<String>; 5], i32)> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    if u32_at(0)? != 0x4C {
        return None;
    }
    let flags = u32_at(20)?;
    let icon_index = u32_at(56)? as i32;
    let has = |bit: usize| flags & (1 << bit) != 0;
    let unicode = has(7);
    let mut o = 0x4C;
    if has(0) {
        o += 2 + u16_at(o)?; // LinkTargetIDList
    }
    if has(1) {
        o += u32_at(o)?; // LinkInfo
    }
    let mut out: [Option<String>; 5] = Default::default();
    for (slot, bit) in [2, 3, 4, 5, 6].into_iter().enumerate() {
        if !has(bit) {
            continue;
        }
        let n = u16_at(o)?;
        let len = if unicode { n * 2 } else { n };
        let data = b.get(o + 2..o + 2 + len)?;
        out[slot] = Some(if unicode {
            String::from_utf16_lossy(&data.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        } else {
            String::from_utf8_lossy(data).into_owned()
        });
        o += 2 + len;
    }
    Some((out, icon_index))
}

/// The command-line arguments stored in a shortcut.
pub fn lnk_arguments(b: &[u8]) -> Option<String> {
    lnk_strings(b)?.0[3].clone()
}

/// Where a shortcut's own icon is (a file and the icon's index in it), so its picture can
/// be read without the little shortcut arrow Windows draws over it.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn lnk_icon(path: &Path) -> Option<(PathBuf, i32)> {
    let (s, index) = lnk_strings(&std::fs::read(path).ok()?)?;
    let loc = s[4].clone()?;
    // %SystemRoot% and the like
    let expanded = loc.split('%').enumerate().map(|(i, part)| if i % 2 == 1 { std::env::var(part).unwrap_or_default() } else { part.to_string() }).collect::<String>();
    let p = PathBuf::from(expanded.trim().trim_matches('"'));
    p.is_file().then_some((p, index))
}

// ---------- a website's own icon, for its bubble ----------

/// A website's own icon as a 64-pixel PNG: the biggest one its page names (the icons a
/// browser would use for a tab or a home-screen shortcut), else `/apple-touch-icon.png`,
/// else `/favicon.ico`. Works the same for any site.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn fetch_site_icon(url: &str) -> Option<Vec<u8>> {
    // the same proxy and trusted certificates as the rest of Windows
    let agent = ureq::AgentBuilder::new()
        .try_proxy_from_env(true)
        .timeout(std::time::Duration::from_secs(8))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0")
        .build();
    let get = |u: &str, max: u64| -> Option<(Vec<u8>, String)> {
        let r = agent.get(u).call().map_err(|e| crate::util::log(&format!("site icon: {u}: {e}"))).ok()?;
        let at = r.get_url().to_string();
        let mut buf = vec![];
        std::io::Read::read_to_end(&mut std::io::Read::take(r.into_reader(), max), &mut buf).ok()?;
        Some((buf, at))
    };
    let mut candidates: Vec<(u32, String)> = vec![];
    let mut base = url.to_string();
    if let Some((html, at)) = get(url, 1_500_000) {
        base = at;
        candidates = icon_links(&String::from_utf8_lossy(&html), &base);
    }
    let origin = origin_of(&base);
    candidates.push((180, format!("{origin}/apple-touch-icon.png")));
    candidates.push((16, format!("{origin}/favicon.ico")));
    candidates.sort_by_key(|c| std::cmp::Reverse(c.0));
    candidates.iter().find_map(|(_, u)| get(u, 2_000_000).and_then(|(bytes, _)| icon_png(&bytes)))
}

/// The page's icon links, with their size (largest wins), as full addresses.
#[cfg_attr(not(windows), allow(dead_code))]
fn icon_links(html: &str, base: &str) -> Vec<(u32, String)> {
    let attr = |tag: &str, name: &str| -> Option<String> {
        let lower = tag.to_ascii_lowercase();
        let mut from = 0;
        while let Some(i) = lower[from..].find(name) {
            let at = from + i;
            from = at + name.len();
            // a whole attribute name, followed by =
            if at > 0 && !lower.as_bytes()[at - 1].is_ascii_whitespace() {
                continue;
            }
            let rest = tag[from..].trim_start();
            let Some(rest) = rest.strip_prefix('=') else { continue };
            let rest = rest.trim_start();
            let (q, body) = match rest.chars().next()? {
                c @ ('"' | '\'') => (c, &rest[1..]),
                _ => (' ', rest),
            };
            let end = body.find(|c: char| c == q || (q == ' ' && (c == '>' || c.is_whitespace()))).unwrap_or(body.len());
            return Some(body[..end].replace("&amp;", "&"));
        }
        None
    };
    let mut out = vec![];
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("<link") {
        let start = from + i;
        let end = html[start..].find('>').map(|e| start + e).unwrap_or(html.len());
        from = end;
        let tag = &html[start..end];
        let rel = attr(tag, "rel").unwrap_or_default().to_ascii_lowercase();
        if !rel.split_whitespace().any(|r| r == "icon" || r == "apple-touch-icon" || r == "apple-touch-icon-precomposed") {
            continue;
        }
        let Some(href) = attr(tag, "href") else { continue };
        if href.to_ascii_lowercase().ends_with(".svg") || attr(tag, "type").map(|t| t.contains("svg")).unwrap_or(false) {
            continue; // drawn as a vector: Luna needs pixels
        }
        let size = attr(tag, "sizes")
            .and_then(|s| s.split(['x', 'X']).next().and_then(|n| n.trim().parse::<u32>().ok()))
            .unwrap_or(if rel.contains("apple") { 180 } else { 32 });
        out.push((size, absolute(&href, base)));
    }
    out
}

#[cfg_attr(not(windows), allow(dead_code))]
fn origin_of(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    format!("{scheme}://{}", rest.split(['/', '?', '#']).next().unwrap_or(rest))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn absolute(href: &str, base: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        href.to_string()
    } else if let Some(rest) = href.strip_prefix("//") {
        format!("https://{rest}")
    } else if href.starts_with('/') {
        format!("{}{href}", origin_of(base))
    } else {
        let dir = base.split(['?', '#']).next().unwrap_or(base);
        let dir = &dir[..dir.rfind('/').map(|i| i + 1).unwrap_or(dir.len())];
        let dir = if dir.ends_with("://") || !dir.contains("://") { format!("{}/", origin_of(base)) } else { dir.to_string() };
        format!("{dir}{href}")
    }
}

/// Any PNG or ICO, as a 64-pixel PNG (small, so it's quick to redraw in Luna's style).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn icon_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let (px, w, h) = if bytes.starts_with(b"\x89PNG") {
        decode_png(bytes)?
    } else if bytes.starts_with(&[0, 0, 1, 0]) {
        decode_ico(bytes)?
    } else {
        return None;
    };
    if w < 16 || h < 16 {
        return None;
    }
    let (px, w, h) = shrink(&px, w, h, 64);
    let mut out = vec![];
    {
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let flat: Vec<u8> = px.iter().flatten().copied().collect();
        e.write_header().ok()?.write_image_data(&flat).ok()?;
    }
    Some(out)
}

#[cfg_attr(not(windows), allow(dead_code))]
type Pixels = (Vec<[u8; 4]>, usize, usize);

#[cfg_attr(not(windows), allow(dead_code))]
fn decode_png(bytes: &[u8]) -> Option<Pixels> {
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let px = match info.color_type {
        png::ColorType::Rgba => buf.chunks(4).take(w * h).map(|c| [c[0], c[1], c[2], c[3]]).collect(),
        png::ColorType::Rgb => buf.chunks(3).take(w * h).map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks(2).take(w * h).map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => buf.iter().take(w * h).map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    Some((px, w, h))
}

/// The largest picture in an .ico: a PNG inside, or a 32-bit bitmap.
#[cfg_attr(not(windows), allow(dead_code))]
fn decode_ico(b: &[u8]) -> Option<Pixels> {
    let n = u16::from_le_bytes([*b.get(4)?, *b.get(5)?]) as usize;
    let entry = (0..n)
        .filter_map(|i| {
            let e = b.get(6 + i * 16..6 + i * 16 + 16)?;
            let size = if e[0] == 0 { 256 } else { e[0] as usize };
            let len = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
            let off = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
            Some((size, b.get(off..off + len)?))
        })
        .max_by_key(|(size, _)| *size)?;
    let data = entry.1;
    if data.starts_with(b"\x89PNG") {
        return decode_png(data);
    }
    let u32_at = |o: usize| data.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
    let header = u32_at(0)? as usize;
    let w = u32_at(4)? as usize;
    let h = (u32_at(8)? as i32).unsigned_abs() as usize / 2; // the height counts the mask too
    let bpp = u16::from_le_bytes([*data.get(14)?, *data.get(15)?]);
    if bpp != 32 || w == 0 || h == 0 || w > 512 {
        return None;
    }
    let rows = data.get(header..header + w * h * 4)?;
    let mut px = vec![[0u8; 4]; w * h];
    for y in 0..h {
        for x in 0..w {
            let s = &rows[((h - 1 - y) * w + x) * 4..][..4]; // stored bottom-up, BGRA
            px[y * w + x] = [s[2], s[1], s[0], s[3]];
        }
    }
    Some((px, w, h))
}

/// Shrink to at most `max` pixels across, averaging (colour weighted by how solid it is).
#[cfg_attr(not(windows), allow(dead_code))]
fn shrink(px: &[[u8; 4]], w: usize, h: usize, max: usize) -> Pixels {
    if w <= max && h <= max {
        return (px.to_vec(), w, h);
    }
    let k = w.max(h) as f64 / max as f64;
    let (nw, nh) = (((w as f64 / k).round() as usize).max(1), ((h as f64 / k).round() as usize).max(1));
    let mut out = vec![[0u8; 4]; nw * nh];
    for y in 0..nh {
        for x in 0..nw {
            let (x0, x1) = ((x as f64 * k) as usize, (((x + 1) as f64 * k) as usize).min(w).max((x as f64 * k) as usize + 1));
            let (y0, y1) = ((y as f64 * k) as usize, (((y + 1) as f64 * k) as usize).min(h).max((y as f64 * k) as usize + 1));
            let mut acc = [0f64; 4];
            let mut n = 0.0;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let p = px[yy * w + xx];
                    let a = p[3] as f64 / 255.0;
                    acc[0] += p[0] as f64 * a;
                    acc[1] += p[1] as f64 * a;
                    acc[2] += p[2] as f64 * a;
                    acc[3] += a;
                    n += 1.0;
                }
            }
            let a = acc[3].max(1e-9);
            out[y * nw + x] = [(acc[0] / a) as u8, (acc[1] / a) as u8, (acc[2] / a) as u8, (acc[3] / n * 255.0).round() as u8];
        }
    }
    (out, nw, nh)
}

/// Where a site's icon is kept once Luna has seen it (for its menu bubble).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn icon_path(url: &str) -> Option<PathBuf> {
    Some(crate::config::config_dir()?.join("icons").join(format!("{}.png", web_label(url))))
}

/// Runs inside every website widget's page. It reports the page's title, icon and what it's
/// playing, from the standard media information (navigator.mediaSession) and the page's
/// audio or video, and works the player the same way the media keys do.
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
  // YouTube Music can replace the media element or reset its volume. Keep Luna's
  // slider choice in the site's persistent WebView storage, not on a single track.
  const keepVolume = location.hostname === "music.youtube.com";
  const volumeKey = "luna:player-volume";
  let preferredVolume = null;
  if (keepVolume) {
    try {
      const raw = localStorage.getItem(volumeKey);
      const v = Number(raw);
      if (raw !== null && Number.isFinite(v) && v >= 0 && v <= 1) preferredVolume = v;
    } catch (_) {}
  }
  const mediaPrototype = HTMLMediaElement.prototype;
  const volumeProperty = Object.getOwnPropertyDescriptor(mediaPrototype, "volume");
  function restoreVolume(m) {
    if (m && preferredVolume !== null && volumeProperty.get.call(m) !== preferredVolume) {
      volumeProperty.set.call(m, preferredVolume);
    }
  }
  if (keepVolume) {
    // A volumechange event comes too late: the site has already changed the live volume.
    // Keep the browser's native getter and settle writes before they reach the audio element.
    Object.defineProperty(mediaPrototype, "volume", {
      ...volumeProperty,
      set(value) { volumeProperty.set.call(this, preferredVolume ?? value); },
    });
    // A new element starts at full volume, including one played before it joins the page.
    const play = mediaPrototype.play;
    mediaPrototype.play = function () {
      restoreVolume(this);
      return play.call(this);
    };
  }
  const biggest = (art) => (art || []).slice().sort((a, b) => parseInt(b.sizes || 0) - parseInt(a.sizes || 0))[0];
  const icon = () => {
    const links = [...document.querySelectorAll('link[rel~="icon"], link[rel="apple-touch-icon"]')];
    const best = links.sort((a, b) => parseInt((b.sizes && b.sizes.value) || 0) - parseInt((a.sizes && a.sizes.value) || 0))[0];
    return best ? best.href : location.origin + "/favicon.ico";
  };
  let lastTrackClock = null;
  function musicTrack(md) {
    if (!keepVolume) return null;
    const player = [document.getElementById("movie_player"), document.querySelector("ytmusic-player-bar")?.playerApi_]
      .find((p) => typeof p?.getVideoData === "function" && typeof p.getPlayerResponse === "function");
    if (!player) return null;
    // Media Session metadata, the player response, and playback can switch at different
    // times. Use the site's video ID to match the response before showing its length.
    try {
      const id = player.getVideoData()?.video_id;
      const details = player.getPlayerResponse()?.videoDetails;
      const measured = Number(player.getDuration?.());
      const position = Number(player.getCurrentTime?.());
      const playback = player.getPlayerState?.();
      const playing = playback === 1 || playback === 3;
      if (!id || details?.videoId !== id) return { timingPending: true, advancing: false, t: 0, dur: 0 };
      const length = Number(details.lengthSeconds);
      const live = details.isLive === true;
      // A different video with the same length can still be on the previous clock.
      const old = lastTrackClock;
      const oldClock = old && old.id !== id && Math.abs(old.dur - measured) < 0.1 && position > 2 && position >= old.t - 0.5;
      const knownLength = Number.isFinite(length) && length > 0;
      const matched = Number.isFinite(position) && position >= 0 && !oldClock &&
        (live || (knownLength && Math.abs(measured - length) <= 2 && position <= measured + 0.1));
      if (matched) lastTrackClock = { id, t: position, dur: measured };
      const sameTitle = !!md && md.title === details.title;
      return {
        title: details.title || md?.title || "",
        artist: (sameTitle && md.artist) || details.author || "",
        album: sameTitle ? md.album : "",
        art: (sameTitle && biggest(md.artwork)?.src) || details.thumbnail?.thumbnails?.at(-1)?.url || "",
        playing,
        timingPending: !matched,
        advancing: matched && playback === 1,
        t: matched ? position : 0,
        dur: live ? 0 : matched ? measured : knownLength ? length : 0,
      };
    } catch (_) {
      return { timingPending: true, advancing: false, t: 0, dur: 0 };
    }
  }
  function state() {
    const m = media();
    const md = navigator.mediaSession && navigator.mediaSession.metadata;
    const playing = m ? !m.paused && !m.ended : navigator.mediaSession && navigator.mediaSession.playbackState === "playing";
    const track = musicTrack(md);
    const has = !!(md && md.title) || !!m || !!track?.title;
    return {
      title: document.title,
      site: location.hostname,
      found,
      // the site offers "Sign in": you're using it as a guest (ads, nothing of yours)
      signIn: !!signInLink(),
      // where its sign-in goes (accounts.google.com, say): signing out clears that too
      signInHost: (() => { const el = signInLink(); try { return el && el.href ? new URL(el.href).hostname : ""; } catch (_) { return ""; } })(),
      media: has ? {
        title: (md && md.title) || "",
        artist: (md && md.artist) || "",
        album: (md && md.album) || "",
        art: md && biggest(md.artwork) ? biggest(md.artwork).src : "",
        playing: !!playing,
        // Play/Pause reflects playback intent. The clock only runs when the media can advance.
        advancing: !!(playing && m && !m.seeking && m.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA),
        rate: m ? m.playbackRate : 1,
        t: m ? m.currentTime : 0,
        dur: m && isFinite(m.duration) ? m.duration : 0,
        volume: preferredVolume ?? (m ? (m.muted ? 0 : m.volume) : 1),
        canPrev: !!handlers.previoustrack,
        canNext: !!handlers.nexttrack,
        ...track,
      } : null,
    };
  }
  let last = "";
  function report(force) {
    if (preferredVolume !== null) restoreVolume(media());
    const s = state();
    const key = JSON.stringify(s);
    if (!force && key === last) return;
    last = key;
    // Stamp after deduplicating: the timestamp alone should not make an event a new state.
    invoke("widget_state", { label: ID, state: { ...s, sampledAt: Date.now() } });
  }
  function act(action, value) {
    const m = media();
    const call = (name, extra) => handlers[name] && (handlers[name]({ action: name, ...extra }), true);
    if (action === "play") call("play") || (m && m.play());
    else if (action === "pause") call("pause") || (m && m.pause());
    else if (action === "next") call("nexttrack");
    else if (action === "prev") call("previoustrack");
    else if (action === "seek") call("seekto", { seekTime: value }) || (m && (m.currentTime = value));
    else if (action === "volume") {
      const volume = Math.max(0, Math.min(1, value));
      if (keepVolume && preferredVolume !== volume) {
        preferredVolume = volume;
        try { localStorage.setItem(volumeKey, String(volume)); } catch (_) {}
      }
      if (keepVolume) {
        // An advert and a track can briefly have overlapping media elements.
        for (const el of document.querySelectorAll("video, audio")) restoreVolume(el);
      } else if (m) m.volume = volume;
      if (m) m.muted = volume === 0;
    }
    setTimeout(() => report(true), 120);
    setTimeout(() => report(true), 600);
  }
  // search, the way you would: type into the site's own search box and press Enter (the
  // page shows its results; you pick from them). Sites without one: their OpenSearch link.
  // ---- choosing what to play, inside Luna ----
  // Search the way you would: type into the site's own search box. As you type, its own
  // suggestions (the standard list a screen reader reads: role="option") come back to Luna;
  // on Enter its results do (every "Play <name>" button, the label screen readers read), and
  // picking one presses that button. Nothing here is written for any particular site.
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const shown = (el) => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== "hidden"; };
  const clean = (t) => (t || "").replace(/\s+/g, " ").trim();
  const searchBox = () => {
    const boxes = [...document.querySelectorAll('input[aria-autocomplete], input[type="search"], input[role="combobox"], input[role="searchbox"], input[name="q"], input[name="search"], input[aria-label*="earch" i], input[placeholder*="earch" i]')];
    return boxes.find(shown) || boxes[0] || null;
  };
  const typeInto = (box, q) => {
    box.focus();
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(box, q);
    box.dispatchEvent(new Event("input", { bubbles: true }));
  };
  // what Luna shows under her search: { q, suggestions: [...] } or { q, results: [...] }
  let found = { q: "", kind: "", items: [] };
  let playables = [];
  let asked = 0;
  async function suggest(q) {
    const ticket = ++asked;
    const box = searchBox();
    if (!box || !q) {
      found = { q, kind: "", items: [] };
      return report(true);
    }
    typeInto(box, q);
    // the site fetches its suggestions; give it a moment, then read them
    for (let i = 0; i < 6; i++) {
      await sleep(250);
      if (ticket !== asked) return;
      const id = box.getAttribute("aria-controls") || box.getAttribute("aria-owns");
      const list = (id && document.getElementById(id)) || document.querySelector('[role="listbox"]');
      const items = list ? [...list.querySelectorAll('[role="option"]')].filter(shown).map((o) => clean(o.getAttribute("aria-label") || o.innerText)).filter(Boolean) : [];
      if (items.length || i === 5) {
        found = { q, kind: "suggestions", items: [...new Set(items)].slice(0, 6) };
        return report(true);
      }
    }
  }
  // the "Play <name>" buttons on the page, each with its row's picture and details
  function readPlayables() {
    const seen = new Set();
    const out = [];
    for (const el of document.querySelectorAll("[aria-label]")) {
      const label = el.getAttribute("aria-label") || "";
      const m = /^play\s+(.+)/i.exec(label);
      if (!m || !shown(el) || seen.has(label)) continue;
      seen.add(label);
      // its row: the nearest ancestor with a picture and more words than the name
      let row = el.parentElement;
      for (let k = 0; row && k < 8 && !(row.querySelector("img") && clean(row.innerText).length > m[1].length); k++) row = row.parentElement;
      const img = row && [...row.querySelectorAll("img")].map((i) => i.currentSrc || i.src).find((u) => /^https?:/.test(u || ""));
      // the row's other lines (the name itself left out): "Video • Daft Punk • 5:22"
      const lines = row ? row.innerText.split(/\n+/).map(clean).filter(Boolean) : [];
      const sub = lines.filter((l) => !m[1].includes(l)).join(" • ");
      out.push({ el, title: clean(m[1]), sub: sub.slice(0, 120), art: img || "" });
      if (out.length >= 12) break;
    }
    return out;
  }
  async function search(q) {
    const ticket = ++asked;
    const box = searchBox();
    if (!box) return;
    typeInto(box, q);
    for (const t of ["keydown", "keypress", "keyup"]) box.dispatchEvent(new KeyboardEvent(t, { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true }));
    if (box.form) box.form.requestSubmit ? box.form.requestSubmit() : box.form.submit();
    found = { q, kind: "searching", items: [] };
    report(true);
    // wait for the results to settle (the same list twice in a row)
    let last = "";
    for (let i = 0; i < 24; i++) {
      await sleep(400);
      if (ticket !== asked) return;
      const now = readPlayables();
      const key = now.map((p) => p.title).join("|");
      if (now.length && key === last) {
        playables = now;
        found = { q, kind: "results", items: now.map(({ title, sub, art }) => ({ title, sub, art })) };
        return report(true);
      }
      last = key;
    }
    playables = readPlayables();
    found = { q, kind: "results", items: playables.map(({ title, sub, art }) => ({ title, sub, art })) };
    report(true);
  }
  // the site's own "Sign in" (a link or button that says just that)
  function signInLink() {
    const all = [...document.querySelectorAll('a, button, [role="button"]')].filter((el) => {
      const words = clean(el.innerText || el.getAttribute("aria-label") || "");
      return /^(sign in|log in|sign in with google)$/i.test(words) && shown(el);
    });
    return all.find((el) => el.tagName === "A" && el.href) || all[0] || null;
  }
  function signIn() {
    const el = signInLink();
    if (el) el.click();
  }
  function pick(i) {
    const p = playables[i];
    if (!p) return;
    p.el.click();
    found = { q: "", kind: "", items: [] };
    setTimeout(() => report(true), 300);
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
  if (keepVolume) {
    // Also cover browser-driven autoplay and element reuse, which need not call play().
    for (const ev of ["loadstart", "loadedmetadata", "play", "volumechange"]) {
      document.addEventListener(ev, (e) => {
        if (e.target instanceof HTMLMediaElement) restoreVolume(e.target);
      }, true);
    }
  }
  for (const ev of ["play", "playing", "waiting", "pause", "ended", "emptied", "loadedmetadata", "durationchange", "volumechange", "seeking", "seeked", "ratechange"]) {
    document.addEventListener(ev, () => report(), true);
  }
  addEventListener("load", () => { report(true); setTimeout(sendIcon, 1500); });
  window.__luna = { act, report, search, suggest, pick, signIn };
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
    fn finds_a_pages_icons_biggest_first_and_makes_full_addresses() {
        let html = r#"<head><link rel="stylesheet" href="/a.css"><link rel="icon" href="/img/favicon_32.png" sizes="32x32">
            <LINK REL="icon" HREF="https://cdn.example.com/i/144.png" sizes="144x144"><link rel='apple-touch-icon' href='touch.png'>
            <link rel="icon" type="image/svg+xml" href="/logo.svg"></head>"#;
        let mut v = icon_links(html, "https://music.example.com/browse/home");
        v.sort_by_key(|c| std::cmp::Reverse(c.0));
        assert_eq!(v, vec![
            (180, "https://music.example.com/browse/touch.png".to_string()),
            (144, "https://cdn.example.com/i/144.png".to_string()),
            (32, "https://music.example.com/img/favicon_32.png".to_string()),
        ]);
    }

    #[test]
    fn icons_become_small_pngs_from_png_or_ico() {
        // a 128px PNG -> 64px
        let mut big = vec![];
        {
            let mut e = png::Encoder::new(&mut big, 128, 128);
            e.set_color(png::ColorType::Rgba);
            e.write_header().unwrap().write_image_data(&vec![200u8; 128 * 128 * 4]).unwrap();
        }
        let out = icon_png(&big).unwrap();
        let (_, w, h) = decode_png(&out).unwrap();
        assert_eq!((w, h), (64, 64));
        // a 32-bit .ico (bitmap inside)
        let (w, h) = (32usize, 32usize);
        let mut bmp = vec![0u8; 40];
        bmp[0..4].copy_from_slice(&40u32.to_le_bytes());
        bmp[4..8].copy_from_slice(&(w as u32).to_le_bytes());
        bmp[8..12].copy_from_slice(&((h * 2) as u32).to_le_bytes());
        bmp[14..16].copy_from_slice(&32u16.to_le_bytes());
        bmp.extend(std::iter::repeat_n([0u8, 0, 255, 255], w * h).flatten()); // red, solid
        let mut ico = vec![0, 0, 1, 0, 1, 0, w as u8, h as u8, 0, 0, 1, 0, 32, 0];
        ico.extend_from_slice(&(bmp.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&bmp);
        let (px, w2, _) = decode_png(&icon_png(&ico).unwrap()).unwrap();
        assert_eq!(w2, 32);
        assert_eq!(px[0], [255, 0, 0, 255]);
        assert!(icon_png(b"<svg/>").is_none());
    }

    /// `cargo test site_icons_live -- --ignored`: real sites (needs the internet).
    #[test]
    #[ignore]
    fn site_icons_live() {
        for u in ["https://music.youtube.com/", "https://open.spotify.com/", "https://github.com/", "https://soundcloud.com/"] {
            let r = fetch_site_icon(u);
            println!("{u}: {:?}", r.as_ref().map(|b| b.len()));
            if let (Some(b), Ok(dir)) = (&r, std::env::var("LUNA_PREVIEW_DIR")) {
                std::fs::write(format!("{dir}/icon-{}.png", site_of(u)), b).unwrap();
            }
        }
    }

    #[test]
    fn knows_when_the_page_has_left_its_site() {
        assert!(same_site("https://music.youtube.com/watch?v=1", "https://music.youtube.com/"));
        assert!(same_site("https://www.youtube.com/", "https://music.youtube.com/"));
        assert!(!same_site("https://accounts.google.com/ServiceLogin", "https://music.youtube.com/"));
        assert_eq!(site_tail("https://music.youtube.com/watch"), "youtube.com");
    }

    #[test]
    fn a_site_keeps_one_window_whatever_page_it_was_added_as() {
        assert_eq!(web_label("https://music.youtube.com/"), web_label("https://music.youtube.com/watch?v=1"));
        assert_ne!(web_label("https://music.youtube.com"), web_label("https://open.spotify.com"));
        assert_eq!(site_of("https://Music.YouTube.com/x?y#z"), "music.youtube.com");
    }
}

#[cfg(test)]
mod shortcut_tests {
    use super::{resolve_shortcut, target_kind, widget_of, TargetKind, Widget};
    use crate::config::Shortcut;

    #[test]
    fn recognises_apps_and_websites() {
        assert_eq!(target_kind("https://github.com"), TargetKind::Web("https://github.com".into()));
        assert_eq!(target_kind("github.com"), TargetKind::Web("https://github.com".into()));
        assert_eq!(target_kind("music.youtube.com"), TargetKind::Web("https://music.youtube.com".into()));
        assert_eq!(target_kind("www.example.org/x"), TargetKind::Web("https://www.example.org/x".into()));
        assert_eq!(target_kind("\"C:\\Apps\\Tool.exe\""), TargetKind::App("C:\\Apps\\Tool.exe".into()));
        let dir = std::env::temp_dir();
        assert_eq!(target_kind(&dir.to_string_lossy()), TargetKind::Other, "a folder: opened in Explorer");
        assert_eq!(target_kind("C:\\Notes\\todo.txt"), TargetKind::Other);
    }

    #[test]
    fn only_youtube_music_uses_the_embedded_website_widget() {
        for target in ["news.example.com", "youtube.com", "https://music.youtube.com.example.org",
                       "https://example.org/?site=music.youtube.com", "https://music.youtube.com@example.org"] {
            let shortcut = Shortcut { target: target.into(), ..Default::default() };
            assert!(matches!(widget_of(&shortcut), Widget::Link { .. }), "{target}");
        }
        let shortcut = Shortcut { target: "https://music.youtube.com/library".into(), ..Default::default() };
        assert!(matches!(widget_of(&shortcut), Widget::Web { .. }));
    }

    /// A .lnk holding just these arguments (Unicode), like a browser's web-app shortcut.
    fn web_app_lnk(args: &str) -> Vec<u8> {
        let mut b = vec![0u8; 0x4C];
        b[0] = 0x4C;
        b[20..24].copy_from_slice(&((1u32 << 5) | (1 << 7)).to_le_bytes());
        let w: Vec<u16> = args.encode_utf16().collect();
        b.extend_from_slice(&(w.len() as u16).to_le_bytes());
        for c in w {
            b.extend_from_slice(&c.to_le_bytes());
        }
        b
    }

    #[test]
    fn a_kind_of_bubble_shows_its_own_page_and_older_settings_still_load() {
        let todo = Shortcut { name: "To-do list".into(), target: r#""C:\Docs\To-do.md""#.into(), kind: "todo".into() };
        assert_eq!(widget_of(&todo), Widget::Kind { id: "todo".into(), path: r"C:\Docs\To-do.md".into(), url: crate::kinds::page_url("todo") });
        // bubbles saved before there were kinds are links, as they were
        let old: Shortcut = serde_json::from_str(r#"{"name":"Music","target":"music.youtube.com"}"#).unwrap();
        assert_eq!((old.kind.as_str(), widget_of(&old)), ("", Widget::Web { url: "https://music.youtube.com".into() }));
    }

    #[test]
    fn web_apps_and_websites_stay_in_luna_other_apps_open_as_apps() {
        let _env = crate::tests::env_lock();
        let menu = std::env::temp_dir().join(format!("luna-startmenu-{}", std::process::id()));
        std::fs::create_dir_all(menu.join("Chrome Apps")).unwrap();
        std::env::set_var("LUNA_START_MENU", &menu);
        // a website is a website, installed or not
        let yt = Shortcut { name: "YouTube Music".into(), target: "music.youtube.com".into(), ..Default::default() };
        assert_eq!(resolve_shortcut(&yt), TargetKind::Web("https://music.youtube.com".into()));
        // an app installed from the browser, added by its name: its website
        let lnk = menu.join("Chrome Apps").join("YouTube Music.lnk");
        std::fs::write(&lnk, web_app_lnk("--profile-directory=Default --app-id=x --app-url=https://music.youtube.com/")).unwrap();
        let by_name = Shortcut { target: "youtube music".into(), ..Default::default() };
        assert_eq!(resolve_shortcut(&by_name), TargetKind::Web("https://music.youtube.com/".into()));
        // an ordinary app from the Start menu stays an app
        let tool = menu.join("Tool.lnk");
        std::fs::write(&tool, web_app_lnk("--safe-mode")).unwrap();
        let t = Shortcut { target: "tool".into(), ..Default::default() };
        assert_eq!(resolve_shortcut(&t), TargetKind::Installed(tool.clone()));
        assert_eq!(super::find_app("  TOOL  "), Some(tool.clone()));
        assert_eq!(super::find_app(&format!("\"{}\"", tool.display())), Some(tool));
        let exe = menu.join("Native App.exe");
        std::fs::write(&exe, []).unwrap();
        assert_eq!(super::find_app(&exe.to_string_lossy()), Some(exe));
        for invalid in ["", "Toool", "a random word", "https://example.com", "missing.exe", "Tool.lnk --arg"] {
            assert_eq!(super::find_app(invalid), None, "{invalid}");
        }
        assert!(super::find_app(&menu.join("Missing.exe").to_string_lossy()).is_none());
        std::env::remove_var("LUNA_START_MENU");
        let _ = std::fs::remove_dir_all(&menu);
    }
}
