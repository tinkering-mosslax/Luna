//! Widget downloads: one `.lunawidget` file per widget.
//!
//! A `.lunawidget` is JSON: `{ "luna": 1, "id": "todo", "files": { "kind.json": "<base64>",
//! "view.html": "<base64>", ... } }`. `luna` is the format's version, the key Luna looks for;
//! `id` is the widget's folder name; `files` are the widget folder's files, by path.
//!
//! Settings checks Downloads on open, then while **Add a bubble** or a widget's details
//! card is visible (see `downloads`). Listing reads packages without running them;
//! nothing is installed until Add or Update. Installing (see `install`) writes its
//! folder beside the other kinds, replacing an older copy of the same widget (never the
//! files bubbles keep: any inside its folder are carried forward), then recycles that
//! widget's downloads at the installed version or older.

use crate::kinds::{self, Kind};
use base64::Engine;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The `.lunawidget` format this Luna reads.
const FORMAT: u32 = 1;
const EXTENSION: &str = "lunawidget";
/// The largest download Luna reads (its files are base64, about a third larger).
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_FILES: usize = 64;
const DOWNLOAD_CHANGED: &str = "download-changed";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    luna: u32,
    id: String,
    files: BTreeMap<String, String>,
}

/// The `version` a widget's `kind.json` gives itself (0 when it gives none).
#[derive(Deserialize, Default)]
#[serde(default)]
struct Version {
    version: u32,
}

/// A widget download that passed every check.
pub struct Download {
    pub path: PathBuf,
    /// Identifies the exact package bytes listed, not just its ID and version.
    pub fingerprint: String,
    /// What it says about itself; `id` is its folder name.
    pub kind: Kind,
    pub version: u32,
    /// Its `icon.png`, for the gallery.
    pub icon: Option<Vec<u8>>,
    /// It brings animations of its own (`animations/*.png`).
    pub animations: bool,
}

/// Where downloads land: Windows' Downloads folder, wherever you've moved it.
fn downloads_dir() -> Option<PathBuf> {
    std::env::var_os("LUNA_DOWNLOADS").map(PathBuf::from).or_else(dirs::download_dir)
}

/// A widget's files, read and checked: the id, kind.json, its version, and every file.
struct Unpacked {
    fingerprint: String,
    kind: Kind,
    version: u32,
    files: Vec<(String, Vec<u8>)>,
}

/// Read a `.lunawidget`, refusing anything malformed, oversized, of another format, or
/// with a file that would land outside its own folder.
fn unpack(path: &Path) -> Option<Unpacked> {
    let meta = path.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let package: Package = serde_json::from_slice(&bytes).ok()?;
    if package.luna != FORMAT || !kinds::valid_id(&package.id) || package.files.len() > MAX_FILES {
        return None;
    }
    let mut files = Vec::with_capacity(package.files.len());
    for (name, data) in &package.files {
        if !kinds::safe_relative(name) {
            return None;
        }
        files.push((name.clone(), base64::engine::general_purpose::STANDARD.decode(data).ok()?));
    }
    let file = |name: &str| files.iter().find(|(n, _)| n == name).map(|(_, bytes)| bytes.as_slice());
    file("view.html")?;
    let manifest = file("kind.json")?;
    let mut kind: Kind = serde_json::from_slice(manifest).ok()?;
    let version = serde_json::from_slice::<Version>(manifest).ok()?.version;
    kind.id = package.id;
    if kind.name.trim().is_empty() {
        kind.name = kind.id.clone();
    }
    let fingerprint = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(&bytes));
    Some(Unpacked { fingerprint, kind, version, files })
}

/// The version of the installed widget `id`, if it's installed and usable.
pub fn installed_version(id: &str) -> Option<u32> {
    kinds::find(id)?;
    let manifest = std::fs::read(kinds::dir().join(id).join("kind.json")).ok()?;
    serde_json::from_slice::<Version>(&manifest).ok().map(|v| v.version)
}

/// Every valid widget download in the Downloads folder, copies included, with when it
/// was saved.
fn scan() -> Vec<(PathBuf, std::time::SystemTime, Unpacked)> {
    let Some(dir) = downloads_dir() else { return vec![] };
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION)))
        .filter_map(|e| {
            let when = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            unpack(&e.path()).map(|widget| (e.path(), when, widget))
        })
        .collect()
}

/// The widget downloads to show: the newest of each widget only (a browser's second copy,
/// `todo (1).lunawidget`, counts once).
pub fn downloads() -> Vec<Download> {
    let mut newest: BTreeMap<String, (u32, std::time::SystemTime, Download)> = BTreeMap::new();
    for (path, when, widget) in scan() {
        let later = newest.get(&widget.kind.id).is_none_or(|(v, t, _)| (widget.version, when) > (*v, *t));
        if later {
            let icon = widget.files.iter().find(|(n, _)| n == "icon.png").map(|(_, b)| b.clone());
            let animations = widget.files.iter().any(|(n, _)| n.starts_with("animations/") && n.ends_with(".png"));
            let download = Download { path, fingerprint: widget.fingerprint, kind: widget.kind, version: widget.version, icon, animations };
            newest.insert(download.kind.id.clone(), (download.version, when, download));
        }
    }
    newest.into_values().map(|(.., d)| d).collect()
}

/// Install the widget download at `path`: its folder replaces any older copy (atomically:
/// a failed write leaves the old one in place), then every download of that widget at
/// this version or older goes to the Recycle Bin.
pub fn install<'a>(path: &Path, expected: &str, kept: impl Iterator<Item = &'a str>) -> Result<Kind, String> {
    let widget = unpack(path).filter(|w| w.fingerprint == expected).ok_or(DOWNLOAD_CHANGED)?;
    let id = widget.kind.id.clone();
    // a widget made for a newer Luna isn't installed: it says so in the gallery instead
    if let Some(why) = kinds::needs_newer_message(&widget.kind) {
        return Err(why);
    }
    if installed_version(&id).is_some_and(|v| v > widget.version) {
        return Err("A newer copy of this widget is already installed.".into());
    }
    let root = kinds::dir();
    let target = root.join(&id);
    let staging = root.join(format!(".install-{id}"));
    let previous = root.join(format!(".previous-{id}"));
    // Never dispose of a backup left by an interrupted replacement.
    if previous.symlink_metadata().is_ok() {
        return Err("An earlier widget update left a backup. Luna won't replace it.".into());
    }
    let saved = saved_files(&target, kept)?;
    std::fs::create_dir_all(&root).and_then(|_| std::fs::create_dir(&staging))
        .map_err(|e| format!("Couldn't prepare the widget update: {e}"))?;
    let write = || -> std::io::Result<()> {
        use std::io::Write;
        for (name, bytes) in &widget.files {
            let file = staging.join(name);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::File::create_new(file)?.write_all(bytes)?;
        }
        // Keep the original at its live path until the full replacement is ready.
        for (relative, source) in saved {
            let file = staging.join(relative);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut input = std::fs::File::open(source)?;
            let mut output = std::fs::File::create_new(file).map_err(|e| {
                std::io::Error::new(e.kind(), "The update conflicts with a bubble's saved file.")
            })?;
            std::io::copy(&mut input, &mut output)?;
        }
        Ok(())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("Couldn't install it: {e}"));
    }
    let had_previous = target.exists();
    let backup = if had_previous { std::fs::rename(&target, &previous) } else { Ok(()) };
    if let Err(e) = backup {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("Couldn't replace the installed copy: {e}"));
    }
    if let Err(e) = std::fs::rename(&staging, &target) {
        let restore = if had_previous { std::fs::rename(&previous, &target) } else { Ok(()) };
        let _ = std::fs::remove_dir_all(&staging);
        if restore.is_err() {
            return Err(format!("Couldn't finish the update. The original is backed up in .previous-{id}."));
        }
        return Err(format!("Couldn't install it: {e}"));
    }
    let _ = std::fs::remove_dir_all(&previous);
    // one copy remains, Luna's: this widget's downloads (copies included) go to the bin
    for (download, _, other) in scan() {
        if other.kind.id == id && other.version <= widget.version
            && (download != path || other.fingerprint == expected) {
            let _ = crate::util::to_recycle_bin(&download);
        }
    }
    kinds::find(&id).ok_or_else(|| "It was installed but can't be opened.".into())
}

/// Move a download you chose not to add to the Recycle Bin (only the exact one listed).
pub fn discard(path: &Path, expected: &str) -> Result<(), String> {
    unpack(path).filter(|w| w.fingerprint == expected).ok_or(DOWNLOAD_CHANGED)?;
    crate::util::to_recycle_bin(path).map_err(|e| format!("Couldn't move it to the Recycle Bin: {e}"))
}

/// Only existing bubble files inside this widget need to be carried into staging.
fn saved_files<'a>(target: &Path, kept: impl Iterator<Item = &'a str>) -> Result<BTreeMap<PathBuf, PathBuf>, String> {
    let mut saved = BTreeMap::new();
    if !target.exists() {
        return Ok(saved);
    }
    let base = target.canonicalize().map_err(|e| e.to_string())?;
    for path in kept.map(Path::new) {
        let resolved = match path.canonicalize() {
            Ok(p) => p,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("Couldn't check a bubble's saved file: {e}")),
        };
        if let Ok(relative) = resolved.strip_prefix(&base) {
            if path.strip_prefix(target).is_ok_and(|original| original != relative) {
                return Err("Luna can't update a widget with a linked saved file.".into());
            }
            if !resolved.is_file() || !relative.to_str().is_some_and(|p| kinds::safe_relative(&p.replace('\\', "/"))) {
                return Err("Luna can't safely carry a bubble's saved file into this update.".into());
            }
            saved.insert(relative.to_path_buf(), resolved);
        } else if path.starts_with(target) {
            return Err("Luna can't update a widget with a linked saved file.".into());
        }
    }
    Ok(saved)
}

/// Whether `path` is a widget download Luna may install: a `.lunawidget` directly in the
/// Downloads folder (never any other file the page names).
pub fn is_download(path: &Path) -> bool {
    let in_downloads = downloads_dir().zip(path.parent()).is_some_and(|(dir, parent)| parent == dir);
    in_downloads && path.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("luna-package-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn package(id: &str, version: u32, files: &[(&str, &str)]) -> String {
        let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
        let manifest = format!(r#"{{"name":"Widget {id}","about":"A test","file":"{id}.md","version":{version}}}"#);
        let mut all: BTreeMap<String, String> = files.iter().map(|(n, t)| (n.to_string(), b64(t))).collect();
        all.entry("kind.json".into()).or_insert_with(|| b64(&manifest));
        all.entry("view.html".into()).or_insert_with(|| b64("<p>widget</p>"));
        serde_json::json!({ "luna": 1, "id": id, "files": all }).to_string()
    }

    #[test]
    fn a_download_you_dont_want_goes_only_if_it_is_the_one_listed() {
        let _env = crate::tests::env_lock();
        let downloads = temp("discard");
        std::env::set_var("LUNA_DOWNLOADS", &downloads);
        let file = downloads.join("unwanted.lunawidget");
        std::fs::write(&file, package("unwanted", 1, &[])).unwrap();
        let listed = super::downloads().remove(0);
        // changed since it was listed: kept, and Settings is told to list again
        assert_eq!(discard(&file, "someone-else"), Err(DOWNLOAD_CHANGED.to_string()));
        assert!(file.exists());
        discard(&file, &listed.fingerprint).unwrap();
        assert!(!file.exists());
        std::env::remove_var("LUNA_DOWNLOADS");
        let _ = std::fs::remove_dir_all(downloads);
    }

    #[test]
    fn lists_the_newest_download_of_each_widget_and_installs_it_as_the_one_copy() {
        let _env = crate::tests::env_lock();
        let (kinds_dir, downloads) = (temp("kinds"), temp("downloads"));
        std::env::set_var("LUNA_KINDS", &kinds_dir);
        std::env::set_var("LUNA_DOWNLOADS", &downloads);
        std::fs::write(downloads.join("notes.lunawidget"), package("notes", 1, &[("fonts/a.woff2", "font")])).unwrap();
        std::fs::write(downloads.join("notes (1).lunawidget"), package("notes", 2, &[])).unwrap();
        std::fs::write(downloads.join("notes.zip"), package("notes", 9, &[])).unwrap();
        std::fs::write(downloads.join("broken.lunawidget"), "{not json").unwrap();
        let found = super::downloads();
        assert_eq!(found.iter().map(|d| (d.kind.id.as_str(), d.version)).collect::<Vec<_>>(), vec![("notes", 2)]);
        assert_eq!(installed_version("notes"), None);

        // installing: its folder appears beside the others; both downloads of it go
        let kind = install(&found[0].path, &found[0].fingerprint, std::iter::empty()).unwrap();
        assert_eq!((kind.id.as_str(), kind.name.as_str()), ("notes", "Widget notes"));
        assert_eq!(installed_version("notes"), Some(2));
        assert!(!downloads.join("notes.lunawidget").exists() && !downloads.join("notes (1).lunawidget").exists());
        assert!(downloads.join("notes.zip").exists() && downloads.join("broken.lunawidget").exists());
        assert!(kinds::list().iter().any(|k| k.id == "notes"));

        // an older download never replaces a newer install; a newer one updates it in place
        std::fs::write(downloads.join("old.lunawidget"), package("notes", 1, &[])).unwrap();
        let old = &super::downloads()[0];
        assert!(install(&old.path, &old.fingerprint, std::iter::empty()).is_err());
        std::fs::write(downloads.join("new.lunawidget"), package("notes", 3, &[("view.html", "<p>three</p>")])).unwrap();
        let saved = kinds_dir.join("notes/lists/Groceries.md");
        let outside = kinds_dir.join("Outside.md");
        std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
        std::fs::write(&saved, "- [x] Apples\n").unwrap();
        std::fs::write(&outside, "unchanged").unwrap();
        let kept = || [&saved, &outside].into_iter().map(|p| p.to_str().unwrap());
        let update = &super::downloads()[0];
        install(&update.path, &update.fingerprint, kept()).unwrap();
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), "- [x] Apples\n");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "unchanged");
        let conflict = downloads.join("conflict.lunawidget");
        std::fs::write(&conflict, package("notes", 4, &[("lists/Groceries.md", "replacement")])).unwrap();
        let update = &super::downloads()[0];
        assert!(install(&conflict, &update.fingerprint, kept()).is_err());
        assert!(conflict.is_file());
        assert_eq!(installed_version("notes"), Some(3));
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), "- [x] Apples\n");
        assert_eq!(std::fs::read_to_string(kinds_dir.join("notes/view.html")).unwrap(), "<p>three</p>");
        assert!(!kinds_dir.join(".previous-notes").exists() && !kinds_dir.join(".install-notes").exists());

        std::env::remove_var("LUNA_KINDS");
        std::env::remove_var("LUNA_DOWNLOADS");
        let _ = std::fs::remove_dir_all(kinds_dir);
        let _ = std::fs::remove_dir_all(downloads);
    }

    #[test]
    fn rejects_a_changed_selection_without_installing_or_recycling() {
        let _env = crate::tests::env_lock();
        let (root, downloads) = (temp("changed-kinds"), temp("changed-downloads"));
        std::env::set_var("LUNA_KINDS", &root);
        std::env::set_var("LUNA_DOWNLOADS", &downloads);
        let path = downloads.join("notes.lunawidget");
        std::fs::write(&path, package("notes", 1, &[])).unwrap();
        let first = super::downloads().remove(0);
        install(&path, &first.fingerprint, std::iter::empty()).unwrap();
        std::fs::write(&path, package("notes", 2, &[])).unwrap();
        let selected = super::downloads().remove(0);

        for replacement in [
            package("other", 2, &[]),
            package("notes", 3, &[]),
            package("notes", 2, &[("view.html", "<p>different, same version</p>")]),
            "incomplete".into(),
        ] {
            std::fs::write(&path, &replacement).unwrap();
            assert_eq!(install(&path, &selected.fingerprint, std::iter::empty()).unwrap_err(), DOWNLOAD_CHANGED);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), replacement);
            assert_eq!(installed_version("notes"), Some(1));
            assert!(kinds::find("other").is_none());
        }
        std::fs::remove_file(&path).unwrap();
        assert_eq!(install(&path, &selected.fingerprint, std::iter::empty()).unwrap_err(), DOWNLOAD_CHANGED);
        std::fs::write(&path, package("notes", 2, &[("view.html", "<p>different, same version</p>")])).unwrap();
        let refreshed = super::downloads().remove(0);
        install(&path, &refreshed.fingerprint, std::iter::empty()).unwrap();
        assert_eq!(installed_version("notes"), Some(2));
        assert!(!path.exists());

        std::env::remove_var("LUNA_KINDS");
        std::env::remove_var("LUNA_DOWNLOADS");
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(downloads);
    }

    #[test]
    fn refuses_downloads_that_could_leave_their_folder_or_are_not_widgets() {
        let _env = crate::tests::env_lock();
        let downloads = temp("refuse");
        std::env::set_var("LUNA_DOWNLOADS", &downloads);
        let bad = [
            package("ok", 1, &[("../escape.js", "x")]),
            package("ok", 1, &[("sub/../../escape.js", "x")]),
            package("ok", 1, &[(".hidden", "x")]),
            package("ok", 1, &[("C:/abs.js", "x")]),
            package("Not-An-Id", 1, &[]),
            package("ok", 1, &[]).replace("\"luna\":1", "\"luna\":2"),
            package("ok", 1, &[]).replace("view.html", "page.html"),
        ];
        for (i, text) in bad.iter().enumerate() {
            let path = downloads.join(format!("bad{i}.lunawidget"));
            std::fs::write(&path, text).unwrap();
            assert!(unpack(&path).is_none(), "case {i} should be refused");
        }
        assert!(super::downloads().is_empty());
        assert!(!is_download(&std::env::temp_dir().join("bad0.lunawidget")));
        assert!(is_download(&downloads.join("bad0.lunawidget")));
        std::env::remove_var("LUNA_DOWNLOADS");
        let _ = std::fs::remove_dir_all(downloads);
    }
}
