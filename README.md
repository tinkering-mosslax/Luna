# Purrca 🐈

A fluffy desktop cat that wanders around your Windows screen and lets you chat with
**Claude Code** or **Pi** in your **Orca** projects, even when Orca is closed.

- Click the cat to open the chat; drag it to carry it around.
- Choose **Project → Worktree → Agent → Conversation**, the same way Orca organises things.
- Continue an existing conversation (including ones started in Orca) or start a new one.
- Claude Code's approval requests appear as **Allow / Always allow / Deny** buttons.
- The agent only runs while you chat. After a few idle minutes it's closed to free
  memory, and your next message picks the same conversation back up.

Bubbles above the cat: `…` working · `!` reply ready · `?` needs your OK.

## Install (Windows 10/11)

Download `Purrca-windows-x64.zip`, unzip it, then right-click `Install-Purrca.ps1` → **Run with PowerShell**.
See `packaging/README.txt` for details and uninstalling.

## How it finds things

| What | Where it comes from |
|---|---|
| Projects | Orca's own list: `%APPDATA%\orca\profiles\<active profile>\profile-state.db`, row `repos` (read-only; safe while Orca runs). Plus folders you add in Settings. |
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
ui/                 the two windows (plain HTML/CSS/JS, no build step)
  cat.html/css/js   the cat: SVG drawing, poses, wandering "brain", click/drag
  chat.html/css/js  chat: pickers, messages, approvals, settings
src-tauri/src/
  lib.rs            windows, tray menu, walking engine, commands for the UI
  agent.rs          runs Claude Code / Pi and turns their output into chat items
  projects.rs       Orca project list + git worktrees
  sessions.rs       finding, titling and reading saved conversations
  config.rs         settings (%APPDATA%\purrca\config.json) and "start with Windows"
  tests.rs          tests (some drive the real `claude`/`pi`)
```

## Building

Needs Rust. On Windows:

```bash
cd src-tauri
cargo build --release
```

The app is `src-tauri\target\release\purrca.exe`. (`cargo install tauri-cli` then `cargo tauri build` makes an installer instead.)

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
cargo test -- --test-threads=1                 # fast
cargo test -- --ignored --test-threads=1       # uses the real claude / pi CLIs
```
