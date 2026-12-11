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
| Go straight to the chat | **Ctrl+Alt+L** |
| Go back | **‹ Back**, or **Esc**: one step at a time, back to Luna |
| Tuck everything away | Click anywhere else (clicking Luna keeps the chat open), or **Ctrl+Alt+L** |
| Rearrange her bubbles | Hold one and drag it; the order is kept |
| Resize a bubble | Drag its far edge or its sides; double-click an edge for its own size again |

## Luna herself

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
  alongside her shortcuts and when another chat is open, unless a higher-priority
  notice needs the spot. They skip the chat you're looking at and open the most
  recently visited chat that's still working elsewhere. If only the chat you're
  looking at is working, the dots stay hidden.
- **She shows what's going on.** Breathing dots while your agent works, then a small
  **Reply** or **Review request** pill above her. A timed **Reply** opens the chat that just
  finished; point at it for a short preview. The bubble eases into the new size when
  its status changes, unless Windows animations are off. **Review request** takes priority
  until the waiting questions or approvals are handled. Answering one doesn't count
  as a reply. If the agent has nothing to say when it finishes, no Reply appears.
  Existing unread replies stay unread while approvals wait.
  After the timed notice, **Reply** opens a single unread chat directly; **2 replies**
  (or more) opens an unread-chat list so you can choose. The dot on her ordinary
  **Chat** shortcut signals attention but doesn't change where Chat opens.
- **She says goodbye.** When you quit, a little bed appears beside her and she curls up in
  it and falls asleep.

## The chat

The chat is a speech bubble on her head, carried along with her. Every panel has the same
top bar: **‹ Back** on the left, what it is in the middle, one action on the right.

- **Agents, projects, conversations.** The chip at the top opens **Chat with**: choose the
  agent, then **Project → Worktree → Conversation**. Switching agents returns you to
  that agent's most recently viewed open conversation in this worktree, if it has
  one. Choose **New Conversation** to start fresh. A conversation is titled by the name you gave it (`/name` or `/rename`), otherwise by a short title Luna has the agent write as soon as you send the first message, otherwise by the first thing you said. This works for every agent that keeps conversations, including ones you add. The agent you are chatting with writes it, on its current default model (or the model you chose in the chat), in a throwaway request that saves nothing. If it can't (no tokens left, not signed in, too slow), Luna tries Claude Code and then Pi if they are installed, and otherwise keeps your first message. The titles are saved in `%APPDATA%\luna\titles.json`. The same order applies to an added agent: a title it reports that is not just your first words counts as a name you gave and is shown; otherwise Luna's title is. A compaction summary is never a title. Search finds conversations by title or by what was said,
  across every agent and project. **Add a project** adds any folder. The trash icon in the
  **Project** dropdown removes it from Luna without deleting the folder or its chats.
  What Claude Code may do without asking is chosen here too.
- **Open chats.** The list is always visible in the picker. Pi and Claude Code chats
  use the name saved with the conversation, even while another project or agent is
  selected. If no saved title is available, Luna keeps a fallback label. Opening an existing
  conversation or sending the first message in a new one adds it; blank chats aren't
  listed. Switch chats while another works, and look for **Working**, **New reply** or
  **Needs you**. Send, Stop, approvals and answers affect only their own chat. Conversations
  the agent can reopen are remembered across restarts; their agents don't restart in the
  background. If Luna starts in a saved conversation, it's already listed. **New reply**
  stays until its conversation is visible and focused, across restarts for saved chats.
  Switching chats keeps unsent text and attachments with their own conversation while
  Luna is open. Clicking **×**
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
- **Other agents.** Pi is the default and Claude Code is built in. Add any other in
  Settings → Your agents (Codex, Gemini CLI, OpenCode, Aider…). Agents that speak ACP (the
  Agent Client Protocol) bring their own commands, settings, approvals and conversations;
  any other tool takes one message at a time (`{prompt}` in its arguments is your message).
  Each shows where it stands ("Not installed", "Sign in once", "Ready") with the one next
  step: **Install** or **Sign in**.
- **Light on memory.** An agent only runs while you chat; after a few idle minutes it's
  closed.

## Bubbles

Add up to six bubbles of your own in **Settings → Bubbles → +**. Each asks just one thing.

| Bubble | What it does |
|---|---|
| **Website** | Opens in your default browser. **YouTube Music** is the exception: its dedicated bubble keeps the turntable, playback controls, search, and saved volume. |
| **App** | Click its bubble to launch the program directly. Enter its exact Start menu name or the full path to an existing `.exe` or `.lnk`. Luna won't add an app it can't find. Browser shortcuts Luna recognizes as websites follow the Website rule above. |
| **Widget** | A widget such as the separate [To-do list](#to-do-lists). Each widget has one bubble: once it has one (on Luna or taken off her), its tile is dimmed. A downloaded `.lunawidget` file appears here by itself, marked **New** until you hover it; **Add** installs it and moves the download to the Recycle Bin, so one copy remains. A newer download shows **Update** in the gallery and above **Remove** in the widget bubble's Settings card. Updating keeps your saved files in place. Before you add a widget, Settings lists what it can do; one that contacts websites is added with **Allow and add**, and its card can **Revoke internet access**. A download's ⋯ → **Delete** moves it to the Recycle Bin. **Delete widget** says first that the widget's saved settings go with it; your saved lists and notes stay. |
| **Make your own** | Choose a project and continue in a new chat with an unsent draft request; attach files there if needed. **Create a custom website bubble…** and **Create a custom app bubble…** under Website and App use the same flow instead of adding a shortcut. The widget lives in its own kind folder: the how-to the agent reads ([`ui/kinds/README.md`](ui/kinds/README.md)) tells it to change nothing else. |

- **YouTube Music:** Choose **Website** and enter `https://music.youtube.com/` to use
  Luna's built-in player. **Spotify:** Choose **Website** and enter
  `https://open.spotify.com/` to open it in your browser, or choose **App** and enter
  `Spotify` if the desktop app is installed. Neither needs a widget download.
- Bubbles take their app's or site's own icon, redrawn in Luna's white line style. A list's
  bubble shows how many are left on it.
- Settings → Bubbles shows her menu as one grid: Chat, Settings and your active bubbles
  (drag to reorder), then removed ones in one dim shade, then **+**. Select a tile to see
  its card; **×** closes it. Right-click a tile for its actions: **Edit widget** (a
  widget), **Customize website…** or **Customize app…**, and **Remove**.
- **Remove** takes an optional bubble off Luna's menu; its tile stays, dimmed. Click or
  right-click it for **Restore** (when one of the six slots is free) or **Delete
  shortcut…**, which asks once more and forgets only the shortcut, never its app, widget
  or files. Chat and Settings are permanent.
- In **Add a bubble**, right-click a local widget or use its **⋯** for **Edit widget**
  (a new chat with a draft naming that widget's folder) or **Delete…**. Confirming
  sends the installed widget folder to the Recycle Bin and removes its active and
  removed bubbles. It keeps your saved lists and notes.
- An older built-in Orca entry is ignored, not converted to a shortcut. To add Orca, use
  **+ → App**.

## To-do lists

To-do is a separate add-on from [Luna Widgets](https://github.com/tinkering-mosslax/Luna-widgets).
[Download `todo.lunawidget`](https://github.com/tinkering-mosslax/Luna-widgets/releases/download/todo-v15/todo.lunawidget)
to Downloads, then open **Settings → Bubbles → +** and choose **To-do list → Add**.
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
  | Past its time | Shows **Due** over her head; click her to open the list |
  | A day without a time | Mentions it that morning; **Due** once the day is over |
  | Today's repeating to-dos | Mentions them in the morning, and in the evening if any are left |

  Only an exact time makes her frantic. Opening her list, or holding her, pauses her.

## Settings

- **Luna.** Roam, sit on windows, speed, size (small, medium, large), **Appearance**
  (System, Light or Dark: Luna, her bubbles and their pages all follow it), and moving her
  back to the corner.
- **Chatter.** Greetings, agent updates and wellbeing nudges, each on or off.
- **Bubbles.** Your bubbles, their order, and adding new ones.
- **Agents.** How long an idle agent is kept running, and where `claude` and `pi` are (only
  shown if Luna can't find them).
- **Your agents.** Adding Codex, Gemini CLI, OpenCode, Aider, or any other.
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
- She stays visible over full-screen videos and games, but keeps quiet while one is running.

## How it works

### Where things come from

| What | Where |
|---|---|
| Projects | Folders you add in Luna, plus local folders with saved chats that you haven't removed from the list. Orca's project list isn't read. |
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
  widgetbar.*            the Back bar over a site's page
  kinds/                 kinds of bubble: how to make one (README.md), the kit their
                         pages get (kit.js, kit.css), and the to-do list (todo/)
  fonts.css, fonts/      Manrope and Silkscreen
src-tauri/src/
  lib.rs                 start-up, tray menu, commands for the UI
  bubble.rs              the bubble's window: beside Luna, following her, opening, closing
  cat_native/            Luna herself
    brain.rs             her behaviour (plain Rust, tested anywhere)
    menu.rs              her menu's order, its side of her, turning round her
    paint.rs             pixels: sprites, speech bubbles, icons, her bed
    win.rs               the layered Win32 window that draws her
  sprites.rs             generated by tools/luna_sprite.py
  talk.rs                what she says and when
  companion.rs           watches time, idle and agent events, and lets her speak
  text.rs                her own text drawing (Manrope)
  widgets.rs             what a bubble is (a site, an app, a kind), site icons
  widget_host.rs         bubbles' windows and commands: playing, sign-in, a kind's file
  kinds.rs               kinds of bubble: listing them and serving their sealed pages
  kind_package.rs        widget downloads (.lunawidget): listing and installing them
  reminders.rs           times and repeats on your lists, and Luna minding them
  kind_animation.rs      a widget's own animations: reading, checking and placing them
  widget_notices.rs      notices a widget's own program leaves for its bubbles (opt-in)
  agent.rs               per-chat processes, routing, queues and saved Open chats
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
| A new type of link bubble | `Widget` in `widgets.rs`, `bubble_look` in `widget_host.rs`, `gallery` and `openWidget` in `chat.js` |
| Something she says | `talk.rs`, `companion.rs` |
| How she moves or looks | `cat_native/brain.rs`, `cat_native/paint.rs`, `tools/luna_sprite.py` |
| A setting | `Config` in `config.rs`, its control in `chat.html` and `showSettings` in `chat.js` |

Every animation follows `docs/motion.md`.

### Building

Needs Rust. On Windows:

```bash
cd src-tauri
cargo build --release
```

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
