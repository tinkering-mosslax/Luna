# Luna architecture

This guide describes the desktop app in this source tree, including unreleased changes. See the [README](../README.md) for user
behavior and the [release guide](releasing.md) for building and packaging it.

![Luna architecture: what's on screen, the Rust host modules, and what lives outside Luna](architecture.svg)

The diagram is drawn by [`tools/architecture-diagram.js`](../tools/architecture-diagram.js).
Whenever the architecture changes (a module, a boundary, or how parts talk to each
other), update the description in that script, run `node tools/architecture-diagram.js`,
and commit the new `architecture.svg` with the change. The browser suite's
`architecture-diagram.js` check fails while the saved image differs from what the script
draws.

## One bubble, several conversations

- The native Win32 cat and its menu live in [`cat_native/`](../src-tauri/src/cat_native).
  [`lib.rs`](../src-tauri/src/lib.rs) dispatches menu actions into Tauri. There is one Chat
  WebView window, not one window per conversation, shared by Chat, Settings and widgets.
- **First open.** So the first click doesn't wait for WebView2 to start, [`bubble.rs`](../src-tauri/src/bubble.rs)
  builds the Chat window hidden at startup. The host positions it in physical pixels
  before fitting its size and zoom to the actual monitor. The page applies its appearance
  and registers `bubble-show`, then emits `bubble-ready`. At that point the host checks
  the hidden window's geometry again before releasing any queued click, so the first
  reveal doesn't pay for a resize from the startup monitor change.
  Settings and widgets can then open without waiting for
  Chat's project, worktree and agent discovery. With an empty snapshot and no saved
  selection or open chats, Chat can open directly to the picker while discovery runs.
  The picker shows a status in place of its controls until the initial selection is
  ready. Agent executable discovery runs on a blocking worker, off the window thread.
  Restored chats, replies and approvals still wait for the validated session; the saved
  worktree query overlaps project discovery and is used only if the project is still
  available. A newer open request
  supersedes a Chat request that is still waiting. A click before the shell is ready is
  queued (`FirstBubble::Warming`). The shell keeps the original click time for diagnostics
  and falls back to a visible build if the shell has not responded after 5 seconds.
  Before sending the opening, the host shows the still-transparent WebView at its anchor.
  Every animated entrance waits for a visible renderer frame and checks that it is still
  the latest request. Reduced motion skips the entrance. Hovering never creates a window.
- **Tucking away.** Closing a panel (Back, a click elsewhere, or Esc) hides the
  window and keeps it, ready, for as long as Luna runs, so every opening is the same quick
  one and a typed draft survives. It costs one WebView's memory while idle. The window is
  only built again if it was lost (the stuck-start fallback above, or a page that never
  answers a close).
- **Native following.** One follower owns the shared panel's anchor and hit-testing
  updates. It resets its local placement state for each showing instead of spawning
  overlapping followers when the panel is quickly tucked and reopened.
- **Each showing is numbered.** Every opening gets the next number under one small lock in
  `bubble.rs` (`Panel`), held only while deciding and never across a window call. It travels
  in `bubble-show` (`showing`), or `__LUNA_SHOWING` for a window built visibly. The page
  closes with that number (`tuck_away` and `back_to_menu` take `showing`). If a newer
  showing began after the page started closing, Luna ignores that close, so a reopen
  within a close never ends up hidden. The 900 ms fallback that closes a stuck page only
  fires if no newer showing began. Repeated clicks are one opening: the same panel asked
  for again within 400 ms while it's out is dropped in Rust, and the page doesn't start
  over a showing of the same panel already under way.
- **Every panel opens the same quick way.** `open_bubble` sends what the panel needs with
  `bubble-show` (`ready`: a widget's details or why it can't open, or the settings), so
  the page pops it without a round trip first. The anchor is applied before the page
  counts as shown, so a reopen after Luna moved lays out on her new side from its first
  frame. A side-crossing still in progress from before is cancelled. A warmed bubble
  moved onto a screen with other scaling is refitted before it's shown. An opening that
  takes more than 120 ms from the click to its first frame is noted in `luna.log` with
  its steps (`note_slow_open`), as is a close that was let go.
- **Shared rendering.** Chat, embedded sites and allowed background pages use the same
  Windows WebView2 process and browser arguments. Luna draws them in
  software (`--disable-gpu`). On the graphics card a bubble waits for whatever game is
  using it: measured with one running, closing fell to 8-37 frames a second with freezes
  of up to half a second, against a steady 60 in software for about the same CPU time.
  Its drawing process runs below normal priority (`yield_to_other_programs` in
  `bubble.rs`; Windows starts it above normal), so it gives way to a video or game.
  So keep per-frame work small: animate only `transform` and `opacity`, move only rows near
  the view, and never change an inherited CSS variable or a `*` rule during motion.
  Anything that never stops moving (the typing dots, **Working**) moves on one shared beat,
  30 a second (`steps()` in `chat.css`, `BEAT` in `chat.js`): a free-running animation redraws
  the whole window 60 times a second.
  `tests/ui/quiet.js` counts the redraws.
- **Resting while out of sight.** A hidden window doesn't tell its page so: left alone, the page
  goes on drawing and keeps its memory. [`pages.rs`](../src-tauri/src/pages.rs) does. Twenty
  seconds after its last use a page rests: it draws nothing, while its
  scripts still run (the chat still gets replies, a website still plays). Review request's page,
  the right-click menu's and a site's Back bar then sleep, as does a website where nothing has
  played for two minutes: she listens every ten seconds and counts from the last sound, and a site
  that says it's playing (also while it loads) stays awake. Only websites give their memory back: Luna's own pages share the panel's process,
  and emptying it made the next opening slower (laying out a panel took about 100 ms instead of 42). `tidy` runs with the background tick; `wake` comes before showing a page or
  talking to it, and as her menu comes out, so the chat is ready before the click. Anything new that
  shows a hidden page or evaluates a script in one must call `wake` first.
- **Never make a window on the main thread.** Windows can't create a page while it answers another
  one: every page of Luna's would stop for good. Plain `#[tauri::command]` functions run there, so
  one that may need a website's window (`web_window`) is `async` or hands over to a thread. A test
  in `widget_host.rs` checks that.
- **Starting stays out of your way.** Making a page stops every window of Luna's for a moment
  (150-350 ms in a debug build). At startup she makes only her panel. The rest waits in `pages::calm`
  until you've left her alone for a few seconds. The right-click menu and a widget that asks
  to load early go first. After at least four quiet seconds and its turn in the queue, one
  already-permitted YouTube Music page can load so it can report the player sooner. Other
  sites still wait for 12 quiet seconds. Until the site reports, its widget shows the last song
  from Luna's profile (see **YouTube Music's last song** below). Choosing a site widget before its site is loaded still loads
  it just after its panel has opened.
- **A page made out of sight never takes the keyboard.** A new window or webview does, unless it's
  built with `.focused(false)`. The panel you had just opened then lost the focus and closed by
  itself. A test in `widget_host.rs` checks every builder.
- **One process for Luna's pages.** `--process-per-site` in `BROWSER_ARGS` puts all of Luna's own
  pages in one process. Widgets' sealed pages and each website keep their own.
- **Quiet while closed.** With nothing out, those loops wait for `PANELS` to be nudged (or a
  second). The pointer is sampled every 12 ms only while it moves. Glass that looks the same as in
  the last frame is copied, not worked out again (`GlassCache`). Words for a chat that's put away
  are sent four times a second.
- **Quiet while open.** The loops in `bubble.rs` that follow the chat and watch for outside
  clicks run 60 times a second while a panel is open. They read its window straight from
  Windows (`chat_native`), since each Tauri window query wakes the main thread.
  Luna's own drawing thread takes a full step only when something is due; in between it
  just samples the pointer for the summoning circle (`glance` in `cat_native/win.rs`).
- **Drawing while unfocused.** A click elsewhere moves the focus to another app before
  the closing motion plays. `BROWSER_ARGS` in `lib.rs` turns off WebView2's occlusion
  tracking and renderer backgrounding so the see-through, always-on-top window keeps
  drawing that motion. The switches are shared by every Luna window, since they share one
  WebView2 instance.
- [`ui/chat.js`](../ui/chat.js) displays one selected chat. It uses its runtime chat ID
  when sending, stopping, or answering an approval or question. A chat-scoped update
  from a background chat does not change the visible transcript. A full reset replaces
  the visible chat; status updates refresh the Open chats list and its indicators.
  `open_chat_titles` copies the listed Pi and Claude Code selections under the chat
  lock, then reads their exact title metadata off-thread using the same parsers as
  the history picker. It doesn't load transcripts, start agents, or depend on the
  selected worktree. The renderer matches titles by agent, worktree and conversation
  ID, keeps the registry's fallback for unknown names, and ignores superseded
  lookups. Every title comes from `sessions::conversation_name`: a name you gave, else the short
  title Luna wrote ([`titles.rs`](../src-tauri/src/titles.rs)), else your first words, never a
  compaction summary. ACP agents' listed titles go through `sessions::acp_title`, the same order: a reported title that isn't just your first words (compared with the words `titles.json` keeps beside each title) counts as a name you gave; otherwise Luna's title; otherwise what the agent reports. ACP names are remembered in the panel after the agent has listed them.
- **Switching chats sends one transcript, less what the page has.** `select` and `show_chat`
  answer without it; it comes once, as the `reset` event, in order with what is said next
  (`settle` in `chat.js`). The page keeps the last four transcripts and says so (`have`):
  each has a number and a count of its changes, so Luna sends only the lines changed since.
  Change a transcript only through `push`, `update` and `append_assistant`, or number it anew.
- **Every opening waits for as little.** The working dots or a reply for a widget's chat you
  left the bubble on shows it as it was (`stillIn`). Otherwise what the page needs comes with the
  opening (`prepared` in `bubble.rs`), and a widget's page loads behind its Settings or chat
  afterwards (`loadBehind`). Opened by its bubble, that page loads once the entrance has begun,
  so both start alike, and one that fits its content opens at the height it last had
  (`fitHeights`). Archiving keeps that height but drops the live page; deleting
  forgets the height as well. `tests/ui/open-paths.js` counts the waits for each way in.
- [`agent.rs`](../src-tauri/src/agent.rs) owns the registry of runtime chats. Each has its
  own agent process, transcript, outgoing queue, pending requests and status. The
  selected chat and the chat being processed can be different. A process run has a
  generation ID so late output from a stopped run cannot be routed to a new run.
  Switching conversations does not stop the chat you left. Agent setup, executable
  paths and idle timeout are under the always-visible **Agent** section under **Chat with**, not global Settings.
  Agent picker switches
  prefer the latest visited open chat for that agent and worktree; explicitly choosing
  **New Conversation** bypasses that lookup. The project picker discards worktree
  results superseded by a newer lookup. Saved entries retain visit order so
  resumable chats keep that preference across restarts. There is no fixed Luna limit
  on open chats; normal system and provider limits still apply.
- The native status uses aggregate agent state. `anyWorking` (any chat busy and not
  waiting for you) drives her laptop animation, whichever chat is on screen and whether
  the bubble is open. The picker shows per-chat **Working**, **New reply**, and **Needs
  you**. The separate `workingElsewhere` flag means at least one listed chat
  outside the displayed transcript is still working. This lets the dots stay clickable
  alongside her menu or another chat without changing the laptop animation. Hover
  changes the dots' emphasis, not their click target. Higher-priority notices still
  come first. At click time Luna opens the most recently visited eligible chat,
  skipping the displayed transcript, idle chats, chats waiting for input, and removed
  entries.
  An approval or question belongs to its chat even if another agent uses the same
  request ID. A pending approval or question uses waiting state, not unread state.
  The desktop pill uses `waitingElsewhere`: if the displayed transcript already
  contains the only pending request, the inline card is enough. A request in
  another chat shows the pill, once no panel is open, and is the target of the separate approval.
  Resting the pointer on **Review request** for 35 ms opens the approval panel, as a click
  does, once per visit of the pointer: it reopens only after the pointer has left a
  visible pill. It doesn't open while Luna is carried or pressed or while she's
  leaving, and the host opens nothing if every request was answered meanwhile.
  [`approval.rs`](../src-tauri/src/approval.rs) opens a separate WebView using the
  same approval cards and stylesheet as the chat. It is prepared hidden once an
  agent works while the chat is away (`warm_for_work`, on the background tick): it's a page as
  large as the chat's. The review signals readiness
  before receiving any cards. An early click or hover queues one request; if
  that preparation fails or times out, the normal on-demand path remains.
  After hiding, the renderer can reopen without building another WebView. Opening or
  answering never selects a transcript. The review has no navigation controls;
  whenever the pinned transcript becomes visible through the regular chat
  controls, the floating review yields to the inline card. The approval window has its own
  placement and capability; it reads the saved Chat width without changing
  `ChatPlace`, and clamps that width to the monitor's work area. It measures its cards
  while hidden, then prefers the pill's side and tries the other unoccupied side
  if needed. If neither side fits with Chat open, it waits for that showing to
  finish closing before placing. It scrolls on a very short screen. The menu makes
  room for both panels, and focusing approval does not dismiss Chat.
  A closing chat reports its tuck before detaching. The pill goes then
  and comes back over her head once the chat is gone (`panel_out` in `cat_native/win/above.rs`). The approval window itself keeps the pill hidden until it
  closes; a failed opening releases it.
- **Tables in replies.** The Chat Markdown renderer shows pipe tables with a header
  and separator as HTML tables, in both saved and streaming replies. Cells wrap to
  the available chat width; if there are too many columns to fit, the table scrolls
  sideways without moving the transcript. The table frame can take keyboard focus
  so the arrow keys can scroll it. Pipes in ordinary text and fenced code
  do not create a table.
- **Finished replies.** `chat.js` reports the visible, focused transcript with
  `mark_read`. The same report also carries the displayed transcript for working dots,
  even when the window loses keyboard focus. Keyboard focus counts as reading only while
  the transcript is at its latest edge. Scrolling upward clears that read claim without
  changing the displayed transcript; incoming words preserve the viewport and show a
  jump-to-latest control plus the current-chat unread dot. Returning to the edge clears
  them and resumes following. The jump is cancellable by scrolling; it tracks the moving
  bottom during a live reply and does not claim read until arrival. A different panel
  or picker clears the display report. The
  backend checks the active chat and window; just having a bubble open does
  not count as seeing the conversation. A turn with assistant text that ends unseen
  marks the chat unread and emits a `finished` event with its chat ID and this turn's
  teaser, if available. Permission-only and other silent completions don't re-mark a
  chat unread or trigger a reply nudge or completion speech.
- **Speech during review.** [The native speech gate](../src-tauri/src/cat_native/speech.rs)
  is muted while any listed chat has a pending request or the review window is
  active, including its exit. It drops queued speech and clears the current
  line. The Win32 painter shares that state: it suppresses hover commentary
  and teaser text and defers update speech. The actionable review pill stays
  visible when eligible.
- **Notifications.** A hovered reply previews the unscaled teaser as its native glass
  expands. It anchors the destination to the resting pill and keeps the whole pill
  within the preview, independently of where the pointer enters. Reversing hover
  keeps the last painted geometry and text blend.
  The same notice still owns the click.
  The [reply queue](../src-tauri/src/cat_native/replies.rs) pauses
  timed replies while a review is pending or active. Expiry waits for the hovered
  teaser to close back to its pill before handing off to the next reply or the
  unread state. Reading or removing a chat also removes its queued notice. After the last request is handled, multiple remaining replies can be
  shown together instead of replaying the backlog. A timed click carries an exact ID
  through the open request and `show_chat`. Reply and working-dots navigation carry
  the native showing number. The agent checks that the showing is still live after
  taking its chat lock, before changing the selected conversation. When the target is
  already the selected chat on screen (and not a restored chat still to be opened),
  `show_chat` records the visit without a `reset`, a settings save or the transcript in
  its reply, so a pill for the chat you just left opens as quickly as the Chat bubble
  instead of copying and re-rendering the whole history. The floating
  review has a separate showing ID and never selects a conversation.
  The renderer ignores older showing numbers and coalesces duplicate openings only
  for the same mode and showing. The approval card's auto-close timer applies only
  to its own showing, so it can't hide a Reply or Chat opened afterward.
  The lingering pill opens one unread chat directly
  or opens an unread-only picker for multiple chats. A stale click on a
  missing or unlisted chat shows a message instead of switching to another transcript.
- **Where a chat lives.** An open chat runs in Chat, in a widget's Customize folder, or
  in an unfinished New Widget draft's folder (`widget_workspace::chat_place`). The reply
  notice names a widget chat by its place ("To-do list (Customize)") without quoting its
  reply. Desktop routes to an exact chat (a timed or lingering Reply, the desktop Unread
  Replies picker, the working dots) go through `routeToChat` in `chat.js`: an ordinary
  chat switches in Main Chat; a widget chat opens on its Customize or New Widget page.
  Only the desktop reply surface crosses scopes; the transcript, Open Chats, saved chats
  and header dot are local. The Chat launcher dot is for Main Chat only. An installed
  widget shows its own unread dot on Widget Settings and a trailing dot and reply
  label on the Chats row, without replacing the row's description. Desktop launcher bubbles keep chat dots at the top right,
  keyed by workspace identity, and widget-owned badges (e.g. To-do) at the top left;
  both may show on the same bubble. Selecting an open chat prepares its transcript
  through the host, then reveals it with the same in-bubble transition as Back and
  focuses the composer, including when the target was already current. Leaving Customize clears the
  saved-history section so it cannot show up in the Main Chat picker. A timed teaser
  expiring is not a read receipt: with the panel closed, the desktop Reply or reply count
  can still lead to that unread conversation. Desktop Reply counts only unread chats it
  can open. An archived widget retains unread state but does not contribute until restored;
  a deleted widget or draft's chat is unlisted by `Agent::close_orphaned_chats` and is not restored.
- **Update announcement.** The checker makes a discovered release available in Settings
  immediately. The native cat holds the notice separately from regular speech until
  Luna is visible, her panel is closed, and no higher-priority status needs the spot.
  The app records the version as announced after a visible frame, not at discovery.
  `settings:update` uses the cached WebView, opens Settings at Version, and does not
  open a browser. A delayed panel response cannot reveal Settings over a newer request.
  The notice waits while the pointer is on it, so it can't fade away from under a click.
- **Keyboard handoff.** Each Luna window opened to be typed or navigated in (Chat, the
  floating approval, a widget's popup menu) activates its top-level window *and* moves
  focus into its WebView (`bubble::focus_bubble_input`). Focusing an element in the page
  alone does not route the first keystroke on Windows. Chat forwards Ctrl+F and F3
  to its document instead of WebView2's page finder; other browser accelerators are unchanged.

## What survives a restart

Interactive Settings edits commit the primary file before publishing the updated state
or clearing preferences for permanently removed shortcuts. If the primary save fails,
the edit is rejected. A backup failure after the primary commits is logged separately.

| State | Owner | Persistence |
| --- | --- | --- |
| Selected conversation and **Open chats** entries | [`config.rs`](../src-tauri/src/config.rs), `Config.last` and `Config.open_chats` | `%APPDATA%\luna\config.json`. An entry stores its selection (including agent, worktree and provider conversation ID), display title, and whether it has an unread reply. At startup that unread state goes to the cat too, so the dot on her **Chat** bubble returns without waiting for a chat event. |
| Short AI titles | [`titles.rs`](../src-tauri/src/titles.rs) | `%APPDATA%\luna\titles.json`, keyed by agent and conversation, each with the first words it was made from (older files hold just the title). `Agent::title_new_conversation` runs as soon as a new conversation has its first message and an id (otherwise after the first reply). It only builds a `titles::Job`: the agent itself first, then Claude Code, then Pi as fallbacks. `titles::start` runs the job on its own thread and tries each writer until a title passes the checks. Nothing is fixed: no model is named, so the agent's current default (or the model chosen in the chat) answers. Claude Code and Pi run once with nothing saved (`claude -p --no-session-persistence --tools "" --setting-sources project --strict-mcp-config`; `pi -p --no-session --no-tools`, with Pi's extensions left on because the model can come from one), the request on standard input. An agent added through ACP is asked on its own temporary connection (`acp::side_session_text`): a new conversation, one question, then `session/delete`, or, for an agent Luna deletes the other way (Codex: its conversation file, see `setup::delete_conversation`), that way once the connection is closed. With neither way to delete, the agent is not asked, so nothing is left in its history. Each writer has 25 s. Only the opening request goes to the writer: a long request is sampled from both ends within the same 1,600-character budget, after attachment and skill bodies are removed. A title of 2–8 words (3–6 are asked for) with no links, paths or odd characters is kept; an unusable answer is asked for once more before the next writer is tried. After saving, Luna updates the matching open row in place. The job never blocks sending or changes the transcript; it logs the writer and failures without logging title text. If no writer returns a usable title, a long message gets the local label **Long Opening Message**; a short message keeps its existing first-words fallback. A one-shot tool keeps no conversation to reopen, so it gets no title. Deleting a conversation also removes its title; a full file (5,000 titles) makes room one title at a time. |
| Saved conversation history | The agent; Luna reads it through [`sessions.rs`](../src-tauri/src/sessions.rs) or ACP | Agent-owned history, not a second transcript stored in Luna's settings. The whole conversation is read (outside the chat's lock, before a selection takes it) and the last four read are kept while their file's size and time are unchanged. Pi's tool answers are passed over without being parsed, and a damaged line is skipped on its own. The page holds it all but mounts only the latest 80 rows at first; scrolling up adds earlier rows in place, and returning to latest releases the older DOM when it is safe to do so. Every panel shares that page, so leaving thousands of visited rows mounted could slow later openings. |
| Local build card destination | [`agent.rs`](../src-tauri/src/agent.rs), `Config.build_chats` | Once a build starts, Luna remembers its saved conversation (agent, worktree and conversation ID) by registered update worktree. This is routing only, separate from the protected approval and fixed recipe. If the conversation isn't open, the watcher waits; without a saved destination it requires a single exact worktree match. `Inner.build_wait` (memory only) holds the reason, and `build_wait_here` gives it to the workspace's chats, with **Build Here** when one has to be chosen. See [local builds](local-chat-build.md). |
| Live agent, queued messages, pending approvals and questions | In-memory runtime chat | Not restarted or replayed by the Open chats list after Luna quits. |
| Unsent text and attachments | In-memory composer, keyed by chat ID in `chat.js` | Kept while switching chats in the loaded bubble. Not saved across Luna restarts. |
| Added and hidden projects | `Config.extra_projects` and `Config.hidden_projects` | Luna settings. Paths are compared using the platform's path conventions. |
| Settings safety | [`config.rs`](../src-tauri/src/config.rs), [`util::write_atomic`](../src-tauri/src/util.rs) | Every save writes a new file, flushes it to disk and swaps it in, then refreshes `config.backup.json`. If a settings file can't be read, Luna moves it to `config.damaged-<time>.json`, loads the backup (or defaults), and says so once she appears. If the damaged file can't be moved, Luna leaves it alone and skips writes until it is fixed or moved. A missing primary is restored from a readable backup. Fields this version doesn't know (from a newer Luna) are kept as they are and written back; only retired fields (`hiddenBubbles`) are dropped. |
| A bubble's kept file | [`kinds::keep`](../src-tauri/src/kinds.rs) | Saved the same whole-or-nothing way, so a crash mid-save leaves the previous version. A linked file is written at its real location. If another app holds the file so it can't be swapped, the save fails and Luna leaves the old contents intact. |
| YouTube Music playback position | `bridge.js` and `music.js` in the standalone package | When the embedded YouTube Music player exposes its track ID, the bridge checks it against the player's response and validates the playback clock before sending the elapsed time. During a handoff the deck holds elapsed time and seeking until the clock is ready; it shows the new duration if confirmed. The media-element path is the fallback if the player interface is unavailable. Samples include their timestamp, playback rate, and whether the clock can advance. The deck accepts position corrections of any size and only projects a fresh, advancing sample for up to 1.5 seconds. A stale cached sample is held at its last known position until the visible panel gets a new report. |
| YouTube Music's last song | [`last_song.rs`](../src-tauri/src/last_song.rs) | `last-song.json` in Luna's profile, by site page: title, artist, album, artwork address, position, length and volume; no account details or searches. Written for a new song, a pause, and at most every 15 seconds while it plays. After a start the widget shows it at once, paused, and Luna keeps it there while the site is still loading. Play pressed meanwhile starts the song once the site has that same title. The site's own report replaces it; if the site is up but brings no song back within 20 seconds, the widget says what the site says. Deleted when YouTube Music reports that you're signed out with nothing playing, on sign-out from Luna, and when the bubble, its widget's code or its site permission goes. |
| YouTube Music volume set with the widget's slider | `bridge.js` in the standalone package | YouTube Music's origin storage in Luna's WebView profile. Once you choose a level, the bridge keeps page volume writes and new playback at that level before they reach the media element, with lifecycle events as a fallback. This applies only to YouTube Music. Clearing the profile's site data also clears the preference. |

A saved conversation opens directly into the bubble and is added to **Open chats**.
A blank **New Conversation** stays off the list. Sending the first message lists it
immediately; it becomes restart-safe once the agent supplies a conversation ID that can
be reopened. One-shot agents without saved sessions cannot restore a conversation.

The restored selection is listed at startup, even for an older settings file with no
saved list. Other saved entries don't start agent processes in the background; their
history opens when selected. Opening the same agent conversation in the same worktree
does not duplicate it. Clicking **×** unlists the entry without deleting its history
or interrupting its reply. If it was selected, `agent.rs` selects a blank conversation
with the same agent, project and worktree, broadcasts the new snapshot, and saves that
selection. It remains selected whether the bubble is hidden and shown again or Luna
is restarted. Removing another entry leaves the selected chat alone. The Tauri command
`close_chat` performs this operation; **Stop** and **Delete conversation** are separate.

## If Luna's window breaks

The desktop cat runs on its own thread ([`cat_native/win.rs`](../src-tauri/src/cat_native/win.rs), its parts in `win/`).
A panic there no longer leaves the app running without her. A panic in a window
message is caught before it can end the app. Then, as for one in her loop, the thread
logs it, closes the broken window, and builds a new one where she was, with the same
shared state (status, replies, shortcuts). She says once that she's back. More than three
restarts in a minute stop the attempts (logged) so a repeating fault can't loop; Chat and
the tray keep working. A Windows build with the `crash-drill` Cargo feature (`cargo build --features crash-drill`),
run with `--crash-drill`, breaks her loop after 5 seconds and a window message after 12, to
check this on Windows. Release builds don't include the drill.

## Projects and conversations

[`projects.rs`](../src-tauri/src/projects.rs) lists only explicitly added folders.
It deduplicates paths and excludes hidden folders. **Remove** in the Project dropdown
hides a folder from the list without changing its history or any running chat. Adding
it back removes the hidden setting. Worktrees come from Git; the selected checkout,
not Git's first checkout, is the default. When an added subfolder is not a worktree root,
Luna uses that exact folder. Provider history is independent of the Projects list and
an open chat does not register a folder. With the corresponding agent selected,
[`sessions.rs`](../src-tauri/src/sessions.rs) lists the saved terminal sessions for that
working folder, including Pi's configured shared session directory. On Windows,
session lookup and built-in agent launch prefer inherited provider directory settings
and fall back to the current user's Windows environment settings when absent. The Project, Worktree, and Conversation dropdowns scroll their
own choices without moving the picker behind them. If the picker itself scrolls and
moves the opening control, the floating list closes. In Conversation, the search bar
stays visible as choices scroll, including during keyboard navigation. The host's
`search_conversations` searches titles only; it does not index transcripts or return
message snippets. Chat keeps the existing project and widget visibility filters.

**Ctrl+F** searches literal text in user and agent messages of only the current chat.
It scans the in-memory transcript in short slices, including older rows that are not
mounted. The compact glass pill floats at the top right over the transcript, which keeps its
size. A match that is already mounted is highlighted in place (CSS Custom Highlight, no
DOM rewrite) and scrolled clear of the bar; a match further than a screen away jumps
with a short fade instead of a long scroll. An older match is shown in a temporary pane of real chat bubbles (up to
41 rows around it) while the live transcript is hidden, not trimmed or expanded. Find
does not invoke the host or store a query. Live replies don't pull the view away while
it is open, and it cannot acknowledge unread replies. As in a browser, clearing the
query or pressing Esc leaves the view at the last match. On Esc, a match from the
temporary pane is carried into the transcript at the same height. If it is near the
mounted rows they extend upward; otherwise only about 80 rows around it are mounted
(a *detached* window, `renderedFrom`..`renderedTo` short of the end) rather than the
history in between, so Esc costs the same at any length (a 6,000-message probe went
from a 1.6 s freeze to under 20 ms). While detached, scrolling down adds later rows and
lets the top go, new rows wait unmounted with **New** on Jump to latest, and Jump to
latest remounts the tail with a short fade. The chat stops following unless that is the latest
edge. With no match ever shown, nothing moves. Focus returns to where it was. Closing or
switching chats clears it.

Luna discovers projects and runs configured chat agents independently. It does
not look for Orca, read its workspaces, or hand chats off to another app.

## Local widgets and desktop shortcut menu

Luna owns the host: the desktop menu, Settings, the sandboxed frame, the kit, theme,
file bridge, checklist reminders and the player for widget animations and notices. A
widget (a *kind*) owns its page, artwork, animations and behavior in its own folder under
`%APPDATA%\luna\kinds`. Luna ships no widgets. A missing or broken widget affects only
its own bubbles.

Chat and Settings are the only built-in menu items and cannot be hidden or removed.
Old `hiddenBubbles` settings are ignored and not written back. The legacy built-in
`orca` order key is ignored, not converted; an Orca app the user adds is an ordinary
App shortcut. Saved shortcut targets are the keys for order and identity.

### Shortcut states

A shortcut is in exactly one list in `config.json`: `shortcuts` (active, at most six)
or `archivedShortcuts` (removed).

| Action | From → to | Effect |
|---|---|---|
| Add | none → active | Requires a free slot. Apps resolve through a local executable or Start menu shortcut. A duplicate target is refused. Each widget kind has one bubble, active or archived; the picker opens an existing bubble's details rather than creating another and `config::second_widget_bubble` enforces the same rule. |
| Remove | active → removed | Leaves the desktop menu, prewarming, reminders, notices and the file bridge; a notice or animation of its own that is playing stops. An embedded site's window is closed and its cached state dropped. |
| Restore | removed → active | Only with a free slot. |
| Delete shortcut | removed → none | After a second confirmation. Forgets the shortcut and its Luna-only state: never its app, widget folder, kept file or a site's sign-in. Widget Settings waits for an in-progress Library package deletion, then checks that the same shortcut and confirmation are still open. |

Every removal path (Settings, the bubble's popup, and deleting an installed widget) saves the
new settings first, then calls `widget_host::forget_removed_bubbles` once. It forgets what Luna
kept only for bubbles that are gone for good: a widget's preferences and last error, the
bubble's Customize folder, and a site's cached menu icon once no other bubble shows that site.
`config::forget_removed_shortcut_state` drops the bubble's menu position and saved size.
Archiving keeps all of it. At startup, empty Customize folders that no bubble owns (left when
Windows couldn't delete a folder an agent was still in) are removed; a folder with anything
in it is never removed automatically.

Settings saves on the backend, which rejects more than six active shortcuts instead of
truncating; loading archives any older overflow. Library changes save in the
background; a failed save restores the previous list and says why.

### New Widget and package intake

LunaV2 routes the dotted **+** on the native menu around Luna directly to **New
Widget** (`widget-draft`). This action stays at the end of the row and is not persisted
in the menu order. It exists only below the active shortcut limit. At capacity,
Settings exposes **Widget Library** so existing widgets can still be managed.
There is no Add gallery or project-based widget handoff.

**Downloads.** **Widget Library → Install Widget File…** opens the native picker in
Downloads. `pick_widget_download` accepts one valid `.lunawidget` directly in Downloads and
returns its name, capabilities, and exact SHA-256 fingerprint without installing it.
**Add** (or **Allow and add** for a widget that requests network access) installs that
version, then creates its bubble. Settings checks Downloads for updates while a widget's
details are open. A newer copy offers **Update** there and on its own row at the top of the Library,
without creating another bubble. If the
download changes or disappears before installation, nothing is installed; the user can
choose the file again. See [`kind_package.rs`](../src-tauri/src/kind_package.rs) for the
4 MB and 64-file limits and package checks; the backend rejects incompatible widgets
(`needsLuna`). A selected package is read, not run.

An update stages a replacement beside the live widget. Saved files outside its folder are
untouched. Existing saved files inside it are copied to the same relative paths before
the replacement goes live. A conflict stops the update before replacing the folder or
recycling any packages. The chosen download and copies at the same or older version are recycled after a
successful install. Confirmed **Delete…** recycles the installed folder
and removes its shortcuts and settings, not saved list/note files or pending downloads.
If a saved file is inside the widget folder, Luna refuses deletion until the file is moved.
Luna validates the folder and saves the new settings before recycling. If saving fails,
the package and shortcuts are left alone. A failed recycle restores the old settings;
if that write also fails, Luna reports both failures and keeps the widget data.

The draft sheet is intake and navigation, not a second chat engine. **+ → Chats**
shows unfinished conversations from New Widget, Add Website and Add App using the
same chat row renderer as ordinary Chat. It reopens the matching workspace and
conversation rather than creating a fresh one. Naming or Continue alone creates no
Chats row. Back from authoring starts a clean intake; a conversation with sent content
remains under Chats, while an untouched workspace is forgotten. Outside dismissal and
switching bubbles preserve the active intake instead. Adding a widget transfers ownership of the same workspace; it doesn’t copy its
conversations. **Widget Library** is a management surface, not a draft-source picker.
It scans Downloads while visible; validated entries can be reviewed with **Install…**.
It never installs on discovery.

The native window handles the configurable summon shortcut (default **Ctrl+Alt+L**)
and the opt-in pointer circle. Both use the same crouch, leap and land beside the
pointer, within the monitor's work area. A recognized circle consumes its trace;
a fresh circle has no fixed cooldown. Very short moves and reduced motion settle
in place. No summon path selects a panel or steals focus. The existing follower
reconciles an already-open panel after landing. This is not a saved home move. The gesture
recognizer is local, keeps only a short motion in memory, and is disabled while using
mouse buttons or while Luna is hidden. The main bubble and Review window disable the
OS border around their transparent stage; the rounded surface is drawn in the WebView.

For exclusive fullscreen, `win.rs` combines the Windows shell's exclusive Direct3D
signal with the foreground window's monitor and bounds. It leaves other monitors
alone and briefly holds the last confirmed monitor through foreground transitions.
If her own display is occupied, she packs the laptop without changing agent work.
[`fullscreen.rs`](../src-tauri/src/cat_native/fullscreen.rs) chooses a free work area
and brings Luna in with a short hop from its facing edge (a stationary fade with
Reduced Motion). Luna keeps the
new home after the game. If no screen fits, the layered window hides without a hit
target until it can reappear. The bubble follower suspends attached-panel geometry
and mouse input during this display transition, then reconciles it without taking
focus. No game process or setting is changed.

Right-clicking a custom widget on Luna's native menu shows a compact Luna-styled
popup in its own WebView, anchored to that bubble. One window
serves every bubble and stays loaded between openings, hidden and see-through, so a
right-click never waits for a WebView to start. Luna places and shows it; its page animates
only transform and opacity. Right-clicking another bubble moves it: the page lets go,
answers `moved`, and comes in at the new place. Each opening has a number that goes with
every answer, so a late one can't close a newer menu. The shown popup is Win32-owned by the
sprite. Luna suspends her periodic topmost raise while a popup is active, and
the row stays out. Her drawing thread only reads a flag for this, never the menu's lock, and
no window is called while that lock is held: a window call can wait for either thread. On an outside press the native watcher
makes the popup click-through and asks its page to fade out; it is hidden once cleared, or
after 350 ms if the page doesn't answer.
Every optional bubble can use it. **Widget Settings** routes to `widget:N:settings`, as do an open
widget's sliders. Settings shares a header, Customize chat and lifecycle controls
across package, Music, and website/app bubbles. Optional feature preferences live on
the shortcut record; missing preferences preserve defaults. Launch options never
retarget the shortcut or change the Music profile. Package permissions, saved file
remain package-only. Connected agents move to the end of the
preset list and are managed from the Chat agent pills (right-click or Shift+F10).
The popup confirms **Delete…** inside the same themed WebView—never a native Windows
message box—then rechecks captured record identity, not
a menu index. Non-package deletion drops only the bubble and Luna-only state, including
saved geometry and the site's cached icon. It never recycles a website, app, local target or shared browser profile.

Widget Settings exposes **New Chat** and **Chats** separately. Both enter the shared
**Customize** Chat interface with a separate selection and folder for each widget. The
shared interface does not share the ordinary agent runner or its tools. Its picker filters open chats and conversation
results to the widget's workspace; ordinary Chat excludes those rows. The
widget name, not the workspace folder, is displayed in the header. Existing
widget pages pause while Customize covers them. Direct settings need no agent.

`widget_workspace.rs` prepares a stable workspace with a baseline, the authoring
contract and a `widget/` draft. It stages settings in `bubble.json` and optionally
a package page. Website and app intake carries a resolved destination as data
instead of inserting a user message. The draft includes no saved widget data
or preferences. Review reports validation errors, changes, and requested site
and background permissions. Preview serves the reviewed page bytes in a
sandboxed iframe with empty in-memory data, no host writes, no host fetch, and no
launch of the original destination. A bounded cache keeps recent reviewed snapshots
independent of subsequent assessments. Return to Chat to revise; only Add or Keep
activates the reviewed changes. A simple shortcut has no prototype page; its compact
review shows only Reset Draft and Add Widget. Keep reassesses the fingerprint under
the workspace and settings locks. For code changes it writes a new private package
revision without overwriting the installed package. One atomic `config.json` commit
switches the shortcut, settings and exact approved grants to the new revision.
A restart before that commit uses the original; a restart after it uses the new
revision. Unreferenced revisions are not offered for use, and original code remains
available to the previous config. The saved-file path and preference namespace
do not change. Keep refuses code edits to a shared package or to a package still
containing a bubble's saved file. The derived `widgets.json` projection is rebuilt
from the authoritative settings on startup. The Chat-only authoring commands are
granted by `capabilities/widget-authoring.json`.

Chat's read-only footer places Project and Model on the left and Context with its
used percentage, filled bar, and token counts on the right. Opening
Chat starts no agent: the footer shows what that chat last reported. Beginning to type
starts Pi (`warm_agent`), so it's ready by the time you send, and asks it for state and
session stats without a prompt. Agents and everything they start run at below-normal
priority (`util::in_background`). Claude supplies the active model and reports per-model
capacity and per-message token usage, including cached input. ACP agents can publish a
model choice and context used/size through session metadata and updates. Values are
chat-scoped. Luna displays a dash where the protocol has no reading, rather than
inventing a default or treating cumulative billable usage as context.
Opening Pi's `/model` choices again asks Pi for its catalog; filtering stays local.
Compaction is a transient per-chat state in agent snapshots and status events. Pi's
`/compact` is tracked until its RPC response; automatic Pi compaction and Claude
status records can change the badge without finishing the turn. A provider that
supplies no compaction signal keeps the generic Working state. The Chat header
uses its existing live status, and a request for input still takes priority. Once
compaction finishes, Luna clears the now-wrong pre-compaction Context reading until the
provider returns fresh session stats.

#### Bounded authoring connection

Customize and New Widget work with Pi and Claude Code. Each has a mode that answers one
request with every tool turned off and saves no conversation
([`widget_edit.rs`](../src-tauri/src/widget_edit.rs)). Luna sends the widget guide, the draft's
text files, any problems Luna found in it and the recent messages; the agent replies with
words and marked file blocks. It can't open, change or run anything. Luna checks every
name and edit, writes the whole new draft beside the old one and swaps it in, and only if
the draft and its widget are as they were when sent (`widget_workspace::stage_edit`). If
Luna can't use the result, the agent gets one more look at the reasons. Stop ends the
program and its reply changes nothing.

The provider sees the draft's files and the chat. It is never sent a widget's saved data,
preferences, grants, or another widget. The agent signs in as it does in a terminal; Luna
copies no credentials. Other agents have no known tool-less mode and are refused, with no
fallback to an ordinary run. Luna keeps what was said beside the draft
(`.luna/chats`, written like a Pi conversation: `sessions::keep_authored`), so it is under
the widget's **Chats** and survives a restart; deleting the widget deletes it. Model and
context come from what the agent reports for that request: each request carries the guide,
the draft and the chat, so that is its size, not a running total.

Every change can be previewed, not only one to the page: `widget_draft` returns the draft's
page under its new name or, for a widget without a page, its card.

#### What agents can change

Every agent program Luna starts for you (Main Chat, titles, status checks, one-message
agents, Customize) goes through [`write_scope.rs`](../src-tauri/src/write_scope.rs). On
Windows, Luna starts herself as a small helper that gives the agent a write-restricted
token: it reads and writes as you do, except in Luna's settings folder, installed widgets,
Customize drafts, and widget packages (`kind.json` beside `view.html`) near the top of your
projects. Programs the agent starts inherit this, and end with it. If the limit can't be
set, the agent isn't started.

The first launch adds two entries to those folders' Windows permissions: a refusal for a
SID only Luna's agents carry, and one restating the owner's usual right to change
permissions, so an agent can't use that right to lift the refusal. Your own access and
other programs' don't change. The helper keeps the folders open meanwhile, so they can't be
renamed; an update or Keep changes only what's inside them. Folders are compared by where they
really are: Luna's settings folder can be a link into a project, and an installed widget held by
its other path couldn't be updated while an agent ran. If a widget's folder still can't be moved,
the update replaces the files inside it, with a backup until it's done (`replace_inside` in
`kind_package.rs`).

Limits: this governs an agent's own file changes, not a program it might ask to act for it
(a scheduled task, a running service). A file already carrying its own explicit permissions
can escape an inherited refusal. Widget packages deeper than four folders, past the first
4,000 folders of a project, or beyond the first 60 packages aren't found. Terminals you
open yourself, including the sign-in terminal, aren't limited. Windows won't *start* WSL from
a limited program (`CreateVm/E_INVALIDARG`): an agent can use it only while it's already
running, and what runs inside it isn't limited.

#### Authoring scope rules

| Surface | May work on | Requests outside that scope |
| --- | --- | --- |
| Main Chat | General questions and the user's ordinary selected project/worktree | Offer **Open New Widget** for Luna widget creation or **Open Customize** for a specific installed widget. Do not pass the ordinary transcript, attachments, approvals or tools along. |
| New Widget | The one selected draft, with disposable preview data | Offer the proper existing widget or Main Chat as an explicit navigation action. Never adopt an existing widget's files or grants. |
| Customize | A candidate for exactly the widget captured on entry | Do not edit another widget, create a different one, modify Main Chat, or touch the live widget. Offer to open the right surface instead. |
| Preview | A reviewed snapshot and disposable preview state | No live writes, account grants or inherited credentials. Activation is a separate confirmed host action. |

A suggestion or click to navigate is not permission to edit. The host must bind each
run to its scope and identity, and revalidate the target when a destination is opened or
a candidate is activated. Crossing scopes starts or resumes only that destination's
conversation; never forward a prompt, files, provider history or approval implicitly.
The host enforces this by giving Customize's agent no tools and by refusing Main Chat's
writes to widget code (see above), not with a prompt asking the model to behave. Main Chat
is otherwise a coding environment with your usual access, not a sandbox. A widget edit can never fall back to that
runner. Existing package kinds can still be shared; a single-widget Customize
does not modify them in place or carry forward a grant to new code.

Back from Settings → Chats returns directly to that widget's Settings; a picker
opened inside a conversation returns to that transcript. The mounted Settings
page is shown before the renderer waits for the ordinary selection to be restored.

Every Customize chat of a widget on Luna has its own draft (`.luna/drafts/<chat>`), begun
from the widget as it is when the first message is sent. **New Chat** is therefore always
new: no words and no undecided change from another chat. Both wait in **Chats** with the
chat that made them. Keep and Keep Original decide only that chat's draft; one begun before
another chat's change was kept is reported as out of date. Deleting a chat deletes its
draft. A shared draft from an earlier version goes to the widget's latest chat. Words typed
but not sent stay for the next New Chat. Settings acknowledges a pending chat open once and
ignores duplicate clicks while it resolves.

New Widget comes back as it was left after outside dismissal or a bubble switch, until a
message is sent. From then on it lives in **+ → Chats** and + starts a new one.
Back deliberately starts clean; only drafts with a sent conversation appear in Chats.
It also resets after a successful add. Its conversation size uses `widgetDraftWidth` and `widgetDraftHeight`.
Luna Settings, New Widget, and each individual widget have separate geometry.
A widget's main view, Settings, Customize and Widget Chats share its geometry
in `pageSizes` under `["widget", kind, target]`, not a position in the row; Luna Settings
uses `luna-settings`. Loading drops sizes saved by earlier previews under other keys.
The widget's own package remains responsible for its page; Luna owns this outer geometry
so a widget cannot resize another. The authoring composer stays at the bottom as
the transcript scrolls above it. Only manual sizing saves geometry; double-click
a resize handle to reset that page.

### Widget lifecycle

| State | Transition |
|---|---|
| Startup | Prepare the kinds directory and refresh the authoring guide. Do not install widgets, compare manifest versions, or modify kind folders or their kept files. |
| Discovery | A folder is usable with a valid id, a readable `kind.json` and a `view.html`. A shortcut stores the kind ID and its kept file's path, never widget code. |
| Open | Host the kind in a sandboxed iframe. Native apps launch directly; ordinary websites open in the default browser. A permitted site package uses the embedded website route and can be warmed while hidden. |
| Archived | Archive moves the widget bubble off the cat's menu; its package, settings, and saved file stay available for Restore. |
| Deleted | Confirmed Delete uses the host's package deletion path. It recycles the package and removes all bubbles and preferences for that kind. The saved list/note files stay untouched. |
| Missing | A shortcut whose widget is no longer usable shows an error instead of mounting a frame. Other shortcuts stay available. |
| Preloaded | Only for `preload: true` (versioned kind). When the chat panel is first warmed or the menu opens, the panel loads the first such bubble's page out of sight. Its file read starts before the frame mounts. After `luna.ready()` it is paused. A different panel opening drops it; it never delays an open. |
| Kept warm | Only after the page calls `luna.keepWarm`. On close or switch, the frame is paused and parked (one at most) instead of removed: no file polling, saves, speech, hops or animations. Reopening the same bubble at the same kind version resumes that frame; another widget, a new version, or removing the bubble drops it. |
| Close or switch | Otherwise remove the frame and stop checking its file. Ignore replies from superseded panel-open requests. The next bubble opens independently. |

Only checklist writes request an immediate reminders scan; periodic scans still pick
up edits made outside Luna.

The file bridge (`widget_read`, `widget_write`, `widget_stamp`) addresses a bubble's
file by its kind ID and kept-file target, not its position in the list. Removing or
reordering another bubble therefore cannot redirect a file operation, and a removed
bubble's requests are rejected.

### Widget features

Every widget feature is opt-in and independent. Each has its own storage and state.
None of them reads or changes another's, and a widget that doesn't use a feature costs
nothing. Luna knows no widget by name. All addressing is by the bubble's kind ID and
target, so another bubble's position or removal can't redirect anything.

| Feature | Opt-in | State and storage | When the bubble is removed | When the widget is deleted |
|---|---|---|---|---|
| Kept file | `file` | The bubble's own file (Documents\Luna by default) | Kept; requests rejected | Kept |
| Preferences | `luna.preferences()` | `%APPDATA%\luna\widget-preferences\<key>.txt`, ≤ 32 KiB, written atomically | Kept, so Restore brings them back; deleted when the shortcut is deleted for good | Deleted |
| Preload and keep warm | `preload`, `luna.keepWarm`, `luna.ready()` | One paused frame in the panel, never polled | Dropped | Dropped |
| Animations | `animations/` | Read from the kind's folder when played; nothing cached | Playing one stops | Gone with the folder |
| Notices | `desktopNotices` + a program of its own or its background page | Read from `%APPDATA%\luna\widget-notices\<key>.json`; per-bubble queue in memory | Pending one dropped; playing one stops | No longer read |
| Message over Luna's head | `bubble`, set by its page or background page (`luna.bubble`) | In memory ([`widget_bubble.rs`](../src-tauri/src/widget_bubble.rs)); gone when Luna quits | Dropped | Dropped |
| Background page | `background` (with any `network` sites), allowed in Settings | One sealed frame in the hidden `worker` window; files in `%APPDATA%\luna\widget-cache\<id>\` (≤ 64 MiB, kept through updates) | Stopped; cache kept | Stopped; cache deleted |

`<key>` is the lowercase hex SHA-256 of the compact JSON `[kind, target]` (see
`kinds::identity_key`).

### Widget permissions, links and diagnostics

The iframe keeps its restrictive CSP, including `connect-src 'none'`. `luna.fetch` is a
host-mediated GET, available only to the frame on screen (not a preloaded or parked one). The host intersects the current
manifest's exact domains with that kind's grants in `config.json`. Approval sends the
sites and background capability shown in Settings and fails if either changed. Installing an update never grants anything by itself; **Allow and update** makes the same grant calls for what the card showed;
they drop grants no longer requested. An open bubble card refreshes its permission
prompt after an update, so new requests are visible without leaving Settings.
Removing a bubble doesn't affect another bubble's
grants; deleting the kind does. Revocation prevents new requests, not replies already in flight.

[`widget_net.rs`](../src-tauri/src/widget_net.rs) accepts public HTTPS domains on the
default port, checks the DNS results used to connect, disallows proxies and redirects,
and bounds reply size (4 MiB), time (15 s) and frequency (60 a minute per widget). It sends no browser
cookies or credentials. `luna.openLink` uses the existing HTTP(S) browser opener, from
the current frame and only with recent user input. It doesn't grant network access.

The host keeps one recent error per kind and file target, bounded to 64 entries for the
session (also written to Luna's log, once per distinct message). Deleting the bubble for
good, or its widget, forgets it. Settings shows it with Clear. Script errors and rejected promises are reported
by the kit; Chromium may redact details from a sandboxed frame. Widget authors can report
a short message explicitly. Don't include private data in diagnostics.

### Background pages

A kind may name a page of its own in `background` (an `.html` file in its folder), with
or without `network` sites. [`background.rs`](../src-tauri/src/background.rs) runs it only
for a kind whose bubble is active (not archived), whose ID is in `widgetBackground`, and
(if it names sites) that still has at least one granted, and only for a compatible `needsLuna`.
`widgetBackground` is set by the same `grant_widget` call that grants any sites (**Allow
and add**, or **Allow** on the card, which says the widget keeps working while Luna runs)
and cleared when they are revoked, when the kind is deleted, or when an update drops
`background` or every granted site. An update that adds `background` to an already
allowed kind doesn't start it by itself: the card lists it and the update button reads
**Allow and update** (`updateAsks` in `ui/chat.js`), which installs the reviewed
fingerprint and then makes the same grant calls. Access that was off stays off. `save_settings` can't change it.

While any page may run, the host keeps one hidden, undecorated window (`worker`,
[`ui/worker.html`](../ui/worker.html)) and destroys it when none may. Every ten seconds
it emits `background-tick` with the list of pages that may run; the window adds or removes
sealed iframes to match (the URL carries the kind version, so an update restarts the
page) and passes the tick on, so a page can do its work even while a hidden window's
timers are throttled. The window's capability (`capabilities/worker.json`) allows only the
bubble file and preference commands, error reports, `widget_bubble` and the four `background_*`
commands. The background commands check the caller is the worker window, and both
background commands and shared bridge calls from this window check that the kind and
target are still allowed to run. `background_fetch` uses `widget_net`, limiting access
to the current manifest's granted sites, with the same per-kind rate limit as the open page. `background_cache`
writes, reads and lists the kind's cache in `%APPDATA%\luna\widget-cache\<id>\`:
lowercase names of at most three parts ending in `.png`, `.jpg`, `.gif`, `.webp`, `.js`
or `.json`, at most 2 MiB each, 64 MiB and 6,000 files in all, written atomically. Its
`fetch` downloads straight from an allowed site into the cache and keeps only a real
picture of at most 256 KiB whose format matches its name. The kind's pages request cache
files as their own: `kinds::serve` answers from the kind's folder first, then from its
cache, so a package's own files always win and the cache survives updates.
`background_notify` writes the bubble's notices file (only with `desktopNotices`, at
most 16 KiB, in the form `widget_notices.rs` reads) for the usual notice path.

### Messages over Luna's head

[`widget_bubble.rs`](../src-tauri/src/widget_bubble.rs) holds every widget's messages
(`luna.bubble`), keyed by the kind and target of the frame that asked, never by anything it
says. The newest one whose widget isn't on screen goes to the native cat as one
`Status::Message(serial)`; a click opens the widget that serial belongs to. `Brain::status`
puts Luna's own first: a request, a reply, working dots, then a message. All of
them behave alike beside a panel (`panel_side` in `cat_native/win/above.rs`): on her other side from the
moment it's asked for until it begins to close, then over her head once it's gone. A chat on
screen (`transcriptChat`) is left out of them. `chat.js` reports
which widget's page is showing (`widget_opened`), and tucking the panel away clears that.
Every change goes through `change`, which copies the top message to the cat after releasing
the store. `sync` drops messages when bubbles or background permission change.

A message that stays on hover is `pinned` in `cat_native/win/draw.rs`: the menu opening doesn't
replace it, and `notice_claim` keeps the row off its side. `presence.rs` times how a pill comes
and goes: it waits until the row has left its spot. "Due" is the To-do list's own
message. `reminders.rs` sets it, as Luna's reserved `luna-due`, only for a checklist whose
widget doesn't do so itself.

### Widget animations and notices

A kind may include `animations/<name>.png` (frames stacked vertically) and
`<name>.json` (frame size, Luna's anchor in the frame, frame time); see
[the authoring guide](../ui/kinds/README.md#animations).
[`kind_animation.rs`](../src-tauri/src/kind_animation.rs) reads them from that kind's
folder only when asked, checks every limit (size, frames, 2.4 s, a static PNG), and
rejects names or paths that leave the folder. Nothing is cached or copied into Luna, so
deleting or updating the widget removes its animations. The native renderer draws the
frames in place of Luna's sprite, mirrored or nudged to stay on screen and clear of a
carried panel, then shows the optional words. With reduced motion it shows only the words.

There are two triggers. `luna.animate(name, text)` from an open page calls
`widget_animate`, which accepts only the active bubble's kind and target. While the page
is closed, [`widget_notices.rs`](../src-tauri/src/widget_notices.rs) polls
`%APPDATA%\luna\widget-notices\<key>.json` for active bubbles of kinds with
`desktopNotices: true`. These files are written by the widget's background page (see
above) or by a separate program of its own, which Luna never starts or installs. The key is the SHA-256 of `[kind, target]`.
Notices are bounded text with an optional animation name. Each is shown once and only
when fresh. Notices from before startup, from the future, more than 30 seconds old, or for
removed bubbles are ignored. A widget notice can appear beside an open panel without
taking focus. For its duration it takes the place of the working dots without touching
agent state; replies and approval requests keep priority. Removing a bubble or deleting
its widget clears a pending notice and stops one that is playing.

### Settings state

The dotted **+** opens the widget choices directly, separate from global
Settings. **Widget Library** replaces the optional arrange grid. Active entries
offer details; archived entries offer **Restore**. The separate website, app, and
package actions still open their own pages. A versioned `widgets.json` beside
`config.json` projects committed active and archived package and built-in widget records. At this
migration stage the settings file still owns writes and rollback compatibility;
the registry is rebuilt from it on startup. Widget code and saved files are not copied
into the registry, and ordinary shortcuts are excluded.

At most one action menu or dropdown is open. It closes when another opens, on Escape,
Tab or an outside press, and when the panel changes. Library row actions are inline,
not floating dropdowns. Icon and package refreshes wait for open menus and do not
replace an in-progress form. Update
controls may appear or disappear in an existing widget card without stealing focus.
Removed tiles use a saved site icon rather than fetching a new one. See
[Motion](motion.md#widget-library) for the card, menu and list transitions.

**Agent connections.** New settings start without a selected agent. Pi and Claude Code
are only discovered after opt-in, or if a legacy profile has saved usage evidence.
An explicit empty connected list is never repopulated by legacy migration. Existing
session files, paths and model settings are retained when disconnecting. Runtime
launch/send guards and conversation-title fallback respect the connected roster.

**Site packages.** YouTube Music is a separate package, not a host player. The one-time
migration carries existing Music URLs and installed Music-app bubbles over to its kind ID,
preserving their original targets, order, Customize workspaces, and per-bubble sizes.
It does not install the package or grant site access. The [generic site capability](../ui/kinds/README.md#working-with-a-website)
ties an exact-origin grant to the package and routes between its sandboxed page and the
bridge for its bubble. Windows for different bubbles or script revisions are separate;
they still use Luna's WebView2 profile, not separate browser accounts. Launch cards
remain distinct: they expose a name and action label and open the same destination only
on user action. There is no package file bridge for a launch card.

On the desktop, only drawn geometry contributes to the native layered window and pointer
handling. See [Motion](motion.md) for reply previews.

**Accounts.** [`accounts/`](../src-tauri/src/accounts/) signs in to Google and Microsoft
in your browser and keeps each sign-in where agents can't open it. An account allows
nothing at first. A widget declares the service actions it needs; the catalogue in
`permissions.rs` supplies the switches. Effective access is the intersection of the
account's allowed actions and the user's choices for that widget instance and code.
Sign-in, additional consent, permissions and send outcomes are separate state machines.
Only Luna's own `chat` WebView invokes the native commands. The Mail widget renders
folders, messages and the composer (`google_connections/inbox.rs`, `gmail.rs`, `outlook.rs`); files
to send or save stay with Luna (`accounts/files.rs`). The Google Calendar widget shows and changes
events in the calendars chosen in Luna's own list (`google_connections/agenda.rs`, `events.rs`), and
the Google Tasks widget tasks in the chosen lists (`task_lists.rs`, `tasks.rs`). A click in the widget
is enough for what can be changed back; Luna confirms sends, deletions and saved files herself.
Both pickers are hosted in `ui/chat.js`; widget pages are never told about the calendars and lists you didn't choose.
Luna hosts the connection UI, authorizes provider calls
and confirms the exact send or Trash request herself. She pauses her agents before a
private response and clears the widget and any confirmation before resuming them.
Opted-in closed-widget reads stay in Luna's native accounts broker and share
the in-memory result with foreground reads. No hidden widget is started and no
private payload is sent to a WebView until a permitted view asks for it.
See [Accounts](accounts.md) for the rules and limits.

The [Google connections scope](google-connections.md) describes the offline policies
and request contracts for Calendar, Gmail, Tasks, and Drive. The [Calendar plan](calendar-integration.md)
covers the separate connection, permission and sync state machines. Apart from email,
Calendar and Tasks, these policies are not connected to the running app. None changes the existing widget
fetch capability.

## Verification boundaries

Rust tests cover chat routing, per-chat approvals, persistence, and project filtering.
The [browser tests](../tests/ui/README.md) use mock Tauri commands and real browser
input; they do not verify Win32 or WebView2 behavior. After a change to window launch
or session restoration, also test in the Windows app: quit and relaunch Luna, hover
and click **Chat** first, then verify the selected saved chat is listed. Check that a
removed entry stays off the list after relaunch without deleting its history. Leave a
reply unread, quit and relaunch, and check the dot on her **Chat** bubble. With two chats
open, click the timed **Reply** notice for a background chat (it should go at the click, and
never show under her), then repeat after the timed
notice expires, and check the unread picker when there is more than one. Keep a draft
with an attachment in one chat while opening another. Check that **Review request** stays
first while a background reply waits, and that Settings or a widget does not mark a
reply read. For YouTube Music, set a low volume and listen through playback, track
changes and any ad transitions for brief spikes, then quit and relaunch with the same
profile to check actual playback and the saved level. Switch away from an existing
chat and back via the agent buttons, then check that **New Conversation** still opens
an empty chat. Leave two chats working, visit one, visit an idle third chat, and tuck
the panel away. The dots should come back over her head only once the panel is gone, and
never show under her, with Luna low on the screen too. Hover Luna and then the dots; the
dots should stay in place, go at the click and return to the last visited working chat.
Check that the dots have room near the top and bottom screen edges. Click outside an open
panel and check the closing motion plays.
