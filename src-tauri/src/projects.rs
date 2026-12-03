//! Luna's project picker combines folders you add and folders with saved chats.

use crate::util::{hide_console, native_path, path_key};
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub name: String,
    pub path: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub is_main: bool,
}

#[derive(Serialize)]
pub struct ProjectList {
    pub projects: Vec<Project>,
}

pub fn folder_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

pub fn list_projects(extra: &[String], hidden: &[String]) -> ProjectList {
    let found = crate::sessions::folders_with_conversations();
    ProjectList { projects: collect_projects(extra, &found, hidden) }
}

fn collect_projects(extra: &[String], found: &[String], hidden: &[String]) -> Vec<Project> {
    let mut seen: HashSet<_> = hidden.iter().map(|p| path_key(p)).collect();
    extra.iter().map(|p| native_path(p))
        .chain(found.iter().filter(|p| Path::new(p).is_dir()).cloned())
        .filter(|p| !p.is_empty() && seen.insert(path_key(p)))
        .map(|path| Project { name: folder_name(&path), path })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_are_deduplicated_and_removed_folders_stay_hidden() {
        let current = std::env::current_dir().unwrap().to_string_lossy().into_owned();
        let extra = vec![current.clone(), current.clone()];
        let found = vec![current.clone()];
        let listed = collect_projects(&extra, &found, &[]);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].path, current);
        assert!(collect_projects(&extra, &found, std::slice::from_ref(&current)).is_empty());
        assert_eq!(collect_projects(&[], &found, &[]).len(), 1);
    }
}
