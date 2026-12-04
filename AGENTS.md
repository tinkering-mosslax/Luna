# Instructions for agents working on Luna

## Required: one folder and branch per update

1. **Start from current `origin/main`.** Before editing, create a named branch for
   each new feature or standalone update, such as `feature/chat-scrolling` or
   `fix/chat-scroll-jump`. Check it out in a Git worktree under
   `Development Files/<Update Name>/worktree/` (`Development Files/` sits beside
   the main `source/` checkout). Keep `main` free of in-progress update work.
   Keep unrelated updates in their own folders and branches.
2. **Keep iterations together.** Use the same branch and update folder for each
   iteration of that update. Commit source and tests in the worktree; keep local
   preview builds, screenshots, and logs under the update folder, not in Git.
   For example, chat scrolling uses `Development Files/Chat Scrolling/` with
   `worktree/`, `previews/v01/`, `previews/v02/`, and `verification/` as needed.
   Use a separate checkout in the same update folder if concurrent tests write files
   into the source tree while a build reads it. Shared tool caches and published
   installer ZIPs can stay in their existing locations.
3. **Review before merging.** Open a pull request into `main`. Describe what changed,
   what should keep working, what was verified, and what wasn't. Add a regression
   test for a bug fix when practical. For visual or interaction changes, include a
   screenshot or short clip when useful and check affected behavior in the Windows
   app when browser tests cannot prove it. Wait for **Rust tests** and **Browser tests**
   on GitHub, complete the documentation pass below, and get approval before merging.
   Don't bypass a failing or missing check to merge a change.
   Every completed merge is a Luna update: record it in the PR and record shipped
   changes in the changelog. A merge does not publish a download; see the
   [release guide](docs/releasing.md) for which updates need one.
4. **Delete the merged branch, not unfinished work.** After verifying the merge
   in `main` (including the PR's merged status if it was squash-merged), check for
   uncommitted work and remove the feature worktree. Then delete the merged
   branch locally and, if pushed, on GitHub. For a squash merge, Git may not
   recognize the old branch tip as merged; verify the PR and its merged changes
   before deleting it. Never force-remove a dirty worktree or delete an unmerged
   branch as routine cleanup. Review leftover previews and logs before removing
   the update folder, and check that no running copy, shortcut, or sign-in task
   points inside it.

## Required: documentation pass before closing an update

Documentation is part of an update, not optional follow-up. This rule applies to
the whole Luna repository, including code, architecture, UI behavior, tests,
configuration, packaging, and releases.

### When to do it

- You do not need to update Markdown after every intermediate edit. Track changes
  that affect documentation as the work progresses.
- When the user confirms that the update batch is done or explicitly asks to
  finalize it (for example, to commit or release it), review the **whole batch**,
  not just the last diff. Complete the documentation pass before reporting the
  update as done or committing or publishing the finalized update. If the user
  pauses the work without closing it, record that the pass is still pending.

### What to do

1. Inventory the repository's maintained Markdown files. Check the README,
   architecture and release guides, test and contributor instructions, and any
   feature or developer guides that could describe the changed behavior. Exclude
   dependencies, generated output, and scratch files.
2. Update **every affected Markdown file**. Verify it against the final source
   and available test or release evidence. Document user-visible behavior,
   component responsibilities, persistence, compatibility, and verification
   limits where they changed. Put each explanation in its most appropriate guide
   and link to it rather than repeating it elsewhere. Leave unrelated or
   historical material alone.
3. Check changed local links and headings, code examples, and the documentation
   diff. Distinguish behavior verified in tests or in the app from behavior only
   inspected in source. Never present unshipped work as released.

### Completion gate

Every final handoff must include a **Documentation** line with the paths updated
and what was checked. If no documentation needed changing, name the areas reviewed
and explain why. If any necessary update could not be made or verified, say what
is pending; do not claim documentation is complete.

This gate does not grant permission to commit, push, publish, or change a release.
