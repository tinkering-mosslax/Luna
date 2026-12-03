# Luna changelog

## [0.1.1](https://github.com/tinkering-mosslax/Luna/releases/tag/v0.1.1) — 2026-12-03

- Keep multiple conversations running in one Chat bubble. Each chat owns its queue,
  transcript, status, approvals and questions. Send and Stop act on the intended chat.
- Keep **Open chats** visible in the picker. Opening a saved conversation or sending
  the first message in a new one lists it; blank chats aren't listed. Reopenable
  entries survive restart, and the startup conversation is listed immediately.
  Removing an entry doesn't stop its reply or delete its history.
- Close the picker and switch directly into a conversation selected from the dropdown
  or search results. Combine local projects into one list, with a remove action that
  hides a project without deleting data. Stop importing Orca's projects; keep the
  explicit handoff to Orca.
- Fix the first **Chat** click from Luna's hover menu by creating the Chat window on
  demand. Reuse a window that has been tucked away.
- Remove the obsolete Orca project database reader and SQLite dependency. Keep
  test-only agent helpers out of the release binary.
- Add chat, persistence, project and launch regression coverage. Make the browser
  runner check the process exit and final result, account for frame timing in the
  resize test, and use 1× scaling for headless to-do iframe pointer tests.

**Release checks:** The clean Windows release candidate source passed 101 Rust tests
(8 opt-in checks skipped) and all 29 browser tests. The Windows zip was extracted and
checked for the expected files and executable version; its SHA-256 matched the
uploaded asset. The first Chat click and startup entry were checked in the Windows
test app. A local update to 0.1.1 was confirmed by checking the running executable
and Windows sign-in task target; the isolated installer harness was not run.

See [Architecture](docs/architecture.md) for implementation details and
[Releasing](docs/releasing.md) for the update process.
