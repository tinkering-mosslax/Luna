//! Notice new code in the build worktree: read it only when its files change, and wait for
//! two matching looks before offering an automatic build.

use std::hash::{Hash, Hasher};
use std::path::Path;

pub(crate) type CodeFingerprint = [u8; 32];

// Leave headroom for a cold offline build, rather than retrying after the user frees a few MB.
const LOW_SPACE: u64 = 512 * 1024 * 1024;
const RECOVERED_SPACE: u64 = 12 * 1024 * 1024 * 1024;

pub(crate) struct BuildOffer {
    pub(crate) code: CodeFingerprint,
    recovery: Recovery,
}

#[derive(Default)]
enum Recovery {
    #[default]
    None,
    Waiting(Vec<std::path::PathBuf>),
    Used,
}

impl BuildOffer {
    pub(crate) fn attempt(code: CodeFingerprint, prior: Option<&Self>) -> Self {
        let recovery = match prior.filter(|prior| prior.code == code).map(|prior| &prior.recovery) {
            Some(Recovery::Waiting(_) | Recovery::Used) => Recovery::Used,
            _ => Recovery::None,
        };
        Self { code, recovery }
    }

    pub(crate) fn wait_for_space(&mut self, paths: Vec<std::path::PathBuf>, free: impl Fn(&Path) -> Option<u64>) -> bool {
        if !matches!(self.recovery, Recovery::None) { return false; }
        let low: Vec<_> = paths.into_iter().filter(|path| free(path).is_some_and(|bytes| bytes < LOW_SPACE)).collect();
        if low.is_empty() { return false; }
        self.recovery = Recovery::Waiting(low);
        true
    }

    pub(crate) fn restore(code: CodeFingerprint, paths: Vec<std::path::PathBuf>) -> Self {
        Self { code, recovery: Recovery::Waiting(paths) }
    }

    pub(crate) fn ready(&self, free: impl Fn(&Path) -> Option<u64>) -> bool {
        matches!(&self.recovery, Recovery::Waiting(low) if low.iter().all(|p| free(p).is_some_and(|bytes| bytes >= RECOVERED_SPACE)))
    }

    pub(crate) fn cancel_recovery(&mut self) {
        if matches!(self.recovery, Recovery::Waiting(_)) { self.recovery = Recovery::Used; }
    }
}

// Old runners didn't record the free bytes. Recognize explicit disk-full errors and the
// WSL host exhaustion seen when ext4 goes read-only and Rust reports I/O failures together.
// This is only a scheduling hint for an already-approved local worktree, not a permission.
pub(crate) fn legacy_storage_failure(log: &str) -> bool {
    log.contains("No space left on device (os error 28)")
        || log.contains("There is not enough space on the disk. (os error 112)")
        || (log.contains("Read-only file system (os error 30)") && log.contains("Input/output error (os error 5)"))
}

/// Adds up the path, size and time of every file under `folder`, without opening any. The
/// order they're listed in makes no difference. A linked folder counts as one entry.
pub(crate) fn stamp(root: &Path, folder: &Path, skip: &dyn Fn(&Path) -> bool) -> std::io::Result<u64> {
    let mut sum = 0u64;
    for entry in std::fs::read_dir(root.join(folder))? {
        let entry = entry?;
        let path = folder.join(entry.file_name());
        if skip(&path) { continue; }
        // (Windows returns these with the listing, so this costs nothing per file)
        let meta = entry.metadata()?;
        let one = if meta.is_dir() {
            stamp(root, &path, skip)?
        } else {
            let mut hash = std::hash::DefaultHasher::new();
            (&path, meta.len(), meta.modified()?).hash(&mut hash);
            hash.finish()
        };
        sum = sum.wrapping_add(one);
    }
    Ok(sum)
}

/// The fingerprint read last, and the stamp its files had just before.
#[derive(Default)]
pub(crate) struct CodeCache {
    stamp: Option<u64>,
    code: Option<CodeFingerprint>,
}

impl CodeCache {
    /// `stamp` must be taken before this call: a file saved during `load` then changes the
    /// next stamp, and is read again. A failed read is never kept.
    pub(crate) fn read(&mut self, stamp: Option<u64>, load: impl FnOnce() -> Option<CodeFingerprint>) -> Option<CodeFingerprint> {
        if stamp.is_none() || self.code.is_none() || stamp != self.stamp {
            self.code = load();
            self.stamp = stamp;
        }
        self.code
    }
}

#[derive(Default)]
pub(crate) struct ChangeWatch {
    baseline: Option<CodeFingerprint>,
    previous: Option<CodeFingerprint>,
}

impl ChangeWatch {
    /// The last build was cut short: whatever code is there now is still to be built. (No code
    /// has this fingerprint.)
    pub(crate) fn resume() -> Self {
        Self { baseline: Some([0; 32]), previous: None }
    }

    #[cfg(test)]
    pub(crate) fn sample(&mut self, code: Option<CodeFingerprint>) -> Option<CodeFingerprint> {
        self.sample_with_recovery(code, |_| false)
    }

    pub(crate) fn sample_with_recovery(&mut self, code: Option<CodeFingerprint>, ready: impl FnOnce(CodeFingerprint) -> bool) -> Option<CodeFingerprint> {
        let stable = self.previous == code;
        self.previous = code;
        let code = code?;
        // The first readable scan sets the baseline; just starting Luna does not queue a build.
        let baseline = self.baseline.get_or_insert(code);
        (stable && (*baseline != code || ready(code))).then_some(code)
    }

    pub(crate) fn handled(&mut self, code: CodeFingerprint) {
        self.baseline = Some(code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_files_are_not_read_again_and_a_failed_read_is_retried() {
        let mut cache = CodeCache::default();
        assert_eq!(cache.read(Some(1), || None), None);
        assert_eq!(cache.read(Some(1), || Some([1; 32])), Some([1; 32]), "a file was briefly locked");
        assert_eq!(cache.read(Some(1), || panic!("read again")), Some([1; 32]));
        assert_eq!(cache.read(Some(2), || Some([2; 32])), Some([2; 32]));
        assert_eq!(cache.read(None, || None), None, "without a stamp, nothing is assumed");
        assert_eq!(cache.read(Some(2), || Some([3; 32])), Some([3; 32]));
    }

    #[test]
    fn a_stamp_notices_edits_additions_and_removals_but_not_skipped_folders() {
        let root = std::env::temp_dir().join(format!("luna-build-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("ui/kinds")).unwrap();
        std::fs::create_dir_all(root.join("ui/out")).unwrap();
        let now = || stamp(&root, Path::new("ui"), &|p| p == Path::new("ui/out")).unwrap();
        std::fs::write(root.join("ui/kinds/a.js"), "one").unwrap();
        let first = now();
        assert_eq!(now(), first);
        std::fs::write(root.join("ui/out/shot.png"), "ignored").unwrap();
        assert_eq!(now(), first);
        std::fs::write(root.join("ui/kinds/a.js"), "longer").unwrap();
        let edited = now();
        assert_ne!(edited, first);
        std::fs::write(root.join("ui/b.js"), "two").unwrap();
        assert_ne!(now(), edited);
        std::fs::remove_file(root.join("ui/b.js")).unwrap();
        assert_eq!(now(), edited);
        assert!(stamp(&root, Path::new("missing"), &|_| false).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn watches_new_stable_code_but_not_the_first_sample_or_a_repeated_build() {
        let mut watch = ChangeWatch::default();
        let (original, editing, saved) = ([1; 32], [2; 32], [3; 32]);
        assert_eq!(watch.sample(Some(original)), None);
        assert_eq!(watch.sample(Some(original)), None);
        assert_eq!(watch.sample(Some(editing)), None);
        assert_eq!(watch.sample(Some(saved)), None);
        assert_eq!(watch.sample(Some(saved)), Some(saved));
        // A ready change remains pending while no eligible chat can take it.
        assert_eq!(watch.sample(Some(saved)), Some(saved));
        watch.handled(saved);
        assert_eq!(watch.sample(Some(saved)), None);
    }

    #[test]
    fn storage_recovery_retries_the_same_stable_code_at_most_once() {
        let code = [1; 32];
        let disk = std::path::PathBuf::from("wsl");
        let output = std::path::PathBuf::from("output");
        let mut offer = BuildOffer::attempt(code, None);
        assert!(!offer.wait_for_space(vec![disk.clone()], |_| None));
        assert!(!offer.wait_for_space(vec![disk.clone()], |_| Some(RECOVERED_SPACE)));
        assert!(offer.wait_for_space(vec![disk.clone(), output], |_| Some(0)));
        assert!(!offer.ready(|_| Some(LOW_SPACE)));
        assert!(!offer.ready(|p| (p == disk).then_some(RECOVERED_SPACE)), "both low drives must recover");
        let mut watch = ChangeWatch::default();
        let sample = |watch: &mut ChangeWatch| watch.sample_with_recovery(Some(code), |_| offer.ready(|_| Some(RECOVERED_SPACE)));
        assert_eq!(sample(&mut watch), None);
        assert_eq!(sample(&mut watch), Some(code));
        assert_eq!(sample(&mut watch), Some(code), "an unavailable chat does not consume the retry");
        let mut retry = BuildOffer::attempt(code, Some(&offer));
        assert!(!retry.wait_for_space(vec![disk.clone()], |_| Some(0)), "a failed retry does not arm another retry");
        assert!(!retry.ready(|_| Some(RECOVERED_SPACE)));
        assert!(BuildOffer::attempt([2; 32], Some(&retry)).wait_for_space(vec![disk], |_| Some(0)), "new edits get their own attempt");
        offer.cancel_recovery();
        assert!(!offer.ready(|_| Some(RECOVERED_SPACE)), "turning off automatic builds cancels the retry");
    }

    #[test]
    fn old_logs_need_specific_storage_evidence() {
        assert!(!legacy_storage_failure("could not compile a crate: type mismatch"));
        assert!(!legacy_storage_failure("Read-only file system (os error 30)"));
        assert!(!legacy_storage_failure("Input/output error (os error 5)"));
        assert!(legacy_storage_failure("error writing: No space left on device (os error 28)"));
        assert!(legacy_storage_failure("couldn't create a temp dir: Input/output error (os error 5)\nfailed to write: Read-only file system (os error 30)"));
    }

    #[test]
    fn a_build_cut_short_is_offered_again_once() {
        let mut watch = ChangeWatch::resume();
        let code = [1; 32];
        assert_eq!(watch.sample(Some(code)), None, "still two matching looks");
        assert_eq!(watch.sample(Some(code)), Some(code));
        watch.handled(code);
        assert_eq!(watch.sample(Some(code)), None);
    }

    #[test]
    fn an_unreadable_scan_breaks_stability_and_an_off_period_discards_pending_changes() {
        let mut watch = ChangeWatch::default();
        let (original, edited) = ([1; 32], [2; 32]);
        assert_eq!(watch.sample(Some(original)), None);
        assert_eq!(watch.sample(Some(edited)), None);
        assert_eq!(watch.sample(None), None);
        assert_eq!(watch.sample(Some(edited)), None);
        assert_eq!(watch.sample(Some(edited)), Some(edited));
        watch = ChangeWatch::default();
        assert_eq!(watch.sample(Some(edited)), None);
        assert_eq!(watch.sample(Some(edited)), None);
    }
}
