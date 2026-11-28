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
use std::io::{BufRead, BufReader};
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
    let t = text_of_content(content)?;
    let t = t.trim();
    if t.is_empty() || t.starts_with('<') {
        return None;
    }
    Some(t.to_string())
}

// ---------- listing ----------

pub fn list_conversations(agent: &str, cwd: &str) -> Vec<Conversation> {
    let mut out = match agent {
        "pi" => list_pi(cwd),
        _ => list_claude(cwd),
    };
    out.sort_by(|a, b| b.updated_ms.cmp(&a.updated_ms));
    out.truncate(60);
    out
}

fn list_claude(cwd: &str) -> Vec<Conversation> {
    let root = claude_projects_dir();
    let Some(dir) = find_session_dir(&root, &claude_folder_name(cwd), cwd) else { return vec![] };
    let now = now_ms();
    let mut out = vec![];
    for f in jsonl_files(&dir) {
        let Some(id) = f.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
        let Some(title) = claude_title(&f) else { continue };
        let updated_ms = mtime_ms(&f);
        out.push(Conversation { id, title, updated_ms, recent: now.saturating_sub(updated_ms) < 120_000 });
    }
    out
}

fn claude_title(path: &Path) -> Option<String> {
    let f = File::open(path).ok()?;
    let mut first_user: Option<String> = None;
    let mut named: Option<String> = None;
    let mut summary: Option<String> = None;
    for line in BufReader::new(f).lines().flatten() {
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
    named.or(summary).or(first_user).map(|t| one_line(&t, 80))
}

fn list_pi(cwd: &str) -> Vec<Conversation> {
    let root = pi_sessions_dir();
    let Some(dir) = find_session_dir(&root, &pi_folder_name(cwd), cwd) else { return vec![] };
    let now = now_ms();
    let mut out = vec![];
    for f in jsonl_files(&dir) {
        let title = pi_title(&f).unwrap_or_else(|| "(empty conversation)".into());
        if title == "(empty conversation)" {
            continue;
        }
        let updated_ms = mtime_ms(&f);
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
    let f = File::open(path).ok()?;
    let mut first_user: Option<String> = None;
    let mut name: Option<String> = None;
    for line in BufReader::new(f).lines().flatten() {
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
                        if !t.trim().is_empty() {
                            first_user = Some(t);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    name.or(first_user).map(|t| one_line(&t, 80))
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
    let path = match agent {
        "pi" => PathBuf::from(id),
        _ => {
            let root = claude_projects_dir();
            match find_session_dir(&root, &claude_folder_name(cwd), cwd) {
                Some(d) => d.join(format!("{id}.jsonl")),
                None => return vec![],
            }
        }
    };
    let Ok(f) = File::open(&path) else { return vec![] };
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

    for line in BufReader::new(f).lines().flatten() {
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
