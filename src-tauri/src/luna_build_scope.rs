//! Resolve paths for the opt-in local builder. Discover only worktrees registered
//! with the selected Luna checkout; never execute Git or code during discovery.

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

const MAX_METADATA: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Workspace(PathBuf);

impl Workspace {
    /// The caller must still get explicit native consent for this root before it
    /// is allowed to run a build. The source files here only identify the layout.
    pub(crate) fn open(root: &Path) -> Option<Self> {
        directory(root).ok()?;
        directory(&root.join("Development Files")).ok()?;
        directory(&root.join("source/.git/worktrees")).ok()?;
        directory(&root.join("source/src-tauri")).ok()?;
        let config = read_plain(&root.join("source/src-tauri/tauri.conf.json"))?;
        let config: serde_json::Value = serde_json::from_str(&config).ok()?;
        (config.get("identifier")?.as_str()? == "dev.luna.desktop").then(|| Self(root.to_owned()))
    }

    pub(crate) fn root(&self) -> &Path { &self.0 }

    pub(crate) fn targets(&self) -> Vec<PathBuf> {
        let development = self.0.join("Development Files");
        let registry = self.0.join("source/.git/worktrees");
        // Registration lives in the source checkout, not in the workspace folder
        // selected in Chat. Keep automatic discovery independent of that picker.
        if directory(&registry).is_err() || directory(&development).is_err() { return vec![]; }
        let Ok(entries) = fs::read_dir(registry) else { return vec![]; };
        let mut roots: Vec<_> = entries.flatten().filter_map(|entry| registered_worktree(&development, &entry.path())).collect();
        roots.sort();
        roots.dedup_by(|a, b| same_path(a, b));
        roots
    }
}

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    a.to_str().zip(b.to_str()).is_some_and(|(a, b)| crate::util::path_key(a) == crate::util::path_key(b))
}

pub(crate) fn ordinary_absolute(path: &Path) -> bool {
    matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && path.is_absolute() && !path.components().any(|c| c == Component::ParentDir)
        && path.to_str().is_some_and(|p| !p.chars().any(char::is_control))
}

pub(crate) fn regular(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

pub(crate) fn directory(path: &Path) -> io::Result<()> {
    if !ordinary_absolute(path) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Luna requires an absolute path on a local drive."));
    }
    for part in path.ancestors().filter(|p| p.has_root()) {
        let meta = fs::symlink_metadata(part)?;
        if !meta.is_dir() || !regular(&meta) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "The build path must not contain redirected folders."));
        }
    }
    Ok(())
}

pub(crate) fn read_plain(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || !regular(&meta) || meta.len() > MAX_METADATA as u64 { return None; }
    let mut value = String::new();
    File::open(path).ok()?.take((MAX_METADATA + 1) as u64).read_to_string(&mut value).ok()?;
    (value.len() <= MAX_METADATA).then_some(value)
}

fn git_line(path: &Path) -> Option<String> {
    let value = read_plain(path)?;
    let value = value.trim_end_matches(['\r', '\n']);
    (!value.is_empty() && !value.chars().any(char::is_control)).then(|| value.to_owned())
}

fn registered_worktree(development: &Path, entry: &Path) -> Option<PathBuf> {
    directory(entry).ok()?;
    let gitfile = PathBuf::from(git_line(&entry.join("gitdir"))?);
    if !ordinary_absolute(&gitfile) || !gitfile.file_name()?.to_str()?.eq_ignore_ascii_case(".git") { return None; }
    let root = gitfile.parent()?;
    let update = root.parent()?;
    if !root.file_name()?.to_str()?.eq_ignore_ascii_case("worktree") || !same_path(update.parent()?, development) { return None; }
    directory(root).ok()?;
    let backlink = git_line(&gitfile)?;
    let backlink = Path::new(backlink.strip_prefix("gitdir: ")?);
    if !ordinary_absolute(backlink) || !same_path(entry, backlink) { return None; }
    if git_line(&entry.join("commondir"))? != "../.." { return None; }
    Some(root.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_only_linked_updates_inside_the_selected_luna_workspace() {
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let base = Temp(std::env::temp_dir().join(format!("luna-build-scope-{}-{unique}", std::process::id())));
        let root = base.0.join("Luna");
        let development = root.join("Development Files");
        let registry = root.join("source/.git/worktrees");
        let register = |tree: &Path, name: &str| {
            let entry = registry.join(name);
            fs::create_dir_all(&entry).unwrap();
            fs::create_dir_all(tree).unwrap();
            fs::write(entry.join("gitdir"), format!("{}\n", tree.join(".git").display())).unwrap();
            fs::write(entry.join("commondir"), "../..\n").unwrap();
            fs::write(tree.join(".git"), format!("gitdir: {}\n", entry.display())).unwrap();
        };
        let desktop = development.join("Desktop Fixes/worktree");
        register(&desktop, "desktop");
        assert!(Workspace::open(&root).is_none(), "layout alone is not a Luna checkout");
        let host = root.join("source/src-tauri");
        fs::create_dir(&host).unwrap();
        fs::write(host.join("tauri.conf.json"), "{\"identifier\":\"dev.luna.desktop\"}").unwrap();
        let workspace = Workspace::open(&root).unwrap();
        assert_eq!(workspace.root(), root.as_path());
        assert_eq!(workspace.targets(), vec![desktop.clone()]);

        let other = base.0.join("Other/worktree");
        register(&other, "other");
        register(&development.join("Nested/Too Deep/worktree"), "nested");
        fs::create_dir_all(development.join("Not Registered/worktree")).unwrap();
        // A later registration is found on the next scan without opening a new workspace.
        let future = development.join("Future Update/worktree");
        register(&future, "future");
        assert_eq!(workspace.targets(), vec![desktop.clone(), future.clone()]);
        fs::write(future.join(".git"), format!("gitdir: {}\n", registry.join("desktop").display())).unwrap();
        assert_eq!(workspace.targets(), vec![desktop]);
        fs::write(registry.join("desktop/commondir"), "../../../elsewhere\n").unwrap();
        assert!(workspace.targets().is_empty());
    }
}
