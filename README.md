# Luna

A tiny pixel black cat with blue eyes who lives on your Windows desktop and lets you chat
with **Claude Code** or **Pi** in your **Orca** projects, even when Orca is closed.

- Rest the pointer on Luna (or click her) and three round bubbles pop out of her: **Chat** (with Pi or your
  chosen agent), **Orca** (opens Orca on the same worktree) and **Settings**. Click her again
  or anywhere else to tuck them away. **Ctrl+Alt+L** goes straight to the chat.
- Every bubble is the size you make it, the same size for all of them (the chat, Settings,
  a to-do list or any kind's page): drag its far edge or its sides; double-click an edge
  for its own size again. A site's player starts as big as the player and keeps a size of
  its own once you size it. A question to approve is just as big as what it asks.
- Monochrome, light or dark (Settings → Luna → Appearance: System, Light or Dark; Luna, her
  bubbles and their pages all follow it). The one colour is red, for deleting.
- Right-click a to-do list's tab or a to-do to rename or delete it (or "⋯" by the tabs).
- Settings → Bubbles shows her menu as it is: drag a bubble to move it, tap one to see
  it (and remove it, or add it back), + to add one from a gallery (each kind asks just one
  thing).
- Add up to six bubbles of your own: a website or web app, a program, a to-do list, or
  a kind you made. Each one is a widget, worked out from what it points at, with
  nothing written for particular apps. A site runs inside Luna, signed in as you: its widget
  is a turntable showing what's playing (any site that plays media, from the information
  it gives Windows' media keys), with play/pause, previous/next, seeking, volume and a
  search that asks the site itself. **Open** shows the whole site inside Luna, and music keeps
  playing when it's tucked away. Bubbles take
  their app's or site's own icon, redrawn in Luna's white line style. Hold a bubble and
  drag it to rearrange them; the order is kept.
- A bubble can also be a **kind** (Settings → Kinds of bubble): a to-do list comes with
  Luna, and each kind keeps a plain file of its own (the to-do list is a Markdown checklist,
  so you, an editor and the agents can all change it; Luna's list follows along). Its
  `## headings` are tabs, and the raised pill flows from tab to tab. Any to-do can repeat
  (Daily, Weekdays, Weekly, Monthly: type "every day", or pick it from its row): ticked,
  it's done for now, says when it's back, and Luna brings it back unticked the next time
  round. Her menu bubble shows how many are left, and now and then she mentions it ("3
  left for today."). To-dos for today without a time she mentions in the morning ("Today:
  Stretch and Read.") and, if any are left, in the evening. Type "Call Sam by 5pm" (or "at 5pm",
  "friday 5pm", "on 5/12", "before tmrw") and it has a time: Luna mentions it an hour
  before; from ten minutes before she leaps at your pointer and swats at it, ears back,
  whatever you're doing, until it's ticked off; and "Due" shows over her head until it's
  done, whether the list is open or not. Only a time makes her frantic: a day alone ("by
  friday") she mentions that morning. Tick one off and she knocks it off the list with a
  paw; the last one, she hops. Delete one and it goes up in a puff of her pixel dust. **Make your own**
  asks an agent to make a new kind: each one is a small folder in `%APPDATA%\luna\kinds`,
  sealed off from everything but its own file (see `ui/kinds/README.md`).
- The chat is a speech bubble on her head: just a text box at first, growing as the
  conversation does, and carried along with her. Every panel has the same top bar:
  **‹ Back** on the left (Esc does the same, one step at a time toward Luna), what it is in
  the middle, and one action on the right.
- **Everything your agent offers:** type `/` for what the agent you're talking to can do,
  as it describes it: its skills, prompt templates and commands, and its settings
  (`/model`, `/thinking`, `/effort`, `/mode`…) with their choices. Pick a setting's choice
  and it's applied; anything else is filled in for you to finish, and the agent runs it as it
  does in its own terminal. Claude Code lists its own (all of them work); Pi lists its skills,
  templates and extension commands, and its built-in commands are its RPC calls; an agent you
  add over ACP advertises its own. What you choose is kept for next time.
- **While it works:** keep typing. Pi takes your message at once (before its next step),
  Claude Code queues it itself, and for the others it waits ("Sends when this reply is done").
- **Pictures and files:** paste a screenshot into the box, or drop files on the chat or on Luna
  herself; they go with your next message, pictures as pictures and files as where they are.
- **When it asks you something** (a Pi extension, Claude Code's questions, an ACP agent's form),
  it's a card in the chat: tap a choice, say yes or no, or type an answer.
- **"Needs OK" on Luna** opens just what's waiting (approvals and questions); answer and it
  tucks back into her. Point at "Reply" and it shows the gist of the answer.
- **Search all conversations** from the Conversation list in "Chat with": this folder's by title
  or by what was said, then every other agent's and project's under "Elsewhere" (Pi's and Claude
  Code's by what was said, agents you added by title). Pick one and it opens where it lives.
- Drag her anywhere, on any monitor, or give her a flick and she glides to a soft stop.
  She glances toward the pointer when it comes near; wiggle it near her and she crouches,
  wiggles and pounces on it. Stroke the pointer back and forth over her and she purrs.
  A click wakes her from a nap.
- Other agents (Codex, Gemini CLI, OpenCode, Aider, or any other) can be added in
  Settings → Your agents. Those that speak ACP (the Agent Client Protocol: Gemini CLI,
  OpenCode, Codex through its adapter, and many more) bring their own commands, settings,
  approvals and conversations (opened, played back and deleted, like Pi's and Claude Code's);
  a tool without it takes one message at a time (`{prompt}` in
  its arguments is your message). Each shows where it stands ("Not installed", "Sign in once",
  "Ready") with the one next step: **Install** or **Sign in** opens a terminal window that runs
  the tool's own install or sign-in, and Luna checks again when you close it. If an agent says
  it isn't signed in, its message in the chat has a **Sign in** button too.
- Projects are in the chat's "Chat with" panel (the chip at the top of the chat): Orca's
  projects, plus any folder you add with **Add a project** (Windows' folder picker opens).
  Its worktree shows in the chip too. Conversations are listed by what they were about and
  when, so you can pick one up again. Orca's location only appears there if Luna can't find it.
- Quitting, she says goodbye, a little bed appears beside her, and she curls up in it
  and falls asleep before Luna closes.
- She roams the whole screen and across monitors, naps after bursts of activity, hops
  onto the window you're using and rides along when you move it.
- She greets you by time of day, tells you when your agent is done or needs you, and
  gently nudges you to stretch or drink water now and then (all switchable).
- One click hands over to Orca: it opens on the same worktree, in a chat with the same agent
  (if none is open there yet, Orca starts one).
- She's a companion first: rest the pointer on her and she says something of her own for the
  moment; she hops when a long task finishes and says how long it took, tells you what finished
  while you were away, and sums up the day in the evening.
- Pi is the default agent; Claude Code is built in too, and you can add any other
  command-line agent (Codex, Gemini CLI, OpenCode, Aider…) in Settings → Your agents. Tap the chip at the top of the bubble to choose
  **Agent**, then **Project → Worktree → Conversation**, the same way Orca organises things.
- Continue an existing conversation (including ones started in Orca) or start a new one.
- Claude Code's approval requests appear as **Allow / Always allow / Deny** buttons.
- The agent only runs while you chat; after a few idle minutes it's closed to free memory.

Above Luna: breathing dots while your agent works, then a small "Reply" or "Needs OK" pill. Hover her and she says it in words ("Chat with Pi" when idle). Her speech bubbles follow Windows light/dark mode.
When a reply lands while the chat is closed, she says its first sentence, e.g. "Pi: The build passes now."

## Light on your PC

- On Windows Luna is drawn natively from 19×15-pixel frames: no browser engine runs
  while the chat is closed. The chat window (WebView2) is created when you open it and
  freed when you close it.
- Motion is synced to the display refresh while she moves; when she's still, her
  thread sleeps until the next blink.
- She stays visible over full-screen videos and games, but keeps quiet (no chatter) while one is running.

## Install (Windows 10/11)

Download `Luna-windows-x64.zip`, unzip it, then right-click `Install-Luna.ps1` → **Run with PowerShell**.
See `packaging/README.txt` for details and uninstalling.

## How it finds things

| What | Where it comes from |
|---|---|
| Projects | Orca's own list: `%APPDATA%\orca\profiles\<active profile>\profile-state.db`, row `repos` (read-only; safe while Orca runs). Plus folders you add with "Add a project" in the chat's picker. |
| Worktrees | `git worktree list --porcelain` in the project folder |
| Claude Code conversations | `%USERPROFILE%\.claude\projects\<folder>\<session-id>.jsonl` |
| Pi conversations | `%USERPROFILE%\.pi\agent\sessions\--<folder>--\*.jsonl` |
| `claude` / `pi` programs | PATH, the usual install folders, or a path you set in Settings |

## How it talks to the agents

- **Claude Code**: `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-prompt-tool stdio [--resume <id>] [--fork-session]`.
  Approvals arrive as `control_request`/`can_use_tool` and are answered with `control_response`.
  This is the same channel Anthropic's Agent SDK uses.
- **Pi**: `pi --mode rpc [--session <file> | --fork <file>]`, with JSONL commands (`prompt`, `abort`, `get_state`) and events
  (`message_update`, `tool_execution_*`, `agent_settled`). This is the mode Orca itself uses for Pi.

Both run hidden (no console window) in the worktree folder, so conversations stay tied to the right directory.

## Code layout

```
ui/                 Luna's bubble (plain HTML/CSS/JS, no build step)
  chat.html/css/js  the bubble: chat, pickers, approvals, Settings, widgets
  widgetbar.*       the Back bar over a site's page
  kinds/            kinds of bubble: how they're made (README.md), Luna's kit for their
                    pages (kit.js, kit.css), and the ones she comes with (todo/)
  fonts.css, fonts/ Manrope and Silkscreen (SIL Open Font License)
src-tauri/src/
  lib.rs            start-up, tray menu, commands for the UI
  bubble.rs         the chat bubble's window: beside Luna, following her, opening, closing
  widgets.rs        what a bubble is (a site, an app, a kind), the page bridge, site icons
  widget_host.rs    widgets' windows and commands: playing, sign-in, sign-out, a kind's file
  kinds.rs          kinds of bubble: installing, listing, serving their sealed pages
  reminders.rs      the times on your lists, and Luna minding them
  setup.rs          getting an agent you added installed and signed in
  text.rs           Luna's own text drawing (Manrope)
  util.rs           finding and opening programs, Orca, screens, the log
  cat_native/       Luna herself
    brain.rs        her behaviour (plain Rust, tested anywhere)
    menu.rs         her menu's order, its side of her, turning round her
    paint.rs        pixels: sprites, speech bubbles, icons and glyphs, her bed
    win.rs          the layered Win32 window that draws her
  talk.rs           what Luna says and when (hand-written lines, no nagging)
  companion.rs      watches time, idle and agent events, and lets Luna speak
  sprites.rs        generated by tools/luna_sprite.py
  agent.rs          runs Pi / Claude Code / your agents, their "/" commands, chat items
  agent/acp.rs      agents that speak ACP: sessions, commands, settings, approvals
  agent/questions.rs when an agent asks you something: one kind of question for every agent
  projects.rs       Orca project list + git worktrees
  sessions.rs       finding, titling and reading saved conversations
  config.rs         settings (%APPDATA%\luna\config.json) and "start with Windows"
  tests.rs          tests (some drive the real `claude`/`pi`)
tools/luna_sprite.py  the pixel art (edit the grids, run it to regenerate frames + icons)
docs/               motion.md (the rules every animation follows), design-research.md
                    (what other apps do well, with its notes in research/)
```

## Adding to Luna

- **A new kind of bubble** (a habit tracker, notes, a timer…): no code in Luna at all. Add a
  folder to `%APPDATA%\luna\kinds` (or, to ship it with Luna, to `ui/kinds/` and the
  `BUILT_IN` list in `kinds.rs`) with a `kind.json` and a `view.html`; it's in **Add a
  bubble** the next time Settings opens. `ui/kinds/README.md` says how; `ui/kinds/todo/`
  is a full example. Its page gets Luna's look and tools from the kit (`kit.css`,
  `kit.js`): her tabs, rows, menus, the poof for deleting, reading and writing its file.
  **Make your own** in Settings asks an agent to do all this for you.
- **A new type of link bubble** (beside Website and App): what it is (`Widget` in
  `widgets.rs`, from what it points at), its picture in her menu (`bubble_look` in
  `widget_host.rs`), its tile in the gallery (`gallery` in `chat.js`) and what it shows
  (`openWidget` in `chat.js`).
- **Something Luna says or does**: what she says is in `talk.rs` and `companion.rs`; how she
  moves is `cat_native/brain.rs` (tested without Windows), and how she's drawn
  `cat_native/paint.rs`.
- **A setting**: a field in `Config` (`config.rs`, saved as JSON), its control in Settings
  (`chat.html`, `showSettings` in `chat.js`); it applies at once through `save_settings`.

Every motion follows `docs/motion.md`.

## Building

Needs Rust. On Windows:

```bash
cd src-tauri
cargo build --release
```

The app is `src-tauri\target\release\luna.exe`. (`cargo install tauri-cli` then `cargo tauri build` makes an installer instead.)

Cross-building the Windows app from Linux, which is how the provided zip was made:

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt-get install gcc-mingw-w64-x86-64
cd src-tauri
cargo build --release --target x86_64-pc-windows-gnu
```

Ship `WebView2Loader.dll` (from the same output folder) next to the `.exe`.

Tests:

```bash
cd src-tauri
cargo test                                      # fast
cargo test -- --ignored --test-threads=1       # uses the real claude / pi CLIs
```

## Credits

Luna uses [Manrope](https://github.com/sharanda/manrope) by the Manrope Project Authors and
[Silkscreen](https://kottke.org/plus/type/silkscreen/) by Jason Kottke, both under the SIL Open
Font License 1.1 (`ui/fonts/*-OFL.txt`, also shipped
next to the app).
