//! Finding and reading saved conversations.
//!
//! Claude Code: ~/.claude/projects/<folder with every non-alphanumeric char turned into '-'>/<session-id>.jsonl
//! Pi:          ~/.pi/agent/sessions/--<folder with / \ : turned into '-'>--/<timestamp>_<id>.jsonl
//!
//! Both are tied to the folder the conversation was started in, which is why the
//! worktree has to be chosen before the conversation.

use crate::util::{home_dir, mtime_ms, now_ms, one_line, path_key};
use serde::Serialize;
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    /// Claude: session id. Pi: full path of the session file.
    pub id: String,
    pub title: String,
    pub updated_ms: u64,
    /// Written to in the last 2 minutes.
    pub recent: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub role: String,
    pub text: String,
}

// ---------- locations ----------

const PI_AGENT_DIR: &str = "PI_CODING_AGENT_DIR";
const PI_SESSION_DIR: &str = "PI_CODING_AGENT_SESSION_DIR";
const CLAUDE_CONFIG_DIR: &str = "CLAUDE_CONFIG_DIR";

/// An Explorer-launched preview can inherit an older environment than a new terminal.
/// Respect process overrides, otherwise read only the provider's Windows user setting.
fn provider_env(name: &str) -> Option<std::ffi::OsString> {
    if let Some(value) = std::env::var_os(name) {
        return (!value.is_empty()).then_some(value);
    }
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let value: String = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment").ok()?.get_value(name).ok()?;
        (!value.is_empty()).then(|| value.into())
    }
    #[cfg(not(windows))]
    None
}

pub(crate) fn apply_storage_env(cmd: &mut std::process::Command, agent: &str) {
    let names: &[&str] = match agent {
        "pi" => &[PI_AGENT_DIR, PI_SESSION_DIR],
        "claude" => &[CLAUDE_CONFIG_DIR],
        _ => &[],
    };
    for name in names {
        if let Some(value) = provider_env(name) {
            cmd.env(name, value);
        }
    }
}

fn storage_path(value: std::ffi::OsString) -> PathBuf {
    let path = PathBuf::from(value);
    path.strip_prefix("~").map_or_else(|_| path.clone(), |rest| home_dir().join(rest))
}

pub fn claude_projects_dir() -> PathBuf {
    provider_env(CLAUDE_CONFIG_DIR).map(storage_path).unwrap_or_else(|| home_dir().join(".claude")).join("projects")
}

pub fn pi_sessions_dir() -> PathBuf {
    if let Some(dir) = provider_env(PI_SESSION_DIR) {
        return storage_path(dir);
    }
    provider_env(PI_AGENT_DIR).map(storage_path).unwrap_or_else(|| home_dir().join(".pi").join("agent")).join("sessions")
}

pub fn claude_folder_name(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

pub fn pi_folder_name(cwd: &str) -> String {
    let trimmed = cwd.strip_prefix('/').or_else(|| cwd.strip_prefix('\\')).unwrap_or(cwd);
    let body: String = trimmed.chars().map(|c| if matches!(c, '/' | '\\' | ':') { '-' } else { c }).collect();
    format!("--{body}--")
}

fn jsonl_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl") && p.is_file())
        .collect()
}

/// Read only the opening metadata when matching a file to a working folder.
fn cwd_in_file(path: &Path) -> Option<String> {
    let f = File::open(path).ok()?;
    for line in BufReader::new(f.take(256 * 1024)).lines().take(60).map_while(Result::ok) {
        if !line.contains("\"cwd\"") {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(&line) {
            if let Some(c) = v.get("cwd").and_then(|c| c.as_str()).filter(|c| !c.is_empty()) {
                return Some(c.to_string());
            }
        }
    }
    None
}

fn session_files(root: &Path, expected: &str, cwd: &str, flat: bool, id: Option<&str>) -> Vec<PathBuf> {
    let matches_id = |f: &Path| id.is_none_or(|id| f.file_stem().is_some_and(|stem| stem == id));
    let want = path_key(cwd);
    let mut files = Vec::new();
    let Ok(dirs) = std::fs::read_dir(root) else { return files };
    let prefix = &expected.as_bytes()[..expected.len().min(40)];
    for dir in dirs.flatten() {
        let name = dir.file_name();
        let name = name.to_string_lossy();
        let exact = name.eq_ignore_ascii_case(expected);
        // Providers can shorten a long directory name. Use bytes for this prefix
        // hint so a Unicode project name cannot panic at the boundary.
        if !exact && !name.as_bytes().get(..prefix.len()).is_some_and(|n| n.eq_ignore_ascii_case(prefix)) {
            continue;
        }
        if !dir.path().is_dir() { continue; }
        files.extend(jsonl_files(&dir.path()).into_iter().filter(|f| {
            matches_id(f) && cwd_in_file(f).map_or(exact, |recorded| path_key(&recorded) == want)
        }));
    }
    if flat {
        // Pi's explicit session directory may hold several projects side by side.
        files.extend(jsonl_files(root).into_iter().filter(|f| {
            matches_id(f) && cwd_in_file(f).is_some_and(|recorded| path_key(&recorded) == want)
        }));
    }
    files
}

fn text_of_content(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => Some(s.clone()),
        Value::Array(blocks) => {
            let mut parts = vec![];
            for b in blocks {
                if b.get("type").and_then(|t| t.as_str()) == Some("text") {
                    if let Some(t) = b.get("text").and_then(|t| t.as_str()) {
                        parts.push(t.to_string());
                    }
                }
            }
            if parts.is_empty() {
                None
            } else {
                Some(parts.join("\n"))
            }
        }
        _ => None,
    }
}

/// Text typed by a person (skips tool results, system reminders and slash-command wrappers).
fn human_text(content: &Value) -> Option<String> {
    let t = readable(&text_of_content(content)?);
    let t = t.trim();
    if t.is_empty() || t.starts_with('<') {
        return None;
    }
    Some(t.to_string())
}

/// Text an agent writes into the conversation when it compacts the history (Pi, and Claude Code
/// after `/compact` or an automatic compaction). You didn't type it, so it never names a conversation.
pub fn is_compaction_summary(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("The conversation history before this point was compacted")
        || t.starts_with("This session is being continued from a previous conversation")
}

/// The one rule that names every conversation, whatever the agent (Pi and Claude Code from their
/// files, an agent you added as it lists them): the name you gave it, else the short title Luna
/// wrote (see `titles`), else what you first said. Never a compaction summary.
pub fn conversation_name(given: Option<&str>, written: Option<&str>, first_said: Option<&str>) -> Option<String> {
    [given, written, first_said]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|t| !t.is_empty() && !is_compaction_summary(t))
        .map(|t| one_line(&readable(t), 140))
}

/// An agent you added lists its own conversations with its own titles. As for Claude Code and
/// Pi, a name you gave wins; otherwise the short title Luna wrote; otherwise what the agent
/// reports. A reported title counts as a name you gave unless it is just your first words (what
/// agents use until a chat is renamed): Luna can't be sure, so it goes by that.
pub fn acp_title(agent: &str, id: &str, reported: Option<&str>) -> String {
    let written = crate::titles::get(agent, id);
    let first = crate::titles::first_said(agent, id);
    pick_acp_title(written.as_deref(), first.as_deref(), reported)
}

fn pick_acp_title(written: Option<&str>, first: Option<&str>, reported: Option<&str>) -> String {
    let given = reported.filter(|r| match (written, first) {
        (Some(_), Some(first)) => !crate::titles::is_automatic(r, first),
        _ => false, // no title of Luna's to compare with: the agent's own is what there is
    });
    conversation_name(given, written, reported).unwrap_or_else(|| "Untitled conversation".into())
}

/// What you actually typed, for a conversation's title. A skill or command you ran is stored
/// with its whole text wrapped in tags (Pi: `<skill name="review" ...>...</skill> your words`,
/// Claude: `<command-name>/review</command-name><command-args>...`): it reads "/review your
/// words" instead.
pub fn readable(text: &str) -> String {
    let t = text.trim();
    let between = |open: &str, close: &str| -> Option<String> {
        let a = t.find(open)? + open.len();
        let b = t[a..].find(close)? + a;
        Some(t[a..b].trim().to_string())
    };
    if t.starts_with("<skill") {
        let name = between("name=\"", "\"").unwrap_or_default();
        let after = t.rfind("</skill>").map(|i| t[i + "</skill>".len()..].trim()).unwrap_or("");
        return format!("/{name} {after}").trim().to_string();
    }
    if let Some(name) = between("<command-name>", "</command-name>") {
        let args = between("<command-args>", "</command-args>").unwrap_or_default();
        let name = if name.starts_with('/') { name } else { format!("/{name}") };
        return format!("{name} {args}").trim().to_string();
    }
    t.to_string()
}

// ---------- listing ----------

pub fn list_conversations(agent: &str, cwd: &str) -> Vec<Conversation> {
    let mut out = match agent {
        "pi" => list_pi(cwd),
        "claude" => list_claude(cwd),
        _ => vec![], // an agent you added lists its own (see `Agent::conversations`)
    };
    out.extend(list_authored(agent, cwd));
    out.sort_by_key(|c| std::cmp::Reverse(c.updated_ms));
    out.truncate(MAX_LISTED);
    out
}

/// How many conversations the picker shows (newest first).
const MAX_LISTED: usize = 400;
/// Titles only need the start and the end of a file; long conversations can be many MB.
const HEAD_BYTES: u64 = 256 * 1024;
const TAIL_BYTES: u64 = 256 * 1024;

/// Lines from the start and end of a file. The bool is true when the whole file was read.
fn head_tail_lines(path: &Path) -> Option<(Vec<String>, bool)> {
    use std::io::{Seek, SeekFrom};
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut read_chunk = |start: u64, n: u64| -> Option<String> {
        f.seek(SeekFrom::Start(start)).ok()?;
        let mut buf = vec![0u8; n as usize];
        f.read_exact(&mut buf).ok()?;
        Some(String::from_utf8_lossy(&buf).into_owned())
    };
    if len <= HEAD_BYTES + TAIL_BYTES {
        let s = read_chunk(0, len)?;
        return Some((s.lines().map(String::from).collect(), true));
    }
    let mut lines = vec![];
    let head = read_chunk(0, HEAD_BYTES)?;
    let mut head_lines: Vec<&str> = head.lines().collect();
    if !head.ends_with('\n') {
        head_lines.pop(); // cut mid-line
    }
    lines.extend(head_lines.into_iter().map(String::from));
    let tail = read_chunk(len - TAIL_BYTES, TAIL_BYTES)?;
    lines.extend(tail.lines().skip(1).map(String::from)); // first line is cut
    Some((lines, false))
}

/// Titles are cached by file size + modified time, so reopening the picker is instant.
fn cached_title(path: &Path, compute: fn(&Path) -> Option<String>) -> Option<String> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    type Cache = HashMap<PathBuf, (u64, u64, u64, Option<String>)>;
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let len = std::fs::metadata(path).ok()?.len();
    let key = (len, mtime_ms(path), crate::titles::version());
    if let Ok(mut c) = CACHE.lock() {
        if let Some((l, m, v, t)) = c.get_or_insert_with(HashMap::new).get(path) {
            if (*l, *m, *v) == key {
                return t.clone();
            }
        }
    }
    let title = compute(path);
    if let Ok(mut c) = CACHE.lock() {
        let map = c.get_or_insert_with(HashMap::new);
        if map.len() > 3000 {
            map.clear();
        }
        map.insert(path.to_path_buf(), (key.0, key.1, key.2, title.clone()));
    }
    title
}

/// Newest files first, with their modified time.
fn newest_first(paths: Vec<PathBuf>) -> Vec<(PathBuf, u64)> {
    let mut files: Vec<(PathBuf, u64)> = paths.into_iter()
        .map(|f| {
            let m = mtime_ms(&f);
            (f, m)
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.1));
    files
}

fn list_claude(cwd: &str) -> Vec<Conversation> {
    let root = claude_projects_dir();
    let files = session_files(&root, &claude_folder_name(cwd), cwd, false, None);
    let now = now_ms();
    let mut out = vec![];
    for (f, updated_ms) in newest_first(files) {
        if out.len() >= MAX_LISTED {
            break;
        }
        let Some(id) = f.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
        let Some(title) = cached_title(&f, claude_title) else { continue };
        out.push(Conversation { id, title, updated_ms, recent: now.saturating_sub(updated_ms) < 120_000 });
    }
    out
}

fn claude_title(path: &Path) -> Option<String> {
    let (lines, whole) = head_tail_lines(path)?;
    let mut first_user: Option<String> = None;
    let mut custom: Option<String> = None;
    let mut named: Option<String> = None;
    let mut summary: Option<String> = None;
    for line in lines {
        let is_title = line.contains("\"custom-title\"") || line.contains("\"ai-title\"");
        let is_summary = line.contains("\"type\":\"summary\"");
        let is_user = first_user.is_none() && line.contains("\"user\"");
        if !(is_title || is_summary || is_user) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match ty {
            "custom-title" | "ai-title" => {
                for k in ["customTitle", "aiTitle", "title"] {
                    if let Some(s) = v.get(k).and_then(|s| s.as_str()) {
                        if !s.trim().is_empty() {
                            if ty == "custom-title" {
                                custom = Some(s.to_string());
                            } else if named.is_none() {
                                named = Some(s.to_string());
                            }
                        }
                    }
                }
            }
            "summary" => {
                if let Some(s) = v.get("summary").and_then(|s| s.as_str()) {
                    summary = Some(s.to_string());
                }
            }
            "user" => {
                if v.get("isMeta").and_then(|b| b.as_bool()).unwrap_or(false)
                    || v.get("isSidechain").and_then(|b| b.as_bool()).unwrap_or(false)
                {
                    continue;
                }
                if let Some(t) = v.get("message").and_then(|m| m.get("content")).and_then(human_text).filter(|t| !is_compaction_summary(t)) {
                    first_user = Some(t);
                }
            }
            _ => {}
        }
    }
    let id = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let written = crate::titles::get("claude", &id).or(named).or(summary);
    conversation_name(custom.as_deref(), written.as_deref(), first_user.as_deref())
        // A big file whose first message we couldn't see still deserves a row.
        .or_else(|| (!whole).then(|| "Untitled conversation".to_string()))
}

fn list_pi(cwd: &str) -> Vec<Conversation> {
    let root = pi_sessions_dir();
    let files = session_files(&root, &pi_folder_name(cwd), cwd, true, None);
    let now = now_ms();
    let mut out = vec![];
    for (f, updated_ms) in newest_first(files) {
        if out.len() >= MAX_LISTED {
            break;
        }
        let Some(title) = cached_title(&f, pi_title) else { continue }; // empty conversation
        out.push(Conversation {
            id: f.to_string_lossy().to_string(),
            title,
            updated_ms,
            recent: now.saturating_sub(updated_ms) < 120_000,
        });
    }
    out
}

fn pi_title(path: &Path) -> Option<String> {
    let (lines, whole) = head_tail_lines(path)?;
    let mut first_user: Option<String> = None;
    let mut name: Option<String> = None;
    for line in lines {
        let is_info = line.contains("\"session_info\"");
        let is_user = first_user.is_none() && line.contains("\"user\"");
        if !(is_info || is_user) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        match v.get("type").and_then(|t| t.as_str()) {
            Some("session_info") => {
                name = v.get("name").and_then(|s| s.as_str()).map(String::from).filter(|s| !s.is_empty());
            }
            Some("message") => {
                let m = v.get("message");
                if m.and_then(|m| m.get("role")).and_then(|r| r.as_str()) == Some("user") {
                    if let Some(t) = m.and_then(|m| m.get("content")).and_then(text_of_content) {
                        let t = readable(&t);
                        if !t.trim().is_empty() && !is_compaction_summary(&t) {
                            first_user = Some(t);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let written = crate::titles::get("pi", &path.to_string_lossy());
    conversation_name(name.as_deref(), written.as_deref(), first_user.as_deref())
        .or_else(|| (!whole).then(|| "Untitled conversation".to_string()))
}

// ---------- searching every conversation ----------

/// A conversation whose title matches: whose it is, where, and when it was updated.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub agent: String,
    pub cwd: String,
    pub id: String,
    pub title: String,
    pub updated_ms: u64,
}

/// Does every word appear (any case)?
pub fn matches(text: &str, words: &[String]) -> bool {
    let t = text.to_lowercase();
    words.iter().all(|w| t.contains(w.as_str()))
}

/// Pi and Claude Code conversations whose titles contain all the words. Newest first.
pub fn search_titles(query: &str) -> Vec<Found> {
    search_title_roots(query, pi_sessions_dir(), claude_projects_dir())
}

fn search_title_roots(query: &str, pi: PathBuf, claude: PathBuf) -> Vec<Found> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    type TitleOf = fn(&Path) -> Option<String>;
    let kinds: [(&str, PathBuf, TitleOf); 2] = [("pi", pi, pi_title), ("claude", claude, claude_title)];
    for (agent, root, title_of) in kinds {
        let Ok(dirs) = std::fs::read_dir(&root) else { continue };
        let mut files = if agent == "pi" { jsonl_files(&root) } else { vec![] };
        files.extend(dirs.flatten().map(|e| e.path()).filter(|p| p.is_dir()).flat_map(|p| jsonl_files(&p)));
        for (f, updated_ms) in newest_first(files) {
            let Some(title) = cached_title(&f, title_of) else { continue };
            if !matches(&title, &words) {
                continue;
            }
            let Some(cwd) = cwd_in_file(&f) else { continue };
            let id = if agent == "pi" { f.to_string_lossy().to_string() } else { f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() };
            out.push(Found { agent: agent.into(), cwd: crate::util::native_path(&cwd), id, title, updated_ms });
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.updated_ms));
    out.truncate(MAX_FOUND);
    out
}

/// How many results a search shows.
pub const MAX_FOUND: usize = 60;

// ---------- Customize chats ----------
// A Customize agent runs without tools and saves nothing itself, so Luna keeps what was said
// with the widget it's about, written like a Pi conversation so everything here can read it.

const AUTHORED: &str = "luna-";

/// A conversation Luna keeps herself: `luna-` and 24 hex digits, never a path.
pub(crate) fn is_authored(id: &str) -> bool {
    id.strip_prefix(AUTHORED).is_some_and(|h| h.len() == 24 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn authored_path(agent: &str, cwd: &str, id: &str) -> Option<PathBuf> {
    (matches!(agent, "pi" | "claude") && is_authored(id))
        .then(|| crate::widget_workspace::chats_dir(cwd)).flatten()
        .map(|dir| dir.join(format!("{agent}-{id}.jsonl")))
}

/// The chat last written to in a widget's `chats` folder, whichever agent it's with.
pub(crate) fn newest_authored(dir: &Path) -> Option<String> {
    newest_first(jsonl_files(dir)).into_iter().find_map(|(f, _)| {
        let stem = f.file_stem()?.to_str()?;
        ["pi-", "claude-"].iter().find_map(|a| stem.strip_prefix(a)).filter(|id| is_authored(id)).map(String::from)
    })
}

fn list_authored(agent: &str, cwd: &str) -> Vec<Conversation> {
    let Some(dir) = crate::widget_workspace::chats_dir(cwd) else { return vec![] };
    let now = now_ms();
    newest_first(jsonl_files(&dir)).into_iter().filter_map(|(f, updated_ms)| {
        let id = f.file_stem()?.to_str()?.strip_prefix(agent)?.strip_prefix('-')?.to_string();
        if !is_authored(&id) { return None; }
        let title = authored_title(agent, &id, &f)?;
        Some(Conversation { id, title, updated_ms, recent: now.saturating_sub(updated_ms) < 120_000 })
    }).collect()
}

/// A Customize chat's title: the short one Luna wrote, or its first message.
fn authored_title(agent: &str, id: &str, path: &Path) -> Option<String> {
    crate::titles::get(agent, id).or_else(|| cached_title(path, pi_title))
}

/// Add one message to a Customize chat's record and return the conversation's id. The first
/// one starts it; carrying on an older conversation (an agent's own) copies `before` into a
/// new record, since that agent's file isn't Luna's to write.
pub(crate) fn keep_authored(agent: &str, cwd: &str, id: &str, before: &[(bool, String)], person: bool, text: &str) -> Option<String> {
    let id = if is_authored(id) { id.to_string() } else { format!("{AUTHORED}{}", &crate::widget_workspace::new_id()[2..]) };
    let path = authored_path(agent, cwd, &id)?;
    let line = |person: bool, text: &str| serde_json::json!({ "type": "message", "message": {
        "role": if person { "user" } else { "assistant" }, "content": [{ "type": "text", "text": text }] } }).to_string() + "\n";
    let mut add = String::new();
    if !path.is_file() {
        add = serde_json::json!({ "type": "session", "cwd": cwd }).to_string() + "\n";
        for (person, text) in before { add += &line(*person, text); }
    }
    add += &line(person, text);
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
        std::io::Write::write_all(&mut std::fs::OpenOptions::new().create(true).append(true).open(&path)?, add.as_bytes())
    };
    match write() {
        Ok(()) => Some(id),
        Err(e) => { crate::util::log(&format!("A Customize message wasn't saved: {e}")); None }
    }
}

/// How a conversation's file is read: Luna's own records are written the way Pi's are.
fn format_of<'a>(agent: &'a str, id: &str) -> &'a str {
    if is_authored(id) { "pi" } else { agent }
}

/// Where a conversation's file lives (Claude: by session id; Pi: the id is the path).
fn conversation_path(agent: &str, cwd: &str, id: &str) -> Option<PathBuf> {
    if is_authored(id) { return authored_path(agent, cwd, id); }
    match agent {
        "pi" => Some(PathBuf::from(id)),
        "claude" => session_files(&claude_projects_dir(), &claude_folder_name(cwd), cwd, false, Some(id))
            .into_iter().next(),
        _ => None,
    }
}

/// Read just one saved title, even if the conversation is too old for the picker list.
pub fn conversation_title(agent: &str, cwd: &str, id: &str) -> Option<String> {
    if cwd.is_empty() || id.is_empty() {
        return None;
    }
    let parser = match format_of(agent, id) {
        "pi" => pi_title,
        "claude" => claude_title,
        _ => return None,
    };
    let path = conversation_path(agent, cwd, id)?;
    if path.extension()? != "jsonl" {
        return None;
    }
    if is_authored(id) { return authored_title(agent, id, &path).filter(|_| path.is_file()); }
    cached_title(&path, parser).filter(|title| !title.trim().is_empty())
}

/// Delete a conversation. Its file goes to the Recycle Bin (on Windows), so it can be put
/// back from there; only files inside the agent's own conversation folder can go.
pub fn delete_conversation(agent: &str, cwd: &str, id: &str) -> Result<(), String> {
    let gone = || "Couldn't find that conversation.".to_string();
    if is_authored(id) {
        let path = authored_path(agent, cwd, id).filter(|p| p.is_file()).ok_or_else(gone)?;
        crate::util::to_recycle_bin(&path)?;
        crate::widget_workspace::forget_chat(cwd, id);
        return Ok(());
    }
    let root = match agent {
        "pi" => pi_sessions_dir(),
        "claude" => claude_projects_dir(),
        _ => return Err(gone()),
    };
    let path = conversation_path(agent, cwd, id).ok_or_else(gone)?.canonicalize().map_err(|_| gone())?;
    let root = root.canonicalize().map_err(|_| gone())?;
    if !path.starts_with(&root) || path.extension().map(|e| e != "jsonl").unwrap_or(true) {
        return Err(gone());
    }
    crate::util::to_recycle_bin(&path)
}

/// When the conversation was last written to (by anyone: Luna, Orca, a terminal).
pub fn conversation_mtime(agent: &str, cwd: &str, id: &str) -> Option<u64> {
    let p = conversation_path(agent, cwd, id)?;
    p.is_file().then(|| mtime_ms(&p))
}

// ---------- history (shown when you resume a conversation) ----------

pub fn load_history(agent: &str, cwd: &str, id: &str, limit: usize) -> Vec<HistoryItem> {
    let Some(path) = conversation_path(agent, cwd, id) else { return vec![] };
    let all = cached_history(format_of(agent, id), &path);
    all[all.len().saturating_sub(limit)..].to_vec()
}

/// Read a conversation ahead of time (outside the chat's lock), so showing it is quick.
pub fn warm_history(agent: &str, cwd: &str, id: &str) {
    if let Some(path) = conversation_path(agent, cwd, id) {
        cached_history(format_of(agent, id), &path);
    }
}

/// A whole long conversation takes a noticeable moment to read. The last few read are
/// kept while their file is unchanged (same size and time), so going back to one is quick.
fn cached_history(agent: &str, path: &Path) -> std::sync::Arc<Vec<HistoryItem>> {
    use std::sync::{Arc, Mutex};
    type Entry = (String, PathBuf, u64, Option<std::time::SystemTime>, Arc<Vec<HistoryItem>>);
    static CACHE: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
    let meta = std::fs::metadata(path).ok();
    let (len, modified) = (meta.as_ref().map_or(0, |m| m.len()), meta.as_ref().and_then(|m| m.modified().ok()));
    let same = |e: &Entry| e.0 == agent && e.1 == path;
    if meta.is_some() {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = cache.iter().find(|e| same(e) && e.2 == len && e.3 == modified) {
            return e.4.clone();
        }
    }
    let items = Arc::new(history_of(agent, path, usize::MAX));
    if meta.is_some() {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|e| !same(e));
        cache.insert(0, (agent.to_owned(), path.to_owned(), len, modified, items.clone()));
        cache.truncate(4);
    }
    items
}

/// What a tool answered, in Pi's file: often most of it, and never shown. Told from the start of
/// the line, without reading the rest. (Inside any text these quotes would be escaped.)
fn is_tool_result(line: &[u8]) -> bool {
    const ROLE: &[u8] = br#""message":{"role":"toolResult""#;
    line[..line.len().min(400)].windows(ROLE.len()).any(|w| w == ROLE)
}

/// What was said in a conversation file (the latest `limit` of it).
fn history_of(agent: &str, path: &Path, limit: usize) -> Vec<HistoryItem> {
    let Ok(f) = File::open(path) else { return vec![] };
    // Conversation selection runs off the UI thread. Read the whole provider history so
    // reopening Luna never presents a misleading partial transcript.
    let mut reader = BufReader::new(f);
    let mut items: Vec<HistoryItem> = vec![];
    // a reply's parts: its words, and a line for each tool it used (Pi and Claude Code
    // name the tool part and its input differently)
    let reply = |items: &mut Vec<HistoryItem>, blocks: &[Value], tool: &str, input: &str| {
        for b in blocks {
            match b.get("type").and_then(|t| t.as_str()) {
                Some("text") => {
                    if let Some(t) = b.get("text").and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty()) {
                        push_history(items, "assistant", t.to_string());
                    }
                }
                Some(t) if t == tool => {
                    let name = b.get("name").and_then(|n| n.as_str()).unwrap_or("tool");
                    push_history(items, "tool", tool_summary(name, b.get(input).unwrap_or(&Value::Null)));
                }
                _ => {}
            }
        }
    };

    // (one damaged line costs only itself, not the rest of the conversation)
    let mut line = Vec::new();
    loop {
        line.clear();
        if !reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) { break; }
        if agent == "pi" && is_tool_result(&line) { continue; }
        let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if agent == "pi" {
            if ty != "message" {
                continue;
            }
            let Some(m) = v.get("message") else { continue };
            match m.get("role").and_then(|r| r.as_str()) {
                Some("user") => {
                    if let Some(t) = m.get("content").and_then(text_of_content) {
                        push_history(&mut items, "user", t);
                    }
                }
                Some("assistant") => {
                    if let Some(Value::Array(blocks)) = m.get("content") {
                        reply(&mut items, blocks, "toolCall", "arguments");
                    }
                }
                _ => {}
            }
        } else {
            if v.get("isSidechain").and_then(|b| b.as_bool()).unwrap_or(false)
                || v.get("isMeta").and_then(|b| b.as_bool()).unwrap_or(false)
            {
                continue;
            }
            let Some(content) = v.get("message").and_then(|m| m.get("content")) else { continue };
            match ty {
                "user" => {
                    if let Some(t) = human_text(content) {
                        push_history(&mut items, "user", t);
                    }
                }
                "assistant" => {
                    if let Value::Array(blocks) = content {
                        reply(&mut items, blocks, "tool_use", "input");
                    }
                }
                _ => {}
            }
        }
    }
    let skip = items.len().saturating_sub(limit);
    items.into_iter().skip(skip).collect()
}

/// Add to a conversation's history; a reply's words in a row stay one bubble.
fn push_history(items: &mut Vec<HistoryItem>, role: &str, text: String) {
    if role == "assistant" {
        if let Some(last) = items.last_mut().filter(|l| l.role == "assistant") {
            last.text.push_str("\n\n");
            last.text.push_str(&text);
            return;
        }
    }
    items.push(HistoryItem { role: role.into(), text });
}

/// "Bash · npm test" style one-liner for a tool call.
pub fn tool_summary(name: &str, input: &Value) -> String {
    let pick = |keys: &[&str]| -> Option<String> {
        for k in keys {
            if let Some(s) = input.get(*k).and_then(|v| v.as_str()) {
                return Some(s.to_string());
            }
        }
        None
    };
    let detail = pick(&[
        "command", "file_path", "path", "pattern", "url", "query", "description", "prompt",
    ])
    .unwrap_or_default();
    if detail.is_empty() {
        name.to_string()
    } else {
        format!("{name} · {}", one_line(&detail, 90))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_search_matches_titles_not_message_text() {
        let root = std::env::temp_dir().join(format!("luna-title-search-{}", std::process::id()));
        let pi = root.join("pi");
        let group = pi.join("project");
        let claude = root.join("claude");
        std::fs::create_dir_all(&group).unwrap();
        let path = group.join("sample.jsonl");
        std::fs::write(&path, concat!(
            r#"{"type":"session","cwd":"/demo"}"#, "\n",
            r#"{"type":"session_info","name":"Indoor Herb Garden"}"#, "\n",
            r#"{"type":"message","message":{"role":"user","content":"Basil needs a window."}}"#, "\n",
            r#"{"type":"message","message":{"role":"assistant","content":"Copper watering can"}}"#,
        )).unwrap();
        let search = |q| search_title_roots(q, pi.clone(), claude.clone());
        assert_eq!(search("garden INDOOR").into_iter().map(|r| r.title).collect::<Vec<_>>(), ["Indoor Herb Garden"]);
        assert!(search("Copper").is_empty());
        assert!(search("Garden Basil").is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn terminal_sessions_in_flat_and_project_storage_are_scoped_by_working_folder() {
        let _env = crate::tests::env_lock();
        let root = std::env::temp_dir().join(format!("luna-terminal-sessions-{}", std::process::id()));
        let cwd = if cfg!(windows) { r"F:\Desk\Café Work" } else { "/desk/Café Work" };
        let other = if cfg!(windows) { r"F:\Desk\Sibling" } else { "/desk/sibling" };
        let group = root.join(pi_folder_name(cwd));
        std::fs::create_dir_all(&group).unwrap();
        let fixture = |file: &Path, cwd: &str, prompt: &str| {
            let header = serde_json::json!({"type": "session", "version": 3, "cwd": cwd});
            let prompt = serde_json::to_string_pretty(&serde_json::json!({"type": "message", "message": {"role": "user", "content": prompt}})).unwrap();
            let prompt = prompt.lines().map(str::trim).collect::<Vec<_>>().join(" ");
            std::fs::write(file, format!("{header}\n{prompt}\n")).unwrap();
        };
        let flat = root.join("terminal-flat.jsonl");
        fixture(&flat, cwd, "From a custom Pi session directory");
        fixture(&group.join("terminal-default.jsonl"), cwd, "From a checkout");
        fixture(&group.join("wrong-owner.jsonl"), other, "Do not list this under the wrong folder");
        fixture(&root.join("unrelated.jsonl"), other, "From another checkout");
        let old = std::env::var_os(PI_SESSION_DIR);
        std::env::set_var(PI_SESSION_DIR, &root);
        let rows = list_conversations("pi", cwd);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|c| c.id == flat.to_string_lossy() && c.title == "From a custom Pi session directory"));
        let id = flat.to_string_lossy();
        assert_eq!(load_history("pi", cwd, &id, usize::MAX)[0].text, "From a custom Pi session directory");
        let search = search_title_roots("custom Pi", root.clone(), root.join("unused"));
        assert_eq!(search.len(), 1);
        assert_eq!(search[0].cwd, crate::util::native_path(cwd));
        if let Some(old) = old { std::env::set_var(PI_SESSION_DIR, old); } else { std::env::remove_var(PI_SESSION_DIR); }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folder_names_match_the_tools() {
        assert_eq!(pi_folder_name(r"F:\Tinkering Mosslax\Second Brain"), "--F--Tinkering Mosslax-Second Brain--");
        assert_eq!(pi_folder_name("/home/me/proj"), "--home-me-proj--");
        assert_eq!(claude_folder_name(r"F:\Tinkering Mosslax\Sur Le Papier"), "F--Tinkering-Mosslax-Sur-Le-Papier");
        assert_eq!(claude_folder_name(r"e:\FYP\fyp"), "e--FYP-fyp");
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn reopening_can_load_the_whole_conversation_not_only_the_tail() {
        let path = std::env::temp_dir().join(format!("luna-whole-history-{}.jsonl", std::process::id()));
        let mut lines = Vec::new();
        for i in 0..80 {
            lines.push(format!(r#"{{"type":"message","message":{{"role":"user","content":"question {i}"}}}}"#));
            lines.push(format!(r#"{{"type":"message","message":{{"role":"assistant","content":[{{"type":"text","text":"answer {i}"}}]}}}}"#));
        }
        std::fs::write(&path, lines.join("\n")).unwrap();
        let all = history_of("pi", &path, usize::MAX);
        assert_eq!(all.len(), 160);
        assert_eq!(all.first().unwrap().text, "question 0");
        assert_eq!(all.last().unwrap().text, "answer 79");
        assert_eq!(history_of("pi", &path, 5).first().unwrap().text, "answer 77");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn tool_answers_are_passed_over_and_a_damaged_line_costs_only_itself() {
        let path = std::env::temp_dir().join(format!("luna-tool-history-{}.jsonl", std::process::id()));
        let mut file = Vec::new();
        file.extend_from_slice(br#"{"type":"message","id":"1","message":{"role":"user","content":"say \"message\":{\"role\":\"toolResult\""}}"#);
        file.extend_from_slice(b"\n{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"\xff\"}}\n");
        file.extend_from_slice(br#"{"type":"message","id":"2","parentId":"1","message":{"role":"toolResult","content":[{"type":"text","text":"a long answer"}]}}"#);
        file.extend_from_slice(b"\r\n");
        file.extend_from_slice(br#"{"type":"message","id":"3","message":{"role":"assistant","content":[{"type":"text","text":"Done."}]}}"#);
        std::fs::write(&path, file).unwrap();
        let all = history_of("pi", &path, usize::MAX);
        let _ = std::fs::remove_file(path);
        assert_eq!(all.iter().map(|i| (i.role.as_str(), i.text.as_str())).collect::<Vec<_>>(),
            [("user", r#"say "message":{"role":"toolResult""#), ("assistant", "Done.")]);
    }

    #[test]
    fn an_unchanged_conversation_is_read_once_and_a_changed_one_again() {
        let path = std::env::temp_dir().join(format!("luna-cached-history-{}.jsonl", std::process::id()));
        let line = |r: &str, t: &str| format!(r#"{{"type":"message","message":{{"role":"{r}","content":"{t}"}}}}"#);
        std::fs::write(&path, line("user", "first")).unwrap();
        let a = cached_history("pi", &path);
        assert!(std::sync::Arc::ptr_eq(&a, &cached_history("pi", &path)), "unchanged: not read again");
        std::fs::write(&path, [line("user", "first"), line("user", "second")].join("\n")).unwrap();
        let b = cached_history("pi", &path);
        assert_eq!(b.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["first", "second"], "a grown file is read again");
        let id = path.to_string_lossy().into_owned();
        assert_eq!(load_history("pi", "", &id, 1).first().unwrap().text, "second");
        let _ = std::fs::remove_file(&path);
        assert!(cached_history("pi", &path).is_empty(), "a missing file is not served from memory");
    }
}

#[cfg(test)]
mod title_tests {
    use super::readable;

    #[test]
    fn a_skill_or_command_reads_as_what_you_typed() {
        let pi = "<skill name=\"review\" location=\"/home/me/.pi/skills/review/SKILL.md\">\n# Review\nCheck the diff...\n</skill>\n\nthe parser changes";
        assert_eq!(readable(pi), "/review the parser changes");
        assert_eq!(readable("<skill name=\"standup\">x</skill>"), "/standup");
        let claude = "<command-message>review is running</command-message>\n<command-name>/review</command-name>\n<command-args>src/lib.rs</command-args>";
        assert_eq!(readable(claude), "/review src/lib.rs");
        assert_eq!(readable("  Fix the flaky test  "), "Fix the flaky test");
    }
}

#[cfg(test)]
mod compaction_title_tests {
    use super::*;

    fn titled(dir: &str, lines: &[&str]) -> Option<String> {
        let path = std::env::temp_dir().join(format!("luna-title-{}-{dir}.jsonl", std::process::id()));
        std::fs::write(&path, lines.join("
")).unwrap();
        let t = if dir == "pi" { pi_title(&path) } else { claude_title(&path) };
        let _ = std::fs::remove_file(&path);
        t
    }

    #[test]
    fn a_compaction_summary_never_names_a_conversation() {
        let summary = "The conversation history before this point was compacted into the following summary:

<summary>## Goal</summary>";
        let claude = [
            format!(r#"{{"type":"user","message":{{"content":[{{"type":"text","text":{}}}]}}}}"#, serde_json::json!(summary)),
            r#"{"type":"user","message":{"content":"please carry on"}}"#.to_string(),
        ];
        let refs: Vec<&str> = claude.iter().map(String::as_str).collect();
        assert_eq!(titled("claude", &refs).as_deref(), Some("please carry on"));
        let pi = [
            format!(r#"{{"type":"message","message":{{"role":"user","content":{}}}}}"#, serde_json::json!(summary)),
            r#"{"type":"message","message":{"role":"user","content":"please carry on"}}"#.to_string(),
        ];
        let refs: Vec<&str> = pi.iter().map(String::as_str).collect();
        assert_eq!(titled("pi", &refs).as_deref(), Some("please carry on"));
        // the shared rule: a given name wins, a summary is skipped, else what was first said
        assert_eq!(conversation_name(Some("Mine"), Some("Fix login flow"), Some("hello")).as_deref(), Some("Mine"));
        assert_eq!(conversation_name(None, Some("Fix login flow"), Some("hello")).as_deref(), Some("Fix login flow"));
        assert_eq!(conversation_name(Some(summary), None, Some("hello")).as_deref(), Some("hello"));
        assert_eq!(conversation_name(Some("  "), None, None), None);
        // an added agent: the name you gave, then Luna's short title, then what the agent reports
        assert_eq!(acp_title("custom:none", "no-such-session", Some("Reported title")), "Reported title");
        let first = Some("Could you help me check whether pi is running");
        // just your first words: Luna's title shows
        assert_eq!(pick_acp_title(Some("Checking Pi status"), first, Some("Could you help me check whe…")), "Checking Pi status");
        // a name you gave inside the agent wins
        assert_eq!(pick_acp_title(Some("Checking Pi status"), first, Some("My Pi notes")), "My Pi notes");
        // nothing of Luna's yet (or an older entry): what the agent reports
        assert_eq!(pick_acp_title(None, None, Some("Whatever it says")), "Whatever it says");
        assert_eq!(pick_acp_title(Some("Checking Pi status"), None, Some("Whatever it says")), "Checking Pi status");
        assert_eq!(acp_title("custom:none", "no-such-session", None), "Untitled conversation");
    }
}

#[cfg(test)]
mod delete_tests {
    use super::*;

    #[test]
    fn deleting_only_reaches_the_agents_own_conversations() {
        let _env = crate::tests::env_lock();
        let root = std::env::temp_dir().join(format!("luna-pi-del-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("--proj--")).unwrap();
        std::env::set_var("PI_CODING_AGENT_SESSION_DIR", &root);
        let conv = root.join("--proj--").join("a.jsonl");
        std::fs::write(&conv, "{}").unwrap();
        let outside = std::env::temp_dir().join(format!("luna-outside-{}.jsonl", std::process::id()));
        std::fs::write(&outside, "{}").unwrap();
        // something outside Pi's folder is refused, and kept
        assert!(delete_conversation("pi", "/proj", &outside.to_string_lossy()).is_err());
        assert!(outside.is_file());
        // a conversation of its own goes
        delete_conversation("pi", "/proj", &conv.to_string_lossy()).unwrap();
        assert!(!conv.exists());
        std::env::remove_var("PI_CODING_AGENT_SESSION_DIR");
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&root);
    }
}
