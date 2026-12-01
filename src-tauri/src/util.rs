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

/// Open a shortcut, folder, file or web address the way Windows would (Explorer decides).
pub fn open_with_windows(target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    Command::new("explorer").arg(target).spawn().map(|_| ()).map_err(|e| e.to_string())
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
/// The program an agent you added runs: its command, found the way a terminal would, or a
/// full path you gave.
pub fn find_command(command: &str) -> Option<PathBuf> {
    find_executable(command, "").or_else(|| Some(PathBuf::from(command.trim().trim_matches('"'))).filter(|p| p.is_file()))
}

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

/// Move a file to the Recycle Bin (elsewhere: delete it).
pub fn to_recycle_bin(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        // the Recycle Bin wants an everyday path, not the long \\?\ form
        let path = plain_path(path);
        use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
        // a list of paths, each ending in a zero, and the list in one more
        let mut from: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
        from.extend([0, 0]);
        let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 || op.fAnyOperationsAborted != 0 {
            return Err("It's still open somewhere, maybe Orca. Close it there and try again.".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
}

/// A path as people write it: Windows' long `\\?\C:\...` form (what resolving a path
/// gives) back to `C:\...`, which older parts of Windows such as the Recycle Bin need.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn plain_path(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

/// The program named at the start of a command or icon entry:
/// `"C:\Apps\Orca\Orca.exe" --x` or `C:\Apps\Orca\Orca.exe,0` -> that .exe.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn exe_in(s: &str) -> Option<PathBuf> {
    let s = s.trim();
    let path = if let Some(rest) = s.strip_prefix('"') { rest.split('"').next()? } else { s.split(',').next()?.split(" --").next()? };
    let path = path.trim();
    path.to_lowercase().ends_with(".exe").then(|| PathBuf::from(path))
}

/// Where Orca is installed: (app, bundled `orca` CLI). Looks at the setting, Orca's usual
/// install folders and Windows' list of installed apps.
pub fn find_orca(override_path: &str) -> (Option<PathBuf>, Option<PathBuf>) {
    let mut apps: Vec<PathBuf> = vec![];
    let o = override_path.trim().trim_matches('"');
    if !o.is_empty() {
        apps.push(PathBuf::from(o));
    }
    #[cfg(windows)]
    {
        if let Some(local) = dirs::data_local_dir() {
            for name in ["Orca", "orca"] {
                apps.push(local.join("Programs").join(name).join("Orca.exe"));
            }
        }
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(pf) = std::env::var_os(var) {
                apps.push(PathBuf::from(pf).join("Orca").join("Orca.exe"));
            }
        }
        // Windows' "Installed apps" list (the installer records where Orca went).
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            if let Ok(un) = RegKey::predef(hive).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall") {
                for key in un.enum_keys().flatten() {
                    if let Ok(k) = un.open_subkey(&key) {
                        let name: String = k.get_value("DisplayName").unwrap_or_default();
                        if name == "Orca" || name.starts_with("Orca ") {
                            let loc: String = k.get_value("InstallLocation").unwrap_or_default();
                            if !loc.is_empty() {
                                apps.push(PathBuf::from(loc.trim_matches('"')).join("Orca.exe"));
                            }
                            // installers often leave the location empty but name the icon:
                            // "C:\...\Orca.exe,0"
                            for v in ["DisplayIcon", "UninstallString"] {
                                let icon: String = k.get_value(v).unwrap_or_default();
                                if let Some(exe) = exe_in(&icon) {
                                    apps.push(exe.with_file_name("Orca.exe"));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    #[cfg(windows)]
    {
        // Orca opens orca:// links, so Windows knows which program that is
        use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
        use winreg::RegKey;
        for (hive, key) in [(HKEY_CURRENT_USER, r"Software\Classes\orca\shell\open\command"), (HKEY_CLASSES_ROOT, r"orca\shell\open\command")] {
            if let Ok(k) = RegKey::predef(hive).open_subkey(key) {
                let cmd: String = k.get_value("").unwrap_or_default();
                if let Some(exe) = exe_in(&cmd) {
                    apps.push(exe);
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        for p in ["/opt/Orca/orca", "/usr/bin/orca-app", "/Applications/Orca.app/Contents/MacOS/Orca"] {
            apps.push(PathBuf::from(p));
        }
    }
    let app = apps.into_iter().find(|p| p.is_file());
    let cli = app
        .as_ref()
        .and_then(|a| a.parent().map(|d| d.join("resources").join("bin").join(if cfg!(windows) { "orca.exe" } else { "orca" })))
        .filter(|p| p.is_file())
        .or_else(|| find_executable("orca", ""));
    (app, cli)
}

/// Open Orca on the given worktree, showing its chat.
/// Starts Orca (or focuses it if it's already running), waits for it to be ready, asks it
/// to switch to the worktree, and if no agent chat is open there, opens one with the same
/// agent (`orca agent launch --surface chat --focus`). Runs in the background.
pub fn open_in_orca(app: Option<PathBuf>, cli: Option<PathBuf>, worktree: String, agent: Option<String>) -> Result<(), String> {
    match &app {
        Some(exe) => {
            // A second launch of Orca just focuses the window that's already open.
            Command::new(exe).spawn().map_err(|e| format!("Couldn't start Orca: {e}"))?;
        }
        None => {
            // Last resort: Orca registers orca:// links with Windows.
            #[cfg(windows)]
            {
                let mut c = Command::new("cmd");
                c.args(["/C", "start", "", "orca://"]);
                hide_console(&mut c);
                c.spawn().map_err(|_| "Couldn't find Orca. Set its location in Settings.".to_string())?;
            }
            #[cfg(not(windows))]
            return Err("Couldn't find Orca. Set its location in Settings.".into());
        }
    }
    if let (Some(cli), false) = (cli, worktree.is_empty()) {
        std::thread::spawn(move || {
            // Orca takes a moment to start; keep asking for up to ~30 seconds.
            for _ in 0..20 {
                let mut c = Command::new(&cli);
                let target = format!("path:{worktree}");
                c.args(["worktree", "activate", "--worktree", &target, "--json"]);
                hide_console(&mut c);
                if c.output().map(|o| o.status.success()).unwrap_or(false) {
                    if let Some(agent) = &agent {
                        open_orca_chat(&cli, &target, agent);
                    }
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(1500));
            }
        });
    }
    Ok(())
}

/// Make sure Orca shows a chat in this worktree: if none is open there, start one.
fn open_orca_chat(cli: &std::path::Path, target: &str, agent: &str) {
    let mut c = Command::new(cli);
    c.args(["agent", "list", "--worktree", target, "--json"]);
    hide_console(&mut c);
    let open_agents = c
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
        .map(|v| count_agents(&v));
    // unknown (an older Orca) counts as "don't start another one"
    if open_agents == Some(0) {
        let mut c = Command::new(cli);
        c.args(["agent", "launch", "--agent", agent, "--worktree", target, "--surface", "chat", "--focus", "--json"]);
        hide_console(&mut c);
        let _ = c.output();
    }
}

/// How many agents `orca agent list --json` reports (its result may be wrapped).
pub fn count_agents(v: &serde_json::Value) -> usize {
    for p in [&v["result"]["agents"], &v["agents"], &v["result"]["result"]["agents"]] {
        if let Some(a) = p.as_array() {
            return a.len();
        }
    }
    usize::MAX
}

/// Split a command line into arguments: spaces separate, "double quotes" group.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut in_q = false;
    let mut has = false;
    for c in s.chars() {
        match c {
            '"' => {
                in_q = !in_q;
                has = true;
            }
            c if c.is_whitespace() && !in_q => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// Remove terminal colour/cursor codes from an agent's output.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            match it.peek() {
                Some('[') => {
                    it.next();
                    // CSI: parameters until a final byte @..~
                    for d in it.by_ref() {
                        if ('@'..='~').contains(&d) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    it.next();
                    // OSC: until BEL or ESC \
                    while let Some(d) = it.next() {
                        if d == '\u{7}' {
                            break;
                        }
                        if d == '\u{1b}' {
                            it.next();
                            break;
                        }
                    }
                }
                _ => {
                    it.next();
                }
            }
        } else if c == '\r' {
            continue;
        } else {
            out.push(c);
        }
    }
    out
}

/// The mouse pointer, in physical screen pixels.
#[cfg(windows)]
pub fn cursor_pos() -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
}

/// Where a window she carries goes (a site's page; her chat has `chat_spot`) for Luna at
/// `cat` (x, y, w, h) on work area `work`, all in physical pixels, for a window of `bw` x
/// `bh`: on the same side of her as her chat would be (towards the middle of the screen,
/// `chat_side`, staying on side `now` until she's a little past the middle), unless it only
/// fits on her other side; kept on the screen. Returns (x, y, above).
pub fn bubble_spot(cat: (i32, i32, i32, i32), work: (i32, i32, i32, i32), scale: f64, bw: f64, bh: f64, now: Option<bool>) -> (i32, i32, bool) {
    let (cx, cy, cw, ch) = cat;
    let (wx, wy, ww, wh) = work;
    let head = cx as f64 + cw as f64 / 2.0;
    let x = (head - bw / 2.0).clamp(wx as f64, ((wx + ww) as f64 - bw).max(wx as f64));
    let (above, below) = chat_rooms(cat, work, scale);
    let room = |up: bool| if up { above } else { below } * scale;
    let mut up = chat_side(cat, work, scale, now);
    if room(up) < bh && room(!up) > room(up) {
        up = !up;
    }
    // its bottom edge just over her ears, or its top just under her paws
    let y = if up { cy as f64 + 2.0 * scale - bh } else { (cy + ch) as f64 - 2.0 * scale };
    let y = y.clamp(wy as f64, ((wy + wh) as f64 - bh).max(wy as f64));
    (x.round() as i32, y.round() as i32, up)
}

/// Where her chat is, as its page last laid it out: on which side of her (None until it's
/// placed) and how wide the bubble in its window is (physical px; 0 until it has said).
/// Luna carries the window by this every frame, so the window and the page always agree.
#[derive(Clone, Copy, Default)]
pub struct ChatPlace {
    pub up: Option<bool>,
    pub bubble_w: f64,
}

pub static CHAT_PLACE: std::sync::Mutex<ChatPlace> = std::sync::Mutex::new(ChatPlace { up: None, bubble_w: 0.0 });

pub fn chat_place() -> ChatPlace {
    *CHAT_PLACE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The room above and below her for the chat (in the page's pixels: `s` is its scale).
fn chat_rooms(cat: (i32, i32, i32, i32), work: (i32, i32, i32, i32), s: f64) -> (f64, f64) {
    let (_, cy, _, ch) = cat;
    let (_, wy, _, wh) = work;
    ((cy as f64 + 2.0 * s - wy as f64) / s, ((wy + wh) as f64 - ((cy + ch) as f64 - 2.0 * s)) / s)
}

/// Which side of her the chat belongs on: towards the middle of the screen. In its bottom
/// half, above her; in its top half, below her. Carried across the middle, it goes across
/// once she's a little past it (so it doesn't flicker as she passes). A side with too little
/// room for a chat (a very short screen) gives way to the other.
pub fn chat_side(cat: (i32, i32, i32, i32), work: (i32, i32, i32, i32), s: f64, now: Option<bool>) -> bool {
    let (above, below) = chat_rooms(cat, work, s);
    let (_, cy, _, ch) = cat;
    let (_, wy, _, wh) = work;
    // how far below the middle of the screen her middle is (the page's pixels)
    let past = ((cy as f64 + ch as f64 / 2.0) - (wy as f64 + wh as f64 / 2.0)) / s;
    let up = match now {
        Some(up) if past.abs() < CHAT_SIDE_MARGIN => up,
        _ => past >= 0.0,
    };
    let room = |up: bool| if up { above } else { below };
    if room(up) < CHAT_MIN_ROOM && room(!up) > room(up) {
        !up
    } else {
        up
    }
}

/// How far past the middle of the screen she goes before her chat crosses to her other
/// side, and the least room a chat needs on a side (the page's pixels).
const CHAT_SIDE_MARGIN: f64 = 60.0;
const CHAT_MIN_ROOM: f64 = 280.0;

/// Where the chat's window goes (physical px): a see-through stage `win` big, with the
/// bubble (`bubble_w` wide) in the middle of it. It's centred on her head, and only held
/// back where the bubble itself would leave the screen, so the window may reach past it.
/// Also returns where her head is in it, and the room the chat has on its side of her
/// (the page's pixels).
pub fn chat_spot(cat: (i32, i32, i32, i32), work: (i32, i32, i32, i32), s: f64, win: (f64, f64), bubble_w: f64, up: bool) -> (i32, i32, f64, f64) {
    let (cx, cy, cw, ch) = cat;
    let (wx, _, ww, _) = work;
    let bw = if bubble_w > 0.0 { bubble_w } else { 340.0 * s }.min(ww as f64);
    let head = cx as f64 + cw as f64 / 2.0;
    let side = (win.0 - bw) / 2.0;
    let x = (head - win.0 / 2.0).clamp(wx as f64 - side, (wx + ww) as f64 - bw - side);
    let (above, below) = chat_rooms(cat, work, s);
    let y = if up { cy as f64 + 2.0 * s - win.1 } else { (cy + ch) as f64 - 2.0 * s };
    (x.round() as i32, y.round() as i32, (head - x.round()) / s, if up { above } else { below })
}

/// Your main display's scaling (125% = 1.25): the one scale Luna and her bubbles use on
/// every screen, so they never change size when moving between screens.
pub fn system_scale() -> f64 {
    #[cfg(windows)]
    {
        let d = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() };
        if d > 0 {
            return d as f64 / 96.0;
        }
    }
    1.0
}

/// Append a line to Luna's log (%APPDATA%\luna\luna.log), kept small. For start-up
/// problems that would otherwise leave no trace (Luna has no console).
pub fn log(msg: &str) {
    use std::io::Write;
    let Some(dir) = dirs::config_dir().map(|d| d.join("luna")) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("luna.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("luna.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

#[cfg(test)]
mod orca_cli_tests {
    use super::count_agents;
    use serde_json::json;

    #[test]
    fn reads_how_many_agents_orca_has_open() {
        assert_eq!(count_agents(&json!({"result": {"agents": [{"id": "a"}, {"id": "b"}], "truncated": false}})), 2);
        assert_eq!(count_agents(&json!({"agents": []})), 0);
        // something we don't understand never counts as "none open"
        assert_eq!(count_agents(&json!({"ok": true})), usize::MAX);
    }
}

#[cfg(test)]
mod exe_in_tests {
    use super::exe_in;

    #[test]
    fn long_windows_paths_become_everyday_ones() {
        use crate::util::plain_path;
        use std::path::Path;
        assert_eq!(plain_path(Path::new(r"\\?\C:\Users\me\.pi\a.jsonl")), Path::new(r"C:\Users\me\.pi\a.jsonl"));
        assert_eq!(plain_path(Path::new(r"\\?\UNC\nas\share\a.jsonl")), Path::new(r"\\nas\share\a.jsonl"));
        assert_eq!(plain_path(Path::new(r"C:\plain.jsonl")), Path::new(r"C:\plain.jsonl"));
    }

    #[test]
    fn the_chat_stays_on_luna_and_on_the_screen() {
        use crate::util::{chat_side, chat_spot};
        let work = (0, 0, 1920, 1040);
        // on the taskbar: above her, the screen's height its room, the bubble centred on her
        let cat = (900, 980, 100, 60);
        assert!(chat_side(cat, work, 1.0, None));
        let (x, y, tail, room) = chat_spot(cat, work, 1.0, (680.0, 900.0), 340.0, true);
        assert_eq!((x, y, tail, room.round()), (950 - 340, 982 - 900, 340.0, 982.0));
        // at the right edge: the window reaches past the screen; the bubble just touches it
        let cat = (1850, 980, 60, 60);
        let (x, _, tail, _) = chat_spot(cat, work, 1.0, (680.0, 900.0), 340.0, true);
        assert_eq!(x + 170 + 340, 1920);
        assert_eq!(tail, 1880.0 - x as f64);
        // up near the top: below her
        let top = (800, 60, 100, 60);
        assert!(!chat_side(top, work, 1.0, None));
        let (_, y, _, room) = chat_spot(top, work, 1.0, (680.0, 900.0), 340.0, false);
        assert_eq!((y, room.round()), (118, 922.0));
        // the middle of the screen decides: bottom half above her, top half below her
        let lower = (800, 560, 100, 60); // her middle 70 px below the screen's (520)
        let upper = (800, 400, 100, 60); // 90 px above it
        assert!(chat_side(lower, work, 1.0, None) && !chat_side(upper, work, 1.0, None));
        // carried across the middle: it goes across once she's a little past it, not before
        let just_over = (800, 470, 100, 60); // 20 px above the middle
        assert!(chat_side(just_over, work, 1.0, Some(true)), "still above her, just past the middle");
        assert!(!chat_side(just_over, work, 1.0, Some(false)));
        assert!(!chat_side(upper, work, 1.0, Some(true)), "well past it: below her now");
        // kept above her just past the middle of a short screen, where there's too little
        // room for it above and more below: below her
        let short = (0, 0, 1920, 400);
        assert!(!chat_side((800, 150, 100, 60), short, 1.0, Some(true)), "too little room above");
    }

    #[test]
    fn a_sites_page_goes_where_her_chat_would() {
        use crate::util::bubble_spot;
        let work = (0, 0, 1920, 1040);
        // bottom half: above her, its bottom edge on her ears
        let (_, y, up) = bubble_spot((900, 900, 100, 60), work, 1.0, 600.0, 700.0, None);
        assert!(up && y == 902 - 700);
        // top half: below her, its top under her paws
        let (_, y, up) = bubble_spot((900, 100, 100, 60), work, 1.0, 600.0, 700.0, None);
        assert!(!up && y == 158);
        // carried just past the middle: it stays where it is
        assert!(bubble_spot((900, 470, 100, 60), work, 1.0, 600.0, 400.0, Some(true)).2);
        // taller than the room below her: still below (there's less above), kept on the screen
        let (_, y, up) = bubble_spot((900, 380, 100, 60), work, 1.0, 600.0, 700.0, None);
        assert!(!up && y == 1040 - 700, "{y}");
        // kept above her past the middle, where it doesn't fit and below has more room: below
        assert!(!bubble_spot((900, 420, 100, 60), work, 1.0, 600.0, 500.0, Some(true)).2);
    }

    #[test]
    fn finds_the_program_in_command_and_icon_entries() {
        assert_eq!(exe_in(r#""C:\Users\Me\AppData\Local\Programs\Orca\Orca.exe" "%1""#).unwrap().to_string_lossy(), r"C:\Users\Me\AppData\Local\Programs\Orca\Orca.exe");
        assert_eq!(exe_in(r"D:\Apps\Orca\Orca.exe,0").unwrap().to_string_lossy(), r"D:\Apps\Orca\Orca.exe");
        assert_eq!(exe_in(r"D:\Apps\Orca\Uninstall Orca.exe /currentuser").map(|p| p.to_string_lossy().into_owned()), None);
        assert_eq!(exe_in(""), None);
    }
}
