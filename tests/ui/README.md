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

- `field-light.js` checks that the Chat message box and agent setup typing fields
  have the same single focus rim, glow, and fill in both themes. It also checks
  blur, keyboard focus, reduced motion, and a visible outline in forced colors.
  It measures Send/Stop and their glyphs in the idle, one-line, multiline narrow,
  working, and attachment-only composer states. Browser screenshots do not
  verify the rendering in WebView2.
- `widget-draft.js` exercises the shared Chat surface in widget workspaces in
  both themes and anchor directions. It covers compact naming, resolved Website
  intake, connected-agent roster updates (including unavailable connections),
  context, no commands offered, fresh/reopened chats, shared Chat list rows, the clean-Back
  versus preserved-outside lifecycle, no history entry from naming alone, guided empty
  intake, sandboxed preview, reset feedback, explicit permission approval, separate
  **New Chat**/**Chats** Settings choices, and keeping ordinary Chat's unsent text
  separate even when a Customize selection fails.
  `bubbles.js` covers App and Website intake and reviewed settings changes. It holds a
  Library package deletion open and checks that a confirmed Website deletion waits,
  then removes only the intended shortcut;
  `kinds.js` checks To-do's shared geometry and that its saved data is unchanged.
  These are browser tests with a host double, not native or agent isolation proof.
- `widget-menu.js` checks the standalone Luna-styled action popup in both themes: one page
  reused for every bubble, moving between them (also during its exit), compositor-only
  motion, nothing drawn between openings, the inline delete confirmation, keyboard focus,
  once-only choices and Reduced Motion. Native outside presses and popup z-order still need
  Windows checks.
- `customize-chat.js` covers Customize for a widget on Luna: previews of a new name and of a
  card, Context before and after a reply, words kept when a message is refused, and
  reopening the chat from **Chats**.
- `chat-places.js` checks that local chat lists and unread dots do not cross
  Main Chat, Customize and New Widget. Desktop Reply, working dots, and the
  named global unread list route to the exact destination, not to an archived
  widget, deleted draft or unrelated transcript.
- `surface-consistency.js` opens every page on the glass (Chat, Chat With, Luna
  Settings, a widget, Widget Settings, its Chats and conversation, New Widget's pages)
  in both themes and checks they share one top edge and shade, Back, title, header
  height, and Luna Settings' section margins. `SURFACE_SHOTS=1` saves each page.
- `send-motion.js` checks that Reduced Motion's typing dots stand still across 30 frames,
  and samples every frame of a short send, a long send (the composer
  shrinking), the typing dots and a reply as it wraps: rows glide together without a
  jump, a reversal or scrolling past the end, the sent message appears from
  transparent, and Reduced Motion moves nothing. The reply also crosses the
  classic-scrollbar threshold without moving either edge of the user's bubble.
- `page-motion.js` photographs transitions in Main Chat, widget Settings and Chats,
  and New Widget, frozen every 20 ms of the crossfade in both themes. It checks
  for flashes and dimming, including Back when selecting a different or already
  current Open Chats row, and checks that the composer gets focus. Reduced Motion
  must swap without a crossfade. The suite allows this screenshot-heavy script up to
  15 minutes; other scripts keep their five-minute timeout.
- `chat-follow.js` checks scrollbar visibility in both themes without hovering,
  autofocus, New Chat draft clearing, follow-at-latest behavior,
  stable reading position, unread controls that stay visible during a live jump until
  arrival, keyboard focus after the jump, Reduced Motion, and composer sizing across
  restored drafts and width changes. A 400-message conversation starts with 80 mounted
  rows, loads earlier rows in place, and sheds those offscreen rows on return to latest.
  The widget-draft test also switches between two Customize conversations with separate
  unsent drafts. Windows placement, blur and activation still require the native app.
  `widget-draft.js` and `sink.js` check that closing holds the current dimensions and does
  not open the row before dismissal. `sink.js` also checks that the tail scales and fades
  with Chat and widgets on either side of Luna, including when an opening is interrupted.
- `slash.js` checks that reopening `/model` in an existing Pi chat requests the
  agent's changed catalog, filtering choices does not make more requests, and keyboard
  movement through a long catalog scrolls just the options under the pinned header.
  It also checks that the command list is inert during exit and can reopen if you keep typing.
- `settings-more.js` checks that agent controls are absent from global Settings,
  available under **Chat with → Agent**, accept a custom agent configuration, and
  save the idle timeout there. It also checks that connected presets move behind
  unconnected ones and that an agent pill's context menu can cancel or disconnect.
  It also checks that repeated right-clicks and switching across three agents reuse
  the open panel. `bubbles.js` checks a held press on a second Library menu trigger,
  transparent Add App card styling, shared Music and settings dimensions, the hidden
  Settings button while inside Settings, and reviewed Music and launch-card changes.
  `player-size.js` checks that two site widgets don't
  share drag sizes with each other or Chat.
  `order-sync.js` checks that an archive snapshot from the native shell refreshes
  an already open Settings panel even when the order did not change.
- `terminal-history.js` checks an empty Projects list, adding a linked checkout, opening its
  terminal conversation, and restoring a chat without registering a project.
- `open-chats.js` checks switching, chat-specific actions, work continuing in the
  background, project removal, the list staying visible when empty, and reopening after
  removing the current chat and leaving via Back or an outside click. It also checks
  that agent switching requests resume while **New Conversation** starts fresh,
  and that a delayed project lookup cannot select a worktree from the previous project.
  It checks that saved Open chats titles survive agent/worktree switches and that a
  superseded metadata lookup can't replace them.
- `park.js` checks, with and without Reduced Motion, that the page is parked
  (transparent, no state classes, nothing animating, that frame drawn) whenever it asks
  to hide the chat window, and that reopening while it parks keeps the new opening.
- `pill-open.js` checks that a status pill (`working:N`, `reply:N`) for the chat already
  on screen keeps its rows, replays no row entrances and starts its entrance within a
  frame of the Chat bubble; that a whole transcript (`reset`) never replays row
  entrances; and that new replies still animate. Native IPC cost is covered by the Rust
  test that a notice for the chat on screen sends no `reset` or transcript.
- `chat-tables.js` checks tables in saved and streaming replies, wrapping as the
  pane resizes, and local keyboard scrolling for wide tables. It also checks that ordinary
  pipes and fenced code stay text and HTML in cells is not executed.
- `chat-stream.js` streams random Markdown in pieces and compares every step with the same
  text drawn whole. It also checks that a long reply's finished paragraphs aren't read again.
  `LUNA_STREAM_SEED` and `LUNA_STREAM_REPLIES` choose another run.
- `reply.js` checks that going from one chat to another is a page turn in a panel that stays out, exact timed replies, single and multiple lingering replies, stale
  targets, and cold and prewarmed views. Reply and the desktop working dots dismiss
  open project and command menus. It also checks that drafts and attachments stay
  with their chat and that Settings does not report a transcript as read. It delays a Reply request to check that a newer showing can open the same
  target without waiting and that a late older showing is ignored. It simulates
  native open requests rather than clicking the Win32 pill.
- `accounts.js` drives the Mail example through Luna's widget bridge in both themes:
  identity-only sign-in before showing the permission picker, default-deny grants,
  independent account choices, a synthetic Calendar permission,
  plain text, folders, search, older mail, sorting, saving and attaching files, answers to
  everyone, forwarding, exact trusted confirmation, duplicate and unconfirmed sends, Trash,
  reopening changed widget code, and teardown before asking Luna to resume agents.
  It uses a stand-in native service, not real providers or Windows protection.
- `tasks.js` checks Google Tasks default deny, the trusted picker with several lists, adding,
  editing, completing and moving tasks, no change without a click, an unconfirmed change, Luna's
  question before deleting, due dates in two time zones, automatic visible updates,
  refresh after returning from another app, accounts in Widget Settings,
  removing an account from the widget only or from Luna, the default-off closed-check switch
  and private teardown.
- `picker-switch.js` chooses another chat in the picker and looks at every frame: the rows under
  **Project** keep their place and words until that chat is there, then show its own.
- `local-chat-build.js` checks the build card, the reason shown while new code waits, and that
  **Build Here** sends the build request in that chat without touching your draft.
- `customize-chat.js` also checks that the page of a widget that fits its content doesn't hide
  that widget's own new chat.
- `calendar.js` drives the Google Calendar example the same way, in two time zones: default
  deny, Luna's own calendar list, a busy agent, several calendars, other days, adding, editing and
  moving events, Luna's question before deleting, the widget being
  refused the list and the choice, reading that starts while the page still loads, and
  teardown when closed while the list is on its way.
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
- `widget-file-poll.js` verifies that a slow kept-file check doesn't overlap another check, that a changed file reaches the visible widget, and that fileless site and private widgets don't check or pre-read a file.
- `site-widget.js` uses a synthetic package to exercise Luna's site-consent screen,
  scoped state and actions, optional header Account placement and routing, options,
  fit sizing, the full-page handoff, and installation for an existing migrated bubble.
  The standalone YouTube Music project's tests exercise its own clock, native Like
  handoff and site-side updates, volume and title layout without live media or WebView2.
- `search.js` checks the solid search surface and that choosing a result closes the
  picker and shows the destination. In Project, Worktree, and Conversation it verifies
  that wheel scrolling stays inside the menu even at the boundary and that scrolling
  the picker dismisses the menu. It also checks that the Conversation search header
  stays put and does not obscure the option highlighted with the keyboard. It checks
  that a dismissed dropdown is inert during its exit, reopens without a stale layer, and
  closes immediately with Reduced Motion. Local and cross-project results match
  titles only, even when a synthetic host result contains a transcript snippet.
- `find.js` exercises Ctrl+F against a 420-row transcript with only the tail mounted.
  It checks the top-right bar floats without resizing or moving the transcript, that matches are highlighted in
  real chat bubbles (older ones in a temporary slice, without mounting the live history),
  literal case-insensitive matches, next/previous, live edits, no matches, Escape,
  draft preservation, staying at the last match when the query is cleared or Esc is
  pressed (including carrying an older match into the transcript at the same height,
  mounting only the rows around it, reading on downward, a reply arriving meanwhile,
  and Jump to latest restoring the tail), query clearing on a transcript switch, and absence
  of host searches or sends. Chromium does not verify the Windows accelerator handoff.
- `theme.js` checks the contrast of secondary labels and destructive actions over
  representative light and dark surfaces; it does not measure live desktop backgrounds.
- `bubbles.js` checks dedicated add forms, shared Widget Settings and editable Music and launch cards, explicit app launch, adding a package,
  archive and restore in the Widget Library, and explicit deletion without affecting
  other entries. `six.js` checks the limit and the Settings fallback to Widget Library
  in the browser; Rust checks native slot ordering below and at capacity. Neither test
  is a hands-on native launcher check.
- `widget-permissions.js` checks the permission and version summaries, consent and
  revocation, fresh consent when a widget newly requests background access, and last-error
  cards with mocked Tauri commands. It also checks that a card's **Allow** and **Clear** are
  buttons at the end of their line, in the same place, with **Allow** highlighted.
- `open-paths.js` opens the bubble every way there is after every kind of chat, counts what each
  waits for from Luna, and checks a chat's transcript comes once and is shown whole.
  It also checks that Tab shows button focus without an opening highlight, an ordinary
  widget page starts loading after the entrance begins, and an auto-fit widget's view
  and Settings reopen at its measured height. `opening.js` samples the entire
  reopen animation after a change of side: it must start on the new side and stay
  visible at one resting height. These browser checks do not see the native launcher.
- `quiet.js` counts how often the screen is redrawn while a chat is open: never when idle,
  and on one beat of 30 a second while it works; the dot of **Working** never jumps.
- `widget-bubble.js` checks that a widget's page and background page set and clear messages
  over Luna's head only as themselves, and that Luna hears which widget is on screen.
  `due-bubble.js` (needs `LUNA_TEST_KINDS`) checks when the To-do list says **Due**. How
  Luna picks and draws a message is in the Rust tests; hovering needs the Windows app.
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
  part of the app payload.
- The core suite runs without a To-do package. Set `LUNA_TEST_KINDS` to the folder
  containing standalone `todo/` to also run `kinds.js`, `due.js`, `tabs.js`, and
  `when-test.js`. A supplied but incomplete fixture fails rather than silently skipping.
- `downloads.js` checks individual file selection, cancellation, explicit install
  after confirmation, installing before adding a bubble, and declining a changed
  fingerprint. It also covers incoming updates, new permission prompts, focus staying
  on the current card, and archiving after reopening Settings.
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
  A simulated slow renderer checks that the entrance starts on its first visible frame
  rather than waiting through several slow frames. A separate 325 ms main-thread stall
  checks that the transform/opacity animations advance without a JavaScript frame clock
  on both first open and reopen. Reopening still waits for visibility, and both use the
  nominal 700 ms entrance. This does not measure native Windows paint timing.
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
  focus return, menu dismissal on wheel scrolling, row glides and reduced motion in light and dark. It also checks Undo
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
