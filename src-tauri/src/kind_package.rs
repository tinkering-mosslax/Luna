//! Widget downloads: one `.lunawidget` file per widget.
//!
//! A `.lunawidget` is JSON: `{ "luna": 1, "id": "todo", "files": { "kind.json": "<base64>",
//! "view.html": "<base64>", ... } }`. `luna` is the format's version, the key Luna looks for;
//! `id` is the widget's folder name; `files` are the widget folder's files, by path.
//!
//! The picker checks a single file before installation. Settings checks Downloads for
//! newer versions while a widget's details are visible. Reading a package never runs it;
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
pub(crate) const MAX_BYTES: u64 = 4 * 1024 * 1024;
pub(crate) const MAX_FILES: usize = 64;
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
    /// Its `icon.png`, if provided by the package.
    pub icon: Option<Vec<u8>>,
    /// It brings animations of its own (`animations/*.png`).
    pub animations: bool,
}

/// Where downloads land: Windows' Downloads folder, wherever you've moved it.
pub(crate) fn downloads_dir() -> Option<PathBuf> {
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
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let package: Package = serde_json::from_slice(&bytes).ok()?;
    if package.luna != FORMAT || !kinds::valid_id(&package.id) || private_revision(&package.id)
        || package.files.len() > MAX_FILES {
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

/// The widget files in Downloads as the folder lists them (path, when saved, size), without
/// opening any: while this is the same, so is what they hold (installing checks the bytes).
pub(crate) fn downloads_stamp() -> Vec<(PathBuf, Option<std::time::SystemTime>, u64)> {
    let mut files: Vec<_> = downloads_dir().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION)))
        .filter_map(|e| e.metadata().ok().map(|m| (e.path(), m.modified().ok(), m.len())))
        .collect();
    files.sort();
    files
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

fn to_download(path: PathBuf, widget: Unpacked) -> Download {
    let icon = widget.files.iter().find(|(n, _)| n == "icon.png").map(|(_, b)| b.clone());
    let animations = widget.files.iter().any(|(n, _)| n.starts_with("animations/") && n.ends_with(".png"));
    Download { path, fingerprint: widget.fingerprint, kind: widget.kind, version: widget.version, icon, animations }
}

/// What the selected widget file contains, without installing it. Only files
/// Luna can actually install are eligible for the confirmation step. The shared
/// installer also uses this on non-Windows targets to identify the previous widget.
pub(crate) fn download_at(path: PathBuf) -> Option<Download> {
    if !is_download(&path) { return None; }
    let widget = unpack(&path)?;
    Some(to_download(path, widget))
}

/// The widget downloads to show: the newest of each widget only (a browser's second copy,
/// `todo (1).lunawidget`, counts once).
pub fn downloads() -> Vec<Download> {
    let mut newest: BTreeMap<String, (u32, std::time::SystemTime, Download)> = BTreeMap::new();
    for (path, when, widget) in scan() {
        let later = newest.get(&widget.kind.id).is_none_or(|(v, t, _)| (widget.version, when) > (*v, *t));
        if later {
            let download = to_download(path, widget);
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
    // Enforce compatibility again at installation, not just at confirmation.
    if let Some(why) = kinds::needs_newer_message(&widget.kind) {
        return Err(why);
    }
    let id = widget.kind.id.clone();
    if installed_version(&id).is_some_and(|v| v > widget.version) {
        return Err("A newer copy of this widget is already installed.".into());
    }
    let kind = install_files(&id, &widget.files, kept)?;
    // one copy remains, Luna's: this widget's downloads (copies included) go to the bin
    for (download, _, other) in scan() {
        if other.kind.id == id && other.version <= widget.version
            && (download != path || other.fingerprint == expected) {
            let _ = crate::util::to_recycle_bin(&download);
        }
    }
    Ok(kind)
}

/// Reserved for immutable code revisions referenced by config, never a download ID.
pub(crate) fn private_revision(id: &str) -> bool {
    id.starts_with("lr-") && id.len() == 35 && id[3..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Stage a complete new revision without replacing either old code or saved files.
pub(crate) fn stage_revision(id: &str, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    if !private_revision(id) || kinds::dir().join(id).symlink_metadata().is_ok() {
        return Err("Invalid or already staged widget revision.".into());
    }
    install_files(id, files, std::iter::empty()).map(|_| ())
}

/// Write a widget's checked files as its installed folder `id`, replacing any older copy
/// atomically: a failed write leaves the old one in place. Bubbles' saved files inside the
/// old folder (`kept`) are carried forward. Used by downloads and by Customize drafts.
pub(crate) fn install_files<'a>(id: &str, files: &[(String, Vec<u8>)], kept: impl Iterator<Item = &'a str>) -> Result<Kind, String> {
    if !kinds::valid_id(id) || files.iter().any(|(name, _)| !kinds::safe_relative(name)) {
        return Err("That widget can't be installed.".into());
    }
    let root = kinds::dir();
    let target = root.join(id);
    let staging = root.join(format!(".install-{id}"));
    let previous = root.join(format!(".previous-{id}"));
    // Never dispose of a backup left by an interrupted replacement.
    if previous.symlink_metadata().is_ok() {
        return Err("An earlier widget update left a backup. Luna won't replace it.".into());
    }
    let saved = saved_files(&target, kept)?;
    if staging.symlink_metadata().is_ok() {
        std::fs::remove_dir_all(&staging).map_err(|e| format!("Couldn't prepare the widget update: {e}"))?;
    }
    std::fs::create_dir_all(&root).and_then(|_| std::fs::create_dir(&staging))
        .map_err(|e| format!("Couldn't prepare the widget update: {e}"))?;
    let write = || -> std::io::Result<()> {
        use std::io::Write;
        for (name, bytes) in files {
            let file = staging.join(name);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = std::fs::File::create_new(file)?;
            out.write_all(bytes)?;
            if private_revision(id) { out.sync_all()?; }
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
    if private_revision(id) && had_previous {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("A widget revision already exists; Luna won't overwrite it.".into());
    }
    let backup = if had_previous { move_folder(&target, &previous) } else { Ok(()) };
    if let Err(e) = backup {
        // Something keeps the folder from moving. Its files can still be replaced.
        let replaced = if in_use(&e) { replace_inside(&target, &staging, &previous) } else { Err(e) };
        let _ = std::fs::remove_dir_all(&staging);
        return match replaced {
            Ok(()) => kinds::find(id).ok_or_else(|| "It was installed but can't be opened.".into()),
            Err(_) if previous.exists() => Err(format!("Couldn't finish the update. The original is backed up in .previous-{id}.")),
            Err(e) if in_use(&e) => Err("Another program has its files open. Close it and try again.".into()),
            Err(e) => Err(format!("Couldn't replace the installed copy: {e}")),
        };
    }
    if let Err(e) = move_folder(&staging, &target) {
        let restore = if had_previous { std::fs::rename(&previous, &target) } else { Ok(()) };
        let _ = std::fs::remove_dir_all(&staging);
        if restore.is_err() {
            return Err(format!("Couldn't finish the update. The original is backed up in .previous-{id}."));
        }
        return Err(format!("Couldn't install it: {e}"));
    }
    let _ = std::fs::remove_dir_all(&previous);
    kinds::find(id).ok_or_else(|| "It was installed but can't be opened.".into())
}

/// Windows won't move a folder while anything in it is open.
fn in_use(e: &std::io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32))
}

/// Move a folder, waiting a moment for whatever is just reading from it (its page, a virus
/// scanner) to finish.
fn move_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    for _ in 0..6 {
        match std::fs::rename(from, to) {
            Err(e) if in_use(&e) => std::thread::sleep(std::time::Duration::from_millis(60)),
            done => return done,
        }
    }
    std::fs::rename(from, to)
}

/// Every file under a folder, by its path inside it.
fn files_in(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let (mut files, mut folders) = (vec![], vec![PathBuf::new()]);
    while let Some(inside) = folders.pop() {
        for entry in std::fs::read_dir(folder.join(&inside))? {
            let entry = entry?;
            let name = inside.join(entry.file_name());
            if entry.file_type()?.is_dir() { folders.push(name) } else { files.push(name) }
        }
    }
    Ok(files)
}

/// Make `target` hold exactly the files in `from`, without moving it: each is replaced whole.
/// One already the same is left alone.
fn mirror(from: &Path, target: &Path) -> std::io::Result<()> {
    let new = files_in(from)?;
    // (kind.json last: until then it's still the old version)
    let (manifest, rest): (Vec<_>, Vec<_>) = new.iter().partition(|f| f.as_path() == Path::new("kind.json"));
    for name in rest.into_iter().chain(manifest) {
        let (bytes, file) = (std::fs::read(from.join(name))?, target.join(name));
        if std::fs::read(&file).is_ok_and(|old| old == bytes) { continue; }
        if let Some(parent) = file.parent() { std::fs::create_dir_all(parent)?; }
        crate::util::write_atomic(&file, &bytes)?;
    }
    for old in files_in(target)?.iter().filter(|f| !new.contains(f)) {
        std::fs::remove_file(target.join(old))?;
    }
    Ok(())
}

/// Update a widget whose folder can't be moved. If a file can't be replaced, everything goes
/// back as it was; the backup in `previous` stays only if that fails too.
fn replace_inside(target: &Path, staging: &Path, previous: &Path) -> std::io::Result<()> {
    let copied = files_in(target).and_then(|files| files.iter().try_for_each(|name| {
        let to = previous.join(name);
        if let Some(parent) = to.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::copy(target.join(name), to).map(|_| ())
    }));
    if let Err(e) = copied {
        let _ = std::fs::remove_dir_all(previous); // (nothing was changed yet)
        return Err(e);
    }
    let done = mirror(staging, target);
    if done.is_ok() || mirror(previous, target).is_ok() {
        let _ = std::fs::remove_dir_all(previous);
    } else {
        crate::util::log("A widget update stopped halfway; its backup is kept");
    }
    done
}

/// Only existing bubble files inside this widget need to be carried into staging.
fn saved_files<'a>(target: &Path, kept: impl Iterator<Item = &'a str>) -> Result<BTreeMap<PathBuf, PathBuf>, String> {
    let mut saved = BTreeMap::new();
    if !target.exists() {
        return Ok(saved);
    }
    let base = target.canonicalize().map_err(|e| e.to_string())?;
    // A website bubble's target is its address, not a file. Windows can't even look one up.
    let is_site = |t: &str| ["http://", "https://"].iter().any(|s| t.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)));
    for path in kept.filter(|t| !is_site(t)).map(Path::new) {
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
    fn updating_skips_a_website_address_but_still_carries_saved_files() {
        let root = temp("site-target");
        let target = root.join("notes");
        std::fs::create_dir_all(&target).unwrap();
        let saved = target.join("mine.md");
        std::fs::write(&saved, "mine").unwrap();
        // Only Windows rejects a URL as a file name (elsewhere it's just not found), so this
        // part proves the fix when the tests run on Windows.
        let kept = ["https://music.example.test/", "HTTP://music.example.test/", saved.to_str().unwrap()];
        let found = saved_files(&target, kept.into_iter()).unwrap();
        assert_eq!(found.keys().collect::<Vec<_>>(), [Path::new("mine.md")]);
        // An unreadable real path still stops the update rather than risking its contents.
        let unreadable = target.join("a".repeat(300));
        assert!(saved_files(&target, [unreadable.to_str().unwrap()].into_iter()).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn picking_a_file_inspects_only_that_download_and_does_not_install_it() {
        let _env = crate::tests::env_lock();
        let (root, downloads, outside) = (temp("picker-kinds"), temp("picker-downloads"), temp("picker-outside"));
        std::env::set_var("LUNA_KINDS", &root);
        std::env::set_var("LUNA_DOWNLOADS", &downloads);
        let selected = downloads.join("selected.lunawidget");
        let newer = downloads.join("newer.lunawidget");
        let unrelated = outside.join("elsewhere.lunawidget");
        let nested = downloads.join("nested");
        std::fs::create_dir(&nested).unwrap();
        for (path, version) in [(&selected, 1), (&newer, 2), (&unrelated, 1)] {
            std::fs::write(path, package("notes", version, &[])).unwrap();
        }
        let nested = nested.join("also-notes.lunawidget");
        std::fs::write(&nested, package("notes", 3, &[])).unwrap();
        let picked = download_at(selected.clone()).unwrap();
        assert_eq!((picked.path, picked.version), (selected.clone(), 1));
        assert!(!picked.fingerprint.is_empty());
        assert!(download_at(unrelated.clone()).is_none());
        assert!(download_at(nested).is_none());
        #[cfg(unix)]
        {
            let link = downloads.join("linked.lunawidget");
            std::os::unix::fs::symlink(unrelated, &link).unwrap();
            assert!(download_at(link).is_none());
        }
        assert!(!root.join("notes").exists());
        assert!(selected.is_file() && newer.is_file());
        std::env::remove_var("LUNA_KINDS");
        std::env::remove_var("LUNA_DOWNLOADS");
        for path in [root, downloads, outside] { std::fs::remove_dir_all(path).unwrap(); }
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
    fn the_downloads_stamp_changes_with_the_widget_files_only() {
        let _env = crate::tests::isolate_config();
        let dir = temp("stamp");
        std::fs::create_dir_all(&dir).unwrap();
        let before = std::env::var_os("LUNA_DOWNLOADS");
        std::env::set_var("LUNA_DOWNLOADS", &dir);
        assert!(downloads_stamp().is_empty());
        std::fs::write(dir.join("todo.lunawidget"), "one").unwrap();
        let first = downloads_stamp();
        assert_eq!((first.len(), &downloads_stamp()), (1, &first), "nothing changed");
        std::fs::write(dir.join("photo.png"), "x").unwrap();
        assert_eq!(downloads_stamp(), first, "other files don't count");
        std::fs::write(dir.join("todo.lunawidget"), "another").unwrap();
        assert_ne!(downloads_stamp(), first);
        std::fs::remove_file(dir.join("todo.lunawidget")).unwrap();
        assert!(downloads_stamp().is_empty());
        if let Some(v) = before { std::env::set_var("LUNA_DOWNLOADS", v); } else { std::env::remove_var("LUNA_DOWNLOADS"); }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_widget_whose_folder_cant_move_is_updated_inside_it_or_left_as_it_was() {
        let _env = crate::tests::isolate_config();
        let top = temp("inside");
        let (target, staging, previous) = (top.join("todo"), top.join(".install-todo"), top.join(".previous-todo"));
        let fill = |dir: &Path, files: &[(&str, &str)]| for (name, text) in files {
            let f = dir.join(name);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, text).unwrap();
        };
        let all = |dir: &Path| {
            let mut v: Vec<_> = files_in(dir).unwrap().iter().map(|f| (f.to_string_lossy().replace('\\', "/"), std::fs::read_to_string(dir.join(f)).unwrap())).collect();
            v.sort();
            v
        };
        let old = [("kind.json", "1"), ("view.html", "old"), ("gone.js", "x"), ("art/a.png", "same")];
        fill(&target, &old);
        fill(&staging, &[("kind.json", "2"), ("view.html", "new"), ("due.js", "y"), ("art/a.png", "same")]);
        replace_inside(&target, &staging, &previous).unwrap();
        assert_eq!(all(&target), all(&staging));
        assert!(!previous.exists());
        // a file that can't be replaced (a folder is in its way): all as it was
        let _ = std::fs::remove_dir_all(&target);
        fill(&target, &old);
        std::fs::create_dir_all(target.join("due.js")).unwrap();
        fill(&target, &[("due.js/x", "in the way")]);
        let before = all(&target);
        assert!(replace_inside(&target, &staging, &previous).is_err());
        assert_eq!(all(&target), before);
        assert!(!previous.exists());
        let _ = std::fs::remove_dir_all(top);
    }

    /// The folder held open as Luna's agent guard holds folders: Windows won't move it.
    #[cfg(windows)]
    #[test]
    fn an_update_goes_in_while_something_holds_the_widgets_folder() {
        use std::os::windows::fs::OpenOptionsExt;
        let _env = crate::tests::isolate_config();
        let top = temp("held");
        let before = std::env::var_os("LUNA_KINDS");
        std::env::set_var("LUNA_KINDS", &top);
        let files = |version: u32, extra: &str| vec![("kind.json".to_string(), format!(r#"{{"name":"To-do","file":"T.md","version":{version}}}"#).into_bytes()),
            ("view.html".into(), format!("v{version}").into_bytes()), (extra.into(), b"x".to_vec())];
        install_files("todo", &files(15, "old.js"), std::iter::empty()).unwrap();
        const LIST: u32 = 1;
        const SHARE_READ_WRITE: u32 = 3;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let held = std::fs::OpenOptions::new().access_mode(LIST).share_mode(SHARE_READ_WRITE).custom_flags(BACKUP_SEMANTICS).open(top.join("todo")).unwrap();
        assert!(std::fs::rename(top.join("todo"), top.join("moved")).is_err_and(|e| in_use(&e)), "it can't be moved");
        install_files("todo", &files(16, "due.js"), std::iter::empty()).unwrap();
        assert_eq!(installed_version("todo"), Some(16));
        assert_eq!(std::fs::read_to_string(top.join("todo/view.html")).unwrap(), "v16");
        assert!(top.join("todo/due.js").exists() && !top.join("todo/old.js").exists());
        assert_eq!(std::fs::read_dir(&top).unwrap().count(), 1, "nothing left behind");
        drop(held);
        // and once it's let go, the ordinary way
        install_files("todo", &files(17, "due.js"), std::iter::empty()).unwrap();
        assert_eq!(installed_version("todo"), Some(17));
        if let Some(v) = before { std::env::set_var("LUNA_KINDS", v); } else { std::env::remove_var("LUNA_KINDS"); }
        let _ = std::fs::remove_dir_all(top);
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
