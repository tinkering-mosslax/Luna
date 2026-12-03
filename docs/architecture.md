# Luna architecture

This guide describes the shipped desktop app. See the [README](../README.md) for user
behavior and the [release guide](releasing.md) for building and packaging it.

## One bubble, several conversations

- The native Win32 cat and its menu live in [`cat_native/`](../src-tauri/src/cat_native).
  [`lib.rs`](../src-tauri/src/lib.rs) dispatches menu actions into Tauri. There is one Chat
  WebView window, not one window per conversation. [`bubble.rs`](../src-tauri/src/bubble.rs)
  creates it on the first click, passing the requested panel and anchor in its
  initialization script. Hovering does not create a hidden Chat window: a click could
  otherwise send `bubble-show` before the page could listen. After it has been shown,
  the window can be tucked away and reused. An unused tucked window is normally freed
  after 20 seconds; a draft can keep it around.
- [`ui/chat.js`](../ui/chat.js) displays one selected chat. It uses its runtime chat ID
  when sending, stopping, or answering an approval or question. A chat-scoped update
  from a background chat does not change the visible transcript. A full reset replaces
  the visible chat; status updates refresh the Open chats list and its indicators.
- [`agent.rs`](../src-tauri/src/agent.rs) owns the registry of runtime chats. Each has its
  own agent process, transcript, outgoing queue, pending requests and status. The
  selected chat and the chat being processed can be different. A process run has a
  generation ID so late output from a stopped run cannot be routed to a new run.
  Switching conversations does not stop the chat you left. There is no fixed Luna limit
  on open chats; normal system and provider limits still apply.
- The native status uses aggregate agent state. The picker shows per-chat **Working**,
  **New reply**, and **Needs you**. An approval or question belongs to its chat even if
  another agent uses the same request ID.

## What survives a restart

| State | Owner | Persistence |
| --- | --- | --- |
| Selected conversation and **Open chats** entries | [`config.rs`](../src-tauri/src/config.rs), `Config.last` and `Config.open_chats` | `%APPDATA%\luna\config.json`. An entry stores its selection (including agent, worktree and provider conversation ID) and display title. |
| Saved conversation history | The agent; Luna reads it through [`sessions.rs`](../src-tauri/src/sessions.rs) or ACP | Agent-owned history, not a second transcript stored in Luna's settings. |
| Live agent, queued messages, pending approvals and questions | In-memory runtime chat | Not restarted or replayed by the Open chats list after Luna quits. |
| Added and hidden projects | `Config.extra_projects` and `Config.hidden_projects` | Luna settings. Paths are compared using the platform's path conventions. |

A saved conversation opens directly into the bubble and is added to **Open chats**.
A blank **New Conversation** stays off the list. Sending the first message lists it
immediately; it becomes restart-safe once the agent supplies a conversation ID that can
be reopened. One-shot agents without saved sessions cannot restore a conversation.

The restored selection is listed at startup, even for an older settings file with no
saved list. Other saved entries don't start agent processes in the background; their
history opens when selected. Opening the same agent conversation in the same worktree
does not duplicate it. Clicking **×** unlists the entry without deleting its history
or interrupting its reply. If that was the selected chat, it stays on screen for now,
but it isn't reopened and re-added on the next launch. The Tauri command named
`close_chat` performs this unlist operation; **Stop** and **Delete conversation** are
separate actions.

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
removed entry stays off the list after relaunch without deleting its history.
