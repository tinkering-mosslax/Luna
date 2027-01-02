//! Opt-in local development runner. It deliberately uses trusted Pi-style WSL
//! permissions, not a sandbox. Never accept paths, commands or arguments from Chat.

use crate::agent::BuildStep;
use crate::luna_build_approval::PendingBuild;
use crate::luna_build_result::{Finished, LastBuild};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, FILE_ATTRIBUTE_REPARSE_POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_TASKMODAL, MB_YESNO};

const RECIPE: &str = include_str!("luna_local_build.sh");
// Also bump this when changing native launcher behavior or the approved build scope.
const RECIPE_ID: &str = "luna/public-workspace-windows-offline-wsl/2";
const LIMIT: usize = 64 * 1024 * 1024;
const NO_WINDOW: u32 = 0x0800_0000;
const WSL_DISTRO: &str = "Ubuntu-24.04";
const STORAGE_FORMAT: &str = "storage-retry-v1";
const STORAGE_WAITING: &str = "waiting-for-storage";
const ROOT_INPUTS: &[&str] = &[".gitattributes", ".gitignore", ".github", "AGENTS.md", "CHANGELOG.md", "README.md", "docs", "packaging", "src-tauri", "tests", "tools", "ui"];

use crate::luna_build_scope::{ordinary_absolute, same_path, Workspace};

fn workspace_for_chat(selected: &str) -> Option<Workspace> {
    let path = Path::new(selected);
    if let Some(workspace) = Workspace::open(path) { return Some(workspace); }
    if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("source")) {
        let workspace = Workspace::open(path.parent()?)?;
        if is_home_chat(&workspace, selected) { return Some(workspace); }
    }
    let base = path.parent()?.parent()?.parent()?;
    let workspace = Workspace::open(base)?;
    workspace.targets().iter().any(|root| same_path(root, path)).then_some(workspace)
}

/// Only one opted-in workspace, independent of the current Chat selection.
fn workspace() -> Option<Workspace> {
    let file = grant_path().ok()?;
    let text = crate::luna_build_scope::read_plain(&file)?;
    let (key, root) = text.split_once('\n')?;
    if key.len() != 64 || key != grant_key(root, RECIPE_ID, RECIPE) { return None; }
    Workspace::open(Path::new(root))
}

static GRANT_IO: Mutex<()> = Mutex::new(());

fn grant_key(root: &str, recipe_id: &str, recipe: &str) -> String {
    let mut hash = Sha256::new();
    let root = crate::util::path_key(root);
    for part in [root.as_str(), recipe_id, recipe] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    hex(&hash.finalize())
}

fn grant_path() -> Result<PathBuf, String> {
    let profile = crate::config::config_dir().ok_or("Luna has nowhere to keep project build settings.")?;
    let config = fs::canonicalize(profile).map_err(|e| format!("Couldn't locate Luna's protected profile: {e}"))?;
    // Resolve the trusted profile junction, not any build source directories.
    directory(&config)?;
    Ok(config.join("automatic-build-workspace-v1.grant"))
}

pub(crate) fn automatic_enabled() -> bool {
    let Ok(_lock) = GRANT_IO.lock() else { return false; };
    workspace().is_some()
}

pub(crate) fn enabled_for(selected: &str) -> bool {
    let Ok(_lock) = GRANT_IO.lock() else { return false; };
    workspace().is_some_and(|workspace| in_workspace(&workspace, selected))
}

pub(crate) fn disable_automation(selected: &str) -> Result<bool, String> {
    let _lock = GRANT_IO.lock().map_err(|_| "Project build settings are unavailable.")?;
    if !workspace().is_some_and(|workspace| in_workspace(&workspace, selected)) { return Ok(false); }
    match fs::remove_file(grant_path()?) {
        Ok(()) => { cancel_storage_recovery(); Ok(false) }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => { cancel_storage_recovery(); Ok(false) }
        Err(e) => Err(format!("Couldn't turn off automatic builds: {e}")),
    }
}

/// Save an explicit choice from visible Main Chat while the native agent launch gate is quiet.
pub(crate) fn save_automation_choice(selected: &str, chat_window: usize) -> Result<bool, String> {
    if chat_window == 0 || unsafe { IsWindowVisible(chat_window as _) } == 0 {
        return Err("Open Main Chat to turn on automatic builds.".into());
    }
    let chosen = workspace_for_chat(selected).ok_or("Open a registered Luna project to enable automatic builds.")?;
    let root = chosen.root().to_str().ok_or("This workspace path isn't supported.")?;
    let key = grant_key(root, RECIPE_ID, RECIPE);
    if enabled_for(selected) { return Ok(true); }
    // The visible Main Chat checkbox is the only approval step. Keep it open
    // and let it show the saved state without moving focus to a native dialog.
    let _lock = GRANT_IO.lock().map_err(|_| "Project build settings are unavailable.")?;
    if workspace_for_chat(selected).as_ref() != Some(&chosen)
        || unsafe { IsWindowVisible(chat_window as _) } == 0 {
        return Err("The workspace or Chat changed before the choice could be saved.".into());
    }
    let file = grant_path()?;
    match fs::symlink_metadata(&file) {
        Ok(info) if info.is_file() => {
            check_file(&info)?;
            fs::remove_file(&file).map_err(|e| format!("Couldn't replace the previous build permission: {e}"))?;
            cancel_storage_recovery();
        }
        Ok(_) => return Err("The project build setting isn't a regular file.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Couldn't read the project build setting: {e}")),
    }
    let mut marker = crate::write_scope::new_private_build_grant(&file)
        .map_err(|e| format!("Couldn't save this project's build permission: {e}"))?;
    if let Err(e) = marker.write_all(format!("{key}\n{root}").as_bytes()).and_then(|()| marker.sync_all()) {
        drop(marker);
        let _ = fs::remove_file(&file);
        return Err(format!("Couldn't save the project build permission: {e}"));
    }
    // The private file is opened exclusively for writing. Close it before
    // rereading; the UI must only tick if the saved choice is usable.
    drop(marker);
    if workspace().as_ref() != Some(&chosen) {
        return Err("Luna couldn't read the saved automatic build setting.".into());
    }
    Ok(true)
}

/// There while an automatic build runs. Still there at startup: Luna ended during one, and the
/// build with her (see `run_review`).
fn running_mark() -> Option<PathBuf> { Some(crate::config::config_dir()?.join("automatic-build-workspace-v1.running")) }

pub(crate) fn take_interrupted() -> Option<PathBuf> {
    let mark = running_mark()?;
    let root = read_small(&mark);
    let _ = fs::remove_file(mark);
    root.map(PathBuf::from)
}

pub(crate) use crate::luna_build_watch::CodeFingerprint;
use crate::luna_build_watch::{legacy_storage_failure, stamp, BuildOffer, CodeCache};
/// The folders whose files make a new build worthwhile (Markdown in them doesn't).
const CODE_INPUTS: &[&str] = &["src-tauri", "ui", "tests", "tools", "packaging"];
static LAST_OFFER: Mutex<BTreeMap<PathBuf, BuildOffer>> = Mutex::new(BTreeMap::new());

fn read_small(path: &Path) -> Option<String> {
    let info = fs::symlink_metadata(path).ok()?;
    check_file(&info).ok()?;
    if !info.is_file() || info.len() > 8192 { return None; }
    let mut value = String::new();
    File::open(path).ok()?.take(8193).read_to_string(&mut value).ok()?;
    if value.len() > 8192 { return None; }
    let value = value.trim_end_matches(['\r', '\n']);
    (!value.is_empty() && !value.chars().any(char::is_control)).then(|| value.to_owned())
}

pub(crate) fn targets() -> Vec<PathBuf> {
    workspace().map(|workspace| workspace.targets()).unwrap_or_default()
}

pub(crate) fn is_worktree(root: &Path, selected: &str) -> bool { same_path(root, Path::new(selected)) }

fn is_home_chat(workspace: &Workspace, selected: &str) -> bool {
    is_worktree(workspace.root(), selected) || is_worktree(&workspace.root().join("source"), selected)
}

pub(crate) fn workspace_chat(selected: &str) -> bool {
    workspace().is_some_and(|p| is_home_chat(&p, selected))
}

fn in_workspace(workspace: &Workspace, selected: &str) -> bool {
    is_home_chat(workspace, selected) || workspace.targets().iter().any(|root| is_worktree(root, selected))
}

pub(crate) fn offer_scope(root: &Path, selected: &str) -> bool {
    is_worktree(root, selected) || workspace_chat(selected)
}

/// An update as its folder names it, which is how Chat asks for its build.
pub(crate) fn update_name(root: &Path) -> String {
    root.parent().and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The folders (path keys) whose chats an update's build may go to: see `offer_scope`.
pub(crate) fn chat_places(root: &Path) -> Vec<String> {
    let home = workspace().map(|w| [w.root().to_owned(), w.root().join("source")]);
    std::iter::once(root.to_owned()).chain(home.into_iter().flatten())
        .filter_map(|p| p.to_str().map(crate::util::path_key)).collect()
}

pub(crate) fn auto_scope(selected: &str) -> bool { workspace_for_chat(selected).is_some() }

pub(crate) fn manual_target(selected: &str, name: Option<&str>) -> Option<PathBuf> {
    let workspace = workspace()?;
    choose_manual_target(workspace.targets(), is_home_chat(&workspace, selected), selected, name)
}

fn choose_manual_target(targets: Vec<PathBuf>, home: bool, selected: &str, name: Option<&str>) -> Option<PathBuf> {
    if let Some(name) = name {
        // Match a registered folder name, never a path supplied by Chat.
        let mut matches = targets.into_iter().filter(|root| (home || is_worktree(root, selected))
            && root.parent().and_then(Path::file_name).and_then(|p| p.to_str())
                .is_some_and(|folder| folder.eq_ignore_ascii_case(name)));
        let first = matches.next()?;
        return matches.next().is_none().then_some(first);
    }
    if home && targets.len() == 1 { return targets.into_iter().next(); }
    targets.into_iter().find(|root| is_worktree(root, selected))
}

#[test]
fn a_named_manual_build_selects_only_a_registered_update_in_scope() {
    let tasks = PathBuf::from("F:/Luna/Development Files/Google Tasks/worktree");
    let other = PathBuf::from("F:/Luna/Development Files/Other/worktree");
    let choose = |home, selected, name| choose_manual_target(vec![tasks.clone(), other.clone()], home, selected, name);
    assert_eq!(choose(true, "F:/Luna", Some("Google Tasks")), Some(tasks.clone()));
    assert_eq!(choose(true, "F:/Luna", None), None);
    assert_eq!(choose(true, "F:/Luna", Some("Missing")), None);
    assert_eq!(choose(false, "F:/unrelated", Some("Google Tasks")), None);
    assert_eq!(choose(false, "F:/Luna/Development Files/Google Tasks/worktree", Some("Other")), None);
    assert_eq!(choose(false, "F:/Luna/Development Files/Google Tasks/worktree", None), Some(tasks));
}

/// A root is already checked by enumeration; the build also rechecks it on launch.
pub(crate) fn live_code(root: &Path, cache: &mut CodeCache) -> Option<CodeFingerprint> {
    let files = CODE_INPUTS.iter()
        .try_fold(0u64, |sum, folder| stamp(root, Path::new(folder), &excluded).map(|one| sum.wrapping_add(one))).ok();
    cache.read(files, || {
        directory(root).ok()?;
        Some(Snapshot::read(root, false).ok()?.code_fingerprint())
    })
}

pub(crate) fn already_offered(root: &Path, code: CodeFingerprint) -> bool {
    LAST_OFFER.lock().is_ok_and(|last| last.get(root).is_some_and(|offer| offer.code == code && !offer.ready(free_bytes)))
}

pub(crate) fn storage_recovered(root: &Path) -> bool {
    // A newly edited worktree should build its current code, not the failed review copy.
    LAST_OFFER.lock().is_ok_and(|last| last.get(root).is_some_and(|offer| offer.ready(free_bytes)))
}

pub(crate) fn cancel_storage_recovery() {
    if let Ok(mut last) = LAST_OFFER.lock() {
        for offer in last.values_mut() { offer.cancel_recovery(); }
    }
}

// Query the Windows volumes, not free blocks inside the dynamically growing Linux disk.
// Resolve only the existing local distro registration, never a path supplied by build output.
fn wsl_disk_folder() -> Option<PathBuf> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let distros = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Lxss").ok()?;
    for entry in distros.enum_keys().flatten() {
        let Ok(distro) = distros.open_subkey(entry) else { continue; };
        if distro.get_value::<String, _>("DistributionName").is_ok_and(|name| name == WSL_DISTRO) {
            return distro.get_value::<String, _>("BasePath").ok().map(PathBuf::from);
        }
    }
    None
}

fn free_bytes(path: &Path) -> Option<u64> {
    use std::path::{Component, Prefix};
    if !path.is_absolute() || !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))) {
        return None;
    }
    let dir: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut bytes = 0;
    let ok = unsafe { GetDiskFreeSpaceExW(dir.as_ptr(), &mut bytes, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(bytes)
}

fn job_time(name: &str) -> Option<u64> {
    let (time, rest) = name.strip_prefix("chat-build-")?.split_once('-')?;
    let (pid, id) = rest.split_once('-')?;
    pid.parse::<u32>().ok()?;
    id.parse::<u64>().ok()?;
    time.parse().ok()
}

fn latest_job(verification: &Path) -> Option<(u64, PathBuf)> {
    directory(verification).ok()?;
    fs::read_dir(verification).ok()?.filter_map(|entry| {
        let entry = entry.ok()?;
        let time = job_time(entry.file_name().to_str()?)?;
        Some((time, entry.path()))
    }).max()
}

fn log_reports_storage_failure(path: &Path) -> bool {
    let result = (|| -> Option<bool> {
        let meta = fs::symlink_metadata(path).ok()?;
        check_file(&meta).ok()?;
        if !meta.is_file() { return None; }
        let mut log = File::open(path).ok()?;
        let bound = 128 * 1024;
        log.seek(SeekFrom::Start(meta.len().saturating_sub(bound))).ok()?;
        let mut text = Vec::new();
        log.take(bound).read_to_end(&mut text).ok()?;
        Some(legacy_storage_failure(&String::from_utf8_lossy(&text)))
    })();
    result.unwrap_or(false)
}

/// A job record can wake an already opted-in worktree, never authorize one or supply
/// the source to run. Only consider the latest job, not older failures behind it.
fn recoverable_job(verification: &Path, grant_since: SystemTime, now: SystemTime) -> Option<PathBuf> {
    let (at, job) = latest_job(verification)?;
    directory(&job).ok()?;
    let started = UNIX_EPOCH.checked_add(Duration::from_millis(at))?;
    let age = now.duration_since(started).ok()?;
    if started < grant_since || fs::symlink_metadata(job.join("preview")).is_ok() { return None; }
    let has_format = fs::symlink_metadata(job.join(STORAGE_FORMAT)).is_ok();
    let waiting = if has_format {
        read_small(&job.join(STORAGE_WAITING)).as_deref() == Some("1")
    } else {
        age <= Duration::from_secs(7 * 24 * 60 * 60)
            && matches!(read_small(&job.join("phase.txt")).as_deref(), Some("clippy" | "tests" | "build"))
            && log_reports_storage_failure(&job.join("build.log"))
    };
    waiting.then_some(job)
}

pub(crate) fn restore_storage_retry(root: &Path) {
    let probe = || {
        let verification = root.parent()?.join("verification");
        let grant_since = fs::metadata(grant_path().ok()?).ok()?.modified().ok()?;
        let job = recoverable_job(&verification, grant_since, SystemTime::now())?;
        let code = Snapshot::read(&job.join("source"), true).ok()?.code_fingerprint();
        Some(BuildOffer::restore(code, vec![verification, wsl_disk_folder()?]))
    };
    if let Some(pending) = probe() {
        if let Ok(mut last) = LAST_OFFER.lock() { last.entry(root.to_owned()).or_insert(pending); }
    }
}

fn wait_for_storage(root: &Path, code: CodeFingerprint, output: &Path) -> bool {
    let Ok(_permit) = GRANT_IO.lock() else { return false; };
    if workspace().is_none_or(|workspace| !workspace.targets().iter().any(|target| target.as_path() == root)) { return false; }
    let Ok(mut last) = LAST_OFFER.lock() else { return false; };
    let Some(offer) = last.get_mut(root).filter(|offer| offer.code == code) else { return false; };
    let paths = std::iter::once(output.to_owned()).chain(wsl_disk_folder()).collect();
    offer.wait_for_space(paths, free_bytes)
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) const CHAT_PAUSED: &str = "Luna is reviewing or building an update. Chat replies resume when it finishes.";
pub(crate) fn active() -> bool { ACTIVE.load(Ordering::Acquire) }

pub(crate) struct ActiveBuild(());
impl ActiveBuild {
    pub(crate) fn begin() -> Result<Self, String> {
        ACTIVE.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self(())).map_err(|_| CHAT_PAUSED.into())
    }
}
impl Drop for ActiveBuild {
    fn drop(&mut self) { ACTIVE.store(false, Ordering::Release); }
}

struct Snapshot {
    entries: Vec<(PathBuf, Vec<u8>)>,
    directories: Vec<PathBuf>,
}

impl Snapshot {
    fn read(root: &Path, staged: bool) -> Result<Self, String> {
        // Fixed local Luna layout, including untracked files in reviewed source folders.
        // Do not run Git, honor repository filters, or copy build caches.
        if staged {
            directory(root)?;
            for entry in fs::read_dir(root).map_err(display_error)? {
                let entry = entry.map_err(display_error)?;
                if !entry.file_name().to_str().is_some_and(|name| ROOT_INPUTS.contains(&name)) {
                    return Err("An unexpected file appeared in the staged source.".into());
                }
            }
        }
        let mut value = Self { entries: Vec::new(), directories: Vec::new() };
        let mut budget = LIMIT;
        for name in ROOT_INPUTS {
            value.collect(root, Path::new(name), &mut budget, 0, staged)?;
        }
        value.entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        value.directories.sort_unstable();
        Ok(value)
    }

    fn bundle(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(self.directories.len() as u64).to_le_bytes());
        for path in &self.directories {
            let name = path.to_str().expect("validated relative UTF-8 path");
            out.extend_from_slice(&(name.len() as u64).to_le_bytes());
            out.extend_from_slice(name.as_bytes());
        }
        for (path, bytes) in &self.entries {
            let name = path.to_str().expect("validated relative UTF-8 path");
            out.extend_from_slice(&(name.len() as u64).to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        out
    }

    fn code_fingerprint(&self) -> CodeFingerprint {
        let mut hash = Sha256::new();
        for (path, bytes) in &self.entries {
            if !CODE_INPUTS.iter().any(|part| path.starts_with(Path::new(part)))
                || path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("md")) { continue; }
            let name = path.to_str().expect("validated relative UTF-8 path");
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name.as_bytes());
            hash.update((bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        }
        let mut digest = [0; 32];
        digest.copy_from_slice(&hash.finalize());
        digest
    }

    fn stage(&self, directory: &Path) -> Result<(), String> {
        fs::create_dir(directory).map_err(display_error)?;
        for relative in &self.directories {
            fs::create_dir_all(directory.join(relative)).map_err(display_error)?;
        }
        for (relative, bytes) in &self.entries {
            let path = directory.join(relative);
            fs::create_dir_all(path.parent().ok_or("Missing snapshot parent.")?).map_err(display_error)?;
            fs::OpenOptions::new().create_new(true).write(true).open(path).and_then(|mut f| f.write_all(bytes)).map_err(display_error)?;
        }
        Ok(())
    }
}

fn display_error(e: std::io::Error) -> String { e.to_string() }
fn check_file(meta: &fs::Metadata) -> Result<(), String> {
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err("The local build path contains a redirected file or folder.".into());
    }
    Ok(())
}
fn excluded(path: &Path) -> bool {
    // Browser tests create ignored `__*.html` pages beside `ui/chat.html` so
    // their relative assets work. The stamp scan and source copy share this
    // rule so neither a watcher scan nor a build sees these scratch pages.
    let test_page = path.parent() == Some(Path::new("ui"))
        && path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.starts_with("__"))
        && path.extension().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("html"));
    test_page || ["src-tauri/target", "src-tauri/gen", "tests/ui/out", "tests/ui/node_modules"].iter().any(|s| path == Path::new(s))
        || path.components().any(|c| c.as_os_str().to_str().is_some_and(|s| s.eq_ignore_ascii_case(".git")))
}
impl Snapshot {
    fn collect(&mut self, root: &Path, relative: &Path, budget: &mut usize, depth: u8, staged: bool) -> Result<(), String> {
        if excluded(relative) {
            return if staged { Err("An unexpected cache, test page or metadata path appeared in the staged source.".into()) } else { Ok(()) };
        }
        let name = relative.to_str().ok_or("A build input has an unsupported filename.")?;
        if depth > 24 || name.chars().any(char::is_control) || self.entries.len() + self.directories.len() >= 10_000 {
            return Err("A build input path or the number of files exceeds the review limit.".into());
        }
        let path = root.join(relative);
        let meta = fs::symlink_metadata(&path).map_err(display_error)?;
        check_file(&meta)?;
        if meta.is_dir() {
            self.directories.push(relative.to_owned());
            for entry in fs::read_dir(&path).map_err(display_error)? {
                let entry = entry.map_err(display_error)?;
                self.collect(root, &relative.join(entry.file_name()), budget, depth + 1, staged)?;
            }
        } else if meta.is_file() {
            let mut bytes = Vec::new();
            File::open(&path).map_err(display_error)?.take(*budget as u64 + 1).read_to_end(&mut bytes).map_err(display_error)?;
            *budget = budget.checked_sub(bytes.len()).ok_or("The source snapshot exceeds 64 MiB.")?;
            self.entries.push((relative.to_owned(), bytes));
        } else { return Err("The source snapshot contains an unsupported file type.".into()); }
        Ok(())
    }
}

fn directory(path: &Path) -> Result<(), String> {
    for part in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        let meta = fs::symlink_metadata(part).map_err(display_error)?;
        check_file(&meta)?;
        if !meta.is_dir() { return Err("The build path must be a directory.".into()); }
    }
    Ok(())
}

fn wide(s: &str) -> Vec<u16> { std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect() }
fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }

/// The stage the recipe last named, and how many of the four are done before it.
fn phase(path: &Path) -> Option<(&'static str, u8)> {
    let mut marker = String::new();
    File::open(path).ok()?.take(32).read_to_string(&mut marker).ok()?;
    match marker.trim() {
        "cache" => Some(("Waiting for the build cache", 0)),
        "clippy" => Some(("Checking the Windows code", 0)),
        "tests" => Some(("Running Rust tests", 1)),
        "build" => Some(("Building the Windows app", 2)),
        "package" => Some(("Packaging the preview", 3)),
        _ => None,
    }
}

pub(crate) fn run(root: &Path, auto: Option<CodeFingerprint>, mut on_step: impl FnMut(BuildStep)) -> Result<Finished, String> {
    run_review(root, auto, &mut on_step, true)
}

fn run_review(root: &Path, auto: Option<CodeFingerprint>, on_step: &mut dyn FnMut(BuildStep), refresh: bool) -> Result<Finished, String> {
    if !targets().iter().any(|target| target.as_path() == root) {
        return Err("This is no longer a registered Luna update worktree. No build started.".into());
    }
    let unattended = automatic_enabled();
    if auto.is_some_and(|code| already_offered(root, code)) {
        return Ok("This code was already offered for a build. Nothing ran.".into());
    }
    if auto.is_some() && !unattended {
        return Ok("Automatic builds are off for this project. Nothing ran.".into());
    }
    if auto.is_some() {
        // The approved runner took the offer. Even an error before staging must not
        // make the watcher keep reopening the same recovery attempt.
        if let Some(offer) = LAST_OFFER.lock().map_err(|_| "Couldn't track this build. No build started.")?.get_mut(root) {
            if offer.ready(free_bytes) { offer.cancel_recovery(); }
        }
    }
    let update = root.parent().ok_or("The configured worktree has no update folder.")?;
    let verification = update.join("verification");
    match fs::create_dir(&verification) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(display_error(e)),
    }
    directory(&verification)?;
    let windows = PathBuf::from(std::env::var_os("SystemRoot").ok_or("The Windows system folder is unavailable.")?).join("System32");
    if !windows.is_absolute() { return Err("The Windows system folder is unavailable.".into()); }
    let wsl = windows.join("wsl.exe");
    if !wsl.is_file() { return Err("Windows could not find the existing WSL launcher.".into()); }

    let snapshot = Snapshot::read(root, false).map_err(|e| format!("Couldn't capture the local Luna source: {e}"))?;
    let code = snapshot.code_fingerprint();
    if auto.is_some_and(|expected| expected != code) {
        return Ok("Source changed before the build review could open. No build started.".into());
    }
    let pending = PendingBuild::new(snapshot.bundle()).ok_or("Couldn't create a review for this source copy.")?;
    let review = pending.review();
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis();
    let job = verification.join(format!("chat-build-{timestamp}-{}-{}", std::process::id(), review.id));
    fs::create_dir(&job).map_err(display_error)?;
    // A newer attempt supersedes the old record, even if the retry itself fails.
    File::create(job.join(STORAGE_FORMAT)).map_err(display_error)?;
    let source = job.join("source");
    snapshot.stage(&source)?;
    let manifest = job.join("review.txt");
    let digest = hex(&review.digest);
    let mut review_file = File::create(&manifest).map_err(display_error)?;
    writeln!(review_file, "Luna local Windows build and Rust checks\r\nWorktree: {}\r\nReview copy: {}\r\nSnapshot SHA-256: {digest}\r\n\r\nOnly approve source you trust: build scripts and tests run with your normal WSL development permissions.\r\n\r\nSHA-256 and path for every source file:\r", root.display(), source.display()).map_err(display_error)?;
    for (path, bytes) in &snapshot.entries {
        writeln!(review_file, "{}  {}\r", hex(&Sha256::digest(bytes)), path.display()).map_err(display_error)?;
    }
    drop(review_file);
    let file_count = snapshot.entries.len();
    drop(snapshot);
    {
        let mut last = LAST_OFFER.lock().map_err(|_| "Couldn't track this build. No build started.")?;
        let offer = BuildOffer::attempt(code, last.get(root));
        last.insert(root.to_owned(), offer);
    }
    if !unattended {
        Command::new(windows.join("notepad.exe")).arg(&manifest).current_dir(&windows).spawn()
            .map_err(|e| format!("Couldn't open the build review. No build started: {e}"))?;
        let label = wide("Luna — approve local build?");
        let text = wide(&format!("Review the source file list in Notepad.\n\nWorktree: {}\nFiles: {}\nSnapshot: {digest}\n\nThis runs the Windows build, Windows Clippy, and Rust tests with your usual WSL permissions. Only approve code you trust. Nothing will be installed.\n\nBuild and test this copy?", root.display(), file_count));
        // The existing gate has verified that all tracked agents are gone before this prompt.
        let decision = unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), label.as_ptr(), MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_TASKMODAL | MB_SETFOREGROUND) };
        if decision != IDYES { return Ok("Build cancelled. No build or tests started.".into()); }
    }

    directory(root)?;
    directory(&verification)?;
    let current = Snapshot::read(root, false).map_err(|e| format!("Couldn't recheck the source. No build started: {e}"))?.bundle();
    let approved = pending.approve(review, &current);
    drop(current);
    let Some(approved) = approved else {
        if unattended { return Err("The source changed before the automatic build. No build started.".into()); }
        if !refresh { return Err("The source changed again after review. No build started.".into()); }
        on_step(BuildStep::before("The source changed, so Luna is opening a fresh review", "The old approval won't run anything."));
        return run_review(root, None, on_step, false);
    };
    directory(&job)?;
    let staged = Snapshot::read(&source, true).map_err(|e| format!("Couldn't recheck the review copy. No build started: {e}"))?.bundle();
    if staged != approved.into_snapshot() { return Err("The review copy changed. No build started.".into()); }
    let log = job.join("build.log");
    let output = File::create(&log).map_err(display_error)?;
    let errors = output.try_clone().map_err(display_error)?;
    // Serialize the final permission check and launch with turning the setting off.
    let permit = if unattended {
        let lock = GRANT_IO.lock().map_err(|_| "Project build settings are unavailable.")?;
        if workspace().is_none() {
            return Ok("Automatic builds were turned off. Nothing ran.".into());
        }
        Some(lock)
    } else { None };
    if !targets().iter().any(|target| target.as_path() == root) {
        return Err("This is no longer a registered Luna update worktree. No build started.".into());
    }
    let cache_key = grant_key(root.to_str().ok_or("The worktree path isn't supported.")?, RECIPE_ID, RECIPE);
    // Its input is a pipe that's never written to: it closes when Luna ends, however she ends,
    // and the recipe stops then. A build must not go on while no launch gate holds agents back.
    let mut child = Command::new(wsl).args(["-d", WSL_DISTRO, "--cd"]).arg(&source)
        .args(["--exec", "/usr/bin/env", "-u", "BASH_ENV", "-u", "ENV", "/bin/bash", "--noprofile", "--norc", "-c", RECIPE, "luna-local-build"])
        .arg(cache_key).current_dir(&windows).env_remove("WSLENV").stdin(Stdio::piped())
        .stdout(Stdio::from(output)).stderr(Stdio::from(errors)).creation_flags(NO_WINDOW).spawn()
        .map_err(|e| format!("Couldn't start the approved WSL build: {e}. Log: {}", log.display()))?;
    drop(permit);
    if let Some(mark) = running_mark().filter(|_| unattended) {
        let _ = crate::util::write_atomic(&mark, root.to_string_lossy().as_bytes());
    }
    // The cat only starts working after a real process starts, not during consent or review.
    let started = crate::util::now_ms();
    let marker = job.join("phase.txt");
    let mut stage = ("Starting WSL", 0);
    on_step(BuildStep::running(stage, started));
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("Couldn't check the approved build: {e}. Log: {}", log.display()))? {
            break status;
        }
        // (the page counts the seconds itself: it only hears about a new stage)
        if let Some(now) = phase(&marker).filter(|now| *now != stage) {
            stage = now;
            on_step(BuildStep::running(stage, started));
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    if unattended { let _ = take_interrupted(); } // it ran to its end, whatever that was
    if status.code() == Some(75) {
        return Err(format!("Another build still holds the build cache. No checks started. Log: {}", log.display()));
    }
    if !status.success() {
        let recovery = if auto.is_some() && wait_for_storage(root, code, &verification) {
            if crate::util::write_atomic(&job.join(STORAGE_WAITING), b"1").is_ok() {
                " A drive used by this build is nearly full. Luna will wait for space and try once more, even if you restart her."
            } else {
                " A drive used by this build is nearly full. While Luna stays open, she'll wait for space and try once more."
            }
        } else { "" };
        return Err(format!("It stopped at “{}” ({status}).{recovery} Log: {}", stage.0, log.display()));
    }
    let preview = job.join("preview/Luna.exe");
    if !preview.is_file() { return Err(format!("WSL reported success, but no preview appeared. Log: {}", log.display())); }
    Ok(Finished { text: format!("{}: Windows Clippy, Rust tests, and the Windows build passed. Browser tests weren't run.",
        update.file_name().unwrap_or_default().to_string_lossy()), preview: Some(preview) })
}

/// The trusted profile contains the path; the page never chooses a folder.
pub(crate) fn show_preview(at: u64) -> Result<(), String> {
    let preview = LastBuild::load().filter(|b| b.at == at).and_then(|b| b.preview).ok_or("A newer build has replaced this one.")?;
    let folder = saved_preview_folder(&preview).ok_or("Luna couldn't find that saved preview in its update folder.")?;
    crate::util::open_with_windows(crate::util::native_path(&folder.to_string_lossy()))
}

/// Opening an existing preview folder does not run code. A changed build recipe,
/// revoked approval, or removed worktree must not hide an already built preview.
fn saved_preview_folder(preview: &Path) -> Option<&Path> {
    fn named(path: &Path, name: &str) -> bool {
        path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(name))
    }
    if !ordinary_absolute(preview) || !named(preview, "Luna.exe") { return None; }
    let folder = preview.parent().filter(|p| named(p, "preview"))?;
    let job = folder.parent()?;
    // Require the same timestamp, process ID, and review ID format as the runner.
    let id = job.file_name()?.to_str()?.strip_prefix("chat-build-")?;
    let ids: Vec<_> = id.split('-').collect();
    if ids.len() != 3 || ids.iter().any(|id| id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit())) { return None; }
    let verification = job.parent().filter(|p| named(p, "verification"))?;
    let development = verification.parent()?.parent().filter(|p| named(p, "Development Files"))?;
    Workspace::open(development.parent()?)?;
    directory(folder).ok()?;
    let info = fs::symlink_metadata(preview).ok()?;
    check_file(&info).ok()?;
    info.is_file().then_some(folder)
}

#[cfg(test)]
#[test]
fn latest_failed_storage_build_can_be_recovered_after_restart_or_upgrade() {
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let base = Temp(std::env::temp_dir().join(format!("luna-storage-recovery-{}-{now}", std::process::id())));
    let after = UNIX_EPOCH + Duration::from_secs(10);
    let old = base.0.join("chat-build-1000-20-1");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("phase.txt"), "tests\n").unwrap();
    fs::write(old.join("build.log"), "error: couldn't create a temp dir: Input/output error (os error 5)\nerror: failed to write: Read-only file system (os error 30)").unwrap();
    assert_eq!(recoverable_job(&base.0, UNIX_EPOCH, after), Some(old.clone()));
    assert_eq!(recoverable_job(&base.0, after, after), None, "a fresh grant doesn't revive an old failure");
    assert_eq!(recoverable_job(&base.0, UNIX_EPOCH, after + Duration::from_secs(8 * 24 * 60 * 60)), None, "don't revive stale legacy logs");
    let newer = base.0.join("chat-build-2000-20-2");
    fs::create_dir(&newer).unwrap();
    fs::write(newer.join(STORAGE_FORMAT), "").unwrap();
    assert_eq!(recoverable_job(&base.0, UNIX_EPOCH, after), None, "don't search behind a newer attempt");
    fs::write(newer.join(STORAGE_WAITING), "1").unwrap();
    assert_eq!(recoverable_job(&base.0, UNIX_EPOCH, after), Some(newer.clone()), "new runners remember a confirmed disk failure");
    fs::create_dir(newer.join("preview")).unwrap();
    assert_eq!(recoverable_job(&base.0, UNIX_EPOCH, after), None, "never redo a packaged preview");
}

#[cfg(test)]
#[test]
fn saved_preview_folder_does_not_require_a_build_grant_or_live_worktree() {
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let base = Temp(std::env::temp_dir().join(format!("luna-preview-folder-{}-{now}", std::process::id())));
    let root = &base.0;
    fs::create_dir_all(root.join("source/.git")).unwrap();
    fs::create_dir_all(root.join("source/src-tauri")).unwrap();
    fs::write(root.join("source/src-tauri/tauri.conf.json"), br#"{"identifier":"dev.luna.desktop"}"#).unwrap();
    let folder = root.join("Development Files/Finished Update/verification/chat-build-10-20-30/preview");
    fs::create_dir_all(&folder).unwrap();
    let preview = folder.join("Luna.exe");
    fs::write(&preview, b"dummy").unwrap();
    assert_eq!(saved_preview_folder(&preview), Some(folder.as_path()));
    assert_eq!(saved_preview_folder(&folder.join("../preview/Luna.exe")), None);
    let outsider = root.join("Other/Finished Update/verification/chat-build-10-20-30/preview");
    fs::create_dir_all(&outsider).unwrap();
    fs::write(outsider.join("Luna.exe"), b"dummy").unwrap();
    assert_eq!(saved_preview_folder(&outsider.join("Luna.exe")), None);
    fs::remove_file(&preview).unwrap();
    assert_eq!(saved_preview_folder(&preview), None);
}

#[cfg(test)]
#[test]
fn project_grant_does_not_apply_to_a_different_workspace_or_recipe() {
    let key = grant_key("F:/Projects/Luna", "recipe/1", "build");
    assert_eq!(key, grant_key(r"f:\projects\Luna", "recipe/1", "build"));
    assert_ne!(key, grant_key("F:/Projects/Other", "recipe/1", "build"));
    assert_ne!(key, grant_key("F:/Projects/Luna", "recipe/2", "build"));
    assert_ne!(key, grant_key("F:/Projects/Luna", "recipe/1", "test && build"));
}

#[cfg(test)]
#[test]
fn automatic_review_needs_new_code_in_the_configured_workspace() {
    let root = Path::new(r"F:\Dev\Luna\Development Files\Luna Update\worktree");
    assert!(is_worktree(root, "f:/dev/luna/development files/luna update/worktree"));
    assert!(!is_worktree(root, "f:/dev/luna/source"));
    assert!(!is_worktree(root, "f:/dev/Luna-like"));
    assert!(!is_worktree(root, ""));
    let source = |docs: &[u8], code: &[u8]| Snapshot {
        entries: vec![(PathBuf::from("ui/README.md"), docs.to_vec()), (PathBuf::from("ui/chat.js"), code.to_vec())],
        directories: vec![],
    }.code_fingerprint();
    let before = source(b"doc", b"code");
    let unchanged = source(b"changed doc", b"code");
    let edited = source(b"doc", b"new code");
    assert_eq!(before, unchanged, "documentation alone doesn't start a build");
    assert_ne!(before, edited);
}

#[cfg(test)]
#[test]
fn reviewed_source_ignores_browser_scratch_pages_and_rejects_staged_changes() {
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let base = Temp(std::env::temp_dir().join(format!("luna-build-snapshot-{}-{now}", std::process::id())));
    fs::create_dir(&base.0).unwrap();
    let live = base.0.join("worktree");
    fs::create_dir(&live).unwrap();
    for name in ROOT_INPUTS { fs::create_dir(live.join(name)).unwrap(); }
    fs::create_dir_all(live.join("tests/ui/out")).unwrap();
    fs::write(live.join("tests/ui/out/ignored"), b"not copied").unwrap();
    fs::write(live.join("src-tauri/source"), b"original source").unwrap();
    fs::write(live.join("ui/chat.html"), b"real panel").unwrap();
    let ui_stamp = || stamp(&live, Path::new("ui"), &excluded).unwrap();
    let before_stamp = ui_stamp();
    let before = Snapshot::read(&live, false).unwrap();
    fs::write(live.join("ui/__t.html"), b"temporary browser fixture").unwrap();
    assert_eq!(ui_stamp(), before_stamp, "a browser test doesn't cause a rescan");
    let snapshot = Snapshot::read(&live, false).unwrap();
    assert_eq!(snapshot.code_fingerprint(), before.code_fingerprint());
    assert_eq!(snapshot.bundle(), before.bundle());
    fs::write(live.join("ui/chat.html"), b"real panel updated").unwrap();
    assert_ne!(ui_stamp(), before_stamp);
    assert_ne!(Snapshot::read(&live, false).unwrap().code_fingerprint(), before.code_fingerprint());
    let staged = base.0.join("source");
    snapshot.stage(&staged).unwrap();
    assert_eq!(Snapshot::read(&staged, true).unwrap().bundle(), snapshot.bundle());
    assert!(!staged.join("tests/ui/out").exists());
    assert!(!staged.join("ui/__t.html").exists());
    fs::write(staged.join("ui/__t.html"), b"extra file not in reviewed source").unwrap();
    assert!(Snapshot::read(&staged, true).is_err());
    fs::remove_file(staged.join("ui/__t.html")).unwrap();
    fs::write(staged.join("src-tauri/source"), b"changed source").unwrap();
    assert_ne!(Snapshot::read(&staged, true).unwrap().bundle(), snapshot.bundle());
    fs::create_dir(staged.join(".cargo")).unwrap();
    assert!(Snapshot::read(&staged, true).is_err());
}
