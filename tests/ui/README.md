# Interface tests

Each script opens a page of Luna's bubble (`ui/`) in a real browser, with Luna's side
mocked (`mock.js`), uses it the way you would, and prints `PASS` or `FAIL` for each check,
then `ALL PASS`. Screenshots go to `out/`.

```bash
cd tests/ui
npm ci
npx playwright install chromium
node run.js          # all of them
node open-chats.js   # just the Open chats behavior
```

GitHub Actions runs this suite on Windows for pull requests into `main` and pushes to
`main`, alongside the Rust tests on Linux and a Windows build of the app (the
Windows-only desktop code isn't compiled by the Linux tests). The committed lockfile keeps the Playwright
version consistent; `npm ci` installs that version.

The suite reports a pass only if the script exits successfully and ends with
`ALL PASS`. Run an individual script for the full error if the summary is not enough.

- `open-chats.js` checks switching, chat-specific actions, work continuing in the
  background, project removal, the list staying visible when empty, and reopening after
  removing the current chat and leaving via Back or an outside click. It also checks
  that agent switching requests resume while **New Conversation** starts fresh,
  and that a delayed project lookup cannot select a worktree from the previous project.
  It checks that saved Open chats titles survive agent/worktree switches and that a
  superseded metadata lookup can't replace them.
- `reply.js` checks exact timed replies, single and multiple lingering replies, stale
  targets, and cold and prewarmed views. It also checks that drafts and attachments
  stay with their chat and that Settings does not report a transcript as read. It delays a Reply request to check that a newer showing can open the same
  target without waiting and that a late older showing is ignored. It simulates
  native open requests rather than clicking the Win32 pill.
- `approve.js` opens separate real browser pages with mocked Tauri commands. It checks
  that the approval waits for its final side, leaves the transcript alone, answers the
  pinned chat, keeps the original card choices, and cannot close a newly opened Reply.
  It checks that the startup review stays empty until requested, then renders
  without an extra snapshot call. It also checks shared bubble motion, the
  consistent typeface, compact placement and scrolling, Esc, pointer-exit motion,
  reduced motion, and fast handoff to the inline card. Rust tests cover startup
  readiness and fallback, pointer travel, placement, pending snapshots, silent
  approvals, and cancelled or unsupported responses. Windows hover, focus, and
  motion still require a desktop check; browser tests mock the host.
  The reply suite also checks working-dots navigation and that an unfocused transcript
  stays displayed for working dots without being marked read. Rust tests cover target
  selection, agent-switch restoration, and pause, grouping and removal in the reply queue.
- `update-navigation.js` simulates the native update request for cold, prewarmed,
  Chat, and already-open Settings views. It checks that Version is visible and only the
  **Get version …** button opens the release link, and a delayed update request cannot
  replace a newer Chat request. Rust tests also check that an interrupted notice waits
  for a clear moment and is acknowledged once. Rust geometry tests check dot
  centering, a shared centre (no sideways step) for dots, labels and previews in every
  changeover frame, pointer coverage and space for both labels during the native changeover;
  actual Windows hover, timing feel and announcement clicks still need a desktop check.
- `music-volume.js` exercises the real site bridge on a synthetic page. It checks that
  a site's volume write is blocked immediately, before an event can repair it, and
  checks new playback and media replacement. It also checks reload and restart using
  a persistent Chromium profile, not live YouTube Music or WebView2.
- `music-timing.js` tests the real injected bridge against simulated media events, and the
  bubble clock with a controlled Chromium clock. It checks buffering, playback rate, small
  position corrections, stale reports, and paused seeks. It also simulates both orders
  of a track change: the new title before timing and the new timing before the title.
  It does not contact YouTube or verify that the live player exposes the same interface.
- `search.js` checks the solid search surface and that choosing a result closes the
  picker and shows the destination.
- `theme.js` checks the contrast of secondary labels and destructive actions over
  representative light and dark surfaces; it does not measure live desktop backgrounds.
- `bubbles.js` checks Settings → Bubbles: Chat and Settings survive legacy hidden
  settings and remain after removing all six optional bubbles; a local widget has a
  fallback icon distinct from App; App validation rejects a typo without saving and saves
  a resolved shortcut. It covers website and app customization entry, the one grid
  (active, then dimmed removed tiles in one fixed shade, then Add), clearing the
  selection, the project picker closing on scroll, Remove gliding the same tile into the
  dimmed group without dust, Restore and the six-slot cap, and two-step deletion for
  removed shortcuts and gallery widgets. Right-clicking an active bubble offers its own
  change (Edit widget, Customize website… or Customize app…, whose Back returns to it) and
  Remove; right-clicking Chat shows its card. Action menus open by right-click, **⋯** or
  Shift+F10, move by arrow keys, close with Escape returning focus, keep the card's
  height and scroll position, and stay centered and still between actions and
  confirmation.
- `widget-permissions.js` checks the permission and version summaries, consent and
  revocation, fresh consent when a widget newly requests background access, and last-error
  cards with mocked Tauri commands. It also checks that a card's **Allow** and **Clear** are
  buttons at the end of their line, in the same place, with **Allow** highlighted.
- `background-worker.js` checks that the worker mounts only runnable jobs, scopes bridge
  calls to their own frames, rejects foreground actions, and detaches a revoked job.
- `steady.js` checks that the chat stays centred on Luna at odd and even widths and
  display scales, in every frame while its width changes.
- `local-host.js` is mandatory in CI. It uses a small fixture under `tests/ui/fixtures/`
  to test the shared sandbox, file bridge, tabs, and recovery after a missing kind. It
  also checks that the project picker opens without an Orca action; that a kind's
  preferences are separate from its kept file and survive remounting; that `luna.animate`
  reaches Luna for its own bubble only and the `desktopNotices` flag arrives; that
  opted-in frames stop polling when closed; and that a `preload` widget starts its read
  before mount, loads hidden without polling, opens in place, and survives another panel.
  The fixture is not
  part of the app payload. The optional kind suite checks the project picker and that a
  new widget chat does not inherit draft attachments.
- The core suite runs without a To-do package. Set `LUNA_TEST_KINDS` to the folder containing the standalone `todo/` package to also run `kinds.js`, `due.js`, `tabs.js`, and `when-test.js`. A supplied but incomplete fixture fails rather than silently skipping. Rust reminder tests cover the host's checklist timing regardless of whether To-do is present.
- Gallery deletion in `bubbles.js` checks confirmation, a failed recycle that leaves
  the widget and bubbles in place, and successful deletion without removing unrelated
  shortcuts. The filesystem behavior is covered separately in `kinds.rs`.
- `downloads.js` checks widget downloads in **Add a bubble**: a download is listed by name
  from the gallery's first frame, marked **New**; hovering fades the mark in place and it
  stays seen; one arriving while the gallery is open slides in while a frame recording
  shows no tile or card height moving more than 12 px a frame; one that goes fades out;
  a newer copy shows **Update** in the gallery and on an open bubble card without
  stealing focus. An update that adds permissions refreshes the open card's consent prompt.
  Replacing the selected package before Add or Update refreshes the
  selection without installing it. Removing a bubble after reopening Settings moves it to the faded
  list exactly once, even when the details card survived the reload. **Add** installs a
  download before adding its bubble, the card crossfading to it.
- `pack-widget.js` checks `tools/pack-widget.js`: format 1, the folder name as id, every
  file (subfolders too) in base64 without hidden files, and refusal of folders that aren't
  widgets. It needs no browser; `kind_package.rs`'s Rust tests check the reading side.
- `architecture-diagram.js` checks that `docs/architecture.svg` is exactly what
  `tools/architecture-diagram.js` draws, so the diagram is regenerated with every
  architecture change. It needs no browser.
- `menuopen.js` checks first render without a show event, switching between panels,
  the hidden startup window (it reports ready without showing or marking anything read,
  and a first request opens the panel asked for), and one opening duration for every
  panel.
- `copy.js` checks **Copy message** and **Copy selection** on right-click, that a plain click readies the message
  box without losing a text selection, that the chat can be typed in before its
  conversation list has loaded, and that choosing from the message box's right-click menu
  doesn't close the chat (the next click outside does).
- Tests that measure motion wait for it rather than a fixed delay, so a busy machine
  doesn't fail them: `player-size.js`, `carry.js` and `tidy.js` wait for the size, tail
  or scroll to settle, and `sink.js` checks the actual motion end for Back and the
  embedded website's Open full page handoff.
- `first-open.js` holds project discovery open while the shared WebView announces readiness.
  It checks that Settings and a prepared widget show without it, the saved worktree query
  starts in parallel, and a waiting Chat neither replaces the newer panel nor marks it read.
- `fresh-first-open.js` holds project, agent and worktree discovery open with an empty
  snapshot. It checks that Chat appears on both the hidden-prewarm and visible fallback
  paths, offers no premature controls, and fills the picker once discovery completes.
  A file dropped on Luna during discovery goes to the resulting chat, not the empty
  placeholder. The test does not time WebView2 startup on a fresh Windows profile.
- `first-motion.js` simulates delayed window visibility on repeated fresh loads. It checks
  that Chat, Settings and widgets start exactly one entrance after visibility, even with
  a duplicate open request, and that reduced motion skips opening and closing animations.
  A simulated 325 ms main-thread stall checks that the transform/opacity animations
  advance without a JavaScript frame clock on both first open and reopen. Reopening
  still waits for visibility, and both use the nominal 700 ms entrance. This does not
  measure native Windows paint timing.
- `opening.js` checks opening: a reopen after Luna moved lays out on her new side from
  its first frame (no fade across, no jump). Settings and widgets open from what Luna sends,
  without waiting. The same panel asked for twice at once is prepared and popped once.
  Closing and Back send the showing number they close. Reopening during a Website's
  closing animation cancels that delayed handoff. `LUNA_REPORT=1` lists every check that
  fails rather than stopping, to see what an older build gets wrong.
- `resize.js` checks intermediate sizes, lack of overshoot, and the final size;
  limits on per-frame movement account for elapsed time.
- `tabs.js` checks default time order, manual moves and persistence across an iframe reload
  using a mocked checklist, including inserting timed and untimed tasks in custom
  tabs. It also checks shared columns with mixed and wrapped rows, pointer tracking,
  immediate grip hiding on release, drag cancellation, keyboard moves, menu focus and
  focus return, row glides and reduced motion in light and dark. It also checks Undo
  restores an open recurring task, keeps a newer addition, and restores a done task
  without unchecking it.

These tests use real Chromium input and fake app commands. They don't verify a Windows
cold launch, live agent processes, persisted settings after a real quit, or the
installer. See [Architecture](../../docs/architecture.md#verification-boundaries)
and [Releasing](../../docs/releasing.md) for those checks.

`tabs.js`, `due.js`, and `kinds.js` use 1× device scaling for pointer tests inside the
to-do list's sandboxed iframe. On Windows, the headless Chromium runs at 2× scaling
lost clicks before they reached the frame, even with the full Chromium binary. These
tests still send real browser clicks; high-DPI interaction in the Windows app should
be checked separately in WebView2.
