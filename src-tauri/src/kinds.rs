//! Kinds of bubble: what a bubble of your own can be besides a link (an app, a folder, a
//! site). A to-do list is one; you, or an agent you ask, can make more.
//!
//! A kind is a folder in `%APPDATA%\luna\kinds\<id>\`:
//!
//! - `kind.json`: its name, a line about it, and the file a bubble of it keeps;
//! - `view.html`: the page it shows in Luna's bubble;
//! - `icon.png` (optional): drawn in her line style in her menu.
//!
//! Its page runs sealed off, served from Luna's own `luna-kind:` address: it can't reach
//! the internet, your files or the agents. It talks to Luna through `luna` (kit.js), and
//! may read and write only the one file its bubble keeps. Kit.css gives it Luna's look.
//!
//! Luna ships no kinds and never changes their folders on her own. You add one by making a
//! folder here (`ui/kinds/README.md` says how, for you and for an agent), or by adding a
//! downloaded `.lunawidget` from **+ → Install Widget File…** (see kind_package.rs).

use crate::accounts::permissions::May;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What a kind says about itself (its `kind.json`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Kind {
    /// Its folder's name: lowercase letters, digits and dashes.
    #[serde(skip_deserializing)]
    pub id: String,
    pub name: String,
    /// A line about it, shown when inspecting a widget package.
    pub about: String,
    /// The kind of file a bubble of it keeps ("To-do.md": a Markdown file). Each bubble's
    /// own is named after the bubble, in Documents\Luna unless you choose somewhere else.
    pub file: String,
    /// What Luna minds in its file for you: "checklist", a Markdown checklist whose to-dos
    /// may have a time (see reminders.rs). Empty: nothing.
    pub reminders: String,
    /// Its own version (see kind.json): a newer one reloads a page Luna kept warm.
    pub version: u32,
    /// Loaded out of sight when her menu comes out, so its bubble opens ready.
    pub preload: bool,
    /// Windows: show notices that a separate local program leaves for this kind's bubbles
    /// (see widget_notices.rs). Luna never starts that program.
    pub desktop_notices: bool,
    /// It may show short messages over Luna's head (`luna.bubble`: see widget_bubble.rs). One
    /// that keeps a checklist and has a background page then says itself when a to-do is due.
    pub bubble: bool,
    /// The oldest Luna it works with ("0.1.8"); an older Luna says so instead of adding it.
    pub needs_luna: String,
    /// The sites its page may contact (exact host names, https only), once you allow them.
    pub network: Vec<String>,
    /// A page of its own (`worker.html`) that Luna keeps running out of sight while she
    /// runs, once you allow it (see background.rs). It may contact only `network` sites, if any.
    pub background: String,
    /// A website it works with, signed in as you (see `site_home`), once you allow it.
    pub site: Option<KindSite>,
    /// What it needs you to connect, and why (see `connection`).
    pub connect: Option<KindConnect>,
    /// On/off choices shown in its Widget Settings and given to its page (`luna.options`).
    pub options: Vec<KindOption>,
    /// Its bubble fits the height its page reports until you size it yourself.
    pub fit_content: bool,
}

/// A website a widget works with: Luna keeps the site open out of sight in its own
/// window, signed in as you, and runs the widget's `script` there (on that site only).
/// The widget's page and its script talk only through Luna (`luna.site` in kit.js).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct KindSite {
    /// The site's address (https only), where its page window starts.
    pub home: String,
    /// A script in the widget's folder, run in the site's pages.
    pub script: String,
}

/// What a widget needs connected before it's any use. It says what, never how: Luna works
/// that out and does it, and the widget never holds the sign-in.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct KindConnect {
    /// What you get from connecting, in a few words ("See your latest emails here").
    pub why: String,
    /// The services it can use, any one of them: "google", "microsoft".
    pub services: Vec<String>,
    /// What it would like to do there ("mail.see"…: accounts/permissions.rs lists them all). You
    /// choose which of these it may.
    pub uses: Vec<String>,
    /// A site (exact host name) that gives you a personal key to paste.
    pub key: String,
}

/// One on/off choice a widget offers (`id`: letters, digits and dashes).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct KindOption {
    pub id: String,
    pub label: String,
    pub default: bool,
}

/// The largest site script Luna will run.
pub const MAX_SITE_SCRIPT: u64 = 256 * 1024;

/// The site a kind works with, as its origin ("https://music.example.com"), if it names a
/// valid https address with a plain host name (no user, password or port).
pub fn site_home(kind: &Kind) -> Option<String> {
    let site = kind.site.as_ref()?;
    let url = tauri::Url::parse(site.home.trim()).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    (url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.port().is_none()
        && valid_host(&host) && safe_relative(site.script.trim()) && site.script.trim().ends_with(".js"))
        .then(|| format!("https://{host}"))
}

/// How a kind gets connected, worked out from its `kind.json`: `site` (you sign in on the
/// website itself), `account` (Google, Microsoft) or `key` (one you paste). `unknown` is one
/// this Luna can't read, or that names more than one way. None: it needs nothing.
/// Naming one grants and reads nothing: you connect it yourself, in the widget.
pub fn connection(kind: &Kind) -> Option<serde_json::Value> {
    let c = kind.connect.clone().unwrap_or_default();
    let why: String = c.why.split_whitespace().collect::<Vec<_>>().join(" ")
        .chars().filter(|c| !c.is_control()).take(90).collect();
    let mut ways = Vec::new();
    if kind.site.is_some() {
        ways.push(site_home(kind).map(|o| serde_json::json!({ "way": "site", "host": o.trim_start_matches("https://") })));
    }
    if !c.services.is_empty() || !c.uses.is_empty() {
        let mut services = c.services.clone();
        services.sort();
        services.dedup();
        let known = !services.is_empty() && services.iter().all(|s| matches!(s.as_str(), "google" | "microsoft"))
            && !c.uses.is_empty() && c.uses.iter().all(|u| crate::accounts::permissions::ALL.iter().any(|p| p.id == u));
        // (what it reads could leave Luna by a website, or while you aren't looking)
        let alone = kind.network.is_empty() && kind.background.is_empty() && kind.site.is_none();
        ways.push((known && alone).then(|| serde_json::json!({ "way": "account", "services": services, "uses": May::from(c.uses.clone()).sound() })));
    }
    if !c.key.is_empty() {
        ways.push(valid_host(&c.key).then(|| serde_json::json!({ "way": "key", "host": c.key })));
    }
    if ways.is_empty() && kind.connect.is_none() { return None; }
    let mut way = match ways.as_slice() {
        [Some(way)] => way.clone(),
        _ => serde_json::json!({ "way": "unknown" }),
    };
    way["why"] = why.into();
    Some(way)
}

/// Does it work with accounts you choose (see accounts/widgets.rs)? Then it may do nothing that
/// could carry what's in them out of Luna.
pub fn uses_accounts(kind: &Kind) -> bool {
    connection(kind).is_some_and(|c| c["way"] == "account")
}

/// The script a kind runs on its site, read from its own folder (capped in size).
pub fn site_script(kind: &Kind) -> Option<String> {
    site_home(kind)?;
    let path = dir().join(&kind.id).join(kind.site.as_ref()?.script.trim());
    let resolved = path.canonicalize().ok()?;
    let folder = dir().join(&kind.id).canonicalize().ok()?;
    (resolved.starts_with(&folder) && std::fs::metadata(&resolved).ok()?.len() <= MAX_SITE_SCRIPT)
        .then(|| std::fs::read_to_string(&resolved).ok()).flatten()
}

/// The choices a kind offers, valid ones only, each once (at most twelve).
pub fn options(kind: &Kind) -> Vec<KindOption> {
    let mut out: Vec<KindOption> = Vec::new();
    for o in &kind.options {
        let id = o.id.trim().to_string();
        let label: String = o.label.trim().chars().filter(|c| !c.is_control()).take(40).collect();
        if valid_id(&id) && !label.is_empty() && !out.iter().any(|x| x.id == id) && out.len() < 12 {
            out.push(KindOption { id, label, default: o.default });
        }
    }
    out
}

/// This Luna's version, for a kind's `needsLuna`.
pub const LUNA_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Stable Luna releases are compared as three numeric components.
fn version_parts(v: &str) -> Option<[u64; 3]> {
    let mut parts = [0; 3];
    let mut components = v.split('.');
    for part in &mut parts {
        let s = components.next()?;
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *part = s.parse().ok()?;
    }
    components.next().is_none().then_some(parts)
}

/// The Luna version a kind needs, if that's newer than this one (or isn't a version at all).
pub fn needs_newer(kind: &Kind) -> Option<String> {
    let wanted = kind.needs_luna.trim();
    if wanted.is_empty() {
        return None;
    }
    match (version_parts(wanted), version_parts(LUNA_VERSION)) {
        (Some(w), Some(have)) if w <= have => None,
        _ => Some(wanted.to_string()),
    }
}

/// Why a kind can't be used by this Luna, shown in package details and on its bubble.
pub fn needs_newer_message(kind: &Kind) -> Option<String> {
    needs_newer(kind).map(|v| format!("{} needs Luna {v} or newer.", kind.name))
}

/// A host a kind may name in `network`: a plain domain name, nothing else.
pub fn valid_host(h: &str) -> bool {
    h.len() <= 253 && h.contains('.') && !h.starts_with('.') && !h.ends_with('.')
        && h.split('.').all(|l| !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

/// The sites a kind asks for (at most eight, valid names only, each once).
pub fn network_hosts(kind: &Kind) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for h in &kind.network {
        let h = h.trim().to_ascii_lowercase();
        if valid_host(&h) && !hosts.contains(&h) && hosts.len() < 8 {
            hosts.push(h);
        }
    }
    hosts
}

/// What a kind can do, for you to see before adding it (Settings shows it in words).
pub fn capabilities(kind: &Kind, has_animations: bool) -> serde_json::Value {
    serde_json::json!({
        "network": network_hosts(kind),
        "background": background_page(kind).is_some(),
        "notices": kind.desktop_notices,
        "bubble": kind.bubble,
        "preload": kind.preload,
        "reminders": kind.reminders == "checklist",
        "animations": has_animations,
        "needsNewer": needs_newer(kind),
        "site": site_home(kind).map(|o| o.trim_start_matches("https://").to_string()),
        "connect": connection(kind),
    })
}

/// The background page a kind names, if it's a page in its own folder.
pub fn background_page(kind: &Kind) -> Option<String> {
    let page = kind.background.trim();
    (safe_relative(page) && page.ends_with(".html")).then(|| page.to_string())
}

/// Whether an installed kind has any animations of its own.
pub fn has_animations(id: &str) -> bool {
    valid_id(id) && std::fs::read_dir(dir().join(id).join("animations")).is_ok_and(|mut d| {
        d.any(|e| e.is_ok_and(|e| e.path().extension().is_some_and(|x| x == "png")))
    })
}

/// One bubble's private name (lowercase hex SHA-256 of `[kind, target]` as compact JSON),
/// so files about it never depend on where its kept file lives.
pub fn identity_key(kind: &str, target: &str) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    let digest = Sha256::digest(serde_json::to_vec(&(kind, target)).map_err(|e| e.to_string())?);
    let mut key = String::with_capacity(64);
    for byte in digest {
        write!(&mut key, "{byte:02x}").expect("writing to a string cannot fail");
    }
    Ok(key)
}

/// How kinds are made (written beside them, for you and for an agent asked to make one).
const README: &str = include_str!("../../ui/kinds/README.md");

/// Luna's own part of every kind's page, served at `/_luna/…`.
const KIT: &[(&str, &str, &[u8])] = &[
    ("kit.js", "text/javascript", include_bytes!("../../ui/kinds/kit.js")),
    ("kit.css", "text/css", include_bytes!("../../ui/kinds/kit.css")),
    ("fonts/manrope-500.woff2", "font/woff2", include_bytes!("../../ui/fonts/manrope-latin-500-normal.woff2")),
    ("fonts/manrope-600.woff2", "font/woff2", include_bytes!("../../ui/fonts/manrope-latin-600-normal.woff2")),
    ("fonts/manrope-700.woff2", "font/woff2", include_bytes!("../../ui/fonts/manrope-latin-700-normal.woff2")),
];

/// The address kinds' pages are served from.
pub const SCHEME: &str = "luna-kind";

/// What a kind's page may do: run its own scripts and styles, show pictures, nothing else
/// (nothing fetched, nothing sent).
pub const PAGE_POLICY: &str = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'none'; form-action 'none'";

/// Where kinds live.
pub fn dir() -> PathBuf {
    std::env::var_os("LUNA_KINDS").map(PathBuf::from).unwrap_or_else(|| crate::config::config_dir().unwrap_or_default().join("kinds"))
}

/// A folder name that can be a kind's id (and nothing that leaves the kinds folder).
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A path inside a kind's folder: `view.html`, `fonts/a.woff2`. No empty, hidden (`.x`)
/// or parent parts, and no drive or backslash, so it can never leave the folder.
pub(crate) fn safe_relative(path: &str) -> bool {
    !path.is_empty() && path.len() <= 200
        && path.split('/').all(|part| !part.is_empty() && !part.starts_with('.') && !part.contains(['\\', ':']))
}

/// Prepare local widget storage without installing or changing widgets.
pub fn prepare_directory() {
    let root = dir();
    if std::fs::create_dir_all(&root).is_ok() {
        let _ = std::fs::write(root.join("README.md"), README);
    }
}

fn read(root: &Path, id: &str) -> Option<Kind> {
    let text = std::fs::read_to_string(root.join(id).join("kind.json")).ok()?;
    let mut k: Kind = serde_json::from_str(&text).ok()?;
    k.id = id.to_string();
    if k.name.trim().is_empty() {
        k.name = id.to_string();
    }
    Some(k)
}

/// A usable kind: a valid folder name with a readable manifest and a page. Anything
/// less is left out, so a missing or broken widget is not offered as a starting widget.
fn usable(root: &Path, id: &str) -> Option<Kind> {
    (valid_id(id) && root.join(id).join("view.html").is_file()).then(|| read(root, id)).flatten()
}

/// Every usable kind there is, by name.
pub fn list() -> Vec<Kind> {
    let root = dir();
    let mut kinds: Vec<Kind> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| usable(&root, &e.file_name().to_string_lossy()))
        .collect();
    kinds.sort_by_key(|k| k.name.to_lowercase());
    kinds
}

/// A checked package path. Validation does not touch either the package or its data.
pub(crate) struct KindDeletion<'a> {
    id: &'a str,
    path: PathBuf,
}

impl KindDeletion<'_> {
    pub(crate) fn recycle(self) -> Result<(), String> {
        crate::util::to_recycle_bin(&self.path)?;
        // Only downloaded copies, never the user's saved widget file.
        if let Some(cache) = cache_dir(self.id) {
            let _ = std::fs::remove_dir_all(cache);
        }
        Ok(())
    }
}

pub(crate) fn prepare_delete<'a>(id: &'a str, kept: impl Iterator<Item = &'a str>) -> Result<KindDeletion<'a>, String> {
    let root = dir();
    let folder = root.join(id);
    let missing = || "That widget isn't installed.".to_string();
    if !valid_id(id) {
        return Err(missing());
    }
    let meta = std::fs::symlink_metadata(&folder).map_err(|_| missing())?;
    if !meta.is_dir() || usable(&root, id).is_none() {
        return Err(missing());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("Luna can't delete a linked widget folder.".into());
        }
    }
    let resolved = folder.canonicalize().map_err(|e| e.to_string())?;
    if kept.filter_map(|p| Path::new(p).canonicalize().ok()).any(|p| p.starts_with(&resolved)) {
        return Err("Move the bubble's saved file out of the widget folder first.".into());
    }
    Ok(KindDeletion { id, path: resolved })
}

/// One usable kind, by its folder name.
pub fn find(id: &str) -> Option<Kind> {
    usable(&dir(), id)
}

/// Its picture for Luna's menu, if it has one.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn icon(id: &str) -> Option<PathBuf> {
    valid_id(id).then(|| dir().join(id).join("icon.png")).filter(|p| p.is_file())
}

/// Where bubbles keep their files, unless you choose somewhere else: Documents\Luna.
pub fn keep_dir() -> PathBuf {
    if std::env::var_os("LUNA_ISOLATED_PROFILE").is_some() {
        return crate::config::config_dir().unwrap_or_default().join("files");
    }
    dirs::document_dir().unwrap_or_else(crate::util::home_dir).join("Luna")
}

/// The ending of the files a bubble of this kind keeps (".md"; ".txt" if it doesn't say).
pub fn extension(kind: &Kind) -> String {
    Path::new(&kind.file).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_else(|| ".txt".into())
}

/// The address of a kind's page (as the chat's page reaches it on this system).
pub fn page_url(id: &str) -> String {
    if cfg!(windows) {
        format!("http://{SCHEME}.localhost/{id}/")
    } else {
        format!("{SCHEME}://localhost/{id}/")
    }
}

/// Answer a request for something on a kind's page: Luna's kit (`/_luna/…`), the page
/// itself (`/<id>/`, the kit put in), or a file beside it (`/<id>/<file>`).
pub fn serve(path: &str) -> (u16, &'static str, Vec<u8>) {
    let path = path.trim_start_matches('/');
    if let Some(name) = path.strip_prefix("_luna/") {
        return KIT.iter().find(|(n, ..)| *n == name).map(|(_, mime, b)| (200, *mime, b.to_vec())).unwrap_or((404, "text/plain", vec![]));
    }
    // A Customize draft's reviewed snapshot: `/_draft/<snapshot>/<file>`.
    let (draft, path) = match path.strip_prefix("_draft/") {
        Some(rest) => (true, rest),
        None => (false, path),
    };
    let (id, rest) = path.split_once('/').unwrap_or((path, ""));
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    if !(rest.is_empty() || safe_relative(rest)) || (!draft && !valid_id(id)) {
        return (404, "text/plain", vec![]);
    }
    if draft {
        let name = if rest.is_empty() { "view.html" } else { rest };
        let Some(bytes) = crate::widget_workspace::preview_file(id, name) else {
            return (404, "text/plain", vec![]);
        };
        if name.ends_with(".html") {
            return match std::str::from_utf8(&bytes) {
                Ok(html) => (200, "text/html", with_kit(html).into_bytes()),
                Err(_) => (404, "text/plain", vec![]),
            };
        }
        return (200, mime_of(name), bytes);
    }
    let base = dir().join(id);
    if rest.is_empty() || rest.ends_with(".html") {
        let page = if rest.is_empty() { "view.html" } else { rest };
        let Ok(html) = std::fs::read_to_string(base.join(page)) else { return (404, "text/plain", vec![]) };
        return (200, "text/html", with_kit(&html).into_bytes());
    }
    // The kind's own files first; then what its background page saved (see `cache_write`).
    let file = std::fs::read(base.join(rest)).or_else(|e| cache_file(id, rest).ok_or(e).and_then(std::fs::read));
    match file {
        Ok(b) => (200, mime_of(rest), b),
        Err(_) => (404, "text/plain", vec![]),
    }
}

/// The address of a Customize draft's page, for its preview.
pub fn draft_url(token: &str) -> String {
    page_url(&format!("_draft/{token}"))
}

/// Preview may only load assets from its snapshot and Luna's kit, not other widget pages.
/// An installed widget's page policy when it may show pictures from allowed sites: only
/// the `network` hosts it still asks for and you allowed (https). None: `PAGE_POLICY`.
pub(crate) fn page_policy(id: &str, granted: &[String]) -> Option<String> {
    if !valid_id(id) || granted.is_empty() { return None; }
    let kind = find(id)?;
    let hosts: Vec<String> = network_hosts(&kind).into_iter().filter(|h| granted.contains(h)).map(|h| format!("https://{h}")).collect();
    (!hosts.is_empty()).then(|| PAGE_POLICY.replace("img-src 'self' data:", &format!("img-src 'self' data: {}", hosts.join(" "))))
}

pub(crate) fn draft_policy(path: &str) -> Option<String> {
    let (token, _) = path.trim_start_matches('/').strip_prefix("_draft/")?.split_once('/')?;
    let (id, fingerprint) = token.rsplit_once('-')?;
    if !crate::widget_workspace::valid_id(id) || fingerprint.len() != 32
        || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let draft = draft_url(token);
    let kit = page_url("_luna");
    Some(format!("default-src 'none'; script-src 'unsafe-inline' {draft} {kit}kit.js; \
        style-src 'unsafe-inline' {draft} {kit}kit.css; img-src {draft} data:; \
        font-src {draft} {kit}fonts/; connect-src 'none'; form-action 'none'; base-uri 'none'"))
}

// ---------- what a background page keeps beside its kind ----------

const CACHE_FILE_MAX: usize = 2 * 1024 * 1024;
const CACHE_TOTAL_MAX: u64 = 64 * 1024 * 1024;
const CACHE_FILES_MAX: usize = 6000;

/// Where a kind's background page keeps files: beside Luna's settings, not in the kind's
/// folder, so an update of the kind keeps them. Deleting the kind deletes them.
pub fn cache_dir(id: &str) -> Option<PathBuf> {
    valid_id(id).then(|| crate::config::config_dir().unwrap_or_default().join("widget-cache").join(id))
}

/// A name a background page may save under: `logos/123.png`, `season/fa-cup.js`. Lowercase,
/// at most three parts, and only pictures, scripts or data.
pub fn cache_name(name: &str) -> bool {
    safe_relative(name) && name.len() <= 120 && name.split('/').count() <= 3
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.' | b'/'))
        && matches!(name.rsplit('.').next(), Some("png" | "jpg" | "gif" | "webp" | "js" | "json"))
}

fn cache_file(id: &str, name: &str) -> Option<PathBuf> {
    cache_name(name).then(|| cache_dir(id)).flatten().map(|d| d.join(name))
}

fn cache_usage(dir: &Path) -> (u64, usize) {
    let (mut bytes, mut files) = (0, 0);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.metadata() {
                Ok(m) if m.is_dir() => stack.push(e.path()),
                Ok(m) => { bytes += m.len(); files += 1; }
                Err(_) => {}
            }
        }
    }
    (bytes, files)
}

/// Save one of a background page's files, whole or not at all, within its kind's allowance.
pub fn cache_write(id: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
    let file = cache_file(id, name).ok_or("That isn't a name a widget can save under.")?;
    if bytes.len() > CACHE_FILE_MAX {
        return Err("That file is too big for a widget's cache.".into());
    }
    let root = cache_dir(id).unwrap_or_default();
    let old = std::fs::metadata(&file).map(|m| m.len()).ok();
    let (used, files) = cache_usage(&root);
    if used - old.unwrap_or(0) + bytes.len() as u64 > CACHE_TOTAL_MAX || (old.is_none() && files >= CACHE_FILES_MAX) {
        return Err("The widget's cache is full.".into());
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    crate::util::write_atomic(&file, bytes).map_err(|e| e.to_string())
}

/// A background page's saved text file, if it has one.
pub fn cache_read(id: &str, name: &str) -> Option<String> {
    let file = cache_file(id, name)?;
    (std::fs::metadata(&file).ok()?.len() as usize <= CACHE_FILE_MAX).then(|| std::fs::read_to_string(file).ok()).flatten()
}

/// The names a background page saved in one of its folders (`logos`), or at its top.
pub fn cache_list(id: &str, folder: &str) -> Vec<String> {
    let Some(root) = cache_dir(id) else { return vec![] };
    let at = if folder.is_empty() { Some(root) } else { (safe_relative(folder) && folder.split('/').count() <= 2).then(|| root.join(folder)) };
    let mut names: Vec<String> = at.into_iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .map(|n| if folder.is_empty() { n } else { format!("{folder}/{n}") })
        .filter(|n| cache_name(n))
        .collect();
    names.sort();
    names
}

/// A picture's kind and size from its first bytes: only PNG, JPEG, GIF and WebP are kept.
pub fn picture(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    let be = |i: usize| -> Option<u32> { Some(u32::from_be_bytes(bytes.get(i..i + 4)?.try_into().ok()?)) };
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR") {
        return Some(("png", be(16)?, be(20)?));
    }
    if bytes.starts_with(b"\xff\xd8\xff") { return Some(("jpg", 0, 0)); }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let le = |i: usize| bytes.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as u32);
        return Some(("gif", le(6)?, le(8)?));
    }
    if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" { return Some(("webp", 0, 0)); }
    None
}

/// The page with Luna's kit put in first, so `luna` and her look are there before it runs.
fn with_kit(html: &str) -> String {
    let kit = r#"<meta charset="utf-8"><meta name="color-scheme" content="light dark"><link rel="stylesheet" href="/_luna/kit.css"><script src="/_luna/kit.js"></script>"#;
    match html.find("<head>") {
        Some(i) => format!("{}{kit}{}", &html[..i + 6], &html[i + 6..]),
        None => format!("<!doctype html><head>{kit}</head>{html}"),
    }
}

fn mime_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "html" => "text/html",
        "json" => "application/json",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

// ---------- the file a bubble keeps ----------

/// A bubble's file as it is now: its text, and a stamp that changes when it does (0: it
/// isn't there yet).
#[derive(Serialize, Debug, PartialEq)]
pub struct Kept {
    pub text: String,
    pub stamp: u64,
}

/// Has it changed since? (Its stamp: 0 when it isn't there.)
pub fn stamp(path: &Path) -> u64 {
    std::fs::metadata(path)
        .ok()
        .map(|m| {
            let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos() as u64).unwrap_or(1);
            t ^ m.len().rotate_left(48)
        })
        .unwrap_or(0)
}

/// A bubble's private preferences: not widget assets or its kept file. Keyed by both fixed
/// parts of the bubble's identity (see `identity_key`), so an update, a move in the menu or a
/// restart doesn't reset them and another bubble can't reach them.
pub fn preferences(root: &Path, kind: &str, target: &str, text: Option<&str>) -> Result<String, String> {
    use std::io::{Read, Write};
    const LIMIT: u64 = 32 * 1024;
    let key = identity_key(kind, target)?;
    let dir = root.join("widget-preferences");
    if text.is_some() {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    } else if !dir.exists() {
        return Ok(String::new());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let dir = dir.canonicalize().map_err(|e| e.to_string())?;
    if dir != root.join("widget-preferences") {
        return Err("Invalid widget preferences directory.".into());
    }
    let file = dir.join(format!("{key}.txt"));
    match std::fs::symlink_metadata(&file) {
        Ok(m) if !m.is_file() || m.len() > LIMIT || file.canonicalize().ok().as_ref() != Some(&file) =>
            return Err("Invalid widget preferences file.".into()),
        Ok(_) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && text.is_none() => return Ok(String::new()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    if let Some(text) = text {
        if text.len() as u64 > LIMIT {
            return Err("Widget preferences are too big.".into());
        }
        // Write a new file first, so a failed write never leaves a partial save.
        let tmp = dir.join(format!("{key}.{}.new", std::process::id()));
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| e.to_string())?;
        let written = f.write_all(text.as_bytes()).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = written.and_then(|_| std::fs::rename(&tmp, &file)) {
            let _ = std::fs::remove_file(tmp);
            return Err(e.to_string());
        }
        return Ok(String::new());
    }
    let mut saved = String::new();
    std::fs::File::open(file).and_then(|f| f.take(LIMIT + 1).read_to_string(&mut saved)).map_err(|e| e.to_string())?;
    if saved.len() as u64 > LIMIT {
        return Err("Widget preferences are too big.".into());
    }
    Ok(saved)
}

/// A widget bubble is gone for good (its shortcut deleted, or its widget): its private
/// preferences go too, so a later bubble with the same file never inherits them.
pub fn forget_preferences(root: &Path, kind: &str, target: &str) {
    let Ok(key) = identity_key(kind, target) else { return };
    let file = root.join("widget-preferences").join(format!("{key}.txt"));
    if std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(file);
    }
}

/// The largest file a bubble keeps (it's for lists and notes, not documents).
const MAX_KEPT: u64 = 1 << 20;

pub fn kept(path: &Path) -> Result<Kept, String> {
    let stamp = stamp(path);
    if stamp == 0 {
        return Ok(Kept { text: String::new(), stamp });
    }
    if std::fs::metadata(path).map(|m| m.len() > MAX_KEPT).unwrap_or(false) {
        return Err("That file is too big for a bubble.".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    Ok(Kept { text, stamp })
}

pub fn keep(path: &Path, text: &str) -> Result<u64, String> {
    if text.len() as u64 > MAX_KEPT {
        return Err("That's too much for a bubble.".into());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    // whole or not at all: a crash mid-save never leaves a cut-off list
    crate::util::write_atomic(path, text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(stamp(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-kinds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn deleting_a_kind_takes_its_folder_and_leaves_kept_files() {
        let _env = crate::tests::env_lock();
        let d = temp("delete");
        std::env::set_var("LUNA_KINDS", &d);
        std::fs::create_dir_all(d.join("notes/fonts")).unwrap();
        std::fs::write(d.join("notes/kind.json"), r#"{"name":"Notes","file":"Notes.md"}"#).unwrap();
        std::fs::write(d.join("notes/view.html"), "<p>notes</p>").unwrap();
        std::fs::write(d.join("notes/fonts/a.woff2"), "font").unwrap();
        let kept = d.join("Notes.md");
        std::fs::write(&kept, "- [ ] keep me").unwrap();
        let inside = d.join("notes/Inside.md");
        std::fs::write(&inside, "keep me too").unwrap();
        assert!(prepare_delete("notes", inside.to_str().into_iter()).is_err());
        assert!(inside.is_file());
        std::fs::rename(&inside, d.join("Inside.md")).unwrap();
        let prepared = prepare_delete("notes", kept.to_str().into_iter()).unwrap();
        assert!(d.join("notes/view.html").is_file(), "validation alone never recycles the package");
        prepared.recycle().unwrap();
        assert!(!d.join("notes").exists() && find("notes").is_none());
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "- [ ] keep me");
        for not_installed in ["notes", "../outside", "Not-An-Id", ""] {
            assert!(prepare_delete(not_installed, std::iter::empty()).is_err(), "{not_installed}");
        }
        std::env::remove_var("LUNA_KINDS");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn startup_leaves_local_widgets_and_data_alone() {
        let _env = crate::tests::env_lock();
        let d = temp("install");
        std::env::set_var("LUNA_KINDS", &d);
        prepare_directory();
        assert!(d.join("README.md").is_file() && list().is_empty());
        std::fs::create_dir_all(d.join("todo")).unwrap();
        let manifest = r#"{"name":"Local list","file":"To-do.md","reminders":"checklist","version":1}"#;
        std::fs::write(d.join("todo/kind.json"), manifest).unwrap();
        std::fs::write(d.join("todo/view.html"), "<p>mine</p>").unwrap();
        std::fs::write(d.join("To-do.md"), "- [ ] Keep my list").unwrap();
        prepare_directory();
        assert_eq!(find("todo").unwrap().reminders, "checklist");
        assert_eq!(std::fs::read_to_string(d.join("todo/kind.json")).unwrap(), manifest);
        assert_eq!(std::fs::read_to_string(d.join("todo/view.html")).unwrap(), "<p>mine</p>");
        assert_eq!(std::fs::read_to_string(d.join("To-do.md")).unwrap(), "- [ ] Keep my list");
        std::fs::remove_file(d.join("todo/view.html")).unwrap();
        assert!(find("todo").is_none() && list().is_empty());
        assert!(d.join("To-do.md").is_file());
        // your own kinds are listed by name; a folder that isn't a kind isn't
        for (id, name) in [("habits", "Habits"), ("notes", "Notes")] {
            std::fs::create_dir_all(d.join(id)).unwrap();
            std::fs::write(d.join(id).join("kind.json"), format!(r#"{{"name":"{name}","file":"{name}.md"}}"#)).unwrap();
            std::fs::write(d.join(id).join("view.html"), "<p>kind</p>").unwrap();
        }
        std::fs::create_dir_all(d.join("Not A Kind")).unwrap();
        let names: Vec<String> = list().into_iter().map(|k| k.name).collect();
        assert_eq!(names, vec!["Habits", "Notes"]);
        assert_eq!(extension(&find("habits").unwrap()), ".md");
        assert_eq!(extension(&Kind::default()), ".txt");
        std::env::remove_var("LUNA_KINDS");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_kinds_page_gets_the_kit_and_nothing_outside_its_folder() {
        let _env = crate::tests::env_lock();
        let d = temp("serve");
        std::env::set_var("LUNA_KINDS", &d);
        std::fs::create_dir_all(d.join("notes")).unwrap();
        std::fs::write(d.join("notes/view.html"), "<html><head><title>n</title></head><body>hi</body></html>").unwrap();
        std::fs::write(d.join("notes/pic.png"), b"png").unwrap();
        std::fs::write(d.join("secret.txt"), b"no").unwrap();
        let (code, mime, body) = serve("/notes/");
        let page = String::from_utf8(body).unwrap();
        assert_eq!((code, mime), (200, "text/html"));
        assert!(page.starts_with("<html><head><meta charset") && page.contains("/_luna/kit.js") && page.contains("<body>hi</body>"));
        assert_eq!(serve("/notes/pic.png"), (200, "image/png", b"png".to_vec()));
        assert_eq!(serve("/_luna/kit.js").0, 200);
        for bad in ["/notes/../secret.txt", "/../secret.txt", "/notes/..", "/NOTES/", "/notes/.hidden", "/notes/C:/x", "/_luna/nope.js"] {
            assert_eq!(serve(bad).0, 404, "{bad}");
        }
        // A preview only serves the reviewed in-memory snapshot (not workspace files).
        let id = "w-0123456789abcdef01234567-abcdef01abcdef01abcdef01abcdef01";
        let policy = draft_policy(&format!("/_draft/{id}/")).unwrap();
        assert!(policy.contains("default-src 'none'") && policy.contains(&draft_url(id)));
        assert!(!policy.contains(&page_url("notes")));
        crate::widget_workspace::test_preview(id, b"<html><head></head><body>draft</body></html>");
        let (code, _, body) = serve(&format!("/_draft/{id}/"));
        let page = String::from_utf8(body).unwrap();
        assert!(code == 200 && page.contains("/_luna/kit.js") && page.contains("draft"));
        assert!(draft_url(id).ends_with(&format!("/_draft/{id}/")));
        for bad in [format!("/_draft/{id}/../AGENTS.md"), "/_draft/w-1/".into(), "/_draft/../notes/".into()] {
            assert_eq!(serve(&bad).0, 404, "{bad}");
        }
        assert_eq!(serve(&format!("/_draft/{id}/bubble.json")).0, 404);
        assert_eq!(serve(&format!("/_draft/{id}/view.html")).0, 200);
        std::env::remove_var("LUNA_KINDS");
    }

    #[test]
    fn a_kind_says_which_luna_it_needs_and_which_sites_it_wants() {
        let k = |needs: &str| Kind { name: "W".into(), needs_luna: needs.into(), ..Default::default() };
        assert_eq!(needs_newer(&k("")), None);
        assert_eq!(needs_newer(&k(LUNA_VERSION)), None);
        assert_eq!(needs_newer(&k("0.0.1")), None);
        assert_eq!(needs_newer(&k("99.0.0")), Some("99.0.0".into()));
        assert_eq!(needs_newer(&k("0.0.1.bad")), Some("0.0.1.bad".into()));
        assert_eq!(needs_newer(&k("not a version")), Some("not a version".into()));
        assert_eq!(needs_newer_message(&k("99.1.0")).unwrap(), "W needs Luna 99.1.0 or newer.");
        let sites = Kind { network: ["API.weather.com", "https://x.com", "*.bad.com", "localhost", "site.espn.com", "api.weather.com", "-a.com"].map(String::from).to_vec(), ..Default::default() };
        assert_eq!(network_hosts(&sites), vec!["api.weather.com", "site.espn.com"]);
        let caps = capabilities(&sites, true);
        assert_eq!(caps["network"], serde_json::json!(["api.weather.com", "site.espn.com"]));
        assert_eq!(caps["animations"], true);
    }

    #[test]
    fn luna_works_out_how_a_widget_is_connected() {
        let read = |json: &str| connection(&serde_json::from_str::<Kind>(json).unwrap());
        let way = |json: &str| read(json).map(|c| c["way"].as_str().unwrap().to_string());
        assert_eq!(read(r#"{"name":"To-do"}"#), None);
        let shop = r#""site":{"home":"https://Shop.example.com/orders","script":"bridge.js"}"#;
        assert_eq!(read(&format!(r#"{{{shop},"connect":{{"why":" Track\n your parcels "}}}}"#)),
            Some(serde_json::json!({ "way": "site", "host": "shop.example.com", "why": "Track your parcels" })));
        assert_eq!(way(&format!("{{{shop}}}")).as_deref(), Some("site"), "an older widget needs no change");
        assert_eq!(read(r#"{"connect":{"why":"Mail","services":["microsoft","google","google"],"uses":["mail.see"]}}"#),
            Some(serde_json::json!({ "way": "account", "services": ["google", "microsoft"], "uses": ["mail.see"], "why": "Mail" })));
        assert_eq!(way(r#"{"connect":{"key":"api.weather.com"}}"#).as_deref(), Some("key"));
        for bad in [
            r#"{"connect":{}}"#.to_string(),
            r#"{"connect":{"services":["other"],"uses":["mail.see"]}}"#.into(),
            r#"{"connect":{"services":["google"],"uses":["mail.see","mail.everything"]}}"#.into(),
            r#"{"connect":{"services":["google"]}}"#.into(),
            r#"{"connect":{"key":"https://api.weather.com/v1"}}"#.into(),
            r#"{"site":{"home":"http://shop.example.com","script":"bridge.js"}}"#.into(),
            format!(r#"{{{shop},"connect":{{"key":"api.weather.com"}}}}"#),
            r#"{"connect":{"key":"api.weather.com","services":["google"],"uses":["mail.see"]}}"#.into(),
            r#"{"connect":{"services":["google"],"uses":["mail.see"]},"network":["example.com"]}"#.into(),
            r#"{"connect":{"services":["google"],"uses":["mail.see"]},"background":"work.html"}"#.into(),
        ] {
            assert_eq!(way(&bad).as_deref(), Some("unknown"), "{bad}");
        }
        let mail = |json: &str| uses_accounts(&serde_json::from_str::<Kind>(json).unwrap());
        assert!(mail(r#"{"connect":{"services":["google"],"uses":["mail.see"]}}"#));
        assert_eq!(read(r#"{"connect":{"services":["google"],"uses":["mail.open"]}}"#).unwrap()["uses"], serde_json::json!(["mail.see", "mail.open"]), "with what it needs");
        assert!(mail(r#"{"connect":{"services":["google"],"uses":["tasks.see"]}}"#));
        assert!(!mail(r#"{"connect":{"services":["google"],"uses":["tasks.complete"]}}"#) && !mail(&format!("{{{shop}}}")));
        let long = Kind { connect: Some(KindConnect { why: "a".repeat(500), ..Default::default() }), ..Default::default() };
        assert_eq!(connection(&long).unwrap()["why"].as_str().unwrap().len(), 90);
    }

    #[test]
    fn a_background_cache_keeps_only_safe_names_and_real_pictures() {
        for ok in ["logos/123.png", "season/fa-cup.js", "catalogue.json", "a/b/c.json"] {
            assert!(cache_name(ok), "{ok}");
        }
        for bad in ["", "../x.png", "logos/X.png", "a/b/c/d.png", "view.html", "x.exe", ".hidden.json", "a\\b.png"] {
            assert!(!cache_name(bad), "{bad}");
        }
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(32u32.to_be_bytes());
        png.extend(32u32.to_be_bytes());
        assert_eq!(picture(&png), Some(("png", 32, 32)));
        assert_eq!(picture(b"GIF89a\x10\0\x08\0"), Some(("gif", 16, 8)));
        assert_eq!(picture(b"<html>"), None);
    }

    #[test]
    fn manifest_reads_version_and_preload_and_defaults_them() {
        let root = temp("manifest");
        for (id, manifest) in [("fast", r#"{"name":"Fast","version":25,"preload":true}"#), ("plain", r#"{"name":"Plain"}"#)] {
            std::fs::create_dir_all(root.join(id)).unwrap();
            std::fs::write(root.join(id).join("kind.json"), manifest).unwrap();
            std::fs::write(root.join(id).join("view.html"), "<p>hi</p>").unwrap();
        }
        let fast = usable(&root, "fast").unwrap();
        assert_eq!((fast.version, fast.preload), (25, true));
        let plain = usable(&root, "plain").unwrap();
        assert_eq!((plain.version, plain.preload), (0, false));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preferences_survive_reopen_without_touching_the_kept_file() {
        let root = temp("preferences");
        std::fs::create_dir_all(&root).unwrap();
        let feed = root.join("kept.json");
        std::fs::write(&feed, "fixture data").unwrap();
        let target = feed.to_str().unwrap();
        assert_eq!(preferences(&root, "example", target, None).unwrap(), "");
        preferences(&root, "example", target, Some("first setting")).unwrap();
        assert_eq!(preferences(&root, "example", target, None).unwrap(), "first setting");
        preferences(&root, "example", target, Some("second setting")).unwrap();
        assert!(preferences(&root, "example", target, Some(&"x".repeat(32 * 1024 + 1))).is_err());
        assert_eq!(preferences(&root, "example", target, None).unwrap(), "second setting");
        assert_eq!(preferences(&root, "other-kind", target, None).unwrap(), "");
        assert_eq!(preferences(&root, "example", "other-target", None).unwrap(), "");
        // gone for good: forgotten, and only that bubble's
        preferences(&root, "other-kind", target, Some("kept")).unwrap();
        forget_preferences(&root, "example", target);
        assert_eq!(preferences(&root, "example", target, None).unwrap(), "");
        assert_eq!(preferences(&root, "other-kind", target, None).unwrap(), "kept");
        assert_eq!(std::fs::read_to_string(&feed).unwrap(), "fixture data");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_bubbles_file_is_kept_and_its_changes_noticed() {
        let d = temp("kept");
        let f = d.join("Luna/To-do.md");
        assert_eq!(kept(&f).unwrap(), Kept { text: String::new(), stamp: 0 });
        let s1 = keep(&f, "- [ ] one\n").unwrap();
        assert_ne!(s1, 0);
        assert_eq!(kept(&f).unwrap(), Kept { text: "- [ ] one\n".into(), stamp: s1 });
        // changed elsewhere (an agent, an editor): the stamp says so
        std::fs::write(&f, "- [ ] one\n- [ ] two\n").unwrap();
        assert_ne!(stamp(&f), s1);
    }
}
