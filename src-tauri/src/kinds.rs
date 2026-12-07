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
//! downloaded `.lunawidget` from **Add a bubble** (see kind_package.rs).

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
    /// A line about it, for the gallery in Settings.
    pub about: String,
    /// The kind of file a bubble of it keeps ("To-do.md": a Markdown file). Each bubble's
    /// own is named after the bubble, in Documents\Luna unless you choose somewhere else.
    pub file: String,
    /// What Luna minds in its file for you: "checklist", a Markdown checklist whose to-dos
    /// may have a time (see reminders.rs). Empty: nothing.
    pub reminders: String,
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
/// less is left out, so a missing or broken widget never reaches the gallery or a frame.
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

/// Delete kind `id`: its folder goes to the Recycle Bin (recoverable). The files its
/// bubbles keep live elsewhere (Documents\Luna) and stay.
pub fn delete<'a>(id: &str, kept: impl Iterator<Item = &'a str>) -> Result<(), String> {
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
    crate::util::to_recycle_bin(&resolved)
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
    let (id, rest) = path.split_once('/').unwrap_or((path, ""));
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    if !valid_id(id) || !(rest.is_empty() || safe_relative(rest)) {
        return (404, "text/plain", vec![]);
    }
    let base = dir().join(id);
    if rest.is_empty() || rest == "view.html" {
        let Ok(html) = std::fs::read_to_string(base.join("view.html")) else { return (404, "text/plain", vec![]) };
        return (200, "text/html", with_kit(&html).into_bytes());
    }
    match std::fs::read(base.join(rest)) {
        Ok(b) => (200, mime_of(rest), b),
        Err(_) => (404, "text/plain", vec![]),
    }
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
        assert!(delete("notes", inside.to_str().into_iter()).is_err());
        assert!(inside.is_file());
        std::fs::rename(&inside, d.join("Inside.md")).unwrap();
        delete("notes", kept.to_str().into_iter()).unwrap();
        assert!(!d.join("notes").exists() && find("notes").is_none());
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "- [ ] keep me");
        for not_installed in ["notes", "../outside", "Not-An-Id", ""] {
            assert!(delete(not_installed, std::iter::empty()).is_err(), "{not_installed}");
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
        std::env::remove_var("LUNA_KINDS");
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
