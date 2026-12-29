//! In-memory approval for a single Luna source snapshot. This module does not read a
//! worktree, show UI, or start a process. The runner (luna_build.rs) compares its staged
//! copy with the approved bytes, and builds that copy rather than the original worktree.

use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_REVIEW: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Review {
    pub(crate) id: u64,
    pub(crate) digest: [u8; 32],
}

/// The trusted host prepares this pending request from the source bundle it shows
/// to the user. Dropping it cancels the request. It cannot be cloned or deserialized.
#[must_use]
pub(crate) struct PendingBuild {
    snapshot: Vec<u8>,
    review: Review,
}

/// Only the successful, consuming approval can create this value.
#[must_use]
pub(crate) struct ApprovedBuild(Vec<u8>);

impl PendingBuild {
    pub(crate) fn new(snapshot: Vec<u8>) -> Option<Self> {
        if snapshot.is_empty() { return None; }
        let mut digest = [0; 32];
        digest.copy_from_slice(&Sha256::digest(&snapshot));
        let id = NEXT_REVIEW.fetch_add(1, Ordering::Relaxed);
        Some(Self { snapshot, review: Review { id, digest } })
    }

    pub(crate) fn review(&self) -> Review { self.review }

    /// The caller must supply the identity from the trusted approval UI and the
    /// freshly captured bundle, in the same deterministic format. Any mismatch
    /// consumes the request too: the user must review again.
    pub(crate) fn approve(self, displayed: Review, current: &[u8]) -> Option<ApprovedBuild> {
        if displayed != self.review || current != self.snapshot.as_slice() { return None; }
        Some(ApprovedBuild(self.snapshot))
    }
}

impl ApprovedBuild {
    pub(crate) fn into_snapshot(self) -> Vec<u8> { self.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_passes_only_the_original_bundle_to_the_runner() {
        let bytes = b"deterministic source bundle";
        let pending = PendingBuild::new(bytes.to_vec()).unwrap();
        let displayed = pending.review();
        let approved = pending.approve(displayed, bytes).unwrap();
        assert_eq!(approved.into_snapshot().as_slice(), bytes);
    }

    #[test]
    fn rejects_a_stale_review_or_an_edited_bundle() {
        let pending = PendingBuild::new(b"same source".to_vec()).unwrap();
        let older = PendingBuild::new(b"same source".to_vec()).unwrap();
        assert!(pending.approve(older.review(), b"same source").is_none());

        let pending = PendingBuild::new(b"current source".to_vec()).unwrap();
        let shown = pending.review();
        assert!(pending.approve(shown, b"changed source").is_none());
    }

    #[test]
    fn empty_input_does_not_create_a_review() {
        assert!(PendingBuild::new(vec![]).is_none());
    }
}
