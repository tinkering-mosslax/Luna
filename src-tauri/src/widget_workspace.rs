//! Customize workspaces.
//!
//! Each widget gets a folder of its own under `widget-workspaces`, named by a stable ID kept
//! on its bubble. Customize reuses Chat's presentation, not its execution authority:
//! the agent writes text with no tools (widget_edit.rs), and only Luna changes the draft.
//! The folder holds a draft of the widget in `widget/`:
//!
//! - `bubble.json`: the bubble's own settings (name, card text, which controls show...).
//! - the widget page's files (`kind.json`, `view.html`, ...) for a widget page, or for a
//!   website, app or new widget the agent turns into one.
//!
//! Luna never applies a draft on its own. Keep Changes (Add to Luna for a new widget)
//! applies exactly the draft that was reviewed, after checking it, and only what changed
//! since the draft began, so a setting changed meanwhile in Widget Settings survives.

use crate::agent::{lock, SharedAgent};
use crate::config::{self, Config, Shortcut, WidgetFeatures};
use crate::kinds::{self, Kind};
use crate::widget_edit::Draft;
use crate::{kind_package, widgets, R};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

const DRAFT: &str = "widget";
const SETTINGS: &str = "bubble.json";
const BASE: &str = "base.json";
/// One change to workspaces at a time (opening, keeping, discarding).
static WORK: Mutex<()> = Mutex::new(());

pub(crate) fn lock_drafts() -> R<std::sync::MutexGuard<'static, ()>> {
    WORK.lock().map_err(|_| "Customize is unavailable.".into())
}

/// Where workspaces live: beside Luna's settings.
pub(crate) fn root() -> PathBuf {
    std::env::var_os("LUNA_WIDGET_WORKSPACES").map(PathBuf::from)
        .unwrap_or_else(|| config::config_dir().unwrap_or_default().join("widget-workspaces"))
}

/// A workspace ID: `w-` and 24 lowercase hex digits. It is also the ID of a widget page
/// made in it, so retrying an interrupted Add never leaves a second copy.
pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 26 && id.starts_with("w-") && id[2..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let seed = format!("{:?}|{}|{}|{:p}", std::time::SystemTime::now(), std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed), &COUNT);
    let hash = Sha256::digest(seed.as_bytes());
    format!("w-{}", hash.iter().take(12).map(|b| format!("{b:02x}")).collect::<String>())
}

fn folder(id: &str) -> R<PathBuf> {
    if !valid_id(id) { return Err("That Customize folder isn't Luna's.".into()); }
    Ok(root().join(id))
}

/// Reviewed bytes only, never the agent's mutable directory. Keep a few versions so
/// another assessment (including one with no preview) can't break an already-open iframe.
const PREVIEW_SLOTS: usize = 4;
type Previews = std::collections::VecDeque<(String, Files)>;
static PREVIEW: Mutex<Previews> = Mutex::new(Previews::new());

fn remember_preview(cache: &mut Previews, token: String, files: Files) {
    cache.retain(|(key, _)| key != &token);
    cache.push_back((token, files));
    if cache.len() > PREVIEW_SLOTS { cache.pop_front(); }
}

pub(crate) fn preview_file(token: &str, name: &str) -> Option<Vec<u8>> {
    let cache = PREVIEW.lock().ok()?;
    let (_, files) = cache.iter().find(|(key, _)| key == token)?;
    files.iter().find(|(n, _)| n == name).map(|(_, b)| b.clone())
}

#[cfg(test)]
pub(crate) fn test_preview(token: &str, html: &[u8]) {
    remember_preview(&mut PREVIEW.lock().unwrap(), token.into(), vec![("view.html".into(), html.to_vec())]);
}

#[test]
fn a_reviewed_preview_survives_another_snapshot_and_the_cache_is_bounded() {
    let mut cache = Previews::new();
    let page = |body| vec![("view.html".into(), vec![body])];
    remember_preview(&mut cache, "first".into(), page(1));
    remember_preview(&mut cache, "second".into(), page(2));
    assert_eq!(cache.front().unwrap().1, page(1));
    remember_preview(&mut cache, "second".into(), page(2));
    assert_eq!(cache.len(), 2);
    for i in 0..PREVIEW_SLOTS {
        remember_preview(&mut cache, format!("new-{i}"), page(3));
    }
    assert_eq!(cache.len(), PREVIEW_SLOTS);
    assert!(!cache.iter().any(|(key, _)| key == "first"));
}

/// Whether workspace `id` belongs to a widget on Luna (not an unfinished new one).
fn owned(cfg: &Config, id: &str) -> bool {
    cfg.shortcuts.iter().any(|s| s.workspace.as_deref() == Some(id))
}

/// Where a chat's draft is. Every Customize chat of a widget on Luna has one of its own
/// (`.luna/drafts/<chat>`, laid out like the workspace), so a new chat always starts from the
/// widget as it is, and two chats never mix their changes. An unfinished new widget is one
/// draft: the workspace itself.
fn space(cfg: &Config, id: &str, chat: &str) -> R<PathBuf> {
    let ws = folder(id)?;
    Ok(if owned(cfg, id) && crate::sessions::is_authored(chat) { chat_space(&ws, chat) } else { ws })
}

fn chat_space(ws: &Path, chat: &str) -> PathBuf {
    ws.join(".luna").join("drafts").join(chat)
}

/// A deleted chat's draft goes with it.
pub(crate) fn forget_chat(cwd: &str, chat: &str) {
    if let Some(ws) = workspace_of(cwd).and_then(|id| folder(&id).ok()).filter(|_| crate::sessions::is_authored(chat)) {
        let _ = std::fs::remove_dir_all(chat_space(&ws, chat));
    }
}

fn installed_page(cfg: &Config, sc: &Shortcut) -> Option<(u32, Files)> {
    (!sc.kind.is_empty()).then(|| (kind_package::installed_version(&sc.kind).unwrap_or(0), installed_files(&sc.kind, cfg)))
}

/// A message is on its way in `chat`: its draft exists, begun from the widget as it is now
/// (an edited one stays as it was left). Caller holds the draft lock.
pub(crate) fn begin(cfg: &Config, id: &str, chat: &str) -> R<()> {
    let Some(sc) = cfg.shortcuts.iter().find(|s| s.workspace.as_deref() == Some(id)) else { return Ok(()) };
    if !crate::sessions::is_authored(chat) { return Err("This chat couldn't be saved, so nothing was changed.".into()); }
    prepare_customize(&space(cfg, id, chat)?, &live_bubble(sc), installed_page(cfg, sc)).map(|_| ())
}

/// Earlier versions kept one draft for all of a widget's chats. If it holds changes, they
/// belong to the last chat, which made them.
fn give_draft_to_its_chat(cfg: &Config, id: &str) {
    let changed = |s: Status| !s.changes.is_empty() || !s.problems.is_empty();
    if !assess(cfg, id, "").is_ok_and(|(s, _)| changed(s)) { return; }
    let Ok(ws) = folder(id) else { return };
    let Some(chat) = crate::sessions::newest_authored(&ws.join(".luna").join("chats")) else { return };
    let to = chat_space(&ws, &chat);
    if to.exists() { return; }
    let moved = std::fs::create_dir_all(to.join(".luna"))
        .and_then(|_| std::fs::rename(ws.join(".luna").join(BASE), to.join(".luna").join(BASE)))
        .and_then(|_| std::fs::rename(ws.join(DRAFT), to.join(DRAFT)));
    if let Err(e) = moved { crate::util::log(&format!("A widget draft stayed where it was: {e}")); }
}

/// Whether `path` is inside a Customize workspace (those chats aren't restored as Chat's own).
pub(crate) fn owns(path: &str) -> bool {
    let key = |p: &Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
    let root = key(&root());
    let path = key(Path::new(path));
    !path.is_empty() && path.starts_with(&format!("{root}/"))
}

/// At a process boundary, also recognize junctions/aliases of an authoring workspace.
pub(crate) fn restricted_path(path: &str) -> bool {
    if path.is_empty() { return false; }
    let key = |p: &Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
    let path = Path::new(path);
    let root = root();
    if owns(&path.to_string_lossy()) || key(path) == key(&root) { return true; }
    path.canonicalize().ok().zip(root.canonicalize().ok()).is_some_and(|(p, r)| {
        let (p, r) = (key(&p), key(&r));
        p == r || p.starts_with(&format!("{r}/"))
    })
}

/// The Customize folder a chat runs in (its ID), if it runs in one.
pub(crate) fn workspace_of(path: &str) -> Option<String> {
    let key = |p: &Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
    let base = key(&root()) + "/";
    key(Path::new(path)).strip_prefix(&base).and_then(|rest| rest.split('/').next())
        .filter(|id| valid_id(id)).map(str::to_owned)
}

/// Where Luna keeps what was said in the Customize folder `cwd` (see `sessions::keep_authored`).
pub(crate) fn chats_dir(cwd: &str) -> Option<PathBuf> {
    let ws = folder(&workspace_of(cwd)?).ok()?;
    ws.is_dir().then(|| ws.join(".luna").join("chats"))
}

/// Where a chat in a Customize folder belongs, for notices and chat lists: its widget's
/// Customize (active or archived) or an unfinished New Widget draft. None for a chat
/// outside the folders, or for one whose draft or widget is gone (`orphaned`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Place { Customize(String), NewWidget(String) }

pub(crate) fn chat_place(cfg: &Config, path: &str) -> Option<Place> {
    let id = workspace_of(path)?;
    if let Some(sc) = cfg.shortcuts.iter().chain(&cfg.archived_shortcuts).find(|s| s.workspace.as_deref() == Some(id.as_str())) {
        return Some(Place::Customize(sc.name.clone()));
    }
    read_base(&folder(&id).ok()?).filter(|b| b.adds).map(|b| Place::NewWidget(b.bubble.name.unwrap_or_default()))
}

impl Place {
    /// "To-do list (Customize)": who replied, on Luna's reply notice.
    pub(crate) fn speaker(&self) -> String {
        match self {
            Place::Customize(name) => format!("{name} (Customize)"),
            Place::NewWidget(name) if name.is_empty() => "New Widget".into(),
            Place::NewWidget(name) => format!("{name} (New Widget)"),
        }
    }
}

/// Desktop Reply may only advertise a chat that can be opened. Archived widgets
/// keep their unread state until restored, without an unopenable notice.
pub(crate) fn can_offer_reply(cfg: &Config, path: &str) -> bool {
    if !owns(path) { return true; }
    let Some(id) = workspace_of(path) else { return false; };
    if cfg.shortcuts.iter().any(|s| s.workspace.as_deref() == Some(&id)) { return true; }
    if cfg.archived_shortcuts.iter().any(|s| s.workspace.as_deref() == Some(&id)) { return false; }
    matches!(chat_place(cfg, path), Some(Place::NewWidget(_)))
}

/// A chat left in the folder of a deleted draft or widget: never restored or listed.
pub(crate) fn orphaned(cfg: &Config, path: &str) -> bool {
    owns(path) && chat_place(cfg, path).is_none()
}

// ---------- the bubble's own settings, as the agent sees them ----------

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Type {
    Website, App, File,
    // ("music": a draft base from when YouTube Music was built into Luna; it's a package now)
    #[serde(alias = "music")]
    Package,
    New,
}

/// `bubble.json`. Every key is optional so a draft may leave one out; an unknown key is
/// an error the agent can read and fix.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Bubble {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    ty: Option<Type>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    opens: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    open_button_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    card_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    open_directly: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    show_address: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    show_open_button: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    load_ahead: Option<bool>,
}

/// The fields of `bubble.json`, in the order changes are listed.
const FIELDS: [&str; 8] = ["name", "opens", "openButtonLabel", "cardText", "openDirectly", "showAddress",
    "showOpenButton", "loadAhead"];

fn field(b: &Bubble, name: &str) -> Value {
    serde_json::to_value(b).ok().and_then(|v| v.get(name).cloned()).unwrap_or(Value::Null)
}

fn set_field(b: &mut Bubble, name: &str, value: Value) -> R<()> {
    let mut v = serde_json::to_value(&*b).map_err(|e| e.to_string())?;
    if value.is_null() { v.as_object_mut().map(|o| o.remove(name)); } else { v[name] = value; }
    *b = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(())
}

/// Which fields a bubble of this type has. A widget page made from a website or app keeps
/// where it came from, so its Open button still has a label.
fn fields_for(ty: Type, page: bool, preload: bool) -> &'static [&'static str] {
    match (ty, page) {
        (Type::New, false) => &["name", "opens", "openButtonLabel", "cardText", "openDirectly", "showAddress"],
        (Type::Website | Type::App | Type::File, false) => &["name", "opens", "openButtonLabel", "cardText", "openDirectly", "showAddress"],
        (_, true) if preload => &["name", "opens", "openButtonLabel", "showOpenButton", "loadAhead"],
        (_, true) => &["name", "opens", "openButtonLabel", "showOpenButton"],
        (Type::Package, false) => &["name", "showOpenButton"],
    }
}

fn type_of(sc: &Shortcut) -> Type {
    if !sc.kind.is_empty() { return Type::Package; }
    match widgets::widget_of(sc) {
        widgets::Widget::App { .. } => Type::App,
        widgets::Widget::File { .. } => Type::File,
        widgets::Widget::Link { .. } => Type::Website,
        widgets::Widget::LaunchCard { .. } => match widgets::resolve_shortcut(sc) {
            widgets::TargetKind::Web(_) => Type::Website,
            widgets::TargetKind::Other => Type::File,
            _ => Type::App,
        },
        widgets::Widget::Kind { .. } => Type::Package,
    }
}

fn display_name(sc: &Shortcut, kind: Option<&Kind>) -> String {
    if !sc.name.trim().is_empty() { return sc.name.clone(); }
    if let Some(k) = kind { return k.name.clone(); }
    match type_of(sc) {
        Type::Website => widgets::site_of(&sc.target),
        _ => Path::new(&sc.target).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| sc.target.clone()),
    }
}

/// The bubble as it is on Luna now.
fn live_bubble(sc: &Shortcut) -> Bubble {
    let ty = type_of(sc);
    let kind = (!sc.kind.is_empty()).then(|| kinds::find(&sc.kind)).flatten();
    let f = sc.features.clone().unwrap_or_default();
    let label = || f.open_button_label.clone().or_else(|| sc.launch_label.clone()).unwrap_or_else(|| "Open".into());
    let mut b = Bubble { ty: Some(ty), name: Some(display_name(sc, kind.as_ref())), ..Default::default() };
    match ty {
        Type::Package => {
            b.opens = sc.opens.clone();
            b.open_button_label = sc.opens.as_ref().map(|_| label());
            b.show_open_button = Some(!f.hide_open);
            b.load_ahead = kind.filter(|k| k.preload).map(|_| !f.disable_preload);
        }
        _ => {
            b.opens = Some(sc.target.clone());
            b.open_button_label = Some(label());
            b.card_text = Some(f.note.clone().unwrap_or_default());
            b.open_directly = Some(widgets::opens_directly(sc, &widgets::widget_of(sc)));
            b.show_address = Some(!f.hide_destination);
        }
    }
    b
}

/// A bubble's settings as a shortcut: `sc` with `b` written into it.
fn write_bubble(sc: &mut Shortcut, b: &Bubble, page: bool) {
    let mut f: WidgetFeatures = sc.features.clone().unwrap_or_default();
    if let Some(name) = &b.name { sc.name = name.trim().to_string(); }
    if let Some(v) = b.show_open_button { f.hide_open = !v; }
    if let Some(v) = b.load_ahead { f.disable_preload = !v; }
    if let Some(label) = &b.open_button_label {
        f.open_button_label = Some(label.trim().to_string());
        if !page && sc.kind.is_empty() { sc.launch_label = Some(label.trim().to_string()); }
    }
    if !page {
        if let Some(text) = &b.card_text { f.note = Some(text.trim().to_string()).filter(|t| !t.is_empty()); }
        if let Some(v) = b.open_directly { f.open_directly = Some(v); }
        if let Some(v) = b.show_address { f.hide_destination = !v; }
    }
    sc.features = (f != WidgetFeatures::default()).then_some(f);
}

fn web_address(text: &str) -> Option<String> {
    let url = tauri::Url::parse(text.trim()).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some() && url.username().is_empty() && url.password().is_none())
        .then(|| text.trim().to_string())
}

/// Why `value` can't be this field, if it can't.
fn check_field(name: &str, value: &Value) -> Option<String> {
    let text = |max: usize, blank_ok: bool| match value.as_str() {
        Some(s) if s.chars().count() <= max && (blank_ok || !s.trim().is_empty())
            && !s.chars().any(|c| c.is_control() && !(blank_ok && c == '\n')) => None,
        _ => Some(format!("`{name}` must be text{} of at most {max} characters.", if blank_ok { "" } else { ", not empty," })),
    };
    match name {
        "name" => text(48, false),
        "openButtonLabel" => text(40, false),
        "cardText" => text(600, true),
        "opens" => match value.as_str().and_then(web_address) {
            Some(_) => None,
            None => Some("`opens` must be a full http or https address.".into()),
        },
        _ => (!value.is_boolean()).then(|| format!("`{name}` must be true or false.")),
    }
}

// ---------- the draft's files ----------

/// A widget page's files: path inside the page folder, and bytes.
type Files = Vec<(String, Vec<u8>)>;

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn hashes(files: &Files) -> BTreeMap<String, String> {
    files.iter().map(|(n, b)| (n.clone(), hash(b))).collect()
}

/// Every page file in `dir` (not `bubble.json`), refusing what couldn't be installed.
pub(crate) fn read_files(dir: &Path) -> Result<Files, String> {
    let mut files = Vec::new();
    let mut total = 0u64;
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((at, prefix)) = stack.pop() {
        match at.symlink_metadata() {
            Ok(m) if m.is_dir() && not_redirected(&m) => (),
            Err(e) if prefix.is_empty() && e.kind() == std::io::ErrorKind::NotFound => return Ok(files),
            _ => return Err("A widget page folder is missing or redirected.".into()),
        }
        let entries = std::fs::read_dir(&at).map_err(|e| e.to_string())?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if rel == SETTINGS { continue; }
            let meta = entry.path().symlink_metadata().map_err(|e| e.to_string())?;
            if !not_redirected(&meta) || !(meta.is_dir() || meta.is_file()) {
                return Err(format!("`{rel}` is not a plain file or directory."));
            }
            if !kinds::safe_relative(&rel) { return Err(format!("`{rel}`: names can't start with a dot or hold `\\` or `:`.")); }
            if meta.is_dir() { stack.push((entry.path(), rel)); continue; }
            total += meta.len();
            if files.len() >= kind_package::MAX_FILES || total > kind_package::MAX_BYTES {
                return Err(format!("A widget page can have at most {} files and 4 MB.", kind_package::MAX_FILES));
            }
            let file = std::fs::File::open(entry.path()).map_err(|e| format!("Couldn't read `{rel}`: {e}"))?;
            if !single_link(&file) { return Err(format!("`{rel}` is a linked file.")); }
            let mut bytes = Vec::new();
            file.take(kind_package::MAX_BYTES - (total - meta.len()) + 1).read_to_end(&mut bytes)
                .map_err(|e| format!("Couldn't read `{rel}`: {e}"))?;
            total = total - meta.len() + bytes.len() as u64;
            if total > kind_package::MAX_BYTES { return Err("The widget page exceeds 4 MB.".into()); }
            files.push((rel, bytes));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

/// The page's `kind.json`, checked as Luna will use it, or every reason it can't be.
fn check_page(files: &Files) -> Result<Kind, Vec<String>> {
    let mut problems = Vec::new();
    let file = |name: &str| files.iter().find(|(n, _)| n == name).map(|(_, b)| b.as_slice());
    if file("view.html").is_none() { problems.push("The page needs `view.html`.".into()); }
    let Some(manifest) = file("kind.json") else {
        problems.push("The page needs `kind.json`.".into());
        return Err(problems);
    };
    let kind: Kind = match serde_json::from_slice(manifest) {
        Ok(k) => k,
        Err(e) => { problems.push(format!("`kind.json` can't be read: {e}")); return Err(problems); }
    };
    // A widget that works with a website keeps no file (its bubble is that site).
    let site = kind.site.is_some();
    if site && kinds::site_home(&kind).is_none() {
        problems.push("`site` needs an https `home` address and a `script` in the folder ending in `.js`.".into());
    }
    let saved = Path::new(&kind.file);
    if site && kind.file.trim().is_empty() {
        // (fine)
    } else if kind.file.trim().is_empty() || saved.file_name().map(|n| n.to_string_lossy()) != Some(kind.file.as_str().into())
        || saved.extension().is_none() || kind.file.contains(['/', '\\', ':']) {
        problems.push("`kind.json` needs `file`: a file name with an ending, such as `Schedule.json`.".into());
    }
    if !matches!(kind.reminders.as_str(), "" | "checklist") {
        problems.push("`reminders` can only be \"checklist\".".into());
    }
    if let Some(why) = kinds::needs_newer_message(&kind) { problems.push(why); }
    if kind.network.len() > 8 { problems.push("`network` can list at most eight sites.".into()); }
    for host in &kind.network {
        if !kinds::valid_host(&host.trim().to_ascii_lowercase()) {
            problems.push(format!("`network`: \"{host}\" isn't an exact domain name like `api.example.com`."));
        }
    }
    if !kind.background.is_empty() && (!kind.background.ends_with(".html") || file(&kind.background).is_none()) {
        problems.push(format!("`background` names `{}`, which isn't an HTML page in the folder.", kind.background));
    }
    if problems.is_empty() { Ok(kind) } else { Err(problems) }
}

/// The page's files with `version` set by Luna.
fn stamp_version(files: &Files, version: u32, name: &str) -> R<Files> {
    files.iter().map(|(n, b)| {
        if n != "kind.json" { return Ok((n.clone(), b.clone())); }
        let mut manifest: Value = serde_json::from_slice(b).map_err(|e| e.to_string())?;
        manifest["version"] = json!(version);
        if manifest.get("name").and_then(Value::as_str).is_none_or(|s| s.trim().is_empty()) {
            manifest["name"] = json!(name);
        }
        Ok((n.clone(), serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?))
    }).collect()
}

// ---------- the base: what the draft began from ----------

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Base {
    bubble: Bubble,
    /// The installed page it began from: version and file hashes.
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<(u32, BTreeMap<String, String>)>,
    /// Not on Luna yet: Add to Luna makes its bubble.
    #[serde(default)]
    adds: bool,
}

fn read_base(ws: &Path) -> Option<Base> {
    serde_json::from_slice(&std::fs::read(ws.join(".luna").join(BASE)).ok()?).ok()
}

fn write_json(path: &Path, value: &impl Serialize) -> R<()> {
    if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    crate::util::write_atomic(path, &bytes).map_err(|e| e.to_string())
}

/// The installed page's files, without any bubble's saved file kept inside its folder.
fn installed_files(id: &str, cfg: &Config) -> Files {
    let dir = kinds::dir().join(id);
    let kept: Vec<PathBuf> = cfg.shortcuts.iter().chain(&cfg.archived_shortcuts).map(|s| PathBuf::from(&s.target)).collect();
    read_files(&dir).unwrap_or_default().into_iter()
        .filter(|(n, _)| !kept.iter().any(|k| k == &dir.join(n)))
        .collect()
}

/// Write the draft afresh from `bubble` and `page`, and remember it as the base.
fn materialize(ws: &Path, bubble: &Bubble, page: Option<(u32, Files)>, adds: bool) -> R<()> {
    let draft = ws.join(DRAFT);
    if draft.symlink_metadata().is_ok() { std::fs::remove_dir_all(&draft).map_err(|e| e.to_string())?; }
    std::fs::create_dir_all(&draft).map_err(|e| e.to_string())?;
    write_json(&draft.join(SETTINGS), bubble)?;
    if let Some((_, files)) = &page {
        for (name, bytes) in files {
            let path = draft.join(name);
            if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
            std::fs::write(path, bytes).map_err(|e| e.to_string())?;
        }
    }
    let base = Base { bubble: bubble.clone(), page: page.map(|(v, f)| (v, hashes(&f))), adds };
    write_json(&ws.join(".luna").join(BASE), &base)
}

/// Refresh a clean draft only if its starting point actually changed. Never
/// replace edited files, even when the live widget has changed underneath them.
fn prepare_customize(ws: &Path, live: &Bubble, installed: Option<(u32, Files)>) -> R<bool> {
    let base = read_base(ws);
    let draft = ws.join(DRAFT);
    let files = if base.is_some() { read_files(&draft).ok() } else { None };
    let page = installed.is_some() || files.as_ref().is_some_and(|files| !files.is_empty());
    if let Some(base) = base.as_ref() {
        let bubble: Option<Bubble> = std::fs::read(draft.join(SETTINGS)).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let clean = bubble.as_ref() == Some(&base.bubble) &&
            files.as_ref().map(hashes) == Some(base.page.as_ref().map(|(_, h)| h.clone()).unwrap_or_default());
        if !clean { return Ok(page); }
        if !base.adds && &base.bubble == live && base.page == installed.as_ref().map(|(v, f)| (*v, hashes(f))) {
            return Ok(page);
        }
    }
    let page = installed.is_some();
    materialize(ws, live, installed, false)?;
    Ok(page)
}

// ---------- the instructions the agent reads ----------

fn contract(name: &str, ty: Type, opens: Option<&str>, page: bool) -> String {
    let what = match (ty, page) {
        (Type::New, _) => "a new widget that isn't on Luna yet".to_string(),
        (_, true) => match opens {
            Some(o) => format!("a widget page made for {o}"),
            None => "a widget page".to_string(),
        },
        (Type::Website, false) => format!("a card that opens the website {}", opens.unwrap_or("")),
        (Type::App, false) => format!("a card that opens the app {}", opens.unwrap_or("")),
        (_, false) => format!("a card that opens {}", opens.unwrap_or("a file")),
    };
    let settings = match (ty, page) {
        (_, true) => "\
| key | what it does |
| --- | --- |
| `name` | its name on Luna (at most 48 characters) |
| `opens` | the website or app its Open button and `luna.open()` open (set by Luna; a new widget may set a web address) |
| `openButtonLabel` | the Open button's words (at most 40 characters), when it opens something |
| `showOpenButton` | show the Open button in its header |
| `loadAhead` | load it before it's opened (only for pages that use `luna.keepWarm`) |
",
        _ => "\
| key | what it does |
| --- | --- |
| `name` | its name on Luna (at most 48 characters) |
| `opens` | what it opens (set by Luna; a new widget may set a full web address) |
| `openButtonLabel` | the Open button's words (at most 40 characters) |
| `cardText` | words on its card, above the button (at most 600 characters) |
| `openDirectly` | open straight from Luna's menu, without the card |
| `showAddress` | show the address on the card |
",
    };
    let pages = {
        let connected = match opens {
            Some(o) => format!("- **This widget's own website or app.** `luna.open()` opens {o} (from a click). \
Use it for an Open button or links into it.\n"),
            None => String::new(),
        };
        format!("\
## A widget page

{start}A widget page is a small web page Luna shows as the widget, in a sealed frame with \
Luna's kit. It is `widget/kind.json` and `widget/view.html`, plus any styles, scripts and \
pictures beside them. `LUNA-WIDGETS.md` here describes every part of it: read it before you \
make or change a page.

- Luna sets the page's ID and `version`. Leave them out.
- **Connect it to a website** by listing the site's exact HTTPS host in `kind.json` \
`network` and reading it with `await luna.fetch(url)`. There are no cookies, sign-ins or \
custom headers, so use an address that needs none: a public API, or a feed with a private \
link the person gives you (for example a calendar's secret iCal address). Ask the person \
for such a link and keep it with `luna.preferences(text)`, not in the page's files. \
To keep it current while closed, add a `background` page.
{connected}- Keep the widget's own data in its file, with `luna.read()` and `luna.write(text)`.
- Use Luna's look: her colours and pieces from LUNA-WIDGETS.md, few words, no emojis.
",
            start = if page { "" } else { "To make this widget more than a card, add a widget page. " })
    };
    format!("\
# Luna widget: {name}

You're customizing **{name}**, {what}, in Luna, a desktop companion. The person is \
chatting with you from Luna's Customize. Work only in this folder.

Start by understanding the one job this widget should do. If the person's first message \
doesn't make the purpose, information, or main interaction clear, ask one short, useful \
question at a time before editing. Don't turn the intake into a long form, repeat facts they \
already gave you, or claim work is done before the draft exists.

Luna applies nothing by itself. When your draft is ready, tell the person: Luna shows \
what changed above the message box, with **Preview**, **Keep Original** and **Keep \
Changes**. If Luna can't use the draft, it lists the problems there; fix exactly those.

## `widget/bubble.json`

The bubble's own settings. Change values only; Luna checks each one.

{settings}
{pages}
## Rules

- Change only files in `widget/`. Don't touch Luna's settings, other widgets, its other \
folders or anything else on this computer.
- A page can't reach the network or files except through Luna's kit.
- Keep a page small: at most 64 files and 4 MB, no links or hidden files.
")
}

fn write_contract(ws: &Path, name: &str, ty: Type, opens: Option<&str>, page: bool) -> R<()> {
    let text = contract(name, ty, opens, page);
    let write = |file, bytes: &[u8]| {
        let path = ws.join(file);
        let unchanged = path.symlink_metadata().is_ok_and(|m| m.is_file()) &&
            std::fs::read(&path).is_ok_and(|old| old == bytes);
        if unchanged { Ok(()) } else { crate::util::write_atomic(&path, bytes).map_err(|e| e.to_string()) }
    };
    for file in ["AGENTS.md", "CLAUDE.md"] {
        write(file, text.as_bytes())?;
    }
    let _ = ty;
    write("LUNA-WIDGETS.md", include_bytes!("../../ui/kinds/README.md"))?;
    Ok(())
}

// ---------- what the draft would change ----------

/// The draft assessed against the base and Luna now.
#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    /// What Keep Changes would change, one line each.
    changes: Vec<String>,
    /// Why Luna can't use the draft yet.
    problems: Vec<String>,
    /// Identifies exactly this draft: Keep applies it only if it's still the same.
    fingerprint: String,
    /// Not on Luna yet.
    adds: bool,
    /// The changed widget's page to preview, if it has one: its address.
    #[serde(skip_serializing_if = "Option::is_none")]
    preview: Option<String>,
    /// Without a page: its card as it would be (words, button, address).
    #[serde(skip_serializing_if = "Option::is_none")]
    card: Option<Value>,
    /// Its name as it would be, over the preview as over the widget.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The sites the page asks to contact, and whether it keeps working while closed.
    network: Vec<String>,
    background: bool,
    /// Permissions it asks for that the widget doesn't have yet.
    asks: bool,
}

/// What Keep would do, worked out with the status.
struct Plan {
    /// The bubble now, if it's on Luna.
    owner: Option<Shortcut>,
    bubble: Bubble,
    /// Page files to install, if the page changed.
    files: Option<Files>,
    /// All the draft's page files, changed or not (none: it's a card).
    page: Files,
    /// The page's ID (existing, or this workspace's for a new one).
    page_id: Option<String>,
    kind: Option<Kind>,
}

fn label(field: &str, value: &Value) -> String {
    let shown = |on: &str, off: &str| if value.as_bool() == Some(true) { on.to_string() } else { off.to_string() };
    match field {
        "name" => format!("Name: {}", value.as_str().unwrap_or("")),
        "opens" => format!("Opens: {}", value.as_str().unwrap_or("")),
        "openButtonLabel" => format!("Open Button: {}", value.as_str().unwrap_or("")),
        "cardText" => match value.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            Some(t) => format!("Card Text: {t}"),
            None => "Card Text: removed".into(),
        },
        "openDirectly" => shown("Opens directly from Luna's menu", "Shows its card first"),
        "showAddress" => format!("Address: {}", shown("Shown", "Hidden")),
        "showOpenButton" => format!("Open Button: {}", shown("Shown", "Hidden")),
        "loadAhead" => shown("Loads before it's opened", "Loads when opened"),
        _ => field.to_string(),
    }
}

fn file_list(names: &[&String]) -> String {
    let mut s = names.iter().take(4).map(|n| n.as_str()).collect::<Vec<_>>().join(", ");
    if names.len() > 4 { s.push_str(&format!(" and {} more", names.len() - 4)); }
    s
}

fn assess(cfg: &Config, id: &str, chat: &str) -> R<(Status, Option<Plan>)> {
    let ws = space(cfg, id, chat)?;
    let base = read_base(&ws).ok_or("This Customize folder is missing its starting point. Reopen Customize.")?;
    let owner = cfg.shortcuts.iter().find(|s| s.workspace.as_deref() == Some(id)).cloned();
    let mut status = Status { adds: owner.is_none(), ..Default::default() };
    if owner.is_none() && !base.adds {
        return Err("This widget is no longer on Luna's menu.".into());
    }
    let draft = ws.join(DRAFT);
    let settings = draft.join(SETTINGS);
    if !draft.symlink_metadata().is_ok_and(|m| m.is_dir() && not_redirected(&m))
        || !settings.symlink_metadata().is_ok_and(|m| m.is_file() && not_redirected(&m)) {
        return Err("The widget draft settings are missing or redirected.".into());
    }
    let f = std::fs::File::open(settings).map_err(|_| "Couldn't open the widget draft settings.")?;
    if !single_link(&f) { return Err("The widget draft settings cannot be linked.".into()); }
    let mut bubble_bytes = Vec::new();
    f.take(64 * 1024 + 1).read_to_end(&mut bubble_bytes).map_err(|_| "Couldn't read the widget draft settings.")?;
    if bubble_bytes.len() > 64 * 1024 { return Err("The widget draft settings are too large.".into()); }
    let files = read_files(&draft);
    let mut fingerprint = Sha256::new();
    fingerprint.update(&bubble_bytes);
    if let Ok(files) = &files { for (n, h) in hashes(files) { fingerprint.update(n.as_bytes()); fingerprint.update(h.as_bytes()); } }
    fingerprint.update(serde_json::to_vec(&base).unwrap_or_default());
    if let Some(grant) = owner.as_ref().and_then(|s| cfg.widget_sites.get(&s.kind)) {
        fingerprint.update(grant.as_bytes());
    }
    status.fingerprint = fingerprint.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect();

    let ty = base.bubble.ty.unwrap_or(Type::New);
    let draft_bubble: Bubble = match serde_json::from_slice(&bubble_bytes) {
        Ok(b) => b,
        Err(e) => { status.problems.push(format!("`bubble.json` can't be read: {e}")); return Ok((status, None)); }
    };
    let files = match files {
        Ok(f) => f,
        Err(e) => { status.problems.push(e); return Ok((status, None)); }
    };
    let page_now = !files.is_empty();
    let had_page = base.page.is_some();
    if had_page && !page_now { status.problems.push("The widget page's files are missing. Keep Original to start again.".into()); }
    if draft_bubble.ty.is_some() && draft_bubble.ty != base.bubble.ty { status.problems.push("`type` is set by Luna. Put it back.".into()); }

    // The page: changed, new, or as it was.
    let mut plan_files = None;
    let mut kind = None;
    if page_now {
        match check_page(&files) {
            Err(mut why) => status.problems.append(&mut why),
            Ok(k) => {
                // The website a widget works with, signed in as you, comes only with an
                // installed package you allowed: a draft can't add, move or drop it.
                let installed_site = owner.as_ref().filter(|s| !s.kind.is_empty())
                    .and_then(|s| kinds::find(&s.kind)).and_then(|k| k.site);
                if let Some(site) = &k.site {
                    if !files.iter().find(|(name, _)| name == site.script.trim()).is_some_and(|(_, bytes)| bytes.len() as u64 <= kinds::MAX_SITE_SCRIPT && std::str::from_utf8(bytes).is_ok()) {
                        status.problems.push("The website bridge must be a UTF-8 script in the package.".into());
                    }
                }
                if k.site != installed_site {
                    status.problems.push("The website this widget works with (`site` in `kind.json`) is set by its package. Put it back.".into());
                }
                let before = base.page.as_ref().map(|(_, h)| h.clone()).unwrap_or_default();
                let now = hashes(&files);
                if now != before {
                    let changed: Vec<_> = now.keys().filter(|n| before.get(*n).is_some_and(|h| Some(h) != now.get(*n))).collect();
                    let added: Vec<_> = now.keys().filter(|n| !before.contains_key(*n)).collect();
                    let removed: Vec<_> = before.keys().filter(|n| !now.contains_key(*n)).collect();
                    if had_page {
                        let mut parts = vec![];
                        if !changed.is_empty() { parts.push(format!("changed {}", file_list(&changed))); }
                        if !added.is_empty() { parts.push(format!("added {}", file_list(&added))); }
                        if !removed.is_empty() { parts.push(format!("removed {}", file_list(&removed))); }
                        status.changes.push(format!("Widget Page: {}", parts.join("; ")));
                        // (its script on the website it works with, signed in as you: said plainly)
                        if let (Some(site), Some(origin)) = (k.site.as_ref(), kinds::site_home(&k)) {
                            let script = site.script.trim().to_string();
                            if changed.iter().chain(&added).any(|n| **n == script) {
                                status.changes.push(format!("Runs on {}, signed in as you: changed {script}", origin.trim_start_matches("https://")));
                            }
                        }
                        let id = owner.as_ref().map(|s| s.kind.clone()).unwrap_or_default();
                        let installed = kind_package::installed_version(&id).unwrap_or(0);
                        if cfg.shortcuts.iter().chain(&cfg.archived_shortcuts)
                            .any(|s| s.kind == id && s.workspace.as_deref() != owner.as_ref().and_then(|o| o.workspace.as_deref())) {
                            status.problems.push("Other widgets use this package. Editing its shared page would change them too.".into());
                        }
                        if base.page.as_ref().is_some_and(|(v, _)| *v != installed) {
                            status.problems.push("This widget was updated since the draft began. Keep Original to start from the new version.".into());
                        }
                    } else {
                        status.changes.push(format!("New Widget Page: {} ({} files)", k.name.trim(), files.len()));
                    }
                    plan_files = Some(files.clone());
                }
                let hosts = kinds::network_hosts(&k);
                let page_id = owner.as_ref().filter(|s| !s.kind.is_empty()).map(|s| s.kind.clone());
                let granted = page_id.as_ref().and_then(|p| cfg.widget_grants.get(p)).cloned().unwrap_or_default();
                let running = page_id.as_ref().is_some_and(|p| cfg.widget_background.contains(p));
                status.background = kinds::background_page(&k).is_some();
                status.asks = (!hosts.is_empty() && plan_files.is_some())
                    || hosts.iter().any(|h| !granted.contains(h)) || (status.background && !running);
                if hosts.is_empty() && status.background && status.asks {
                    status.changes.push("Keeps working while Luna runs".into());
                }
                if !hosts.is_empty() && status.asks && plan_files.is_some() {
                    status.changes.push(format!("Contacts: {}{}", hosts.join(", "),
                        if status.background { " · keeps working while Luna runs" } else { "" }));
                }
                if let Some(origin) = kinds::site_home(&k).filter(|origin|
                    plan_files.is_some() && page_id.as_ref().and_then(|id| cfg.widget_sites.get(id)) == Some(origin)) {
                    status.asks = true;
                    status.changes.push(format!("Allow the reviewed revision to work on {}, signed in as you", origin.trim_start_matches("https://")));
                }
                status.network = hosts;
                kind = Some(k);
            }
        }
    }

    // The bubble's settings: what changed since the draft began, onto Luna now.
    let live = owner.as_ref().map(live_bubble).unwrap_or_else(|| base.bubble.clone());
    let preload = kind.as_ref().is_some_and(|k| k.preload);
    let allowed = fields_for(ty, page_now, preload);
    let mut merged = live.clone();
    for name in FIELDS {
        let (was, now, current) = (field(&base.bubble, name), field(&draft_bubble, name), field(&live, name));
        if now == was || now.is_null() { continue; }
        if !allowed.contains(&name) {
            status.problems.push(format!("`{name}` doesn't apply to this widget. Take it out of `bubble.json`."));
            continue;
        }
        if name == "opens" && ty != Type::New {
            status.problems.push("`opens` is set by Luna for this widget. Add a new widget to open something else.".into());
            continue;
        }
        if let Some(why) = check_field(name, &now) { status.problems.push(why); continue; }
        if current != was && current != now {
            status.problems.push(format!("{} changed in Widget Settings meanwhile. Keep Original, or set it again.", label(name, &current)));
            continue;
        }
        if current != now {
            status.changes.push(label(name, &now));
            let _ = set_field(&mut merged, name, now);
        }
    }
    // A website or app entered in New Widget is ready to add as it is.
    if status.adds && ty != Type::New && status.changes.is_empty() && plan_files.is_none() {
        if let Some(opens) = &merged.opens { status.changes.push(label("opens", &json!(opens))); }
    }
    if status.adds && status.problems.is_empty() && !page_now && merged.opens.is_none() && !status.changes.is_empty() {
        status.problems.push("A new widget needs a widget page, or a web address in `opens`.".into());
    }
    if status.adds && !status.changes.is_empty() && !status.changes.iter().any(|c| c.starts_with("Name:")) {
        if let Some(name) = &merged.name { status.changes.insert(0, format!("Name: {name}")); }
    }
    if status.changes.is_empty() && plan_files.is_none() {
        return Ok((status, None));
    }
    let page_id = page_now.then(|| owner.as_ref().filter(|s| !s.kind.is_empty()).map(|s| s.kind.clone()).unwrap_or_else(|| id.to_string()));
    Ok((status, Some(Plan { owner, bubble: merged, files: plan_files, page: files, page_id, kind })))
}

// ---------- commands ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Intake {
    /// "website", "app" or "new".
    kind: String,
    name: String,
    /// What a website or app opens, already found by Luna.
    #[serde(default)]
    opens: Option<String>,
}

/// Open (making it if need be) the Customize folder of the bubble `scope` ([kind, target]),
/// of the unfinished new widget `draft`, or of a new widget described by `intake`.
#[tauri::command]
pub(crate) async fn widget_workspace(app: AppHandle, scope: Option<[String; 2]>, draft: Option<String>,
    intake: Option<Intake>) -> R<Value> {
    tauri::async_runtime::spawn_blocking(move || open_workspace(&app, scope, draft, intake))
        .await.map_err(|e| e.to_string())?
}

fn open_workspace(app: &AppHandle, scope: Option<[String; 2]>, draft: Option<String>, intake: Option<Intake>) -> R<Value> {
    let agent = app.state::<SharedAgent>();
    let _work = WORK.lock().map_err(|_| "Customize is unavailable.")?;
    if let Some([kind, target]) = scope {
        let (sc, cfg) = {
            let g = lock(&agent.inner);
            let sc = g.cfg.shortcuts.iter().find(|s| s.kind == kind && s.target == target).cloned()
                .ok_or("That widget is no longer on Luna's menu.")?;
            (sc, g.cfg.clone())
        };
        let id = match sc.workspace.clone().filter(|w| valid_id(w)) {
            Some(id) => id,
            None => {
                let id = new_id();
                let shortcuts: Vec<Shortcut> = cfg.shortcuts.iter().map(|s| {
                    if *s == sc { Shortcut { workspace: Some(id.clone()), ..s.clone() } } else { s.clone() }
                }).collect();
                crate::commit_settings(app, json!({ "shortcuts": shortcuts }))?;
                id
            }
        };
        let ws = folder(&id)?;
        std::fs::create_dir_all(&ws).map_err(|e| e.to_string())?;
        let cfg = lock(&agent.inner).cfg.clone();
        let sc = cfg.shortcuts.iter().find(|s| s.workspace.as_deref() == Some(id.as_str())).cloned()
            .ok_or("That widget is no longer on Luna's menu.")?;
        let live = live_bubble(&sc);
        give_draft_to_its_chat(&cfg, &id);
        let page = prepare_customize(&ws, &live, installed_page(&cfg, &sc))?;
        write_contract(&ws, live.name.as_deref().unwrap_or(""), type_of(&sc), live.opens.as_deref(), page)?;
        return Ok(json!({ "id": id, "path": ws, "name": live.name, "adds": false }));
    }
    if let Some(id) = draft.filter(|d| valid_id(d)) {
        let ws = folder(&id)?;
        if let Some(base) = read_base(&ws).filter(|b| b.adds) {
            let name = base.bubble.name.clone().unwrap_or_default();
            return Ok(json!({ "id": id, "path": ws, "name": name, "adds": true }));
        }
    }
    let intake = intake.ok_or("Name the widget first.")?;
    let name: String = intake.name.trim().chars().take(48).collect();
    if name.is_empty() { return Err("Name the widget first.".into()); }
    let ty = match intake.kind.as_str() { "website" => Type::Website, "app" => Type::App, _ => Type::New };
    let opens = intake.opens.map(|o| o.trim().to_string()).filter(|o| !o.is_empty());
    if ty != Type::New && opens.is_none() { return Err("Choose what it opens first.".into()); }
    let mut bubble = Bubble { ty: Some(ty), name: Some(name.clone()), ..Default::default() };
    if ty != Type::New {
        bubble.opens = opens.clone();
        bubble.open_button_label = Some("Open".into());
        bubble.card_text = Some(String::new());
        bubble.open_directly = Some(false);
        bubble.show_address = Some(true);
    }
    let id = new_id();
    let ws = folder(&id)?;
    std::fs::create_dir_all(&ws).map_err(|e| e.to_string())?;
    // A new draft that couldn't be set up is never left behind as a nameless folder.
    if let Err(e) = materialize(&ws, &bubble, None, true).and_then(|_| write_contract(&ws, &name, ty, opens.as_deref(), false)) {
        let _ = std::fs::remove_dir_all(&ws);
        return Err(e);
    }
    Ok(json!({ "id": id, "path": ws, "name": name, "adds": true }))
}

/// Remove empty, unowned Customize folders left when Windows couldn't delete a folder an
/// agent was still working in. Only folders with nothing in them: never a draft.
pub(crate) fn tidy_empty(cfg: &Config) {
    let used: std::collections::HashSet<_> = cfg.shortcuts.iter().chain(&cfg.archived_shortcuts)
        .filter_map(|s| s.workspace.clone()).collect();
    let Ok(entries) = std::fs::read_dir(root()) else { return };
    for entry in entries.flatten() {
        let id = entry.file_name().to_string_lossy().into_owned();
        let empty = entry.file_type().is_ok_and(|t| t.is_dir())
            && std::fs::read_dir(entry.path()).is_ok_and(|mut d| d.next().is_none());
        // `remove_dir` itself refuses a folder that isn't empty.
        if valid_id(&id) && !used.contains(&id) && empty { let _ = std::fs::remove_dir(entry.path()); }
    }
}

/// What Keep Changes (or Add to Luna) would do with the draft in workspace `id` now.
/// (Reading and hashing a draft page takes a moment: never on the window's thread.)
#[tauri::command]
pub(crate) async fn widget_draft(agent: State<'_, SharedAgent>, id: String, chat: Option<String>) -> R<Status> {
    let agent = agent.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _work = lock_drafts()?;
        let cfg = lock(&agent.inner).cfg.clone();
        chat_status(&cfg, &id, chat.as_deref().unwrap_or(""))
    }).await.map_err(|e| e.to_string())?
}

/// A draft as captured for one request: what the writer sees, and what must still be so when
/// its reply comes back.
pub(crate) struct EditDraft {
    id: String,
    chat: String,
    owner: Option<Shortcut>,
    fingerprint: String,
    pub(crate) files: Draft,
    pub(crate) problems: Vec<String>,
    pub(crate) guide: String,
}

fn not_redirected(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Includes junctions and other reparse points, not just symlinks.
        meta.file_attributes() & 0x400 == 0
    }
    #[cfg(not(windows))]
    { !meta.file_type().is_symlink() }
}

fn single_link(file: &std::fs::File) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) != 0 && info.nNumberOfLinks == 1 }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        file.metadata().is_ok_and(|m| m.nlink() == 1)
    }
    #[cfg(not(any(unix, windows)))]
    { let _ = file; false }
}

/// Capture the draft for the writer. Never a widget's saved data, its preferences, grants or
/// another widget's files. Caller holds the draft lock.
pub(crate) fn capture_edit(cfg: &Config, id: &str, chat: &str) -> R<EditDraft> {
    let ws = space(cfg, id, chat)?;
    let dir = ws.join(DRAFT);
    for d in [&ws, &dir] {
        if !d.symlink_metadata().is_ok_and(|m| m.is_dir() && not_redirected(&m)) {
            return Err("The widget draft folder isn't a plain folder.".into());
        }
    }
    let (status, _) = assess(cfg, id, chat)?; // (checks bubble.json too: a plain, unlinked, small file)
    let canonical = dir.canonicalize().map_err(|_| "Couldn't check the widget draft.")?;
    if cfg.shortcuts.iter().chain(&cfg.archived_shortcuts).any(|s| Path::new(&s.target).canonicalize().is_ok_and(|p| p.starts_with(&canonical))) {
        return Err("A widget's saved data is in its draft folder. Move it out first.".into());
    }
    let mut files: Draft = read_files(&dir)?.into_iter().collect();
    files.insert(SETTINGS.into(), std::fs::read(dir.join(SETTINGS)).map_err(|_| "Couldn't read the widget draft settings.")?);
    let owner = cfg.shortcuts.iter().find(|s| s.workspace.as_deref() == Some(id)).cloned();
    let guide = std::fs::read_to_string(folder(id)?.join("AGENTS.md")).unwrap_or_default();
    Ok(EditDraft { id: id.into(), chat: chat.into(), owner, fingerprint: status.fingerprint, files, problems: status.problems, guide })
}

/// Put a reply's changes into the draft, only if the draft and its widget are as they were
/// when captured. The new draft is written whole beside it, then swapped in.
pub(crate) fn stage_edit(cfg: &Config, draft: &EditDraft, reply: &crate::widget_edit::Reply) -> R<()> {
    let current = capture_edit(cfg, &draft.id, &draft.chat)?;
    if current.owner != draft.owner || current.fingerprint != draft.fingerprint || current.files != draft.files {
        return Err("The widget draft changed while the agent was writing. Send your message again.".into());
    }
    let files = reply.apply(&draft.files)?;
    if files.len() > kind_package::MAX_FILES || files.values().map(|b| b.len() as u64).sum::<u64>() > kind_package::MAX_BYTES {
        return Err(format!("a widget can have at most {} files and 4 MB", kind_package::MAX_FILES));
    }
    let ws = space(cfg, &draft.id, &draft.chat)?;
    let (dir, next, old) = (ws.join(DRAFT), ws.join(".luna").join("next"), ws.join(".luna").join("before"));
    let swap = || -> std::io::Result<()> {
        for left in [&next, &old] { if left.symlink_metadata().is_ok() { std::fs::remove_dir_all(left)?; } }
        for (name, bytes) in &files {
            let path = next.join(name);
            if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
            std::fs::write(path, bytes)?;
        }
        std::fs::rename(&dir, &old)?;
        if let Err(e) = std::fs::rename(&next, &dir) {
            std::fs::rename(&old, &dir)?;
            return Err(e);
        }
        let _ = std::fs::remove_dir_all(&old);
        Ok(())
    };
    swap().map_err(|e| format!("Couldn't save the draft: {e}"))
}

/// What Luna still can't use in the draft, for the writer's second look.
pub(crate) fn draft_problems(cfg: &Config, id: &str, chat: &str) -> Vec<String> {
    assess(cfg, id, chat).map(|(s, _)| s.problems).unwrap_or_else(|e| vec![e])
}

/// What a chat's draft would change. A chat that hasn't sent anything yet has none.
fn chat_status(cfg: &Config, id: &str, chat: &str) -> R<Status> {
    if owned(cfg, id) && !(crate::sessions::is_authored(chat) && space(cfg, id, chat)?.is_dir()) {
        return Ok(Status::default());
    }
    draft_status(cfg, id, chat)
}

fn draft_status(cfg: &Config, id: &str, chat: &str) -> R<Status> {
    let (mut status, plan) = assess(cfg, id, chat)?;
    if status.problems.is_empty() {
        // Any change can be looked at first, not only one to the page: a new name shows over
        // the page, and a card shows as the card.
        if let Some(p) = plan {
            status.name = p.bubble.name.clone();
            if !p.page.is_empty() {
                let token = format!("{id}-{}", status.fingerprint);
                status.preview = Some(kinds::draft_url(&token));
                let mut cache = PREVIEW.lock().map_err(|_| "Preview is unavailable.")?;
                remember_preview(&mut cache, token, p.page);
            } else if p.owner.is_some() {
                let b = &p.bubble;
                status.card = Some(json!({
                    "text": b.card_text, "button": b.open_button_label.clone().unwrap_or_else(|| "Open".into()),
                    "address": b.opens.clone().filter(|_| b.show_address != Some(false)), "direct": b.open_directly == Some(true),
                }));
            }
        }
    }
    Ok(status)
}

/// Apply the reviewed draft (`fingerprint` from `widget_draft`). `allow`: the person
/// allowed the sites and background work it asks for. Returns the bubble's new identity.
#[tauri::command]
pub(crate) async fn widget_draft_keep(app: AppHandle, id: String, chat: Option<String>, fingerprint: String, allow: bool) -> R<Value> {
    tauri::async_runtime::spawn_blocking(move || keep(&app, &id, chat.as_deref().unwrap_or(""), &fingerprint, allow))
        .await.map_err(|e| e.to_string())?
}

fn keep(app: &AppHandle, id: &str, chat: &str, fingerprint: &str, allow: bool) -> R<Value> {
    let agent = app.state::<SharedAgent>();
    let _work = lock_drafts()?;
    let (bubble, cfg) = {
        let mut g = lock(&agent.inner);
        let (next, bubble) = prepare_keep(&g.cfg, id, chat, fingerprint, allow)?;
        // The sole activation point: pointer, shortcut settings and permission maps in
        // one atomic config write. An unreferenced package cannot run or gain a grant.
        config::persist(&next)?;
        let previous = std::mem::replace(&mut g.cfg, next);
        crate::widget_host::forget_removed_bubbles(&previous, &g.cfg);
        (bubble, g.cfg.clone())
    };
    // A committed Keep must not be reported as failed just because resetting the
    // staging copy failed. Live state and the data file are already consistent.
    if let Err(e) = reset_after_keep(&cfg, &bubble, id) {
        crate::util::log(&format!("Widget saved; couldn't reset its draft: {e}"));
    }
    if let (Ok(ws), true) = (folder(id), crate::sessions::is_authored(chat)) { let _ = std::fs::remove_dir_all(chat_space(&ws, chat)); }
    drop(_work);
    crate::publish_settings(app);
    Ok(json!({ "kind": bubble.kind, "target": bubble.target }))
}

fn prepare_keep(cfg: &Config, id: &str, chat: &str, fingerprint: &str, allow: bool) -> R<(Config, Shortcut)> {
    let (status, plan) = assess(cfg, id, chat)?;
    if status.fingerprint != fingerprint { return Err("The draft changed since you reviewed it. Review it again.".into()); }
    if !status.problems.is_empty() { return Err(status.problems.join(" ")); }
    let plan = plan.ok_or("There's nothing to keep.")?;
    if status.asks && !allow { return Err("Allow what it asks for to keep it.".into()); }
    let name = plan.bubble.name.clone().unwrap_or_default();
    if plan.owner.is_none() && cfg.shortcuts.len() >= config::MAX_SHORTCUTS {
        return Err(format!("Luna's menu is full. Archive a bubble to make room (at most {}).", config::MAX_SHORTCUTS));
    }

    let mut kind = plan.kind.clone();
    let staged = if let (Some(files), Some(page_id)) = (&plan.files, &plan.page_id) {
        if let Ok(directory) = kinds::dir().join(page_id).canonicalize() {
            if cfg.shortcuts.iter().chain(&cfg.archived_shortcuts).any(|s| {
                let path = Path::new(&s.target);
                path.starts_with(kinds::dir().join(page_id)) || path.canonicalize().is_ok_and(|path| path.starts_with(&directory))
            }) {
                return Err("Move the saved widget file outside its code folder before keeping changes.".into());
            }
        }
        let version = kind_package::installed_version(page_id).unwrap_or(0).checked_add(1).ok_or("The widget version can't be incremented.")?;
        let files = stamp_version(files, version, &name)?;
        let revision = format!("lr-{}", &hash(new_id().as_bytes())[..32]);
        kind.as_mut().ok_or("The widget manifest is missing.")?.id = revision.clone();
        Some((revision, files))
    } else { None };

    let page = plan.page_id.is_some();
    let mut next = cfg.clone();
    let shortcuts = &mut next.shortcuts;
    let order = &mut next.menu_order;
    let bubble = match plan.owner.as_ref() {
        Some(owner) => {
            let at = shortcuts.iter().position(|s| s == owner).ok_or("That widget changed meanwhile. Review it again.")?;
            let mut sc = owner.clone();
            if page && sc.kind.is_empty() {
                // a website or app becomes a widget page connected to it
                let k = kind.as_ref().ok_or("The widget page is missing.")?;
                sc = Shortcut { name: sc.name.clone(), kind: k.id.clone(), target: saved_file(&name, k, cfg),
                    opens: Some(owner.target.clone()), workspace: owner.workspace.clone(), ..Default::default() };
                let label = owner.features.as_ref().and_then(|f| f.open_button_label.clone()).or(owner.launch_label.clone());
                sc.features = label.map(|l| WidgetFeatures { open_button_label: Some(l), ..Default::default() });
                for key in order.iter_mut() { if *key == owner.target { key.clone_from(&sc.target); } }
            } else if let Some((revision, _)) = &staged {
                // Keep the same user file and preferences. Don't move, rewrite, or copy
                // user data into a code revision.
                sc.preference_kind = Some(owner.preference_kind().to_owned());
                sc.kind = revision.clone();
            }
            write_bubble(&mut sc, &plan.bubble, page);
            shortcuts[at] = sc.clone();
            sc
        }
        None => {
            let mut sc = Shortcut { name: name.clone(), workspace: Some(id.to_string()), ..Default::default() };
            if page {
                let k = kind.as_ref().ok_or("The widget page is missing.")?;
                sc.kind = k.id.clone();
                sc.target = saved_file(&name, k, cfg);
                sc.opens = plan.bubble.opens.clone();
            } else {
                sc.target = plan.bubble.opens.clone().ok_or("A new widget needs a web address in `opens`.")?;
                sc.launch_label = Some(plan.bubble.open_button_label.clone().unwrap_or_else(|| "Open".into()));
            }
            let taken = |s: &Shortcut| s.target.eq_ignore_ascii_case(&sc.target);
            if cfg.shortcuts.iter().any(taken) { return Err("That's already on Luna. Customize that bubble instead.".into()); }
            if cfg.archived_shortcuts.iter().any(taken) { return Err("That's already in the Widget Library. Restore it there.".into()); }
            write_bubble(&mut sc, &plan.bubble, page);
            shortcuts.push(sc.clone());
            order.push(sc.target.clone());
            sc
        }
    };
    if let Some(owner) = &plan.owner {
        config::forget_removed_shortcut_state(&mut next, &owner.target);
        if staged.is_some() && !owner.kind.is_empty() {
            if let Some(origin) = next.widget_sites.remove(&owner.kind) {
                if allow && kind.as_ref().and_then(kinds::site_home).as_ref() == Some(&origin) {
                    next.widget_sites.insert(bubble.kind.clone(), origin);
                }
            }
            next.widget_grants.remove(&owner.kind);
            next.widget_background.retain(|kind| *kind != owner.kind);
        }
    }
    if allow && status.asks {
        if let Some(kind) = &kind {
            let hosts = kinds::network_hosts(kind);
            if !hosts.is_empty() { next.widget_grants.insert(bubble.kind.clone(), hosts); }
            next.widget_background.retain(|id| id != &bubble.kind);
            if kinds::background_page(kind).is_some() { next.widget_background.push(bubble.kind.clone()); }
        }
    }
    if let Some(why) = config::second_widget_bubble(cfg, &next) { return Err(why); }
    if let Some((revision, files)) = staged {
        kind_package::stage_revision(&revision, &files)?;
    }
    Ok((next, bubble))
}

/// Two chats about one widget: each has its own draft, a new one starts from the widget.
#[cfg(unix)]
#[test]
fn every_customize_chat_has_its_own_draft_and_a_new_one_starts_clean() {
    use std::os::unix::fs::PermissionsExt;
    let _env = crate::tests::isolate_config();
    let temporary = std::env::temp_dir().join(format!("luna-two-chats-{}-{}", std::process::id(), new_id()));
    std::fs::create_dir_all(&temporary).unwrap();
    let restore = ["LUNA_WIDGET_WORKSPACES", "LUNA_KINDS"].map(|k| (k, std::env::var_os(k)));
    std::env::set_var("LUNA_WIDGET_WORKSPACES", temporary.join("widget-workspaces"));
    std::env::set_var("LUNA_KINDS", temporary.join("kinds"));
    let pi = temporary.join("pi");
    std::fs::write(&pi, r##"#!/usr/bin/env python3
import json, sys
if '-p' in sys.argv:  # Luna asking for a short title
    sys.stdin.read(); print('Renaming The Widget'); sys.exit()
said = json.loads(sys.stdin.readline())['message']
out = lambda o: (sys.stdout.write(json.dumps(o) + "\n"), sys.stdout.flush())
now = said.split("# The person's message now")[1].strip()
draft = said.split('# The draft now')[1]
name = draft.split('"name": "')[1].split('"')[0]
text = 'It was ' + name + '.\n<<<EDIT bubble.json>>>\n<<<FIND>>>\n"name": "' + name + '"\n<<<WITH>>>\n"name": "' + now + '"\n<<<END>>>'
out({'type': 'message_end', 'message': {'role': 'assistant', 'content': [{'type': 'text', 'text': text}]}})
out({'type': 'agent_settled'})
for line in sys.stdin:
    c = json.loads(line)
    out({'type': 'response', 'command': c['type'], 'id': c['id'], 'success': True, 'data': {}})
"##).unwrap();
    std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755)).unwrap();
    let page = vec![("kind.json".into(), br#"{"name":"To-do","file":"todo.md","version":1}"#.to_vec()), ("view.html".into(), b"<p>List</p>".to_vec())];
    kind_package::install_files("todo", &page, std::iter::empty()).unwrap();
    let sc = Shortcut { name: "To-do list".into(), kind: "todo".into(), target: "todo.md".into(), workspace: Some(CRASH_WIDGET.into()), ..Default::default() };
    let cfg = Config { connected_builtins: Some(vec!["pi".into()]), pi_path: pi.to_string_lossy().into(), shortcuts: vec![sc.clone()], ..Config::default() };
    let ws = folder(CRASH_WIDGET).unwrap();
    prepare_customize(&ws, &live_bubble(&sc), installed_page(&cfg, &sc)).unwrap();
    let agent = crate::agent::Agent::new(Box::new(|_, _| {}), cfg.clone());
    let path = ws.to_string_lossy().into_owned();
    let open = |conversation: &str| agent.select(config::Selection { project: path.clone(), worktree: path.clone(), agent: "pi".into(), conversation: conversation.into() });
    let send = |chat: u64, text: &str| {
        agent.send_in(Some(chat), text.into(), vec![]).unwrap();
        agent.mark_read(None, None); // (tucked away)
        assert_eq!(agent.working_chat(), Some(chat), "Luna's dots open the widget chat that's working");
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while agent.snapshot().busy { assert!(std::time::Instant::now() < until); std::thread::sleep(std::time::Duration::from_millis(30)); }
        let s = agent.snapshot();
        (s.selection.conversation, s.items.into_iter().map(|i| i.text).collect::<Vec<_>>())
    };
    let changes = |chat: &str| chat_status(&cfg, CRASH_WIDGET, chat).unwrap().changes;

    let (first, said) = send(open("").chat, "My Tasks");
    assert!(said.contains(&"It was To-do list.".to_string()), "{said:?}");
    assert_eq!(changes(&first), ["Name: My Tasks"]);
    // it gets a short name, as any chat does, in its list too
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let name = || crate::sessions::conversation_title("pi", &path, &first);
    while name().as_deref() != Some("Renaming The Widget") {
        assert!(std::time::Instant::now() < until, "{:?}", name());
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    assert_eq!(crate::sessions::list_conversations("pi", &path)[0].title, "Renaming The Widget");
    // left unconfirmed, then a new chat: nothing of the first one, in words or in its draft
    let new = open("");
    assert!(new.items.is_empty() && new.selection.conversation.is_empty());
    assert!(changes("").is_empty(), "nothing sent yet, nothing to decide");
    let (second, said) = send(new.chat, "Errands");
    assert_ne!(second, first);
    assert!(said.contains(&"It was To-do list.".to_string()), "it started from the widget: {said:?}");
    assert_eq!((changes(&first), changes(&second)), (vec!["Name: My Tasks".to_string()], vec!["Name: Errands".to_string()]));
    // the first, from Chats, carries on where it was
    let back = open(&first);
    assert!(back.items.iter().any(|i| i.text == "My Tasks"));
    let (same, said) = send(back.chat, "Chores");
    assert_eq!(same, first);
    assert!(said.contains(&"It was My Tasks.".to_string()), "{said:?}");
    // deciding about one leaves the other; deleting a chat takes its draft
    let shared = agent.clone();
    discard(&shared, CRASH_WIDGET, &second).unwrap();
    assert_eq!((changes(&first), changes(&second)), (vec!["Name: Chores".to_string()], vec![]));
    crate::sessions::delete_conversation("pi", &path, &first).unwrap();
    assert!(!chat_space(&ws, &first).exists());

    // a draft from before chats had their own goes to the chat that made it
    let mut bubble = live_bubble(&sc);
    bubble.name = Some("Left over".into());
    write_json(&ws.join(DRAFT).join(SETTINGS), &bubble).unwrap();
    std::fs::remove_dir_all(chat_space(&ws, &second)).unwrap();
    give_draft_to_its_chat(&cfg, CRASH_WIDGET);
    prepare_customize(&ws, &live_bubble(&sc), installed_page(&cfg, &sc)).unwrap();
    assert_eq!(changes(&second), ["Name: Left over"]);
    assert!(assess(&cfg, CRASH_WIDGET, "").unwrap().0.changes.is_empty());
    for (k, v) in restore { if let Some(v) = v { std::env::set_var(k, v); } else { std::env::remove_var(k); } }
    let _ = std::fs::remove_dir_all(temporary);
}

#[cfg(test)]
const CRASH_WIDGET: &str = "w-0123456789abcdef01234567";

#[test]
fn authoring_keep_child() {
    let Ok(phase) = std::env::var("LUNA_V87_CRASH_AT") else { return };
    let profile = config::config_dir().expect("isolated fixture");
    assert_eq!(std::fs::read_to_string(profile.join("fixture.marker")).unwrap(), CRASH_WIDGET);
    let cfg = config::load();
    let review = draft_status(&cfg, CRASH_WIDGET, "").unwrap();
    let (next, _) = prepare_keep(&cfg, CRASH_WIDGET, "", &review.fingerprint, true).unwrap();
    match phase.as_str() {
        "after" => config::persist(&next).unwrap(),
        "before" => (),
        #[cfg(windows)]
        "locked" => {
            use std::os::windows::fs::OpenOptionsExt;
            // Deny replacement while still allowing Luna's pre-commit read.
            let _lock = std::fs::OpenOptions::new().read(true).share_mode(1 | 2)
                .open(profile.join("config.json")).unwrap();
            assert!(config::persist(&next).is_err());
        }
        _ => panic!("unknown Keep fault point"),
    }
    // Simulate abrupt loss of the app, with no cleanup, draft reset or runtime notification.
    std::process::exit(77);
}

#[test]
fn an_edit_is_staged_and_keep_has_one_restart_boundary() {
    let _env = crate::tests::env_lock();
    let temporary = std::env::temp_dir().join(format!("luna-authoring-{}-{}", std::process::id(), new_id()));
    let profile = temporary.join("profile");
    let restore = ["LUNA_ISOLATED_PROFILE", "LUNA_KINDS", "LUNA_WIDGET_WORKSPACES"].map(|key| (key, std::env::var_os(key)));
    struct Restore(Vec<(&'static str, Option<std::ffi::OsString>)>, PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            for (key, value) in &self.0 {
                if let Some(v) = value { std::env::set_var(key, v); } else { std::env::remove_var(key); }
            }
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }
    std::fs::create_dir_all(&profile).unwrap();
    let _restore = Restore(restore.into_iter().collect(), temporary.clone());
    std::env::set_var("LUNA_ISOLATED_PROFILE", &profile);
    std::env::set_var("LUNA_KINDS", profile.join("kinds"));
    std::env::set_var("LUNA_WIDGET_WORKSPACES", profile.join("widget-workspaces"));
    std::fs::write(profile.join("fixture.marker"), CRASH_WIDGET).unwrap();
    let data = profile.join("kept.json");
    let sibling = temporary.join("other-widget.txt");
    let credentials = temporary.join("synthetic-credentials.txt");
    let ordinary_chat = temporary.join("ordinary-chat.txt");
    for (path, marker) in [(&data, "KEPT_RECORD"), (&sibling, "OTHER_WIDGET"), (&credentials, "FAKE_SECRET"), (&ordinary_chat, "MAIN_CHAT")] {
        std::fs::write(path, marker).unwrap();
    }
    let kind = "disposable-card";
    let hosts = vec!["example.test".to_string()];
    let page = vec![("kind.json".into(), br#"{"name":"Disposable","file":"kept.json","version":1,"network":["example.test"]}"#.to_vec()),
        ("view.html".into(), b"<p>Old label</p>".to_vec())];
    kind_package::install_files(kind, &page, std::iter::empty()).unwrap();
    let sc = Shortcut { name: "Disposable".into(), kind: kind.into(), target: data.to_string_lossy().into_owned(),
        workspace: Some(CRASH_WIDGET.into()), ..Default::default() };
    let mut cfg = Config { connected_builtins: Some(vec!["pi".into()]), ..Default::default() };
    cfg.shortcuts.push(sc.clone());
    cfg.widget_grants.insert(sc.kind.clone(), hosts.clone());
    config::persist(&cfg).unwrap();
    kinds::preferences(&profile, kind, &sc.target, Some(r#"{"kept":true}"#)).unwrap();
    let ws = folder(CRASH_WIDGET).unwrap();
    materialize(&ws, &live_bubble(&sc), Some((1, page.clone())), false).unwrap();
    let view = ws.join(DRAFT).join("view.html");
    // An outside file can't be smuggled into the model's fixed read as a hard link.
    std::fs::remove_file(&view).unwrap();
    std::fs::hard_link(&credentials, &view).unwrap();
    assert!(capture_edit(&cfg, CRASH_WIDGET, "").is_err());
    std::fs::remove_file(&view).unwrap();
    std::fs::write(&view, &page[1].1).unwrap();
    let stale = capture_edit(&cfg, CRASH_WIDGET, "").unwrap();
    std::fs::write(&view, b"<p>Edited while waiting</p>").unwrap();
    assert!(stage_edit(&cfg, &stale, &crate::widget_edit::fixture_edit("Old label", "Late reply")).is_err());
    assert_eq!(std::fs::read(&view).unwrap(), b"<p>Edited while waiting</p>");
    std::fs::write(&view, &page[1].1).unwrap();
    let draft = capture_edit(&cfg, CRASH_WIDGET, "").unwrap();
    assert_eq!(draft.files["view.html"], b"<p>Old label</p>");
    assert_eq!(draft.files.keys().collect::<Vec<_>>(), ["bubble.json", "kind.json", "view.html"], "no saved data, records or other files");
    let outside = crate::widget_edit::Reply::parse("<<<FILE ../base.json>>>\nx\n<<<END>>>").unwrap();
    assert!(stage_edit(&cfg, &draft, &outside).is_err());
    assert!(capture_edit(&cfg, "../other-widget.txt", "").is_err());
    stage_edit(&cfg, &draft, &crate::widget_edit::fixture_edit("Old label", "New label")).unwrap();
    assert!(draft_problems(&cfg, CRASH_WIDGET, "").is_empty());
    assert!(!ws.join(".luna").join("next").exists() && !ws.join(".luna").join("before").exists());
    // Test a settings change in the reviewed draft too; the broker itself cannot make it.
    let mut changed_settings = live_bubble(&sc);
    changed_settings.name = Some("Revised disposable".into());
    write_json(&ws.join(DRAFT).join(SETTINGS), &changed_settings).unwrap();
    let review = draft_status(&cfg, CRASH_WIDGET, "").unwrap();
    assert!(review.asks, "a new code revision needs separate approval for the same host");
    let token = format!("{CRASH_WIDGET}-{}", review.fingerprint);
    assert_eq!(preview_file(&token, "view.html").unwrap(), b"<p>New label</p>");
    assert_eq!(review.name.as_deref(), Some("Revised disposable"));
    // only a new name: the page itself is as it was, and it can still be previewed
    std::fs::write(&view, &page[1].1).unwrap();
    let renamed = draft_status(&cfg, CRASH_WIDGET, "").unwrap();
    assert_eq!(renamed.changes, ["Name: Revised disposable"]);
    assert_eq!(preview_file(renamed.preview.unwrap().rsplit('/').find(|p| !p.is_empty()).unwrap(), "view.html").unwrap(), page[1].1);
    std::fs::write(&view, b"<p>New label</p>").unwrap();
    assert_eq!(std::fs::read(kinds::dir().join(kind).join("view.html")).unwrap(), b"<p>Old label</p>");
    assert!(prepare_keep(&cfg, CRASH_WIDGET, "", &review.fingerprint, false).is_err());
    std::fs::write(&view, b"<p>Edited since review</p>").unwrap();
    assert!(prepare_keep(&cfg, CRASH_WIDGET, "", &review.fingerprint, true).unwrap_err().contains("changed since you reviewed"));
    assert_eq!(preview_file(&token, "view.html").unwrap(), b"<p>New label</p>");
    std::fs::write(&view, b"<p>New label</p>").unwrap();

    #[cfg(windows)]
    let phases = ["before", "locked", "after"];
    #[cfg(not(windows))]
    let phases = ["before", "after"];
    for phase in phases {
        let exit = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "widget_workspace::authoring_keep_child", "--nocapture"])
            .env("LUNA_V87_CRASH_AT", phase).status().unwrap();
        assert_eq!(exit.code(), Some(77), "interrupted Keep at {phase}");
        let restored = config::load();
        let active = &restored.shortcuts[0];
        assert_eq!(active.target, sc.target);
        assert_eq!(active.workspace, sc.workspace);
        assert_eq!(active.preference_kind(), kind);
        let expected = if phase == "after" {
            assert!(kind_package::private_revision(&active.kind));
            assert_eq!(active.name, "Revised disposable");
            assert!(!restored.widget_grants.contains_key(kind));
            b"<p>New label</p>"
        } else {
            assert_eq!(active.kind, kind);
            assert_eq!(active.name, "Disposable");
            b"<p>Old label</p>"
        };
        let registry: Value = serde_json::from_slice(&std::fs::read(profile.join("widgets.json")).unwrap()).unwrap();
        assert_eq!(registry["active"][0]["kind"], active.kind);
        assert_eq!(registry["active"][0]["name"], active.name);
        assert_eq!(restored.widget_grants.len(), 1);
        assert_eq!(restored.widget_grants.get(&active.kind), Some(&hosts));
        assert!(restored.widget_background.is_empty());
        assert_eq!(std::fs::read(kinds::dir().join(&active.kind).join("view.html")).unwrap(), expected);
        assert_eq!(kinds::preferences(&profile, active.preference_kind(), &active.target, None).unwrap(), r#"{"kept":true}"#);
        for (path, marker) in [(&data, "KEPT_RECORD"), (&sibling, "OTHER_WIDGET"), (&credentials, "FAKE_SECRET"), (&ordinary_chat, "MAIN_CHAT")] {
            assert_eq!(std::fs::read_to_string(path).unwrap(), marker);
        }
        assert_eq!(std::fs::read(kinds::dir().join(kind).join("view.html")).unwrap(), b"<p>Old label</p>");
    }
}

/// The whole Customize turn with a stand-in for Pi: a new widget written from nothing, one
/// automatic second look, Stop, and an agent that tries to write outside its draft.
#[cfg(unix)]
#[test]
fn a_tool_less_agent_writes_a_new_widget_and_nothing_else() {
    use std::os::unix::fs::PermissionsExt;
    let _env = crate::tests::isolate_config();
    let temporary = std::env::temp_dir().join(format!("luna-writer-{}-{}", std::process::id(), new_id()));
    std::fs::create_dir_all(&temporary).unwrap();
    let old = std::env::var_os("LUNA_WIDGET_WORKSPACES");
    std::env::set_var("LUNA_WIDGET_WORKSPACES", temporary.join("widget-workspaces"));
    let ws = folder(CRASH_WIDGET).unwrap();
    let sibling = folder("w-0123456789abcdef0123456f").unwrap();
    let bubble = Bubble { ty: Some(Type::New), name: Some("Countdown".into()), ..Default::default() };
    for w in [&ws, &sibling] { materialize(w, &bubble, None, true).unwrap(); }
    write_contract(&ws, "Countdown", Type::New, None, false).unwrap();
    let pi = temporary.join("pi");
    std::fs::write(&pi, r##"#!/usr/bin/env python3
import json, os, sys, time
here = os.path.dirname(os.path.abspath(__file__))
assert '--no-tools' in sys.argv and '--no-session' in sys.argv, sys.argv
asked = json.loads(sys.stdin.readline())
assert asked['type'] == 'prompt'
said = asked['message']
def print(text):
    out = lambda o: (sys.stdout.write(json.dumps(o) + "\n"), sys.stdout.flush())
    out({'type': 'message_end', 'message': {'role': 'assistant', 'content': [{'type': 'text', 'text': text}]}})
    out({'type': 'agent_settled'})
    for line in sys.stdin:
        c = json.loads(line)
        out({'type': 'response', 'command': c['type'], 'id': c['id'], 'success': True, 'data':
            {'model': {'name': 'Fixture Model'}} if c['type'] == 'get_state' else {'contextUsage': {'tokens': 300, 'contextWindow': 1000}}})
now = said.split("# The person's message now")[1]
page = "<<<FILE view.html>>>\n<p>12 days</p>\n<<<END>>>\n"
if 'slow' in now:
    open(here + '/started', 'w').close(); time.sleep(60)
elif 'escape' in now or 'escape' in said.split('# This chat so far')[-1].split('Person: ')[-1]:
    print("<<<FILE ../../w-0123456789abcdef0123456f/widget/view.html>>>\nhijack\n<<<END>>>")
elif 'From Luna' in now:
    assert 'kind.json' in now, now
    print("Your countdown is ready.\n<<<FILE kind.json>>>\n{\"name\":\"Countdown\",\"file\":\"Countdown.md\"}\n<<<END>>>")
elif 'countdown' in now:
    print("Making it.\n" + page)
else:
    print("Which date should it count to?")
"##).unwrap();
    std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cfg = Config { connected_builtins: Some(vec!["pi".into()]), pi_path: pi.to_string_lossy().into(), ..Config::default() };
    let agent = crate::agent::Agent::new(Box::new(|_, _| {}), cfg.clone());
    let path = ws.to_string_lossy().into_owned();
    let chat = agent.select(config::Selection { project: path.clone(), worktree: path, agent: "pi".into(), ..Default::default() }).chat;
    let turn = |text: &str| {
        agent.send_in(Some(chat), text.into(), vec![]).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while agent.snapshot().busy { assert!(std::time::Instant::now() < until); std::thread::sleep(std::time::Duration::from_millis(30)); }
        agent.snapshot().items.into_iter().map(|i| (i.role, i.text)).collect::<Vec<_>>()
    };
    let view = ws.join(DRAFT).join("view.html");
    assert_eq!(turn("Help me").last().unwrap().1, "Which date should it count to?");
    assert!(!view.exists(), "a question changes nothing");
    let now = agent.snapshot();
    assert_eq!((now.model.as_str(), now.context), ("Fixture Model", Some(crate::agent::ContextUsage { used: 300, limit: 1000 })));
    // kept with the widget: listed, reopened word for word, and only here
    let (kept, cwd) = (now.selection.conversation.clone(), now.selection.worktree.clone());
    assert!(crate::sessions::is_authored(&kept), "{kept}");
    let listed = crate::sessions::list_conversations("pi", &cwd);
    assert_eq!(listed.iter().map(|c| (c.id.as_str(), c.title.as_str())).collect::<Vec<_>>(), [(kept.as_str(), "Help me")]);
    assert!(crate::sessions::list_conversations("claude", &cwd).is_empty());
    let said = |id: &str| crate::sessions::load_history("pi", &cwd, id, usize::MAX).into_iter().map(|h| (h.role, h.text)).collect::<Vec<_>>();
    let first = [("user".to_string(), "Help me".to_string()), ("assistant".into(), "Which date should it count to?".into())];
    assert_eq!(said(&kept), first);
    // carrying on an agent's own older conversation starts a record with what was said
    let carried = crate::sessions::keep_authored("pi", &cwd, "/old/session.jsonl", &[(true, "Before".into())], true, "Now").unwrap();
    assert_eq!(said(&carried), [("user".to_string(), "Before".to_string()), ("user".into(), "Now".into())]);
    crate::sessions::delete_conversation("pi", &cwd, &carried).unwrap();
    assert!(crate::sessions::delete_conversation("pi", &cwd, "luna-../../../../../x").is_err());
    assert_eq!(crate::sessions::list_conversations("pi", &cwd).len(), 1);
    let items = turn("A countdown to New Year");
    assert!(items.iter().any(|(r, t)| r == "assistant" && t == "Your countdown is ready."), "{items:?}");
    assert!(!items.iter().any(|(_, t)| t.contains("From Luna") || t.contains("<<<")), "{items:?}");
    assert_eq!(std::fs::read_to_string(&view).unwrap(), "<p>12 days</p>\n");
    let status = draft_status(&cfg, CRASH_WIDGET, "").unwrap();
    assert!(status.problems.is_empty() && status.preview.is_some() && status.adds, "{status:?}");
    let before = read_files(&ws.join(DRAFT)).unwrap();
    assert_eq!(turn("escape").last().unwrap().0, "error");
    assert_eq!(read_files(&ws.join(DRAFT)).unwrap(), before);
    assert!(!sibling.join(DRAFT).join("view.html").exists());
    agent.send_in(Some(chat), "slow".into(), vec![]).unwrap();
    while !temporary.join("started").exists() { std::thread::sleep(std::time::Duration::from_millis(20)); }
    agent.interrupt_in(Some(chat));
    assert!(!agent.snapshot().busy);
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(agent.snapshot().items.last().unwrap().text.starts_with("Stopped."));
    assert_eq!(read_files(&ws.join(DRAFT)).unwrap(), before);
    match old { Some(v) => std::env::set_var("LUNA_WIDGET_WORKSPACES", v), None => std::env::remove_var("LUNA_WIDGET_WORKSPACES") }
    let _ = std::fs::remove_dir_all(temporary);
}

fn reset_after_keep(cfg: &Config, sc: &Shortcut, id: &str) -> R<()> {
    let installed = installed_page(cfg, sc);
    let ws = folder(id)?;
    let live = live_bubble(sc);
    let has_page = installed.is_some();
    materialize(&ws, &live, installed, false)?;
    write_contract(&ws, live.name.as_deref().unwrap_or(""), type_of(sc), live.opens.as_deref(), has_page)
}

/// A new widget page's file: in Luna's usual folder, named after the widget, never over
/// a file that's already there.
fn saved_file(name: &str, kind: &Kind, cfg: &Config) -> String {
    let dir = kinds::keep_dir();
    let stem: String = name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { ' ' } else { c }).collect();
    let stem = stem.trim().trim_end_matches('.');
    let stem = if stem.is_empty() { "Widget" } else { stem };
    let ext = kinds::extension(kind);
    let taken = |p: &Path| p.exists() || cfg.shortcuts.iter().chain(&cfg.archived_shortcuts).any(|s| Path::new(&s.target) == p);
    let mut path = dir.join(format!("{stem}{ext}"));
    let mut n = 2;
    while taken(&path) {
        path = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    path.to_string_lossy().into_owned()
}

/// Put the draft back to what's on Luna now (a new widget: back to its name alone).
/// (It waits for any keep in progress: never on the window's thread.)
#[tauri::command]
pub(crate) async fn widget_draft_discard(agent: State<'_, SharedAgent>, id: String, chat: Option<String>) -> R<()> {
    let agent = agent.inner().clone();
    tauri::async_runtime::spawn_blocking(move || discard(&agent, &id, chat.as_deref().unwrap_or(""))).await.map_err(|e| e.to_string())?
}

fn discard(agent: &SharedAgent, id: &str, chat: &str) -> R<()> {
    let _work = WORK.lock().map_err(|_| "Customize is unavailable.")?;
    let cfg = lock(&agent.inner).cfg.clone();
    let ws = space(&cfg, id, chat)?;
    let base = read_base(&ws).ok_or("This Customize folder is missing its starting point.")?;
    match cfg.shortcuts.iter().find(|s| s.workspace.as_deref() == Some(id)) {
        Some(sc) => materialize(&ws, &live_bubble(sc), installed_page(&cfg, sc), false),
        None if base.adds => materialize(&ws, &base.bubble, None, true),
        None => Err("This widget is no longer on Luna's menu.".into()),
    }
}

/// Remove the folders of bubbles that are gone for good (not archived).
pub(crate) fn forget_removed(before: &Config, after: &Config) {
    let ids = |c: &Config| c.shortcuts.iter().chain(&c.archived_shortcuts)
        .filter_map(|s| s.workspace.clone()).collect::<std::collections::HashSet<_>>();
    let kept = ids(after);
    for id in ids(before).difference(&kept) {
        if let Ok(ws) = folder(id) {
            if let Err(e) = std::fs::remove_dir_all(&ws) {
                if e.kind() != std::io::ErrorKind::NotFound { crate::util::log(&format!("Customize folder not removed: {e}")); }
            }
        }
    }
}

/// A New Widget draft not on Luna yet (a website, app or widget still being made).
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PendingDraft {
    id: String,
    path: PathBuf,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    opens: Option<String>,
}

/// Every New Widget draft not yet added, newest first. Their chats are New Widget's
/// chats; once one is added its folder (and so its chats) belongs to that widget.
/// Drafts are kept until you delete them.
#[tauri::command]
pub(crate) async fn widget_drafts(agent: State<'_, SharedAgent>) -> R<Vec<PendingDraft>> {
    let cfg = lock(&agent.inner).cfg.clone();
    tauri::async_runtime::spawn_blocking(move || pending(&cfg)).await.map_err(|e| e.to_string())
}

/// Remove an unfinished New Widget draft (never a widget's own folder).
#[tauri::command]
pub(crate) async fn widget_draft_forget(agent: State<'_, SharedAgent>, id: String) -> R<()> {
    let agent = agent.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = lock(&agent.inner).cfg.clone();
        forget_draft(&cfg, &id)?;
        agent.close_orphaned_chats();
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

fn forget_draft(cfg: &Config, id: &str) -> R<()> {
    let _work = WORK.lock().map_err(|_| "Customize is unavailable.")?;
    let ws = folder(id)?;
    if cfg.shortcuts.iter().chain(&cfg.archived_shortcuts).any(|s| s.workspace.as_deref() == Some(id))
        || !read_base(&ws).is_some_and(|b| b.adds) {
        return Err("That's a widget's own Customize folder.".into());
    }
    std::fs::remove_dir_all(&ws).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e.to_string()) })
}

fn pending(cfg: &Config) -> Vec<PendingDraft> {
    let used: std::collections::HashSet<_> = cfg.shortcuts.iter().chain(&cfg.archived_shortcuts)
        .filter_map(|s| s.workspace.clone()).collect();
    let Ok(entries) = std::fs::read_dir(root()) else { return vec![] };
    let mut found: Vec<(std::time::SystemTime, PendingDraft)> = entries.flatten().filter_map(|entry| {
        let id = entry.file_name().to_string_lossy().into_owned();
        if !valid_id(&id) || used.contains(&id) { return None; }
        let ws = entry.path();
        let base = read_base(&ws).filter(|b| b.adds)?;
        let at = std::fs::metadata(ws.join(".luna").join(BASE)).and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        Some((at, PendingDraft { id, name: base.bubble.name.unwrap_or_default(), opens: base.bubble.opens, path: ws }))
    }).collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, d)| d).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site() -> Shortcut {
        Shortcut { name: "Reading".into(), target: "https://example.test/".into(), launch_label: Some("Read".into()),
            workspace: Some("w-0123456789abcdef01234567".into()), ..Default::default() }
    }

    fn workspace(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("luna-ws-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn opening_customize_keeps_identical_files_and_refreshes_only_clean_outdated_drafts() {
        let ws = workspace("warm-open");
        let live = live_bubble(&site());
        let files = vec![("view.html".into(), b"before".to_vec())];
        assert!(prepare_customize(&ws, &live, Some((1, files.clone()))).unwrap());
        write_contract(&ws, "Reading", Type::Website, None, true).unwrap();
        let mark = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let view = ws.join(DRAFT).join("view.html");
        let paths = [view.clone(), ws.join("AGENTS.md"), ws.join("CLAUDE.md"), ws.join("LUNA-WIDGETS.md")];
        for path in &paths {
            std::fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(mark).unwrap();
        }
        for _ in 0..3 {
            assert!(prepare_customize(&ws, &live, Some((1, files.clone()))).unwrap());
            write_contract(&ws, "Reading", Type::Website, None, true).unwrap();
        }
        for path in paths {
            assert_eq!(path.metadata().unwrap().modified().unwrap(), mark, "reopening should not rewrite {path:?}");
        }
        assert!(prepare_customize(&ws, &live, Some((2, vec![("view.html".into(), b"after".to_vec())]))).unwrap());
        assert_eq!(std::fs::read(&view).unwrap(), b"after");
        std::fs::write(&view, b"my edit").unwrap();
        assert!(prepare_customize(&ws, &live, Some((3, files))).unwrap());
        assert_eq!(std::fs::read(&view).unwrap(), b"my edit");
        assert_eq!(read_base(&ws).unwrap().page.unwrap().0, 2);
        let _ = std::fs::remove_dir_all(ws);
    }

    #[test]
    fn ids_are_luna_shaped_and_unique() {
        let (a, b) = (new_id(), new_id());
        assert!(valid_id(&a) && valid_id(&b) && a != b);
        for bad in ["w-../../x", "w-0123456789ABCDEF01234567", "x-0123456789abcdef01234567", "w-1"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn a_launch_card_round_trips_through_bubble_json() {
        let sc = site();
        let b = live_bubble(&sc);
        assert_eq!((b.ty, b.open_button_label.as_deref(), b.open_directly), (Some(Type::Website), Some("Read"), Some(false)));
        let mut changed = b.clone();
        changed.card_text = Some("Weekly reading".into());
        changed.show_address = Some(false);
        let mut out = sc.clone();
        write_bubble(&mut out, &changed, false);
        let f = out.features.unwrap();
        assert_eq!((f.note.as_deref(), f.hide_destination, out.target.as_str()), (Some("Weekly reading"), true, "https://example.test/"));
    }

    #[test]
    fn youtube_music_is_customized_like_any_widget_package() {
        let sc = Shortcut { name: "Music".into(), kind: "youtube-music".into(), target: "https://music.youtube.com/".into(), ..Default::default() };
        let b = live_bubble(&sc);
        assert_eq!(b.ty, Some(Type::Package));
        assert!(b.card_text.is_none() && b.opens.is_none());
        // a draft base from when it was built in still reads
        let old: Bubble = serde_json::from_str(r#"{"type":"music","name":"Music"}"#).unwrap();
        assert_eq!(old.ty, Some(Type::Package));
    }

    #[test]
    fn unknown_keys_and_bad_values_are_reported_for_the_agent() {
        assert!(serde_json::from_str::<Bubble>(r#"{"name":"A","script":"x"}"#).unwrap_err().to_string().contains("unknown field `script`"));
        assert!(check_field("name", &json!("")).is_some());
        assert!(check_field("openButtonLabel", &json!("x".repeat(41))).is_some());
        assert!(check_field("cardText", &json!("two\nlines")).is_none());
        assert!(check_field("opens", &json!("javascript:alert(1)")).is_some());
        assert!(check_field("opens", &json!("https://user:pw@example.test")).is_some());
        assert!(check_field("showAddress", &json!("yes")).is_some());
    }

    #[test]
    fn a_page_needs_its_manifest_and_honest_permissions() {
        let page = |manifest: &str| vec![("kind.json".to_string(), manifest.as_bytes().to_vec()), ("view.html".to_string(), b"<p>".to_vec())];
        assert!(check_page(&page(r#"{"name":"Day","file":"Day.json","network":["calendar.google.com"]}"#)).is_ok());
        let why = check_page(&page(r#"{"name":"Day","file":"","network":["https://x"],"background":"worker.html"}"#)).unwrap_err();
        assert!(why.iter().any(|w| w.contains("`file`")) && why.iter().any(|w| w.contains("`network`")) && why.iter().any(|w| w.contains("`background`")), "{why:?}");
        let stamped = stamp_version(&page(r#"{"file":"Day.json","version":99}"#), 3, "Day").unwrap();
        let manifest: Value = serde_json::from_slice(&stamped[0].1).unwrap();
        assert_eq!((manifest["version"].as_u64(), manifest["name"].as_str()), (Some(3), Some("Day")));
    }

    #[test]
    fn draft_files_refuse_hidden_names_and_links() {
        let dir = workspace("files");
        std::fs::write(dir.join(SETTINGS), "{}").unwrap();
        std::fs::create_dir_all(dir.join("img")).unwrap();
        std::fs::write(dir.join("img").join("a.png"), b"x").unwrap();
        std::fs::write(dir.join("view.html"), b"<p>").unwrap();
        let files = read_files(&dir).unwrap();
        assert_eq!(files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["img/a.png", "view.html"]);
        std::fs::write(dir.join(".secret"), b"x").unwrap();
        assert!(read_files(&dir).is_err());
    }

    #[test]
    fn a_draft_applies_only_what_changed_since_it_began() {
        let _env = crate::tests::env_lock();
        let root = workspace("merge");
        std::env::set_var("LUNA_WIDGET_WORKSPACES", &root);
        let sc = site();
        let id = sc.workspace.clone().unwrap();
        let ws = root.join(&id);
        materialize(&ws, &live_bubble(&sc), None, false).unwrap();
        // Meanwhile Widget Settings hides the address; the draft changes the card text.
        let mut live = sc.clone();
        live.features = Some(WidgetFeatures { hide_destination: true, ..Default::default() });
        let mut draft = live_bubble(&sc);
        draft.card_text = Some("Weekly reading".into());
        write_json(&ws.join(DRAFT).join(SETTINGS), &draft).unwrap();
        let cfg = Config { shortcuts: vec![live.clone()], ..Default::default() };
        let (status, plan) = assess(&cfg, &id, "").unwrap();
        assert!(status.problems.is_empty(), "{:?}", status.problems);
        assert_eq!(status.changes, ["Card Text: Weekly reading"]);
        let plan = plan.unwrap();
        assert_eq!((plan.bubble.show_address, plan.bubble.card_text.as_deref()), (Some(false), Some("Weekly reading")));
        // The same field changed both ways is a conflict, not a silent overwrite.
        let mut both = draft.clone();
        both.show_address = Some(true);
        both.card_text = Some("Mine".into());
        let mut live_text = live.clone();
        live_text.features.as_mut().unwrap().note = Some("Other".into());
        write_json(&ws.join(DRAFT).join(SETTINGS), &both).unwrap();
        let cfg = Config { shortcuts: vec![live_text], ..Default::default() };
        let (status, _) = assess(&cfg, &id, "").unwrap();
        assert!(status.problems.iter().any(|p| p.contains("Card Text")), "{:?}", status.problems);
        // `opens` is Luna's for a widget already on Luna.
        let mut moved = live_bubble(&sc);
        moved.opens = Some("https://other.test/".into());
        write_json(&ws.join(DRAFT).join(SETTINGS), &moved).unwrap();
        let cfg = Config { shortcuts: vec![sc.clone()], ..Default::default() };
        assert!(assess(&cfg, &id, "").unwrap().0.problems.iter().any(|p| p.contains("`opens`")));
        std::env::remove_var("LUNA_WIDGET_WORKSPACES");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn workspaces_are_recognised_and_only_removed_with_their_bubble() {
        let _env = crate::tests::env_lock();
        let root = workspace("forget");
        std::env::set_var("LUNA_WIDGET_WORKSPACES", &root);
        let sc = site();
        let id = sc.workspace.clone().unwrap();
        std::fs::create_dir_all(root.join(&id)).unwrap();
        assert!(owns(&root.join(&id).to_string_lossy()) && !owns(&root.to_string_lossy()));
        let before = Config { shortcuts: vec![sc.clone()], ..Default::default() };
        let archived = Config { archived_shortcuts: vec![sc.clone()], ..Default::default() };
        forget_removed(&before, &archived);
        assert!(root.join(&id).exists());
        // A website made into a widget page keeps its folder.
        let page = Config { shortcuts: vec![Shortcut { kind: "w-x".into(), target: "C:/Day.json".into(), ..sc.clone() }], ..Default::default() };
        forget_removed(&before, &page);
        assert!(root.join(&id).exists());
        forget_removed(&before, &Config::default());
        assert!(!root.join(&id).exists());
        std::env::remove_var("LUNA_WIDGET_WORKSPACES");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_chat_knows_its_widget_or_draft_and_a_deleted_one_is_orphaned() {
        let _env = crate::tests::env_lock();
        let root = workspace("place");
        std::env::set_var("LUNA_WIDGET_WORKSPACES", &root);
        let (draft, owned, gone) = ("w-000000000000000000000011", "w-000000000000000000000012", "w-000000000000000000000013");
        let new = Bubble { ty: Some(Type::New), name: Some("Habits".into()), ..Default::default() };
        materialize(&root.join(draft), &new, None, true).unwrap();
        std::fs::create_dir_all(root.join(gone)).unwrap();
        let cfg = Config { shortcuts: vec![Shortcut { name: "To-do".into(), workspace: Some(owned.into()), ..site() }], ..Default::default() };
        let at = |id: &str| root.join(id).join("sub").to_string_lossy().into_owned();
        assert_eq!(workspace_of(&at(draft)).as_deref(), Some(draft));
        assert_eq!(chat_place(&cfg, &at(draft)), Some(Place::NewWidget("Habits".into())));
        assert_eq!(chat_place(&cfg, &at(owned)).map(|p| p.speaker()).as_deref(), Some("To-do (Customize)"));
        assert!(orphaned(&cfg, &at(gone)) && !orphaned(&cfg, &at(draft)) && !orphaned(&cfg, "C:/Projects/app"));
        assert_eq!(workspace_of("C:/Projects/app"), None);
        std::env::remove_var("LUNA_WIDGET_WORKSPACES");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn new_widget_lists_only_drafts_not_yet_added() {
        let _env = crate::tests::env_lock();
        let root = workspace("pending");
        std::env::set_var("LUNA_WIDGET_WORKSPACES", &root);
        let new = Bubble { ty: Some(Type::Website), name: Some("Reading".into()), opens: Some("https://example.test/".into()), ..Default::default() };
        let (open, added, edit) = ("w-000000000000000000000001", "w-000000000000000000000002", "w-000000000000000000000003");
        materialize(&root.join(open), &new, None, true).unwrap();
        materialize(&root.join(added), &new, None, true).unwrap();
        materialize(&root.join(edit), &new, None, false).unwrap();
        let cfg = Config { shortcuts: vec![Shortcut { workspace: Some(added.into()), ..site() }], ..Default::default() };
        let list = pending(&cfg);
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!((list[0].id.as_str(), list[0].name.as_str()), (open, "Reading"));
        // only an unfinished draft can be forgotten
        assert!(forget_draft(&cfg, added).is_err() && root.join(added).exists());
        assert!(forget_draft(&cfg, edit).is_err() && root.join(edit).exists());
        forget_draft(&cfg, open).unwrap();
        assert!(!root.join(open).exists() && pending(&cfg).is_empty());
        // Only empty, unowned folders are tidied; a widget's own empty folder and any
        // folder with something in it stay.
        let (residue, owned_empty) = ("w-000000000000000000000004", added);
        std::fs::create_dir_all(root.join(residue)).unwrap();
        std::fs::remove_dir_all(root.join(owned_empty)).unwrap();
        std::fs::create_dir_all(root.join(owned_empty)).unwrap();
        tidy_empty(&cfg);
        assert!(!root.join(residue).exists());
        assert!(root.join(owned_empty).exists() && root.join(edit).exists());
        std::env::remove_var("LUNA_WIDGET_WORKSPACES");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_contract_names_what_this_widget_can_change() {
        let card = contract("Calendar", Type::Website, Some("https://calendar.google.com/"), false);
        assert!(card.contains("`cardText`") && card.contains("luna.open()") && card.contains("`network`"));
        let package = contract("Music", Type::Package, None, true);
        assert!(package.contains("LUNA-WIDGETS.md") && !package.contains("`cardText`") && !package.contains("built into Luna"));
    }
}
