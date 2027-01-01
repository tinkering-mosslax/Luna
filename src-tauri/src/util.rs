//! Small helpers shared by the other modules.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// For an agent and everything it starts: no console window, and a step behind whatever you're
/// using (starting one, or its builds, never slows the app in front). Children inherit it.
pub fn in_background(cmd: &mut Command) {
    hide_console(cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
}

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

/// Replace `path` with `bytes` whole or not at all: write a new file beside it, flush it to
/// disk, then swap it in. A linked file is written where it really is, so the link stays.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let path = if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        std::fs::canonicalize(path)?
    } else {
        path.to_path_buf()
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let (tmp, mut file) = loop {
        let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = path.with_file_name(format!(".{name}.{}.{serial}.saving", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let swapped = written.and_then(|_| std::fs::rename(&tmp, &path));
    if swapped.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    // If another app locks the file against replacement, leave the original intact.
    swapped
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

/// Something for a thread to wait on when it has nothing to watch, instead of looking again and
/// again: `nudge` lets every waiting thread look at once.
pub(crate) struct Nudge(std::sync::Mutex<u64>, std::sync::Condvar);

impl Nudge {
    pub(crate) const fn new() -> Self {
        Self(std::sync::Mutex::new(0), std::sync::Condvar::new())
    }

    pub(crate) fn nudge(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.1.notify_all();
    }

    /// Until a nudge since `seen` (one that came before the wait counts), or `longest`.
    pub(crate) fn wait(&self, seen: &mut u64, longest: std::time::Duration) {
        let count = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (count, _) = self.1.wait_timeout_while(count, longest, |n| *n == *seen).unwrap_or_else(|e| e.into_inner());
        *seen = *count;
    }
}

#[cfg(test)]
#[test]
fn a_nudge_is_never_missed_and_ends_a_wait_at_once() {
    static N: Nudge = Nudge::new();
    let long = std::time::Duration::from_secs(20);
    let (started, mut seen) = (std::time::Instant::now(), 0);
    N.nudge();
    N.wait(&mut seen, long); // (it came before the wait)
    let other = std::thread::spawn(move || { let mut seen = 1; N.wait(&mut seen, long); });
    std::thread::sleep(std::time::Duration::from_millis(20));
    N.nudge();
    other.join().unwrap();
    assert!(started.elapsed() < long / 2);
    N.wait(&mut seen, std::time::Duration::from_millis(1)); // the second one
    N.wait(&mut seen, std::time::Duration::from_millis(1)); // and nothing new
    assert_eq!(seen, 2);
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

/// Move a file or folder to the Recycle Bin (elsewhere: delete it).
pub fn to_recycle_bin(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        // the Recycle Bin wants an everyday path, not the long \\?\ form
        let path = plain_path(path);
        use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW};
        // a list of paths, each ending in a zero, and the list in one more
        let mut from: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
        from.extend([0, 0]);
        let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        // If Windows can't recycle a widget folder, don't let it delete silently.
        let warn = if path.is_dir() { FOF_WANTNUKEWARNING } else { 0 };
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | warn) as u16;
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 || op.fAnyOperationsAborted != 0 {
            return Err("It's still open in another app. Close it there and try again.".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let result = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
        result.map_err(|e| e.to_string())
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
pub(crate) fn chat_rooms(cat: (i32, i32, i32, i32), work: (i32, i32, i32, i32), s: f64) -> (f64, f64) {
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

/// Append a line to Luna's log (%APPDATA%\luna\luna.log, or the isolated profile's), kept
/// small. For start-up problems that would otherwise leave no trace (Luna has no console).
pub fn log(msg: &str) {
    use std::io::Write;
    let Some(dir) = crate::config::config_dir() else { return };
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
#[test]
fn a_save_is_whole_or_not_at_all_and_leaves_nothing_behind() {
    let dir = std::env::temp_dir().join(format!("luna-atomic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("To-do.md");
    write_atomic(&file, b"- [ ] one\n").unwrap();
    write_atomic(&file, b"- [ ] one\n- [ ] two\n").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "- [ ] one\n- [ ] two\n");
    // a save that can't happen leaves the old file exactly as it was
    assert!(write_atomic(&dir.join("missing").join("x.md"), b"x").is_err());
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(names, vec![std::ffi::OsString::from("To-do.md")], "no half-written files left");
    #[cfg(unix)]
    {
        // a linked file is written where it really is; the link stays a link
        let real = dir.join("real.md");
        std::fs::write(&real, "old").unwrap();
        let link = dir.join("link.md");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, b"new").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Someone else's words on one line: no line breaks, and nothing that makes them read
/// differently from how they're written (such as right-to-left marks). At most `max` characters.
pub(crate) fn plain_text(text: &str, max: usize) -> String {
    let line: String = text.chars().take(max).map(|c| match c {
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
        c if c.is_control() => ' ',
        c => c,
    }).collect();
    line.trim().to_owned()
}

#[cfg(test)]
mod geometry_tests {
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
}
