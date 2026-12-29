//! The latest local build's result, kept in Luna's profile (which agents can't write), so its
//! card is still in its chat after a restart. The next build that finishes replaces it.

use crate::config::Selection;
use crate::sessions::HistoryItem;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// How a build that didn't fail ended. `preview`: the Luna.exe it made, if it ran.
pub(crate) struct Finished {
    pub(crate) text: String,
    pub(crate) preview: Option<PathBuf>,
}

impl From<&str> for Finished {
    fn from(text: &str) -> Self { Self { text: text.into(), preview: None } }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LastBuild {
    agent: String,
    worktree: String,
    conversation: String,
    /// Your last messages before it, as fingerprints: they say where in the chat it goes.
    after: Vec<String>,
    ok: bool,
    text: String,
    /// When it finished (ms).
    pub(crate) at: u64,
    pub(crate) preview: Option<PathBuf>,
}

fn fingerprint(text: &str) -> String {
    Sha256::digest(text.trim().as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn file() -> Option<PathBuf> {
    Some(crate::config::config_dir()?.join("last-build.json"))
}

impl LastBuild {
    /// `said`: your messages in the chat, the latest first.
    pub(crate) fn new<'a>(sel: &Selection, said: impl Iterator<Item = &'a str>, ok: bool, text: String, preview: Option<PathBuf>) -> Self {
        Self { agent: sel.agent.clone(), worktree: sel.worktree.clone(), conversation: sel.conversation.clone(),
            after: said.take(5).map(fingerprint).collect(), ok, text, at: crate::util::now_ms(), preview }
    }

    pub(crate) fn keep(&self) -> Result<(), String> {
        let file = file().ok_or("Luna has no profile folder.")?;
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        crate::util::write_atomic(&file, &bytes).map_err(|e| e.to_string())
    }

    pub(crate) fn load() -> Option<Self> {
        serde_json::from_slice(&std::fs::read(file()?).ok()?).ok()
    }

    /// Where its card goes in this conversation, as read from the agent's file: at the end of
    /// the turn it followed, or last if that can't be found. None: it's from another chat.
    pub(crate) fn place(&self, sel: &Selection, history: &[HistoryItem]) -> Option<usize> {
        let same = !self.conversation.is_empty() && self.conversation == sel.conversation && self.agent == sel.agent
            && crate::util::path_key(&self.worktree) == crate::util::path_key(&sel.worktree);
        if !same || history.is_empty() { return None; }
        let yours = |i: &HistoryItem| i.role == "user";
        let turn = history.iter().rposition(|i| yours(i) && self.after.contains(&fingerprint(&i.text)));
        Some(turn.and_then(|t| history[t + 1..].iter().position(yours).map(|next| t + 1 + next)).unwrap_or(history.len()))
    }

    pub(crate) fn text(&self) -> &str { &self.text }

    /// For its card (`updateBuildNote` in chat.js).
    pub(crate) fn meta(&self) -> Value {
        json!({ "warn": !self.ok, "buildNotice": "build", "built": { "at": self.at,
            "preview": self.preview.is_some(), "current": self.preview.as_deref().is_some_and(running) } })
    }
}

/// Is this file the Luna that's running?
fn running(exe: &Path) -> bool {
    let key = |p: &Path| crate::util::path_key(&crate::util::plain_path(p).to_string_lossy());
    std::env::current_exe().is_ok_and(|own| key(&own) == key(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_goes_back_to_its_place_in_its_own_chat_only() {
        let sel = Selection { agent: "pi".into(), worktree: "/p/luna".into(), conversation: "c1".into(), ..Default::default() };
        let row = |role: &str, text: &str| HistoryItem { role: role.into(), text: text.into() };
        let mut history = vec![row("user", "first"), row("assistant", "ok"), row("user", "fix it"), row("assistant", "fixed"), row("assistant", "really")];
        // (the typed build request itself isn't in the agent's file)
        let last = LastBuild::new(&sel, ["Build and test this update", " fix it ", "first"].into_iter(), true, "Passed.".into(), None);
        assert_eq!(last.place(&sel, &history), Some(5));
        history.push(row("user", "thanks"));
        history.push(row("assistant", "welcome"));
        assert_eq!(last.place(&sel, &history), Some(5), "before what you said next");
        assert_eq!(last.place(&sel, &[row("user", "a summary")]), Some(1), "its turn is gone: last");
        assert_eq!(last.place(&sel, &[]), None);
        for other in [Selection { conversation: "c2".into(), ..sel.clone() }, Selection { agent: "claude".into(), ..sel.clone() }, Selection { worktree: "/p/other".into(), ..sel.clone() }] {
            assert_eq!(last.place(&other, &history), None);
        }
        let unnamed = LastBuild::new(&Selection { conversation: String::new(), ..sel.clone() }, std::iter::empty(), true, "Passed.".into(), None);
        assert_eq!(unnamed.place(&Selection { conversation: String::new(), ..sel }, &history), None);
    }

    #[test]
    fn it_survives_a_restart_and_knows_the_running_version() {
        let _config = crate::tests::isolate_config();
        std::fs::create_dir_all(crate::config::config_dir().unwrap()).unwrap();
        assert_eq!(LastBuild::load(), None);
        let own = std::env::current_exe().unwrap();
        let last = LastBuild::new(&Selection::default(), std::iter::empty(), true, "Passed.".into(), Some(own));
        last.keep().unwrap();
        assert_eq!(LastBuild::load(), Some(last.clone()));
        assert_eq!(last.meta()["built"]["current"], true);
        let next = LastBuild { ok: false, preview: None, ..last };
        next.keep().unwrap();
        assert_eq!(LastBuild::load(), Some(next.clone()), "only the latest is kept");
        assert_eq!(next.meta()["warn"], true);
        assert_eq!(next.meta()["built"]["current"], false);
        std::fs::write(file().unwrap(), "{damaged").unwrap();
        assert_eq!(LastBuild::load(), None);
    }
}
