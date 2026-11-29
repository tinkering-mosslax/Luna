PURRCA - a fluffy desktop cat for chatting with Claude Code or Pi
=================================================================

INSTALL
  1. Unzip this folder anywhere (e.g. Downloads\Purrca).
  2. Right-click Install-Purrca.ps1 > "Run with PowerShell".
     (If Windows asks about running scripts, choose "Run once" / "Yes".)
  3. The cat appears near the bottom-right of your screen, and it will
     start automatically every time you sign in to Windows. (Turn that off
     in the tray menu > "Start with Windows", or in Settings.)

  No admin rights needed. It installs to %LOCALAPPDATA%\Programs\Purrca
  and adds a Start menu shortcut.

  If Windows SmartScreen says "Windows protected your PC" the first time
  Purrca starts: click "More info" > "Run anyway". (The app isn't code-signed.)

USE
  - Click the cat        -> open / close the chat
  - Drag the cat         -> carry it somewhere else
  - Chat window top bar  -> pick Project > Worktree > Agent > Conversation
  - Tray icon (near the clock): roam on/off, bring the cat back,
    start with Windows, quit.
  - Closing the chat (x) keeps the cat running. Quit from the tray.

  Bubbles above the cat:  ...  working,   !  reply ready,   ?  needs your OK

UNINSTALL
  Run %LOCALAPPDATA%\Programs\Purrca\Uninstall-Purrca.ps1
  (add -RemoveSettings to also delete your settings)
