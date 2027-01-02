# Luna

A tiny pixel black cat with blue eyes who lives on your Windows desktop. She's how you talk
to your coding agents (**Pi**, **Claude Code**, or any other) in your project folders, and
she keeps your to-do lists, music and favourite apps one click away.

- [Install](#install)
- [Getting started](#getting-started)
- [Luna herself](#luna-herself)
- [The chat](#the-chat)
- [Bubbles](#bubbles)
- [To-do lists](#to-do-lists)
- [Settings](#settings)
- [Light on your PC](#light-on-your-pc)
- [How it works](#how-it-works)
- [For developers](#for-developers)
- [Credits](#credits)

## Install

Windows 10 or 11, no admin rights needed. Download the Windows x64 zip from
[Releases](https://github.com/tinkering-mosslax/Luna/releases/latest), unzip it, then right-click
`Install-Luna.ps1` → **Run with PowerShell**. Luna starts with Windows from then on (you
can turn that off in the tray menu).

- **A new install** goes to `%LOCALAPPDATA%\Programs\Luna`. To put her somewhere else, run
  `powershell -ExecutionPolicy Bypass -File .\Install-Luna.ps1 -InstallDir "D:\Apps\Luna"`.
- **Updating.** Click Luna's update announcement to jump to **Settings → Version**.
  **Get version …** opens the new GitHub release. It does not install the update.
  Unzip the Windows download and run `Install-Luna.ps1`.
  It replaces the shipped files and leaves Luna's settings and saved conversations alone.
  If you have both a test copy and an everyday copy, use `-InstallDir` as above to choose
  the everyday folder explicitly. Otherwise the installer looks at the sign-in task,
  Start menu shortcut, and running copy, in that order.
- **Uninstalling.** Run `Uninstall-Luna.ps1` in her folder: it removes that folder, and her
  shortcut and start-up entry if they point there. Add `-RemoveSettings` to also delete
  `%APPDATA%\luna`. Your to-do lists in `Documents\Luna` are always kept.

`packaging/README.txt` (in the zip) has the same in short.

## Getting started

| To | Do |
|---|---|
| Open her bubbles | Rest the pointer on Luna, or click her: **Chat**, **Settings** and any you added pop out around her |
| Call Luna beside the pointer, without opening a panel | **Ctrl+Alt+L** by default, or enable **Draw a circle to summon** in **Settings → Luna** |
| Go back | **‹ Back**, or **Esc**: one step at a time, back to Luna |
| Tuck everything away | Click anywhere else (clicking Luna keeps the chat open) |
| Rearrange her bubbles | Hold one and drag it; the order is kept |
| Resize a bubble | Drag its far edge or its sides; double-click an edge for its own size again |

## Luna herself

If a game takes exclusive fullscreen on Luna's monitor, she puts her laptop away and
hops in from the edge of the nearest available monitor, or fades in with Reduced Motion.
She stays there until you move or summon her. With only one usable monitor she steps aside and returns to the same spot when Windows
can draw her again. Agent work keeps running either way. Borderless games don't move
her; use Borderless if you want Luna on the same screen as the game.

- **She lives on your screen.** She roams the whole screen and across monitors, hops
  onto the window you're using and rides along when you move it, and naps after a while.
- **You can move her.** Drag her anywhere (she hangs by her scruff as you carry her), or
  flick her and she glides to a soft stop.
- **She plays.** She glances at the pointer when it comes near; wiggle it and she crouches
  and pounces. Stroke the pointer over her and she purrs. A click wakes her from a nap.
- **She keeps you company.** She greets you by time of day, says something of her own
  when you rest the pointer on her, tells you when your agent is done or needs you, hops
  when a long task finishes, sums up the day in the evening, and now and then reminds you
  to stretch or drink water. Each kind of chatter has its own switch in Settings.
- **She gets to work.** While any chat's agent is working, she flips open a little laptop
  and types, whether her chat is open or not. The working dots stay clickable
  alongside her shortcuts, unless a higher-priority notice needs the spot, and open the most
  recently visited chat that's still working, a widget's chat included.
- **She shows what's going on.** Breathing dots while your agent works, then a small
  **Reply** or **Review request** pill above her. A timed **Reply** opens the chat that just
  finished; point at it for a short preview. The dots, both
  pills and widgets' messages stay while you use a widget, Settings or another chat, on Luna's
  free side. The bubble eases into the new size when
  its status changes, unless Windows animations are off. **Review request** takes priority
  until the waiting questions or approvals are handled. Answering one doesn't count
  as a reply. If the agent has nothing to say when it finishes, no Reply appears.
  Existing unread replies stay unread while approvals wait.
  After the timed notice, **Reply** opens a single unread chat directly; **2 replies**
  (or more) opens an unread-chat list so you can choose. The dot on her ordinary
  **Chat** shortcut signals attention but doesn't change where Chat opens.
- **Your widgets can speak up.** A widget can keep a short message of its own over her
  head, such as the To-do list's **Due**. It stays when you point at her, and opens its
  widget when clicked. Requests for your OK, replies and the working dots come first.
- **She says goodbye.** When you quit, a little bed appears beside her and she curls up in
  it and falls asleep.

## The chat

The chat is a speech bubble on her head, carried along with her. Every panel has the same
top bar: **‹ Back** on the left, what it is in the middle, one action on the right.

- **Agents, projects, conversations.** The chip at the top opens **Chat with**: choose the
  agent, then **Project → Worktree → Conversation**. Switching agents returns you to
  that agent's most recently viewed open conversation in this worktree, if it has
  one. Choose **New Conversation** to start fresh. A conversation is titled by the name you gave it (`/name` or `/rename`), otherwise by a short title Luna has the agent write as soon as you send the first message, otherwise by the first thing you said. This works for every agent that keeps conversations, including ones you add. The agent you are chatting with writes it, on its current default model (or the model you chose in the chat), in a throwaway request that saves nothing. If it can't (no tokens left, not signed in, too slow), Luna tries Claude Code and then Pi if they are installed, and otherwise keeps your first message. The titles are saved in `%APPDATA%\luna\titles.json`. The same order applies to an added agent: a title it reports that is not just your first words counts as a name you gave and is shown; otherwise Luna's title is. A compaction summary is never a title. The **Conversation** dropdown searches only saved titles, including other projects and agents. **Add a project** adds any folder. The trash icon in the
  **Project** dropdown removes it from Luna without deleting the folder or its chats.
  What Claude Code may do without asking is chosen here too.
- **Open chats.** These are the conversations currently kept open in this place.
  Removing one from this list is not deleting its saved history. **Chats** in Customize
  finds saved conversations for that widget; **+ → Chats** finds unfinished New Widget
  conversations. Main Chat and each widget have separate chat lists and unread dots.
  If a widget replies while its chat is closed, use Luna's desktop **Reply** (or **N replies**)
  to find it after the short teaser goes away.
  Pi and Claude Code chats
  use the name saved with the conversation, even while another project or agent is
  selected. If no saved title is available, Luna keeps a fallback label. Opening an existing
  conversation or sending the first message in a new one adds it; blank chats aren't
  listed. Switch chats while another works, and look for **Working**, **New reply** or
  **Needs you**. In the open chat, **Compacting** replaces **Working** while a supported
  agent summarizes earlier context to make room for the conversation to continue.
  Send, Stop, approvals and answers affect only their own chat. Conversations
  the agent can reopen are remembered across restarts; their agents don't restart in the
  background. If Luna starts in a saved conversation, it's already listed. **New reply**
  stays until its latest reply is actually visible and focused, across restarts for saved
  chats. At the bottom, Chat follows a streaming reply. Scroll upward and it keeps your
  place, shows a down button and an unread dot beside New Chat, and resumes following
  only when you reach the latest edge. The jump button stays visible during the move
  (instant with Reduced Motion), and you can interrupt it by scrolling. Reopened provider
  conversations make the complete available transcript reachable by scrolling up.
  Press **Ctrl+F** in a chat for a search bar at the top right. It searches only that
  conversation's messages, including older ones not on screen, and shows each match
  highlighted in the chat itself; use **Enter**
  and **Shift+Enter** or the arrows to move between matches. Like a browser's Find,
  clearing the search or pressing **Esc** leaves the chat at the last match, and your
  draft is unchanged.
  Switching chats keeps unsent text and attachments with their own conversation while
  Luna is open. The message box fits that chat's draft at the current width;
  deliberately choosing **New Chat** clears the old unsent draft. Clicking **×**
  removes an entry without deleting its history or interrupting its reply. If you remove
  the current chat, Luna switches to a **New Conversation** with the same agent and
  worktree and keeps it selected when you reopen Chat.
- **Reading and copying.** Highlight part of a message and right-click for **Copy selection**,
  or right-click without a selection for **Copy message**. Click anywhere in
  the chat and start typing: it goes into the message box.
- **Everything your agent offers.** Type `/` for what the agent can do: its skills,
  commands and prompt templates, and its settings (`/model`, `/effort`, `/mode`…) with their
  choices. What you choose is kept for next time.
- **Keep typing while it works.** Pi takes your message at once, Claude Code queues it,
  and for other agents it waits until the reply is done.
- **Pictures and files.** Paste a screenshot, or drop files on the chat or on Luna herself;
  they go with your next message.
- **Questions and approvals.** When an agent asks you something, it's a card in the chat:
  tap a choice or type an answer. Claude Code's approvals are **Allow / Always allow /
  Deny**. Rest the pointer on **Review request** on Luna (or click it) to open a separate
  approval panel. It uses your saved Chat width where there is room. The pill
  stays hidden if the only request is already shown in your chat. The review opens
  on the pill's side if there is room for the full panel,
  or directly on the other side if needed. If the chat is in the way and there's
  no other place to fit the approval, the chat closes first without changing your
  selection. Hovering never approves anything. Move the pointer away or press Esc
  to dismiss the review without answering. If you open the requesting chat from
  Luna's chat controls, the floating review gives way to its inline card.
  Luna stays quiet while a request is pending or the review is still open.
- **Agents.** A fresh profile has no connected agent. Add Pi, Claude Code, Codex,
  or another preset under **Chat → Connect an Agent**. Connected presets are disabled in the Add list. Chat also keeps
  the agent idle timeout and executable paths if Luna can't find Claude Code or Pi.
  Agents that speak ACP (the
  Agent Client Protocol) bring their own commands, settings, approvals and conversations;
  any other tool takes one message at a time (`{prompt}` in its arguments is your message).
  Each shows where it stands ("Not installed", "Sign in once", "Ready") with the one next
  step: **Install** or **Sign in**.
- **Light on memory.** An agent only runs while you chat; after a few idle minutes it's
  closed.

## Bubbles

Click the dotted **+** beside Luna to open **New Widget**, not global Settings.
Choose **New Widget** to name a fresh widget. **Widget Library** manages existing
bubbles and detects validated `.lunawidget` files in Downloads while open. **Restore**
returns an archived bubble; **Install…** reviews a new download before adding it.
Unfinished conversations from all three add paths appear in **+ → Chats**. They use
the same chat rows as Luna’s Chat. Adding a widget moves those conversations into that
widget’s **Customize**. Use disposable data when testing drafts.

The naming page always opens compact; Continue remembers the authoring page's
last manual size. Naming alone does not create a Chats entry. The empty chat explains
what to describe, and the authoring contract asks one concise follow-up at a time when
purpose, information or interaction is unclear. Resizing a widget doesn't resize its
neighbors or Chat.

Add up to six optional bubbles. The dotted **+** offers **Add Website…** and
**Add App…** without naming a new widget first. At six the dotted **+** is hidden;
**Settings → Widget Library** is still available to archive or delete a bubble.
The dotted **+** returns when there is a free slot.
Ordinary shortcuts still open in the browser or in Windows. Choose **Customize**
on either form to open a creation chat for a launch card. Luna carries over
the destination you entered; the composer is blank so you can ask only for what's
different. A simple shortcut has **Reset Draft** and **Add Widget**. A Draft Preview
is available for a generated page. Try it with disposable data, return to Chat to
revise it, then choose **Add to Luna** when ready. Nothing launches during creation.
Back starts a clean New Widget intake and moves a conversation with sent messages into
**Chats**; clicking outside or choosing another bubble preserves and resumes the current
intake. Completing an add also resets it to the main choices.
**YouTube Music** is a separate `.lunawidget`, like Matchday and To-do. Adding its
address alone creates an ordinary website shortcut. A profile with the old built-in
player keeps the existing Music bubble, its target, settings, and chats. In **Widget
Library**, review the package and choose **Allow and install** to reconnect that bubble.
The package is not bundled with Luna, and migration does not grant signed-in site access.

To add a downloaded widget, select the `.lunawidget` in Downloads via
**Widget Library → Install Widget File…**, review its capabilities, then choose
**Add** or **Allow and add**.
A newer copy of a widget appears on its own row at the top of **Widget Library**. One
press of **Update** (or **Allow and update**) installs it, preserving its saved files. Each widget has one bubble; choosing its file again does not duplicate it.

Right-click any optional bubble beside Luna for **Widget Settings**, **Archive**,
and **Delete…**. The sliders in an open widget lead to the same settings page.
Widget Settings uses Luna Settings' layout: **New Chat** and **Chats** under Customize,
**Options** (on/off toggles that apply at once), **Details**, and **Manage** (Archive,
Delete…). Right-click deletion is confirmed inside Luna’s attached popup, not a Windows
message box.

**Customize** uses Luna Chat in a workspace for that widget. The chip shows the
widget's name and opens its conversations and the agents connected in Chat.
**New Chat** starts blank and **Chats** lets you choose an earlier conversation. The
pencil inside Chat also starts blank without deleting earlier conversations. Models,
skills, and conversation commands belong to ordinary Chat; the editor cannot invoke
them. Luna isn't an agent in the picker.

Customize and New Widget work with **Pi** and **Claude Code**, using the sign-in and model
you already chose. The agent only writes: it gets no tools, and Luna puts what it wrote into
that one widget's draft after checking it. Other agents still work in Main Chat. In turn,
on Windows, Luna blocks direct writes by Main Chat agents to Luna's settings,
installed widgets, drafts, and widget packages it finds in your projects. This is
not a full sandbox; see the [scope and limits](docs/architecture.md#what-agents-can-change).

**Preview** runs reviewed page bytes with disposable data and no host network
access. Review the change and its requested permissions before **Keep Changes**
(or **Allow and Keep**). A changed draft needs review again. Luna activates the
complete revision and the new permissions together without rewriting saved data.
**Keep Original** discards the draft edits. Direct toggles remain in Widget
Settings. See [the authoring boundary and its verification limits](docs/architecture.md#bounded-authoring-connection).

**Archive** takes a bubble off the launcher while keeping its settings and data. Restore it
from **+ → Widget Library**. Confirmed **Delete…** removes Luna's bubble and settings.
For packages it also recycles the package, but keeps saved lists and notes. For Music
and website/app bubbles it never removes the actual destination or shared sign-in.

## To-do lists

To-do is a separate add-on from [Luna Widgets](https://github.com/tinkering-mosslax/Luna-widgets).
[Download `todo.lunawidget`](https://github.com/tinkering-mosslax/Luna-widgets/releases/download/todo-v16/todo.lunawidget)
to Downloads, then choose **Widget Library → Install Widget File…**, select the file, and click **Add**.
Existing local copies and lists are kept in place.

A to-do list is a plain Markdown checklist (in `Documents\Luna`), so you, an editor and
your agents can all change it, and Luna's list follows along.

- **Tabs.** Each `## heading` is a tab. Right-click a tab or use **⋯** to rename or
  delete it. Right-click a task for task actions.
- **Order.** Open tasks appear earliest due first in each tab, with untimed tasks at the
  bottom. Luna saves that order when you change the list. To set a custom order, drag the
  six-dot grip at the right of a task. It appears on hover or keyboard focus; press **↑** or
  **↓** while it has focus to move the task one step. Click the grip (or **⋯** where a
  task can't move) or right-click the row for task actions. A custom tab keeps the
  relative order of existing tasks. New dated or timed tasks still go before the first
  later or untimed task; new untimed tasks go last. Choose **Sort by time** from a task
  or the tab's **⋯** menu to sort the whole tab again.
  Custom order is saved in the checklist with a `<!-- Luna: manual order -->` comment.
- **Ticking off.** Tick one and Luna knocks it off with a paw; tick the last one and she
  hops. Choose **Delete** from a task's menu and it goes up in a puff of her pixel dust.
  **Undo** can restore the
  most recently deleted task for eight seconds (the timer pauses while you point at the
  notice or focus it). It restores that task without undoing other edits. It doesn’t
  restore a deleted tab or survive an external reload of the checklist.
- **Repeating.** Any to-do can repeat: Daily, Weekdays, Weekly or Monthly (type "every day",
  or pick it from its row). Ticked, it's done for now, says when it's back, and Luna
  brings it back unticked the next time round.
- **Times.** Type a time the way you'd say it, and the line under the box shows what she
  understood:

  | You type | It means |
  |---|---|
  | `Call Sam by 5pm`, `at 17:00`, `in 2 hours`, `tonight` | today, at that time |
  | `Exam friday 9am`, `on tues`, `before tmrw` | that day (and time) |
  | `Pay rent 5/12`, `on 25/12/2027`, `dec 5 2027` | that date (day/month) |
  | `Stretch every day 9am`, `Standup weekdays` | repeating, at a time of day |

- **Reminders.** Luna minds every list, open or not:

  | When | What she does |
  |---|---|
  | An hour before a time | Says so ("Renew passport is due at 5pm.") |
  | From ten minutes before | Leaps at your pointer and swats at it, ears back, whatever you're doing, until it's ticked off |
  | From ten minutes before | Shows **Due** over her head until it's ticked off, deleted or moved to later; click it to open the list |
  | A day without a time | Mentions it that morning; **Due** once the day is over |
  | Today's repeating to-dos | Mentions them in the morning, and in the evening if any are left |

  **Due** stays when you point at her, and is out of sight only while the list is open or
  something of Luna's own needs the spot. The To-do list says it itself (from version 16,
  once you allow it to keep working while Luna runs); for older ones Luna does.

  Only an exact time makes her frantic. Opening her list, or holding her, pauses her.

## Settings

- **Luna.** Roam, sit on windows, speed, size (small, medium, large), **Appearance**
  (System, Light or Dark: Luna, her bubbles and their pages all follow it), and moving her
  back to the corner.
- **Chatter.** Greetings, agent updates and wellbeing nudges, each on or off.
- **Dotted +.** Start a new widget, add a website or app, install a widget file, or open the Widget Library.
- **Version.** The version you have. When a newer one is on her
  [Releases](https://github.com/tinkering-mosslax/Luna/releases) page, it appears here
  right away. Luna announces it once, when she is visible and isn't busy with a chat or
  a higher-priority notice. She checks about a minute after launch, then once a day.
  Nothing is downloaded or installed by itself.

The tray icon (near the clock) has the rest: open the chat, roam, start with
Windows, and quit.

Luna is monochrome, in light or dark. Red marks delete or remove actions.

## Light on your PC

- Luna is drawn natively from 19×15-pixel frames. She prepares the Chat window in the
  background at startup and keeps it ready while she runs. Tucking it away leaves your
  draft in place.
- She moves in step with your display; when she's still, her thread sleeps until her next
  blink.
- Pages you aren't looking at rest: they draw nothing and hand back most of their memory, and
  are awake again by the time you click. Music keeps playing.
- She stays visible over full-screen videos and games, but keeps quiet while one is running.

## How it works

### Where things come from

| What | Where |
|---|---|
| Projects | Only folders you add in Luna. A fresh profile has no projects. Adding a folder does not import, move, or rewrite any chat files. |
| Worktrees | `git worktree list --porcelain` in the project folder |
| Claude Code conversations | `%USERPROFILE%\.claude\projects\<folder>\<session-id>.jsonl` |
| Pi conversations | `%USERPROFILE%\.pi\agent\sessions\--<folder>--\*.jsonl` |
| `claude` / `pi` | PATH, the usual install folders, or a path you set in Settings |
| Luna's settings and Open chats list | `%APPDATA%\luna\config.json` (the list stores references, not transcripts), with the last good copy in `config.backup.json`. If the settings file is damaged, Luna puts it aside as `config.damaged-<time>.json`, restores the last good copy (or starts fresh if there is none), and says so once. |
| Kinds of bubble | `%APPDATA%\luna\kinds\` |

### Talking to the agents

- **Claude Code:** `claude -p --input-format stream-json --output-format stream-json
  --verbose --include-partial-messages --permission-prompt-tool stdio [--resume <id>]`.
  Approvals arrive as `control_request` / `can_use_tool` and are answered with
  `control_response`, the same channel as Anthropic's Agent SDK.
- **Pi:** `pi --mode rpc [--session <file> | --fork <file>]`, with JSONL commands
  (`prompt`, `abort`, `get_state`) and events (`message_update`, `tool_execution_*`,
  `agent_settled`), the mode Orca itself uses.
- **ACP agents:** the Agent Client Protocol, over standard input and output.

All run hidden (no console window) in the worktree folder, so conversations stay tied to
the right directory.

## For developers

- [Architecture](docs/architecture.md): the architecture diagram, chat routing and persistence, projects, widgets, and window launch.
- [Releasing](docs/releasing.md): versioning, verification, and the update button.
- [Contributing](AGENTS.md#contributing-changes): pull requests, required checks, and review.
- [Documentation pass](AGENTS.md#required-documentation-pass-before-closing-an-update):
  required before closing each update.
- [Changelog](CHANGELOG.md): shipped changes and release verification.

### Code layout

```
ui/                      the bubble (plain HTML/CSS/JS, no build step)
  chat.html/css/js       chat, pickers, approvals, Settings, widgets
  new-widget.js          the New Widget pages
  widget-menu.*          a bubble's right-click menu
  widgetbar.*            the Back bar over a site's page
  worker.*               the hidden page widgets' background work runs in
  kinds/                 kinds of bubble: how to make one (README.md), the kit their
                         pages get (kit.js, kit.css)
  fonts.css, fonts/      Manrope and Silkscreen
src-tauri/src/
  lib.rs                 start-up, tray menu, commands for the UI
  bubble.rs              the bubble's window: beside Luna, following her, opening, closing
  approval.rs            the separate Review request window
  cat_native/            Luna herself
    brain.rs             her behaviour (plain Rust, tested anywhere)
    menu.rs              her menu's order, its side of her, turning round her
    paint.rs             pixels: sprites, speech bubbles, icons, her bed
    presence.rs          how what's over her head comes out of her and goes back in
    replies.rs, speech.rs  which reply is announced, and when she keeps quiet
    summon.rs, fullscreen.rs  coming when called, and leaving a full-screen game's display
    win.rs               her layered Win32 window: her state, her loop, one step of life
    win/shared.rs        what the rest of Luna may ask of her
    win/input.rs         the pointer and Windows' messages
    win/system.rs        screens, windows to sit on, icons, light or dark
    win/above.rs         what's over her head, and on which side of her
    win/row.rs           the row of her menu
    win/draw.rs          one picture of all of it
  sprites.rs             generated by tools/luna_sprite.py
  talk.rs                what she says and when
  companion.rs           watches time, idle and agent events, and lets her speak
  text.rs                her own text drawing (Manrope)
  widgets.rs             what a bubble is (a site, an app, a kind), site icons
  widget_menu.rs         the window of a bubble's right-click menu
  widget_workspace.rs    New Widget and Customize: a chat's draft, its review and Keep
  widget_host.rs         bubbles' windows and commands: playing, sign-in, a kind's file
  kinds.rs               kinds of bubble: listing them and serving their sealed pages
  kind_package.rs        widget downloads (.lunawidget): listing and installing them
  widget_net.rs          what a widget may fetch, from sites you allowed
  background.rs          widgets' background work, once you allow it
  last_song.rs           YouTube Music's last song, shown while its site loads
  pages.rs               lets pages out of sight rest and sleep
  accounts/              Google and Microsoft sign-ins, widget grants and confirmations (docs/accounts.md)
  google_connections/    provider routes for email, calendars and tasks; its other services, and calendar/, are offline designs
  reminders.rs           times and repeats on your lists, and Luna minding them
  kind_animation.rs      a widget's own animations: reading, checking and placing them
  widget_notices.rs      notices a widget's own program leaves for its bubbles (opt-in)
  widget_bubble.rs       widgets' own messages over Luna's head (opt-in)
  agent.rs               per-chat processes, routing, queues and saved Open chats
  write_scope.rs         keeps agents from changing widget code and Luna's settings
  widget_edit.rs         Customize: a tool-less agent writes, Luna edits the draft
  agent/acp.rs           agents that speak ACP
  agent/questions.rs     an agent's questions, the same for every agent
  projects.rs            Luna's project list and git worktrees
  sessions.rs            finding, titling and reading saved conversations
  setup.rs               installing and signing in agents you added
  config.rs              settings, saved chat entries and "start with Windows"
  updates.rs             checks the latest published GitHub Release
  util.rs                finding programs, positioning panels, and logging
  tests.rs               tests (some drive the real claude and pi)
tools/luna_sprite.py     the pixel art: edit the grids, run it to regenerate the frames
tools/architecture-diagram.js  draws docs/architecture.svg (update it with the architecture)
tools/pack-widget.js     packs a widget folder into a .lunawidget download
docs/motion.md           the rules every animation follows
docs/architecture.md     how the parts fit together, with its diagram (architecture.svg)
docs/design-research.md  what other apps do well (notes in docs/research/)
packaging/               the install and uninstall scripts
tests/ui/                interface tests (see tests/ui/README.md)
tests/installer/         the install and uninstall scripts' tests (Windows)
```

### Adding to Luna

| To add | Where |
|---|---|
| A new kind of bubble | No Luna code: a folder with `kind.json` and `view.html` in `%APPDATA%\luna\kinds`; share it with `tools/pack-widget.js`. See `ui/kinds/README.md`. |
| A new type of link bubble | `Widget` in `widgets.rs`, `bubble_look` in `widget_host.rs`, `addStep` and `openWidget` in `chat.js` |
| Something she says | `talk.rs`, `companion.rs` |
| How she moves or looks | `cat_native/brain.rs`, `cat_native/paint.rs`, `cat_native/presence.rs`, `tools/luna_sprite.py` |
| A setting | `Config` in `config.rs`, its control in `chat.html` and `showSettings` in `chat.js` |

Every animation follows `docs/motion.md`.

### Building

Luna developers on Windows can also use [Automatic builds](docs/local-chat-build.md) for registered Luna worktrees.

Needs Rust. On Windows:

```bash
cd src-tauri
cargo build --release
```

Signing in to Google and Microsoft needs [Luna's registrations](src-tauri/registration/README.md);
a build without them leaves that out.

The app is `src-tauri\target\release\luna.exe`; ship `WebView2Loader.dll` from the same
folder next to it.

Cross-building from Linux (how the release zip is made):

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt-get install gcc-mingw-w64-x86-64
cd src-tauri
cargo build --release --target x86_64-pc-windows-gnu
```

### Tests

```bash
cd src-tauri
cargo test                                   # fast
cargo test -- --ignored --list              # list opt-in tests and preview helpers
```

The ignored tests include real-agent runs that need installed and signed-in agents,
preview generators that need `LUNA_PREVIEW_DIR`, a live website icon check, and a live HTTPS check of widget requests (`widget_net::tests::live_https`).
On Unix, the fast suite uses executable stand-ins for agents. Write those fixtures
with `write_executable_fixture` in `src-tauri/src/tests.rs`: the helper closes the
writable file in a separate process before the test launches it, so concurrent
process launches cannot inherit that descriptor from the test runner.

The interface tests (`tests/ui/`) open the bubble's pages in a real browser and use them the
way you would:

```bash
cd tests/ui
npm ci
npx playwright install chromium
node run.js
```

The installer tests run on Windows with throwaway files, but they stop any running
Luna and temporarily change its shortcut, sign-in task, and Run value. Prefer an
isolated Windows machine or VM:

```powershell
powershell -ExecutionPolicy Bypass -File tests\installer\Test-Installer.ps1
```

## Credits

Luna uses [Manrope](https://github.com/sharanda/manrope) by the Manrope Project Authors and
[Silkscreen](https://kottke.org/plus/type/silkscreen/) by Jason Kottke, both under the SIL
Open Font License 1.1 (`ui/fonts/*-OFL.txt`, also shipped next to the app).
