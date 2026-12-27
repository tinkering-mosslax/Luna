LUNA - a little pixel cat for chatting with Pi, Claude Code or any agent
=============================================================

INSTALL
  1. Unzip this folder anywhere (e.g. Downloads\Luna).
  2. Right-click Install-Luna.ps1 > "Run with PowerShell".
     (If Windows asks about running scripts, choose "Run once" / "Yes".)
  3. Luna appears near the bottom-right of your screen, and she will
     start automatically every time you sign in to Windows. (Turn that off
     in the tray menu > "Start with Windows".)

  No admin rights needed. A new install goes to %LOCALAPPDATA%\Programs\Luna
  and adds a Start menu shortcut. To put her in a folder of your own:
    powershell -ExecutionPolicy Bypass -File .\Install-Luna.ps1 -InstallDir "D:\Apps\Luna"

  If Windows SmartScreen says "Windows protected your PC" the first time
  Luna starts: click "More info" > "Run anyway". (The app isn't code-signed.)

UPDATE
  Run Install-Luna.ps1 from the new release, the same way. It updates Luna
  in place, in whichever folder she is already in (it says which, and why),
  and replaces only the files that come in this zip. Your settings and
  to-do lists stay as they are. If you have a preview and an everyday copy,
  use -InstallDir (as shown above) to choose your everyday folder explicitly.
  You can also unzip the new release straight
  over her folder and run Install-Luna.ps1 from there.
  Settings > Version shows when a new version is out. Clicking Luna's
  announcement jumps there; only Get version opens the release page.
  Luna waits for a clear moment before showing the announcement.

OPTIONAL WIDGETS
  To-do, YouTube Music and Matchday are separate downloads:
  https://github.com/tinkering-mosslax/Luna-widgets
  Save the .lunawidget file to Downloads. In Luna, click the dotted + beside
  her, choose Widget Library, and install it. A newer download offers Update and keeps your lists and settings.

  Coming from Luna 0.1? YouTube Music is no longer built in. Your Music bubble
  stays; install youtube-music.lunawidget and choose Allow and install to
  connect it again. Your to-do lists and other widgets stay as they are.

USE
  - Hover over Luna      -> Chat, Settings, and any bubbles you added pop out.
                            They tuck away when you move off
                            (click her again or elsewhere to tuck them away)
  - Chat and Settings cannot be removed. Removing a shortcut keeps its files.
  - Ctrl+Alt+L           -> Luna comes to your pointer, without opening
                            anything (change it in Settings > Luna)
  - "<" Back or Esc      -> one step back (ends at her menu)
  - Your own bubbles     -> a website opens in your browser, an app
                            launches, a widget opens in Luna
  - Right-click a bubble -> its settings, archive or delete
  - Hold and drag one    -> rearrange her bubbles
  - Drag Luna            -> put her anywhere, on any monitor (let go over a
                            window's top edge and she'll sit on it).
                            Flick her and she glides to a stop.
  - Rest the mouse on her -> she purrs; her status shows in words
  - "Pi . Project" at the top of the chat -> pick Agent, then Project >
                            Worktree > Conversation
  - Type / in the chat   -> everything your agent offers: its skills and
                            commands, and its settings (/model, /thinking...)
  - Paste a picture, or drop files on the chat or on Luna -> they go with
                            your next message
  - Keep typing while it works -> it goes when the agent can take it
  - Search in the Conversation list -> every conversation, every agent
  - Pencil (top right)   -> new chat
  - Tray icon (near the clock): roam on/off, bring Luna back,
    start with Windows, quit.
  - Closing the bubble keeps Luna running. Quit from the tray.

  Agents (Pi, Claude Code, Codex, Gemini CLI, OpenCode, Aider, ...): add
  them in the chat under Connect an Agent, then pick one. Agents that speak
  ACP bring their own commands, settings and conversations.

  Click "..." to open the chat that's working, or the most recently viewed
  working chat if there are several. A timed "Reply" opens the chat that
  just replied; point at it for a preview. A reply count opens an unread
  chat list. "Review request" opens the pending approval on hover or click.
  Move away to dismiss it, or answer in the chat. Hovering doesn't approve anything.
  Switching agents returns to that agent's last open chat in the current
  worktree. Start a fresh chat with New Conversation.
  She also greets you, tells you when your agent is done, and gently
  reminds you to stretch now and then (each can be switched off in
  Settings > Chatter). She stays visible over full-screen
  videos and games, but keeps quiet then.

UNINSTALL
  Run Uninstall-Luna.ps1 in Luna's folder. It removes that folder, and her
  Start menu shortcut and start-up entry if they point there.
  (add -RemoveSettings to also delete your settings in %APPDATA%\luna;
  your to-do lists in Documents\Luna are always kept)
