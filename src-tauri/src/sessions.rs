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
    /// Written to in the last 2 minutes: it may be open in Orca right now.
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
        "codex" => list_codex(cwd),
        _ => vec![], // other agents you add don't keep conversations Luna can read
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
    type Cache = HashMap<PathBuf, (u64, u64, Option<String>)>;
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let len = std::fs::metadata(path).ok()?.len();
    let key = (len, mtime_ms(path));
    if let Ok(mut c) = CACHE.lock() {
        if let Some((l, m, t)) = c.get_or_insert_with(HashMap::new).get(path) {
            if (*l, *m) == key {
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
        map.insert(path.to_path_buf(), (key.0, key.1, title.clone()));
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
                        if !s.trim().is_empty() && (ty == "custom-title" || named.is_none()) {
                            named = Some(s.to_string());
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
                if let Some(t) = v.get("message").and_then(|m| m.get("content")).and_then(human_text) {
                    first_user = Some(t);
                }
            }
            _ => {}
        }
    }
    named
        .or(summary)
        .or(first_user)
        .map(|t| one_line(&t, 140))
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
                        if !t.trim().is_empty() {
                            first_user = Some(t);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    name.or(first_user)
        .map(|t| one_line(&t, 140))
        .or_else(|| (!whole).then(|| "Untitled conversation".to_string()))
}

// ---------- Codex ----------
// Codex keeps every conversation in $CODEX_HOME/sessions/YYYY/MM/DD/rollout-…-<id>.jsonl;
// its first line ("session_meta") names the conversation and the folder it ran in.

fn codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|| home_dir().join(".codex"))
}

/// Every Codex conversation file, newest first.
fn codex_files() -> Vec<(PathBuf, u64)> {
    let mut out = vec![];
    let mut stack = vec![(codex_home().join("sessions"), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && depth < 3 {
                stack.push((p, depth + 1));
            } else if p.extension().map(|x| x == "jsonl").unwrap_or(false) {
                let m = mtime_ms(&p);
                out.push((p, m));
            }
        }
    }
    out.sort_by_key(|(_, m)| std::cmp::Reverse(*m));
    out
}

/// A Codex conversation's id and folder, from its first line.
fn codex_meta(path: &Path) -> Option<(String, String)> {
    let f = File::open(path).ok()?;
    let first = BufReader::new(f).lines().next()?.ok()?;
    let v: Value = serde_json::from_str(&first).ok()?;
    let p = v.get("payload")?;
    Some((p.get("id")?.as_str()?.to_string(), p.get("cwd")?.as_str()?.to_string()))
}

fn list_codex(cwd: &str) -> Vec<Conversation> {
    let want = path_key(cwd);
    let now = now_ms();
    let mut out = vec![];
    for (f, updated_ms) in codex_files() {
        if out.len() >= MAX_LISTED {
            break;
        }
        let Some((id, dir)) = codex_meta(&f) else { continue };
        if path_key(&dir) != want {
            continue;
        }
        let Some(title) = cached_title(&f, codex_title) else { continue }; // nothing said yet
        out.push(Conversation { id, title, updated_ms, recent: now.saturating_sub(updated_ms) < 120_000 });
    }
    out
}

/// What you typed in a Codex message line (not the context Codex adds itself, in tags).
fn codex_user_text(v: &Value) -> Option<String> {
    let p = v.get("payload")?;
    if v.get("type")?.as_str()? != "response_item" || p.get("type")?.as_str()? != "message" || p.get("role")?.as_str()? != "user" {
        return None;
    }
    let text: String = p.get("content")?.as_array()?.iter().filter_map(|b| b.get("text").and_then(|t| t.as_str())).collect::<Vec<_>>().join("\n");
    let text = readable(&text);
    (!text.trim().is_empty() && !text.trim_start().starts_with('<')).then_some(text)
}

fn codex_title(path: &Path) -> Option<String> {
    let (lines, _) = head_tail_lines(path)?;
    lines.iter().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find_map(|v| codex_user_text(&v)).map(|t| one_line(&t, 140))
}

/// The conversation Codex started in `cwd` since `since_ms` (the one a first message made).
pub fn newest_codex_conversation(cwd: &str, since_ms: u64) -> Option<String> {
    let want = path_key(cwd);
    codex_files()
        .into_iter()
        .take_while(|(_, m)| *m + 2_000 >= since_ms)
        .find_map(|(f, _)| codex_meta(&f).filter(|(_, dir)| path_key(dir) == want).map(|(id, _)| id))
}

/// Where a conversation's file lives (Claude: by session id; Pi: the id is the path).
fn conversation_path(agent: &str, cwd: &str, id: &str) -> Option<PathBuf> {
    match agent {
        "pi" => Some(PathBuf::from(id)),
        "claude" => find_session_dir(&claude_projects_dir(), &claude_folder_name(cwd), cwd).map(|d| d.join(format!("{id}.jsonl"))),
        "codex" => codex_files().into_iter().map(|(f, _)| f).find(|f| f.to_string_lossy().ends_with(&format!("-{id}.jsonl"))),
        _ => None,
    }
}

/// Delete a conversation. Its file goes to the Recycle Bin (on Windows), so it can be put
/// back from there; only files inside the agent's own conversation folder can go.
pub fn delete_conversation(agent: &str, cwd: &str, id: &str) -> Result<(), String> {
    let gone = || "Couldn't find that conversation.".to_string();
    let root = match agent {
        "pi" => pi_sessions_dir(),
        "claude" => claude_projects_dir(),
        "codex" => codex_home().join("sessions"),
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

/// Folders that already have conversations (used when Orca's list can't be read).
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
    let Some(path) = conversation_path(agent, cwd, id) else { return vec![] };
    let Ok(mut f) = File::open(&path) else { return vec![] };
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
    let push = |items: &mut Vec<HistoryItem>, role: &str, text: String| {
        // Merge consecutive assistant text chunks into one bubble.
        if role == "assistant" {
            if let Some(last) = items.last_mut() {
                if last.role == "assistant" {
                    last.text.push_str("\n\n");
                    last.text.push_str(&text);
                    return;
                }
            }
        }
        items.push(HistoryItem { role: role.into(), text });
    };

    for line in (&mut reader).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if agent == "codex" {
            if let Some(t) = codex_user_text(&v) {
                push(&mut items, "user", t);
                continue;
            }
            let Some(p) = v.get("payload").filter(|_| ty == "response_item") else { continue };
            match p.get("type").and_then(|t| t.as_str()) {
                Some("message") if p.get("role").and_then(|r| r.as_str()) == Some("assistant") => {
                    if let Some(Value::Array(blocks)) = p.get("content") {
                        let t: Vec<&str> = blocks.iter().filter_map(|b| b.get("text").and_then(|t| t.as_str())).collect();
                        if !t.is_empty() && !t.join("").trim().is_empty() {
                            push(&mut items, "assistant", t.join("\n"));
                        }
                    }
                }
                Some("function_call") => {
                    let name = p.get("name").and_then(|n| n.as_str()).unwrap_or("tool");
                    let args = p.get("arguments").and_then(|a| a.as_str()).and_then(|a| serde_json::from_str::<Value>(a).ok()).unwrap_or(Value::Null);
                    push(&mut items, "tool", tool_summary(name, &args));
                }
                _ => {}
            }
        } else if agent == "pi" {
            if ty != "message" {
                continue;
            }
            let Some(m) = v.get("message") else { continue };
            match m.get("role").and_then(|r| r.as_str()) {
                Some("user") => {
                    if let Some(t) = m.get("content").and_then(text_of_content) {
                        push(&mut items, "user", t);
                    }
                }
                Some("assistant") => {
                    if let Some(Value::Array(blocks)) = m.get("content") {
                        for b in blocks {
                            match b.get("type").and_then(|t| t.as_str()) {
                                Some("text") => {
                                    if let Some(t) = b.get("text").and_then(|t| t.as_str()) {
                                        if !t.trim().is_empty() {
                                            push(&mut items, "assistant", t.to_string());
                                        }
                                    }
                                }
                                Some("toolCall") => {
                                    let name = b.get("name").and_then(|n| n.as_str()).unwrap_or("tool");
                                    let args = b.get("arguments").cloned().unwrap_or(Value::Null);
                                    push(&mut items, "tool", tool_summary(name, &args));
                                }
                                _ => {}
                            }
                        }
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
                        push(&mut items, "user", t);
                    }
                }
                "assistant" => {
                    if let Value::Array(blocks) = content {
                        for b in blocks {
                            match b.get("type").and_then(|t| t.as_str()) {
                                Some("text") => {
                                    if let Some(t) = b.get("text").and_then(|t| t.as_str()) {
                                        if !t.trim().is_empty() {
                                            push(&mut items, "assistant", t.to_string());
                                        }
                                    }
                                }
                                Some("tool_use") => {
                                    let name = b.get("name").and_then(|n| n.as_str()).unwrap_or("tool");
                                    let input = b.get("input").cloned().unwrap_or(Value::Null);
                                    push(&mut items, "tool", tool_summary(name, &input));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let skip = items.len().saturating_sub(limit);
    items.into_iter().skip(skip).collect()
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

#[cfg(test)]
mod codex_tests {
    use super::*;
    use serde_json::json;

    /// A conversation file the way Codex writes them.
    fn write_session(home: &Path, id: &str, cwd: &str, said: &str, replied: &str) {
        let dir = home.join("sessions").join("2026").join("11").join("30");
        std::fs::create_dir_all(&dir).unwrap();
        let lines = [
            json!({ "type": "session_meta", "payload": { "id": id, "cwd": cwd, "originator": "codex_exec" } }),
            json!({ "type": "response_item", "payload": { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "<environment_context>...</environment_context>" }] } }),
            json!({ "type": "response_item", "payload": { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": said }] } }),
            json!({ "type": "response_item", "payload": { "type": "function_call", "name": "shell", "arguments": "{\"command\":[\"cargo\",\"test\"]}" } }),
            json!({ "type": "response_item", "payload": { "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": replied }] } }),
        ];
        let body: String = lines.iter().map(|l| l.to_string() + "\n").collect();
        std::fs::write(dir.join(format!("rollout-2026-11-30T13-36-48-{id}.jsonl")), body).unwrap();
    }

    #[test]
    fn codex_conversations_are_listed_titled_and_read() {
        let _env = crate::tests::env_lock();
        let home = std::env::temp_dir().join(format!("luna-codex-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::env::set_var("CODEX_HOME", &home);
        write_session(&home, "01a2-aaaa", "/work/notes", "Fix the flaky test", "Done: the test waits for the file now.");
        write_session(&home, "01a2-bbbb", "/work/other", "Elsewhere", "x");
        let list = list_conversations("codex", "/work/notes");
        assert_eq!(list.len(), 1, "only this project's: {list:?}");
        assert_eq!(list[0].id, "01a2-aaaa");
        assert_eq!(list[0].title, "Fix the flaky test");
        let h = load_history("codex", "/work/notes", "01a2-aaaa", 40);
        let roles: Vec<&str> = h.iter().map(|i| i.role.as_str()).collect();
        assert_eq!(roles, ["user", "tool", "assistant"], "{h:?}");
        assert_eq!(h[2].text, "Done: the test waits for the file now.");
        // the one a first message just made
        assert_eq!(newest_codex_conversation("/work/notes", 0).as_deref(), Some("01a2-aaaa"));
        assert_eq!(newest_codex_conversation("/work/none", 0), None);
        // and it can be deleted
        delete_conversation("codex", "/work/notes", "01a2-aaaa").unwrap();
        assert!(list_conversations("codex", "/work/notes").is_empty());
        std::env::remove_var("CODEX_HOME");
        let _ = std::fs::remove_dir_all(&home);
    }
}
