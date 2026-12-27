//! Luna's project picker shows only folders you explicitly add.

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
    let mut seen: HashSet<_> = hidden.iter().map(|p| path_key(p)).collect();
    let projects = extra.iter().map(|p| native_path(p))
        .filter(|p| !p.is_empty() && seen.insert(path_key(p)))
        .map(|path| Project { name: folder_name(&path), path })
        .collect();
    ProjectList { projects }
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
    // A folder inside a checkout can have its own terminal history. Do not substitute
    // the repository root when the user explicitly added that folder.
    if !out.iter().any(|w| path_key(&w.path) == path_key(&project)) {
        return vec![Worktree {
            name: folder_name(&project),
            path: project.clone(),
            branch: String::new(),
            is_main: true,
        }];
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
        let listed = list_projects(&extra, &[]).projects;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].path, current);
        assert!(list_projects(&extra, std::slice::from_ref(&current)).projects.is_empty());
        assert!(list_projects(&[], &[]).projects.is_empty(), "terminal history is not a source of projects");
    }
}
