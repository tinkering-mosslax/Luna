# Luna architecture

This guide describes the shipped desktop app. See the [README](../README.md) for user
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
  Windows WebView2 process and browser arguments. Luna uses software rendering there:
  fresh-profile tests on Windows found that the accelerated path could stall during the
  first visible entrance. This is an app-local choice, not a change to Windows graphics
  settings. Rendering-heavy pages may use more CPU.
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
- [`agent.rs`](../src-tauri/src/agent.rs) owns the registry of runtime chats. Each has its
  own agent process, transcript, outgoing queue, pending requests and status. The
  selected chat and the chat being processed can be different. A process run has a
  generation ID so late output from a stopped run cannot be routed to a new run.
  Switching conversations does not stop the chat you left. Agent picker switches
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
  another chat still shows the pill and is the target of the separate approval.
  Resting the pointer on **Review request** for 35 ms opens the approval panel, as a click
  does, once per visit of the pointer: it reopens only after the pointer has left a
  visible pill. It doesn't open while Luna is carried or pressed or while she's
  leaving, and the host opens nothing if every request was answered meanwhile.
  [`approval.rs`](../src-tauri/src/approval.rs) opens a separate WebView using the
  same approval cards and stylesheet as the chat. It is prepared hidden once at
  startup, after the shared chat renderer is ready. The review signals readiness
  before receiving any cards. An early click or hover queues one request; if
  startup preparation fails or times out, the normal on-demand path remains.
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
  A closing chat reports its tuck before detaching. An existing pill stays visible
  in place; one that wasn't already on screen waits until the tuck ends. The approval window itself keeps the pill hidden until it
  closes; a failed opening releases it.
- **Finished replies.** `chat.js` reports the visible, focused transcript with
  `mark_read`. The same report also carries the displayed transcript for working dots,
  even when the window loses keyboard focus. A different panel or picker clears it. The backend checks the active chat and window; just having a bubble open does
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
- **Notifications.** The [reply queue](../src-tauri/src/cat_native/replies.rs) pauses
  timed replies while a review is pending or active. Reading or removing a chat also removes its
  queued notice. After the last request is handled, multiple remaining replies can be
  shown together instead of replaying the backlog. A timed click carries an exact ID
  through the open request and `show_chat`. Reply and working-dots navigation carry
  the native showing number. The agent checks that the showing is still live after
  taking its chat lock, before changing the selected conversation. The floating
  review has a separate showing ID and never selects a conversation.
  The renderer ignores older showing numbers and coalesces duplicate openings only
  for the same mode and showing. The approval card's auto-close timer applies only
  to its own showing, so it can't hide a Reply or Chat opened afterward.
  The lingering pill opens one unread chat directly
  or opens an unread-only picker for multiple chats. A stale click on a
  missing or unlisted chat shows a message instead of switching to another transcript.
  While the pointer is on a native status pill, the glass and its hit area stay
  under the pointer as the preview reflows. Only the content crossfades.
- **Update announcement.** The checker makes a discovered release available in Settings
  immediately. The native cat holds the notice separately from regular speech until
  Luna is visible, her panel is closed, and no higher-priority status needs the spot.
  The app records the version as announced after a visible frame, not at discovery.
  `settings:update` uses the cached WebView, opens Settings at Version, and does not
  open a browser. A delayed panel response cannot reveal Settings over a newer request.

## What survives a restart

Interactive Settings edits commit the primary file before publishing the updated state
or clearing preferences for permanently removed shortcuts. If the primary save fails,
the edit is rejected. A backup failure after the primary commits is logged separately.

| State | Owner | Persistence |
| --- | --- | --- |
| Selected conversation and **Open chats** entries | [`config.rs`](../src-tauri/src/config.rs), `Config.last` and `Config.open_chats` | `%APPDATA%\luna\config.json`. An entry stores its selection (including agent, worktree and provider conversation ID), display title, and whether it has an unread reply. At startup that unread state goes to the cat too, so the dot on her **Chat** bubble returns without waiting for a chat event. |
| Short AI titles | [`titles.rs`](../src-tauri/src/titles.rs) | `%APPDATA%\luna\titles.json`, keyed by agent and conversation, each with the first words it was made from (older files hold just the title). `Agent::title_new_conversation` runs as soon as a new conversation has its first message and an id (otherwise after the first reply). It only builds a `titles::Job`: the agent itself first, then Claude Code, then Pi as fallbacks. `titles::start` runs the job on its own thread and tries each writer until a title passes the checks. Nothing is fixed: no model is named, so the agent's current default (or the model chosen in the chat) answers. Claude Code and Pi run once with nothing saved (`claude -p --no-session-persistence --tools "" --setting-sources project --strict-mcp-config`; `pi -p --no-session --no-tools`, with Pi's extensions left on because the model can come from one), the request on standard input. An agent added through ACP is asked on its own temporary connection (`acp::side_session_text`): a new conversation, one question, then `session/delete`, or, for an agent Luna deletes the other way (Codex: its conversation file, see `setup::delete_conversation`), that way once the connection is closed. With neither way to delete, the agent is not asked, so nothing is left in its history. Each writer has 25 s. A title of 3–8 words (3–6 are asked for) with no links, paths or odd characters is kept; an unusable answer is asked for once more before the next writer is tried. The job never reads or changes a chat's state, never blocks it, and logs which writer wrote each title (and any failure or panic) in `luna.log` instead of raising it; the conversation then keeps your first message. A one-shot tool keeps no conversation to reopen, so it gets no title. Deleting a conversation also removes its title; a full file (5,000 titles) makes room one title at a time. |
| Saved conversation history | The agent; Luna reads it through [`sessions.rs`](../src-tauri/src/sessions.rs) or ACP | Agent-owned history, not a second transcript stored in Luna's settings. |
| Live agent, queued messages, pending approvals and questions | In-memory runtime chat | Not restarted or replayed by the Open chats list after Luna quits. |
| Unsent text and attachments | In-memory composer, keyed by chat ID in `chat.js` | Kept while switching chats in the loaded bubble. Not saved across Luna restarts. |
| Added and hidden projects | `Config.extra_projects` and `Config.hidden_projects` | Luna settings. Paths are compared using the platform's path conventions. |
| Settings safety | [`config.rs`](../src-tauri/src/config.rs), [`util::write_atomic`](../src-tauri/src/util.rs) | Every save writes a new file, flushes it to disk and swaps it in, then refreshes `config.backup.json`. If a settings file can't be read, Luna moves it to `config.damaged-<time>.json`, loads the backup (or defaults), and says so once she appears. If the damaged file can't be moved, Luna leaves it alone and skips writes until it is fixed or moved. A missing primary is restored from a readable backup. Fields this version doesn't know (from a newer Luna) are kept as they are and written back; only retired fields (`hiddenBubbles`) are dropped. |
| A bubble's kept file | [`kinds::keep`](../src-tauri/src/kinds.rs) | Saved the same whole-or-nothing way, so a crash mid-save leaves the previous version. A linked file is written at its real location. If another app holds the file so it can't be swapped, the save fails and Luna leaves the old contents intact. |
| YouTube Music playback position | Media bridge in [`widgets.rs`](../src-tauri/src/widgets.rs) and the deck in [`chat.js`](../ui/chat.js) | When the embedded YouTube Music player exposes its track ID, the bridge checks it against the player's response and validates the playback clock before sending the elapsed time. During a handoff the deck holds elapsed time and seeking until the clock is ready; it shows the new duration if confirmed. The media-element path is the fallback if the player interface is unavailable. Samples include their timestamp, playback rate, and whether the clock can advance. The deck accepts position corrections of any size and only projects a fresh, advancing sample for up to 1.5 seconds. A stale cached sample is held at its last known position until the visible panel gets a new report. |
| YouTube Music volume set with Luna's slider | Site bridge in [`widgets.rs`](../src-tauri/src/widgets.rs) | YouTube Music's origin storage in Luna's WebView profile. Once you choose a level, the bridge keeps page volume writes and new playback at that level before they reach the media element, with lifecycle events as a fallback. This applies only to YouTube Music. Clearing the profile's site data also clears the preference. |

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

The desktop cat runs on its own thread ([`cat_native/win.rs`](../src-tauri/src/cat_native/win.rs)).
A panic there no longer leaves the app running without her. A panic in a window
message is caught before it can end the app. Then, as for one in her loop, the thread
logs it, closes the broken window, and builds a new one where she was, with the same
shared state (status, replies, shortcuts). She says once that she's back. More than three
restarts in a minute stop the attempts (logged) so a repeating fault can't loop; Chat and
the tray keep working. A Windows build with the `crash-drill` Cargo feature (`cargo build --features crash-drill`),
run with `--crash-drill`, breaks her loop after 5 seconds and a window message after 12, to
check this on Windows. Release builds don't include the drill.

## Projects and conversations

[`projects.rs`](../src-tauri/src/projects.rs) combines folders explicitly added in Luna
with local folders it discovers from saved chats. It deduplicates paths and excludes
hidden folders. **Remove** in the Project dropdown hides a folder from Luna's project
list without changing the folder, its history, or any running chat. Adding the folder
back removes the hidden setting. Worktrees come from Git, with a single folder entry
for non-Git projects.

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
| Add | none → active | Only with a free slot. App entries resolve to a local `.exe` or Start menu shortcut first; a duplicate target is refused. Each widget has one bubble, active or removed: its gallery tile is dimmed (`aria-disabled`, its ⋯ still works) and `save_settings` refuses a second (`config::second_widget_bubble`); older settings holding two keep them but gain no more. Websites, apps and Make your own are unaffected. |
| Remove | active → removed | Leaves the desktop menu, prewarming, reminders, notices and the file bridge; a notice or animation of its own that is playing stops. An embedded site's window is closed and its cached state dropped. |
| Restore | removed → active | Only with a free slot. |
| Delete shortcut | removed → none | After a second confirmation. Forgets the shortcut only: never its app, widget folder or kept file. |

Settings saves on the backend, which rejects more than six active shortcuts instead of
truncating; loading archives any older overflow. Settings moves the grid at once and
saves in the background; a failed save moves it back and says why.

### Gallery

**Add a bubble** lists Website, App, every usable local widget and every widget download
waiting in Downloads, by name, then **Make your own**. A widget's action menu offers
**Edit widget** and **Delete…** (and **Update** when a newer download is waiting).
Confirmed deletion recycles the installed widget folder on Windows, then removes its
active and archived shortcuts. It leaves saved files and pending downloads alone. If a
bubble keeps its file inside the widget folder, Luna refuses to delete the widget until
the file is moved. A failed recycle leaves the shortcuts in place.

**Downloads.** [`kind_package.rs`](../src-tauri/src/kind_package.rs) reads
`.lunawidget` files (JSON: `luna` format 1, the widget's `id`, and its files in base64)
straight in Windows' Downloads folder: once when Settings opens and every two seconds
while **Add a bubble** or an installed widget's bubble details card is visible in
Settings. The card offers **Update** above **Remove**, using the same installer as the
gallery. Listing never runs package code. Listing records a SHA-256 fingerprint of the
package bytes. Add and Update pass that fingerprint to the Rust host, which checks the
bytes it will install. If the download changed or disappeared, nothing is installed or
recycled; Settings refreshes the available downloads and waits for another choice.
A file Luna can't read, that is over 4 MB or 64 files, or whose files would leave their
own folder is ignored; of several copies of one widget, the newest counts. A download
not installed shows **New** until hovered (`seenDownloads` remembers `id@version`); one
newer than the installed copy shows **Update**. The Add card lists capabilities before
installation. `needsLuna` compares three numeric version components; the backend refuses
incompatible downloads and won't mount incompatible folders. Showing one only reads it. Installing
writes the folder beside the others (replacing an older copy only after the new one is
complete), and recycles downloads for that widget at the installed version or older.
Saved files outside the widget folder are untouched. Existing saved files inside the
folder are copied into the replacement at the same relative paths before it goes live.
If a package conflicts with a saved file, the update stops before replacing the folder
or recycling the downloads. Only a `.lunawidget` directly in Downloads can be
installed.

**Make your own**, **Create a custom website bubble…**, **Create a custom app bubble…**
and **Edit widget** share one setup: choose a project with Luna's project picker, then
continue in a fresh conversation with an unsent draft. Every draft first points the
agent at the authoring guide's rules, then states its scope (one new folder, or only the
named widget's folder) and ends where the user describes what they want. App
customization validates the app first. Drafts copy no attachments, launch nothing and
add no shortcut. The chosen project does not change where Luna discovers widgets.

### Widget lifecycle

| State | Transition |
|---|---|
| Startup | Prepare the kinds directory and refresh the authoring guide. Do not install widgets, compare manifest versions, or modify kind folders or their kept files. |
| Discovery | A folder is usable with a valid id, a readable `kind.json` and a `view.html`. The gallery lists usable folders; a shortcut stores the kind ID and its kept file's path, never widget code. |
| Open | Host the kind in a sandboxed iframe. Native apps launch directly; ordinary websites open in the default browser. Only the exact `music.youtube.com` host uses the embedded media route and prewarming. |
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
| Background page | `background` + `network`, allowed in Settings | One sealed frame in the hidden `worker` window; files in `%APPDATA%\luna\widget-cache\<id>\` (≤ 64 MiB, kept through updates) | Stopped; cache kept | Stopped; cache deleted |

`<key>` is the lowercase hex SHA-256 of the compact JSON `[kind, target]` (see
`kinds::identity_key`).

### Widget permissions, links and diagnostics

The iframe keeps its restrictive CSP, including `connect-src 'none'`. `luna.fetch` is a
host-mediated GET, available only to the frame on screen (not a preloaded or parked one). The host intersects the current
manifest's exact domains with that kind's grants in `config.json`. Approval sends the
sites and background capability shown in Settings and fails if either changed. Updates don't grant new sites;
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

A kind may name a page of its own in `background` (an `.html` file in its folder) if it
also names `network` sites. [`background.rs`](../src-tauri/src/background.rs) runs it only
for a kind whose bubble is active (not archived), whose ID is in `widgetBackground`, and
that still has at least one granted site, and only for a compatible `needsLuna`.
`widgetBackground` is set by the same `grant_widget` call that grants the sites (**Allow
and add**, or **Allow** on the card, which says the widget keeps working while Luna runs)
and cleared when they are revoked, when the kind is deleted, or when an update drops
`background` or every granted site. An update that adds `background` to an already
allowed kind doesn't start it: the card asks again. `save_settings` can't change it.

While any page may run, the host keeps one hidden, undecorated window (`worker`,
[`ui/worker.html`](../ui/worker.html)) and destroys it when none may. Every ten seconds
it emits `background-tick` with the list of pages that may run; the window adds or removes
sealed iframes to match (the URL carries the kind version, so an update restarts the
page) and passes the tick on, so a page can do its work even while a hidden window's
timers are throttled. The window's capability (`capabilities/worker.json`) allows only the
bubble file and preference commands, error reports and the four `background_*`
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

Settings → Bubbles is one grid: Chat, Settings and the active shortcuts in menu order,
then removed shortcuts in one fixed dim shade, then Add while a slot is free. Only active
tiles can be dragged. Selecting a tile shows one details card; **×** or selecting it
again clears the selection without changing either list. Right-click (or Shift+F10)
opens a tile's actions: an active optional bubble offers **Edit widget**, **Customize
website…** or **Customize app…** (the shared new-chat setup, whose Back returns to that
bubble) and **Remove**; a removed one offers **Restore** and **Delete shortcut…**; Chat
and Settings show their card.

At most one action menu or dropdown is open. Each closes when its anchor scrolls, when
another opens, on Escape, Tab or an outside press, and when the panel changes. Icon and
gallery refreshes arrive asynchronously: they redraw only when their data changed, wait
until an open menu closes, and redraw only the grid, so an open card, form or typed text
is never rebuilt. A redraw of the card's current view updates it in place without
cancelling a transition: the gallery rebuilds where it stands (tiles glide, new ones
slide in, gone ones fade), a bubble's card swaps its words. Only a change of view
crossfades. Removed tiles use an already-saved site icon; nothing is fetched for
them. Motion for the card, menus and grid is described in [Motion](motion.md#settings-bubbles).

On the desktop, only drawn geometry contributes to the native layered window and pointer
handling. See [Motion](motion.md) for reply previews.

## Verification boundaries

Rust tests cover chat routing, per-chat approvals, persistence, and project filtering.
The [browser tests](../tests/ui/README.md) use mock Tauri commands and real browser
input; they do not verify Win32 or WebView2 behavior. After a change to window launch
or session restoration, also test in the Windows app: quit and relaunch Luna, hover
and click **Chat** first, then verify the selected saved chat is listed. Check that a
removed entry stays off the list after relaunch without deleting its history. Leave a
reply unread, quit and relaunch, and check the dot on her **Chat** bubble. With two chats
open, click the timed **Reply** notice for a background chat, then repeat after the timed
notice expires, and check the unread picker when there is more than one. Keep a draft
with an attachment in one chat while opening another. Check that **Review request** stays
first while a background reply waits, and that Settings or a widget does not mark a
reply read. For YouTube Music, set a low volume and listen through playback, track
changes and any ad transitions for brief spikes, then quit and relaunch with the same
profile to check actual playback and the saved level. Switch away from an existing
chat and back via the agent buttons, then check that **New Conversation** still opens
an empty chat. Leave two chats working, visit one, visit an idle third chat, and tuck
the panel away. Hover Luna and then the dots; the dots should stay in place and
return to the last visited working chat when clicked. Repeat with the idle chat still
open. Then focus one of the two working chats: the dots should still open the
other one. When only the displayed chat is working, the desktop dots should stay
hidden even if focus leaves the transcript before the panel closes. Check
that the dots have room near the top and bottom screen edges. Click outside an open
panel and check the closing motion plays.
