//! Small helpers shared by the other modules.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Stop child processes from flashing a console window on Windows.
pub fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn mtime_ms(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Turn a path into the form the OS would show (backslashes on Windows, no trailing slash).
pub fn native_path(p: &str) -> String {
    let mut s = if cfg!(windows) { p.replace('/', "\\") } else { p.to_string() };
    while s.len() > 3 && (s.ends_with('\\') || s.ends_with('/')) {
        s.pop();
    }
    s
}

/// Key used to compare two paths (case-insensitive on Windows).
pub fn path_key(p: &str) -> String {
    let s = native_path(p);
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// Find an executable by name, looking at an explicit override first, then PATH,
/// then the places the Claude Code and Pi installers usually use.
pub fn find_executable(name: &str, override_path: &str) -> Option<PathBuf> {
    let o = override_path.trim().trim_matches('"');
    if !o.is_empty() {
        let p = PathBuf::from(o);
        return if p.is_file() { Some(p) } else { None };
    }

    let exts: Vec<&str> = if cfg!(windows) {
        vec![".exe", ".cmd", ".bat", ".com"]
    } else {
        vec![""]
    };

    let mut dirs_to_search: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs_to_search.extend(std::env::split_paths(&path));
    }
    let home = home_dir();
    dirs_to_search.push(home.join(".local").join("bin"));
    dirs_to_search.push(home.join(".claude").join("local"));
    dirs_to_search.push(home.join(".pi").join("bin"));
    dirs_to_search.push(home.join(".bun").join("bin"));
    dirs_to_search.push(home.join(".npm-global").join("bin"));
    if let Some(appdata) = dirs::config_dir() {
        dirs_to_search.push(appdata.join("npm"));
    }
    if let Some(local) = dirs::data_local_dir() {
        dirs_to_search.push(local.join("Programs").join("pi"));
        dirs_to_search.push(local.join("pi").join("bin"));
        dirs_to_search.push(local.join("pnpm"));
    }
    if !cfg!(windows) {
        dirs_to_search.push(PathBuf::from("/usr/local/bin"));
        dirs_to_search.push(PathBuf::from("/opt/homebrew/bin"));
    }

    for dir in dirs_to_search {
        for ext in &exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Shorten text for one-line summaries.
pub fn one_line(s: &str, max: usize) -> String {
    let flat: String = s
        .chars()
        .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
        .collect();
    let flat = flat.trim();
    if flat.chars().count() <= max {
        flat.to_string()
    } else {
        let cut: String = flat.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

/// Is the Orca desktop app running? Cached for 15 s so repeated checks stay cheap.
pub fn orca_running() -> bool {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    if let Ok(c) = CACHE.lock() {
        if let Some((at, v)) = *c {
            if at.elapsed() < Duration::from_secs(15) {
                return v;
            }
        }
    }
    let running = check_orca_process();
    if let Ok(mut c) = CACHE.lock() {
        *c = Some((Instant::now(), running));
    }
    running
}

fn check_orca_process() -> bool {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("tasklist");
        cmd.args(["/FI", "IMAGENAME eq Orca.exe", "/NH", "/FO", "CSV"]);
        hide_console(&mut cmd);
        cmd.output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("\"orca.exe\""))
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        Command::new("pgrep")
            .args(["-x", "-i", "orca"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

/// Seconds since your last keyboard/mouse input (0 where unknown).
pub fn user_idle_secs() -> f64 {
    #[cfg(windows)]
    {
        crate::cat_native::user_idle_secs()
    }
    #[cfg(not(windows))]
    {
        0.0
    }
}

/// A full-screen app, game or presentation is running: Luna keeps quiet.
pub fn quiet_mode() -> bool {
    #[cfg(windows)]
    {
        crate::cat_native::quiet_mode()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Windows 11 (build 22000+) draws real acrylic glass behind the chat bubble.
pub fn has_acrylic() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
            .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
            .ok()
            .and_then(|b| b.trim().parse::<u32>().ok())
            .map(|b| b >= 22000)
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}
