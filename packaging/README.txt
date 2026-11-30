LUNA - a little pixel cat for chatting with Pi, Claude Code or any agent
=============================================================

INSTALL
  1. Unzip this folder anywhere (e.g. Downloads\Luna).
  2. Right-click Install-Luna.ps1 > "Run with PowerShell".
     (If Windows asks about running scripts, choose "Run once" / "Yes".)
  3. Luna appears near the bottom-right of your screen, and she will
     start automatically every time you sign in to Windows. (Turn that off
     in the tray menu > "Start with Windows".)

  No admin rights needed. It installs to %LOCALAPPDATA%\Programs\Luna
  and adds a Start menu shortcut.

  If Windows SmartScreen says "Windows protected your PC" the first time
  Luna starts: click "More info" > "Run anyway". (The app isn't code-signed.)

USE
  - Hover over Luna      -> her bubbles pop out: Chat, Orca, Settings
                            (and yours); they tuck away when you move off
                            (click her again or elsewhere to tuck them away)
  - Ctrl+Alt+L           -> straight to the chat
  - "<" Back or Esc      -> one step back (ends at her three bubbles)
  - Your own bubbles     -> widgets: a site plays inside Luna (search,
                            play, skip, seek), a folder lists its files
  - Hold and drag one    -> rearrange her bubbles
  - Drag Luna            -> put her anywhere, on any monitor (let go over a
                            window's top edge and she'll sit on it).
                            Flick her and she glides to a stop.
  - Rest the mouse on her -> she purrs; her status shows in words
  - "Pi . Project" at the top of the chat -> pick Agent, then Project >
                            Worktree > Conversation (Pi is the default)
  - Type / in the chat   -> everything your agent offers: its skills and
                            commands, and its settings (/model, /thinking...)
  - Paste a picture, or drop files on the chat or on Luna -> they go with
                            your next message
  - Keep typing while it works -> it goes when the agent can take it
  - Search at the top of "Chat with" -> every conversation, every agent
  - Pencil (top right)   -> new chat
  - Tray icon (near the clock): roam on/off, bring Luna back,
    start with Windows, quit.
  - Closing the bubble keeps Luna running. Quit from the tray.

  Other agents (Codex, Gemini CLI, OpenCode, Aider, ...): add them in
  Settings > Your agents, then pick them in the chat. Agents that speak
  ACP bring their own commands, settings and conversations.

  Over Luna while the chat is closed: "..." working, "Reply", "Needs OK".
  Point at "Reply" for the gist of it; click it for the chat. "Needs OK"
  opens just what's waiting for your answer.
  She also greets you, tells you when your agent is done, and gently
  reminds you to stretch now and then. She stays visible over full-screen
  videos and games, but keeps quiet then.

UNINSTALL
  Run %LOCALAPPDATA%\Programs\Luna\Uninstall-Luna.ps1
  (add -RemoveSettings to also delete your settings)
