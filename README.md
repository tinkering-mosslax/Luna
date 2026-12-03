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

Windows 10 or 11, no admin rights needed. Download `Luna-windows-x64.zip` from
[Releases](https://github.com/tinkering-mosslax/Luna/releases), unzip it, then right-click
`Install-Luna.ps1` → **Run with PowerShell**. Luna starts with Windows from then on (you
can turn that off in the tray menu).

- **A new install** goes to `%LOCALAPPDATA%\Programs\Luna`. To put her somewhere else, run
  `powershell -ExecutionPolicy Bypass -File .\Install-Luna.ps1 -InstallDir "D:\Apps\Luna"`.
- **Updating.** Run `Install-Luna.ps1` from a new release: it updates Luna in place, in
  whichever folder she's already in (found through her sign-in task, her Start menu
  shortcut, or the copy that's running), and says which folder and why. Only the files the
  release ships are replaced. You can also unzip a release straight over her folder and run
  `Install-Luna.ps1` there. Settings → Version shows when a new release is out.
- **Uninstalling.** Run `Uninstall-Luna.ps1` in her folder: it removes that folder, and her
  shortcut and start-up entry if they point there. Add `-RemoveSettings` to also delete
  `%APPDATA%\luna`. Your to-do lists in `Documents\Luna` are always kept.

`packaging/README.txt` (in the zip) has the same in short.

## Getting started

| To | Do |
|---|---|
| Open her bubbles | Rest the pointer on Luna, or click her: **Chat**, **Orca**, **Settings** and any you added pop out around her |
| Go straight to the chat | **Ctrl+Alt+L** |
| Go back | **‹ Back**, or **Esc**: one step at a time, back to Luna |
| Tuck everything away | Click Luna again, or anywhere else |
| Rearrange her bubbles | Hold one and drag it; the order is kept |
| Resize a bubble | Drag its far edge or its sides; double-click an edge for its own size again |

## Luna herself

- **She lives on your screen.** She roams the whole screen and across monitors, hops
  onto the window you're using and rides along when you move it, and naps after a while.
- **You can move her.** Drag her anywhere (she hangs by her scruff as you carry her), or
  flick her and she glides to a soft stop.
- **She gets to work.** With chat tucked away, she flips open a tiny laptop and types
  while an agent works. She puts it away when the work finishes or needs your attention.
- **She plays.** She glances at the pointer when it comes near; wiggle it and she crouches
  and pounces. Stroke the pointer over her and she purrs. A click wakes her from a nap.
- **She keeps you company.** She greets you by time of day, says something of her own
  when you rest the pointer on her, tells you when your agent is done or needs you, hops
  when a long task finishes, sums up the day in the evening, and now and then reminds you
  to stretch or drink water. Each kind of chatter has its own switch in Settings.
- **She shows what's going on.** Breathing dots while your agent works, then a small
  "Reply" or "Needs OK" pill above her. Point at "Reply" for the gist of the answer; when a
  reply lands while the chat is closed, she says its first sentence.
- **She says goodbye.** When you quit, a little bed appears beside her and she curls up in
  it and falls asleep.

## The chat

The chat is a speech bubble on her head, carried along with her. Every panel has the same
top bar: **‹ Back** on the left, what it is in the middle, one action on the right.

- **Agents, projects, conversations.** The chip at the top opens **Chat with**: choose the
  agent, then **Project → Worktree → Conversation**. Pick a conversation to go straight
  into it, or start a new one. Search finds conversations by title or by what was said,
  across every agent and project. **Add a project** adds any folder. The trash icon in the
  **Project** dropdown removes it from Luna without deleting the folder or its chats.
  What Claude Code may do without asking is chosen here too.
- **Open chats.** Opening an existing conversation or sending the first message in a new
  one adds it to the picker. Blank chats aren't listed. Conversations the agent can reopen
  are remembered across restarts; their agents don't restart in the background. Removing
  an entry leaves its history and any reply in progress alone.
- **Everything your agent offers.** Type `/` for what the agent can do: its skills,
  commands and prompt templates, and its settings (`/model`, `/effort`, `/mode`…) with their
  choices. What you choose is kept for next time.
- **Keep typing while it works.** Pi takes your message at once, Claude Code queues it,
  and for other agents it waits until the reply is done.
- **Pictures and files.** Paste a screenshot, or drop files on the chat or on Luna herself;
  they go with your next message.
- **Questions and approvals.** When an agent asks you something, it's a card in the chat:
  tap a choice or type an answer. Claude Code's approvals are **Allow / Always allow /
  Deny**. **Needs OK** on Luna opens just what's waiting.
- **Hand over to Orca.** One click opens Orca on the same worktree, with the same agent.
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
| **Website** | Runs the site inside Luna, signed in as you. A site that plays media shows as a turntable: play/pause, previous/next, seeking, volume, and a search that asks the site itself. **Open** shows the whole site; music keeps playing when it's tucked away. |
| **App** | Opens a program on your computer. |
| **To-do list** | A list Luna minds for you (see [To-do lists](#to-do-lists)). |
| **Make your own** | Describe a new kind of bubble and an agent builds it. |

- Bubbles take their app's or site's own icon, redrawn in Luna's white line style. A list's
  bubble shows how many are left on it.
- Settings → Bubbles shows her menu as it is: drag to reorder, tap one to see it and
  **Remove** it (Chat and Orca can be added back).

## To-do lists

A to-do list is a plain Markdown checklist (in `Documents\Luna`), so you, an editor and
your agents can all change it, and Luna's list follows along.

- **Tabs.** Each `## heading` is a tab. Right-click a tab or a to-do (or use **⋯**) to
  rename or delete it.
- **Ticking off.** Tick one and Luna knocks it off with a paw; tick the last one and she
  hops. Delete one and it goes up in a puff of her pixel dust.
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
  [Releases](https://github.com/tinkering-mosslax/Luna/releases) page, Luna says so once and
  **Get version …** opens it. She looks once a day; nothing is downloaded by itself.

The tray icon (near the clock) has the rest: open the chat, open Orca, roam, start with
Windows, and quit.

Luna is monochrome, in light or dark. The one colour is red, and it means deleting.

## Light on your PC

- Luna is drawn natively from 19×15-pixel frames: no browser engine runs while her bubble
  is closed. Its window is created when you open it and freed when you close it.
- She moves in step with your display; when she's still, her thread sleeps until her next
  blink.
- She stays visible over full-screen videos and games, but keeps quiet while one is running.

## How it works

### Where things come from

| What | Where |
|---|---|
| Projects | Folders you add in Luna, plus local folders with saved chats that you haven't removed from the list |
| Worktrees | `git worktree list --porcelain` in the project folder |
| Claude Code conversations | `%USERPROFILE%\.claude\projects\<folder>\<session-id>.jsonl` |
| Pi conversations | `%USERPROFILE%\.pi\agent\sessions\--<folder>--\*.jsonl` |
| `claude` / `pi` | PATH, the usual install folders, or a path you set in Settings |
| Luna's settings | `%APPDATA%\luna\config.json` |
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
  kinds.rs               kinds of bubble: installing, listing, serving their sealed pages
  reminders.rs           times and repeats on your lists, and Luna minding them
  agent.rs               runs Pi, Claude Code and your agents; "/" commands; chat items
  agent/acp.rs           agents that speak ACP
  agent/questions.rs     an agent's questions, the same for every agent
  projects.rs            Luna's project list and git worktrees
  sessions.rs            finding, titling and reading saved conversations
  setup.rs               installing and signing in agents you added
  config.rs              settings and "start with Windows"
  util.rs                finding programs, Orca, screens, the log
  tests.rs               tests (some drive the real claude and pi)
tools/luna_sprite.py     the pixel art: edit the grids, run it to regenerate the frames
docs/motion.md           the rules every animation follows
docs/design-research.md  what other apps do well (notes in docs/research/)
packaging/               the install and uninstall scripts
tests/ui/                interface tests (see tests/ui/README.md)
tests/installer/         the install and uninstall scripts' tests (Windows)
```

### Adding to Luna

| To add | Where |
|---|---|
| A new kind of bubble | No Luna code: a folder with `kind.json` and `view.html` in `%APPDATA%\luna\kinds` (or `ui/kinds/` plus `BUILT_IN` in `kinds.rs` to ship it). See `ui/kinds/README.md`; `ui/kinds/todo/` is a full example. |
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
cargo test -- --ignored --test-threads=1     # uses the real claude and pi
```

The interface tests (`tests/ui/`) open the bubble's pages in a real browser and use them the
way you would:

```bash
cd tests/ui
npm install
npx playwright install chromium
node run.js
```

The installer tests run on Windows, in throwaway folders; your own shortcut, sign-in task
and Run value are put back afterwards:

```powershell
powershell -ExecutionPolicy Bypass -File tests\installer\Test-Installer.ps1
```

## Credits

Luna uses [Manrope](https://github.com/sharanda/manrope) by the Manrope Project Authors and
[Silkscreen](https://kottke.org/plus/type/silkscreen/) by Jason Kottke, both under the SIL
Open Font License 1.1 (`ui/fonts/*-OFL.txt`, also shipped next to the app).
