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

pub fn claude_projects_dir() -> PathBuf {
    match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d).join("projects"),
        _ => home_dir().join(".claude").join("projects"),
    }
}

pub fn pi_sessions_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PI_CODING_AGENT_SESSION_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    if let Some(d) = std::env::var_os("PI_CODING_AGENT_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d).join("sessions");
    }
    home_dir().join(".pi").join("agent").join("sessions")
}

pub fn claude_folder_name(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

pub fn pi_folder_name(cwd: &str) -> String {
    let trimmed = cwd.strip_prefix('/').or_else(|| cwd.strip_prefix('\\')).unwrap_or(cwd);
    let body: String = trimmed
        .chars()
        .map(|c| if c == '/' || c == '\\' || c == ':' { '-' } else { c })
        .collect();
    format!("--{body}--")
}

fn jsonl_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|e| e == "jsonl").unwrap_or(false))
        .collect()
}

/// Read the `cwd` recorded inside a conversation file (first few lines only).
fn cwd_in_file(path: &Path) -> Option<String> {
    let f = File::open(path).ok()?;
    for line in BufReader::new(f).lines().take(60).flatten() {
        if !line.contains("\"cwd\"") {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(&line) {
            if let Some(c) = v.get("cwd").and_then(|c| c.as_str()) {
                return Some(c.to_string());
            }
        }
    }
    None
}

/// Find the folder holding conversations for `cwd`: try the expected name, then scan
/// (long paths are shortened by the tools, and the name can't always be predicted).
fn find_session_dir(root: &Path, expected: &str, cwd: &str) -> Option<PathBuf> {
    let direct = root.join(expected);
    if direct.is_dir() {
        return Some(direct);
    }
    // Case-insensitive name match (Windows drive letters can differ in case).
    let want = path_key(cwd);
    let rd = std::fs::read_dir(root).ok()?;
    let mut candidates = vec![];
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if name.eq_ignore_ascii_case(expected) {
            return Some(p);
        }
        // Only open files of folders whose name could plausibly match.
        let prefix_len = expected.len().min(40);
        if name.len() >= prefix_len
            && name[..prefix_len.min(name.len())].eq_ignore_ascii_case(&expected[..prefix_len])
        {
            candidates.push(p);
        }
    }
    for p in candidates {
        if let Some(f) = jsonl_files(&p).first() {
            if cwd_in_file(f).map(|c| path_key(&c) == want).unwrap_or(false) {
                return Some(p);
            }
        }
    }
    None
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
    out.sort_by_key(|c| std::cmp::Reverse(c.updated_ms));
    out.truncate(MAX_LISTED);
    out
}

/// How many conversations the picker shows (newest first).
const MAX_LISTED: usize = 400;
/// Titles only need the start and the end of a file; long conversations can be many MB.
const HEAD_BYTES: u64 = 256 * 1024;
const TAIL_BYTES: u64 = 256 * 1024;
/// Resuming shows recent history only, so very large files are read from this far before the end.
const HISTORY_TAIL_BYTES: u64 = 4 * 1024 * 1024;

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
fn newest_first(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut files: Vec<(PathBuf, u64)> = jsonl_files(dir)
        .into_iter()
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
    let Some(dir) = find_session_dir(&root, &claude_folder_name(cwd), cwd) else { return vec![] };
    let now = now_ms();
    let mut out = vec![];
    for (f, updated_ms) in newest_first(&dir) {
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
        let is_user = first_user.is_none() && line.contains("\"type\":\"user\"");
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
    let Some(dir) = find_session_dir(&root, &pi_folder_name(cwd), cwd) else { return vec![] };
    let now = now_ms();
    let mut out = vec![];
    for (f, updated_ms) in newest_first(&dir) {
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
        let is_user = first_user.is_none() && line.contains("\"role\":\"user\"");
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

/// A conversation that matches a search: whose it is, where, and the words that matched.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub agent: String,
    pub cwd: String,
    pub id: String,
    pub title: String,
    pub updated_ms: u64,
    /// The part of it that matched (empty when it was the title).
    pub snippet: String,
}

/// Each conversation's words (what you and the agent said), kept while its file is unchanged.
type Words = std::collections::HashMap<PathBuf, (u64, std::sync::Arc<Vec<String>>)>;
static WORDS: std::sync::Mutex<Option<Words>> = std::sync::Mutex::new(None);

fn words_of(agent: &str, path: &Path, mtime: u64) -> std::sync::Arc<Vec<String>> {
    if let Some((m, w)) = WORDS.lock().ok().and_then(|c| c.as_ref().and_then(|c| c.get(path).cloned())) {
        if m == mtime {
            return w;
        }
    }
    let said: Vec<String> = history_of(agent, path, usize::MAX).into_iter().filter(|h| h.role != "tool").map(|h| h.text).collect();
    let said = std::sync::Arc::new(said);
    if let Ok(mut c) = WORDS.lock() {
        c.get_or_insert_with(Default::default).insert(path.to_path_buf(), (mtime, said.clone()));
    }
    said
}

/// Does every word appear (any case)?
pub fn matches(text: &str, words: &[String]) -> bool {
    let t = text.to_lowercase();
    words.iter().all(|w| t.contains(w.as_str()))
}

/// The words around where `word` is in `text`, on one line.
fn around(text: &str, word: &str) -> String {
    let flat = one_line(text, usize::MAX);
    let lower: Vec<char> = flat.to_lowercase().chars().collect();
    let chars: Vec<char> = flat.chars().collect();
    let w: Vec<char> = word.chars().collect();
    let at = (0..lower.len().saturating_sub(w.len() - 1)).find(|&i| lower[i..].starts_with(&w)).unwrap_or(0);
    // lowercasing can change a text's length; where it does, start from the beginning
    let at = if lower.len() == chars.len() { at } else { 0 };
    let start = at.saturating_sub(40);
    let start = (start..at).find(|&i| i == 0 || chars[i - 1] == ' ').unwrap_or(start);
    let piece: String = chars[start..].iter().take(140).collect();
    let piece = if chars.len() - start > 140 { format!("{}…", piece.trim_end()) } else { piece };
    if start > 0 { format!("…{piece}") } else { piece }
}

/// Every Pi and Claude Code conversation (in any folder) where all the words appear: in its
/// title, or in what was said. Newest first.
pub fn search(query: &str) -> Vec<Found> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    type TitleOf = fn(&Path) -> Option<String>;
    let kinds: [(&str, PathBuf, TitleOf); 2] = [("pi", pi_sessions_dir(), pi_title), ("claude", claude_projects_dir(), claude_title)];
    for (agent, root, title_of) in kinds {
        let Ok(dirs) = std::fs::read_dir(&root) else { continue };
        for dir in dirs.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            for (f, updated_ms) in newest_first(&dir) {
                let Some(title) = cached_title(&f, title_of) else { continue };
                let said = words_of(agent, &f, updated_ms);
                let everything = format!("{title}\n{}", said.join("\n"));
                if !matches(&everything, &words) {
                    continue;
                }
                let Some(cwd) = cwd_in_file(&f) else { continue };
                // the line that says the most of what you looked for
                let best = said.iter().max_by_key(|t| {
                    let l = t.to_lowercase();
                    words.iter().filter(|w| l.contains(w.as_str())).count()
                });
                let snippet = match best.filter(|t| !matches(&title, &words) && t.to_lowercase().contains(words[0].as_str())) {
                    Some(t) => around(t, &words[0]),
                    None => String::new(),
                };
                let id = if agent == "pi" { f.to_string_lossy().to_string() } else { f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() };
                out.push(Found { agent: agent.into(), cwd: crate::util::native_path(&cwd), id, title, updated_ms, snippet });
            }
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.updated_ms));
    out.truncate(MAX_FOUND);
    out
}

/// How many results a search shows.
pub const MAX_FOUND: usize = 60;

/// Where a conversation's file lives (Claude: by session id; Pi: the id is the path).
fn conversation_path(agent: &str, cwd: &str, id: &str) -> Option<PathBuf> {
    match agent {
        "pi" => Some(PathBuf::from(id)),
        "claude" => find_session_dir(&claude_projects_dir(), &claude_folder_name(cwd), cwd).map(|d| d.join(format!("{id}.jsonl"))),
        _ => None,
    }
}

/// Read just one saved title, even if the conversation is too old for the picker list.
pub fn conversation_title(agent: &str, cwd: &str, id: &str) -> Option<String> {
    if cwd.is_empty() || id.is_empty() {
        return None;
    }
    let parser = match agent {
        "pi" => pi_title,
        "claude" => claude_title,
        _ => return None,
    };
    let path = conversation_path(agent, cwd, id)?;
    if path.extension()? != "jsonl" {
        return None;
    }
    cached_title(&path, parser).filter(|title| !title.trim().is_empty())
}

/// Delete a conversation. Its file goes to the Recycle Bin (on Windows), so it can be put
/// back from there; only files inside the agent's own conversation folder can go.
pub fn delete_conversation(agent: &str, cwd: &str, id: &str) -> Result<(), String> {
    let gone = || "Couldn't find that conversation.".to_string();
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

/// Local folders that already have conversations.
pub fn folders_with_conversations() -> Vec<String> {
    let mut out = vec![];
    for root in [claude_projects_dir(), pi_sessions_dir()] {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let mut files = jsonl_files(&p);
            files.sort_by_key(|f| std::cmp::Reverse(mtime_ms(f)));
            if let Some(cwd) = files.iter().take(3).find_map(|f| cwd_in_file(f)) {
                out.push(crate::util::native_path(&cwd));
            }
        }
    }
    out
}

// ---------- history (shown when you resume a conversation) ----------

pub fn load_history(agent: &str, cwd: &str, id: &str, limit: usize) -> Vec<HistoryItem> {
    conversation_path(agent, cwd, id).map(|p| history_of(agent, &p, limit)).unwrap_or_default()
}

/// What was said in a conversation file (the latest `limit` of it).
fn history_of(agent: &str, path: &Path, limit: usize) -> Vec<HistoryItem> {
    let Ok(mut f) = File::open(path) else { return vec![] };
    // Only the recent part matters; skip the start of very large files.
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut reader = if len > HISTORY_TAIL_BYTES {
        use std::io::{Seek, SeekFrom};
        let _ = f.seek(SeekFrom::Start(len - HISTORY_TAIL_BYTES));
        let mut r = BufReader::new(f);
        let mut partial = Vec::new();
        let _ = r.read_until(b'\n', &mut partial); // drop the cut line
        r
    } else {
        BufReader::new(f)
    };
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

    for line in (&mut reader).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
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
    fn folder_names_match_the_tools() {
        assert_eq!(pi_folder_name(r"F:\Tinkering Mosslax\Second Brain"), "--F--Tinkering Mosslax-Second Brain--");
        assert_eq!(pi_folder_name("/home/me/proj"), "--home-me-proj--");
        assert_eq!(claude_folder_name(r"F:\Tinkering Mosslax\Sur Le Papier"), "F--Tinkering-Mosslax-Sur-Le-Papier");
        assert_eq!(claude_folder_name(r"e:\FYP\fyp"), "e--FYP-fyp");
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
