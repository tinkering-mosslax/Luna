# Luna architecture

This guide describes the shipped desktop app. See the [README](../README.md) for user
behavior and the [release guide](releasing.md) for building and packaging it.

## One bubble, several conversations

- The native Win32 cat and its menu live in [`cat_native/`](../src-tauri/src/cat_native).
  [`lib.rs`](../src-tauri/src/lib.rs) dispatches menu actions into Tauri. There is one Chat
  WebView window, not one window per conversation, shared by Chat, Settings and widgets.
- **First open.** So the first click doesn't wait for WebView2 to start, [`bubble.rs`](../src-tauri/src/bubble.rs)
  builds the Chat window hidden at startup (`window.__LUNA_PREWARM` in its initialization
  script). The page loads, starts listening for `bubble-show`, and only then emits
  `bubble-ready`. A click that arrives before that is queued (`FirstBubble::Warming`) and
  opened once the page is ready, so no `bubble-show` is lost. If a queued click is still
  waiting after 5 seconds, the hidden window is closed and the panel opens the ordinary
  way, by building the window visibly. Hovering never creates a window.
- **Tucking away.** Closing a panel (Back, a click elsewhere, Esc, opening Orca) hides the
  window and keeps it, ready, for as long as Luna runs, so every opening is the same quick
  one and a typed draft survives. It costs one WebView's memory while idle. The window is
  only built again if it was lost (the stuck-start fallback above, or a page that never
  answers a close).
- **Drawing while unfocused.** A click elsewhere moves the focus to another app before
  the closing motion plays. `BROWSER_ARGS` in `lib.rs` turns off WebView2's occlusion
  tracking and renderer backgrounding so the see-through, always-on-top window keeps
  drawing that motion. The switches are shared by every Luna window, since they share one
  WebView2 instance.
- [`ui/chat.js`](../ui/chat.js) displays one selected chat. It uses its runtime chat ID
  when sending, stopping, or answering an approval or question. A chat-scoped update
  from a background chat does not change the visible transcript. A full reset replaces
  the visible chat; status updates refresh the Open chats list and its indicators.
- [`agent.rs`](../src-tauri/src/agent.rs) owns the registry of runtime chats. Each has its
  own agent process, transcript, outgoing queue, pending requests and status. The
  selected chat and the chat being processed can be different. A process run has a
  generation ID so late output from a stopped run cannot be routed to a new run.
  Switching conversations does not stop the chat you left. Agent picker switches
  prefer the latest visited open chat for that agent and worktree; explicitly choosing
  **New Conversation** bypasses that lookup. Saved entries retain visit order so
  resumable chats keep that preference across restarts. There is no fixed Luna limit
  on open chats; normal system and provider limits still apply.
- The native status uses aggregate agent state. `anyWorking` (any chat busy and not
  waiting for you) drives her laptop animation, whichever chat is on screen and whether
  the bubble is open. The picker shows per-chat **Working**, **New reply**, and **Needs
  you**. The separate `workingElsewhere` flag means at least one listed chat
  outside the focused transcript is still working. This lets the dots stay clickable
  alongside her menu or another chat without changing the laptop animation. Hover
  changes the dots' emphasis, not their click target. Higher-priority notices still
  come first. At click time Luna opens the most recently visited eligible chat,
  skipping the focused transcript, idle chats, chats waiting for input, and removed
  entries.
  An approval or question belongs to its chat even if another agent uses the same
  request ID.
- **Finished replies.** `chat.js` reports the visible, focused transcript with
  `mark_read`, and clears that report when a different panel, picker, or window takes
  over. The backend checks the active chat and window; just having a bubble open does
  not count as seeing the conversation. A turn that ends unseen marks the chat unread
  and emits a `finished` event with its chat ID and this turn's teaser.
- **Notifications.** The [reply queue](../src-tauri/src/cat_native/replies.rs) pauses
  timed replies behind **Needs OK**. Reading or removing a chat also removes its
  queued notice. After the last request is handled, multiple remaining replies can be
  shown together instead of replaying the backlog. A timed click carries an exact ID
  through the open request and `show_chat`. The lingering pill opens one unread chat
  directly or opens an unread-only picker for multiple chats. A stale click on a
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

| State | Owner | Persistence |
| --- | --- | --- |
| Selected conversation and **Open chats** entries | [`config.rs`](../src-tauri/src/config.rs), `Config.last` and `Config.open_chats` | `%APPDATA%\luna\config.json`. An entry stores its selection (including agent, worktree and provider conversation ID), display title, and whether it has an unread reply. At startup that unread state goes to the cat too, so the dot on her **Chat** bubble returns without waiting for a chat event. |
| Saved conversation history | The agent; Luna reads it through [`sessions.rs`](../src-tauri/src/sessions.rs) or ACP | Agent-owned history, not a second transcript stored in Luna's settings. |
| Live agent, queued messages, pending approvals and questions | In-memory runtime chat | Not restarted or replayed by the Open chats list after Luna quits. |
| Unsent text and attachments | In-memory composer, keyed by chat ID in `chat.js` | Kept while switching chats in the loaded bubble. Not saved across Luna restarts. |
| Added and hidden projects | `Config.extra_projects` and `Config.hidden_projects` | Luna settings. Paths are compared using the platform's path conventions. |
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

## Projects and Orca

[`projects.rs`](../src-tauri/src/projects.rs) combines folders explicitly added in Luna
with local folders it discovers from saved chats. It deduplicates paths and excludes
hidden folders. **Remove** in the Project dropdown hides a folder from Luna's project
list without changing the folder, its history, or any running chat. Adding the folder
back removes the hidden setting. Worktrees come from Git, with a single folder entry
for non-Git projects.

Luna does not read Orca's project database or synchronize project lists with Orca.
**Open in Orca** is an explicit handoff, not part of project discovery or chat
persistence.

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
with an attachment in one chat while opening another. Check that **Needs OK** stays
first while a background reply waits, and that Settings or a widget does not mark a
reply read. For YouTube Music, set a low volume and listen through playback, track
changes and any ad transitions for brief spikes, then quit and relaunch with the same
profile to check actual playback and the saved level. Switch away from an existing
chat and back via the agent buttons, then check that **New Conversation** still opens
an empty chat. Leave two chats working, visit one, visit an idle third chat, and tuck
the panel away. Hover Luna and then the dots; the dots should stay in place and
return to the last visited working chat when clicked. Repeat with the idle chat still
open. Then focus one of the two working chats: the dots should still open the
other one. When only the focused chat is working, they should be hidden. Check
that the dots have room near the top and bottom screen edges. Click outside an open
panel and check the closing motion plays.
