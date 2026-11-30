//! Where projects come from:
//! 1. Orca's own saved list (%APPDATA%\orca\profiles\<active>\profile-state.db, `repos` row).
//! 2. Folders you add by hand in Luna's settings.
//! 3. If Orca's list can't be read: folders that already have Claude Code / Pi conversations.

use crate::util::{hide_console, native_path, path_key};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub name: String,
    pub path: String,
    /// "orca" | "added" | "found"
    pub source: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub is_main: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProjectList {
    pub projects: Vec<Project>,
    /// Human-readable note about where the list came from.
    pub orca_status: String,
    /// Orca itself is installed where Luna can find it (else its location can be set).
    pub orca_found: bool,
}

pub fn orca_data_dir() -> Option<PathBuf> {
    let base = dirs::config_dir()?;
    for name in ["orca", "Orca"] {
        let p = base.join(name);
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Orca keeps repos in an SQLite file. Orca may be running and writing to it, so we
/// open it read-only; if that fails we read a private copy instead.
fn read_repos_from_db(db: &Path) -> Result<Value, String> {
    use rusqlite::{Connection, OpenFlags};
    let query = |conn: &Connection| -> Result<Value, String> {
        let payload: String = conn
            .query_row(
                "SELECT payload FROM profile_state_documents WHERE domain = 'repos'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        serde_json::from_str(&payload).map_err(|e| e.to_string())
    };

    let direct = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| e.to_string())
    .and_then(|c| {
        let _ = c.busy_timeout(std::time::Duration::from_millis(1500));
        query(&c)
    });
    if direct.is_ok() {
        return direct;
    }

    // Fallback: copy db (+ WAL) to a temp folder and read the copy.
    let tmp = std::env::temp_dir().join(format!("luna-orca-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let copy = tmp.join("profile-state.db");
    std::fs::copy(db, &copy).map_err(|e| e.to_string())?;
    // Copy the WAL (recent changes) but not the -shm index: a copy of the index taken while
    // Orca writes can be out of step, and SQLite rebuilds it from the WAL anyway.
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    if wal.exists() {
        let _ = std::fs::copy(&wal, tmp.join("profile-state.db-wal"));
    }
    let result = Connection::open(&copy).map_err(|e| e.to_string()).and_then(|c| query(&c));
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// Returns (repos, status text).
fn read_orca_repos() -> (Vec<Project>, String) {
    let Some(dir) = orca_data_dir() else {
        return (vec![], "Orca not found".into());
    };

    let active = read_json(&dir.join("orca-profile-index.json"))
        .and_then(|v| v.get("activeProfileId").and_then(|s| s.as_str()).map(String::from));

    let mut profile_dirs: Vec<PathBuf> = vec![];
    if let Some(id) = &active {
        if id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            profile_dirs.push(dir.join("profiles").join(id));
        }
    }
    if let Ok(rd) = std::fs::read_dir(dir.join("profiles")) {
        for e in rd.flatten() {
            if !profile_dirs.contains(&e.path()) {
                profile_dirs.push(e.path());
            }
        }
    }

    let mut repos_value: Option<Value> = None;
    let mut last_error = String::new();
    for pd in &profile_dirs {
        let db = pd.join("profile-state.db");
        if db.exists() {
            match read_repos_from_db(&db) {
                Ok(v) => {
                    repos_value = Some(v);
                    break;
                }
                Err(e) => last_error = e,
            }
        }
        if let Some(v) = read_json(&pd.join("orca-data.json")).and_then(|v| v.get("repos").cloned()) {
            repos_value = Some(v);
            break;
        }
    }
    if repos_value.is_none() {
        repos_value = read_json(&dir.join("orca-data.json")).and_then(|v| v.get("repos").cloned());
    }

    let Some(Value::Array(arr)) = repos_value else {
        let msg = if last_error.is_empty() {
            "No projects in Orca yet".to_string()
        } else {
            format!("Couldn't read Orca's projects ({last_error})")
        };
        return (vec![], msg);
    };

    let mut out = vec![];
    for r in arr {
        // Skip SSH / remote-server projects: their files aren't on this PC.
        let remote = r.get("connectionId").map(|v| !v.is_null()).unwrap_or(false)
            || r
                .get("executionHostId")
                .and_then(|v| v.as_str())
                .map(|s| s != "local")
                .unwrap_or(false);
        if remote {
            continue;
        }
        let Some(path) = r.get("path").and_then(|v| v.as_str()) else { continue };
        let path = native_path(path);
        if !Path::new(&path).is_dir() {
            continue;
        }
        let name = r
            .get("displayName")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| folder_name(&path));
        out.push(Project { name, path, source: "orca".into() });
    }
    let n = out.len();
    (out, plural(n, "project from Orca", "projects from Orca"))
}

pub fn folder_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

pub fn list_projects(extra: &[String]) -> ProjectList {
    let (mut projects, mut status) = read_orca_repos();
    let mut seen: HashSet<String> = projects.iter().map(|p| path_key(&p.path)).collect();

    for e in extra {
        let path = native_path(e);
        if path.is_empty() || !seen.insert(path_key(&path)) {
            continue;
        }
        projects.push(Project { name: folder_name(&path), path, source: "added".into() });
    }

    if projects.iter().all(|p| p.source != "orca") {
        // Orca list unavailable: offer folders that already have conversations.
        let found = crate::sessions::folders_with_conversations();
        let mut added = 0;
        for path in found {
            if !Path::new(&path).is_dir() || !seen.insert(path_key(&path)) {
                continue;
            }
            projects.push(Project { name: folder_name(&path), path, source: "found".into() });
            added += 1;
        }
        if added > 0 {
            status.push_str(&format!(" · {}", plural(added, "folder with conversations", "folders with conversations")));
        }
    }
    ProjectList { projects, orca_status: status, orca_found: false }
}

/// List a project's worktrees with `git worktree list`. Non-git folders get one entry.
pub fn list_worktrees(project: &str) -> Vec<Worktree> {
    let project = native_path(project);
    let mut cmd = Command::new("git");
    cmd.args(["-C", &project, "worktree", "list", "--porcelain"]);
    hide_console(&mut cmd);
    let mut out: Vec<Worktree> = vec![];
    if let Ok(o) = cmd.output() {
        if o.status.success() {
            let text = String::from_utf8_lossy(&o.stdout);
            let mut cur: Option<Worktree> = None;
            for line in text.lines() {
                if let Some(p) = line.strip_prefix("worktree ") {
                    if let Some(w) = cur.take() {
                        out.push(w);
                    }
                    let path = native_path(p);
                    cur = Some(Worktree {
                        name: folder_name(&path),
                        path,
                        branch: String::new(),
                        is_main: out.is_empty(),
                    });
                } else if let Some(b) = line.strip_prefix("branch ") {
                    if let Some(w) = cur.as_mut() {
                        w.branch = b.trim_start_matches("refs/heads/").to_string();
                    }
                } else if line == "detached" {
                    if let Some(w) = cur.as_mut() {
                        w.branch = "(detached)".into();
                    }
                } else if line == "bare" {
                    // A bare repo has no files to work in.
                    cur = None;
                } else if line.starts_with("prunable") {
                    cur = None;
                }
            }
            if let Some(w) = cur.take() {
                out.push(w);
            }
        }
    }
    out.retain(|w| Path::new(&w.path).is_dir());
    for w in out.iter_mut() {
        if !w.branch.is_empty() && w.branch != "(detached)" {
            w.name = w.branch.clone();
        }
    }
    if out.is_empty() {
        out.push(Worktree {
            name: folder_name(&project),
            path: project.clone(),
            branch: String::new(),
            is_main: true,
        });
    }
    out
}

/// "1 project", "3 projects".
fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
