# Instructions for agents working on Luna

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
