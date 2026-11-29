LUNA - a little pixel cat for chatting with Claude Code or Pi
=============================================================

INSTALL
  1. Unzip this folder anywhere (e.g. Downloads\Luna).
  2. Right-click Install-Luna.ps1 > "Run with PowerShell".
     (If Windows asks about running scripts, choose "Run once" / "Yes".)
  3. Luna appears near the bottom-right of your screen, and she will
     start automatically every time you sign in to Windows. (Turn that off
     in the tray menu > "Start with Windows", or in Settings.)

  No admin rights needed. It installs to %LOCALAPPDATA%\Programs\Luna
  and adds a Start menu shortcut.

  If Windows SmartScreen says "Windows protected your PC" the first time
  Luna starts: click "More info" > "Run anyway". (The app isn't code-signed.)

USE
  - Click Luna           -> open / close her chat bubble (Esc also closes)
  - Drag Luna            -> put her anywhere, on any monitor (let go over a
                            window's top edge and she'll sit on it)
  - Rest the mouse on her -> she purrs
  - Chip at the top of the bubble -> pick Project > Worktree > Agent >
                                    Conversation (Pi is the default)
  - The  [->]  button in the bubble -> continue in Orca: opens Orca on the
                                    same worktree (tray menu: "Open Orca")
  - Tray icon (near the clock): roam on/off, bring Luna back,
    start with Windows, quit.
  - Closing the bubble keeps Luna running. Quit from the tray.

  Other agents (Codex, Gemini CLI, OpenCode, Aider, ...): add them in
  Settings > Agents, then pick them in the bubble.

  Bubbles above Luna:  ...  working,   !  reply ready,   ?  needs your OK
  She also greets you, tells you when your agent is done, and gently
  reminds you to stretch now and then. Switch any of that off in Settings.
  She stays visible over full-screen videos and games, but keeps quiet then.

UNINSTALL
  Run %LOCALAPPDATA%\Programs\Luna\Uninstall-Luna.ps1
  (add -RemoveSettings to also delete your settings)
