# Luna changelog

## 0.2.2

- On Windows, Luna can build its own registered update worktrees even when Chat is closed. **Automatic builds** is off until you approve a Luna workspace. Builds wait during full-screen use and never install or publish a preview.

- Chat and widget bubbles open and close smoothly, even when you close them mid-opening. The little triangle stays attached, and Luna still respects Windows Reduced Motion.
- Chat is ready to type in as soon as it opens. **Reply** and the working dots dismiss open menus without losing your draft. The scrollbar is easier to see and drag in Light and Dark themes.
- If you confirm a Website widget deletion while the Library is removing another widget, Luna waits and then checks that you're still confirming the same shortcut before removing it.

## 0.2.1

**Before you update:** YouTube Music is no longer built in. Your Music bubble stays, but it needs the separate [YouTube Music widget](https://github.com/tinkering-mosslax/Luna-widgets#youtube-music): download it, open **+ → Widget Library** and choose **Allow and install**. To-do lists, other widgets, settings and conversations stay as they are.

- **Make widgets by chatting.** The dotted **+** beside Luna opens **New Widget**: describe what you want to Pi or Claude Code, try it in a preview with made-up data, and add it when it's right. **Customize** does the same for a widget you have. Nothing changes until you choose **Keep Changes**, and saved data is left alone.
- **Widget Library** (under **+**) installs, updates, archives and restores widgets. Right-click a bubble for its settings, **Archive** or **Delete**. If Luna can't save a deletion, the widget stays.
- **Every place has its own chats.** Main Chat, New Widget and each widget keep separate chats, unsent words and attachments. **Reply** and the working dots open the exact chat.
- **Ctrl+F** searches the whole open conversation. Chat shows the model and how much context is used, when the agent reports them.
- **Agents live in Chat.** Add, choose and disconnect them under **Connect an Agent** instead of in Settings.
- **Smoother Luna.** The dots, **Reply**, **Review request** and messages grow out of Luna and sink back into her, and keep clear of open panels and of her bubbles. **Working** breathes smoothly.
- **Lighter Luna.** Pages you aren't looking at rest, and wake before you see them. On a test PC with three widgets, idle memory fell from about 450 MB to 185 MB.
- **Ctrl+Alt+L** (or drawing a circle with the pointer, if you turn it on) brings Luna to your pointer. It no longer opens Chat. The shortcut can be changed in **Settings → Luna**.
- When a game takes exclusive full screen, Luna hops to another monitor if there is one.
- Widgets can keep a short message over Luna's head, such as To-do's **Due** (To-do v16).
- On Windows, agents can't directly change Luna's settings, installed widgets or widget packages in your projects. This is a guard, not a full sandbox: see the [limits](docs/architecture.md#what-agents-can-change).

## 0.1.14

- On a widget's Settings card, **Allow** (a site waiting for your OK) and **Clear** (its last error) are now buttons at the end of their line, in the same place, with **Allow** highlighted. They were easy-to-miss underlined words.

## 0.1.13

- Conversations resumed from a compaction summary are titled by what you said, not by the summary text. One naming rule now serves Pi, Claude Code and agents you add.
- New conversations get a short 3–6 word title within a few seconds of the first message, for every agent that keeps conversations. The agent you chat with writes it on its current default model (or the one you chose), with Claude Code or Pi as a fallback if it can't. A name you give always wins; if no title can be made, your first message is shown.
- Luna keeps these titles in its own settings folder (`%APPDATA%\luna\titles.json`), never in an agent's own history. Deleting a conversation in Luna also deletes its title.
- For an agent you added, a title it reports that is not just your first words counts as a name you gave and is shown; otherwise Luna's short title is.

## 0.1.12

- **Review request** opens a separate approval with hover or click, without changing your selected chat. It closes when you move away or open the requesting chat, where the request remains available inline.
- Review request matches the saved Chat width, and approval choices sit on the right. Luna stays quiet until the request is handled and the review is closed.
- Waiting for permission or answering a request no longer creates a false **Reply**. A completed turn with assistant text still notifies you when unseen, and existing unread replies are preserved.
- **Open chats** keeps resolved conversation titles across projects, worktrees and agent switches.

## 0.1.11

- Luna uses WebView2 software rendering on Windows to avoid first-opening stalls seen on the hardware-accelerated path. This changes Luna only, not the system graphics settings.
- On Windows with mixed display scaling, Luna adjusts the hidden startup window to its monitor before the first opening.
- The bubble entrance no longer stretches into slow motion when WebView2 drops frames. The glass grows separately from the unscaled content.
- A fresh Chat bubble can open before Luna finishes finding projects and agents. It shows progress in the picker without delaying the entrance.

## 0.1.10

- Widgets can ask to refresh in the background while Luna is running, even with their bubble closed. Downloading a widget does not start it. Background work starts only after approval and stops if you remove the bubble or revoke access.
- When a widget update asks for a new site, its Settings card shows the request without needing to reopen it. Updating does not approve new sites.

## 0.1.9

- Clicking inside a widget while it opens no longer dismisses it. Rapidly reopening a panel keeps its position and click handling consistent.
- Reply, working-dots, and approval requests from superseded panel showings no longer switch the selected chat. Late project lookups no longer select an old worktree.
- Settings changes are applied only after the primary save succeeds, so a rejected save also leaves widget preferences intact.
- Only checklist saves trigger an immediate reminder scan. Periodic scans are unchanged.

## 0.1.8

- **YouTube Music's timer follows playback.** It holds while buffering, respects playback
  speed, and follows small seeks. When a song changes, the player waits for its own
  timing instead of showing the previous song's numbers.
- **The first bubble opens sooner.** Settings and widgets no longer wait for Chat's
  startup scans, and Chat checks the saved worktree while projects are being discovered.
  The first entrance waits until the window is visible. If Windows misses frames,
  the bubble resumes its entrance instead of jumping straight to fully open, including
  when reopened after sitting idle. The entrance takes 0.7 seconds at its normal pace.
- **No duplicate working dots.** Luna doesn't show desktop dots for the conversation
  already on screen, even when it loses keyboard focus.
- **Opening a website's full page lets its bubble finish closing first.**
- **Bubbles open in the right place.** They no longer pop out on Luna's old side, open
  twice on a double click, or disappear because an earlier close arrived late. Settings
  and widgets receive their initial information with the opening when it's ready.
- **Luna's speech bubble stays centred.** Status changes and Chat resizing no longer
  nudge the bubble sideways. Hovering a reply preview still makes room for the pointer.
- **See what a widget can do before adding it.** The gallery lists its abilities, and one
  that contacts websites is added with **Allow and add**. Its Settings card can **Allow**
  new sites or **Revoke internet access**.
- **Widgets can use the internet safely** (`network` in `kind.json`, `luna.fetch`): only
  HTTPS sites they name and you allow, only while open, with no cookies or sign-ins.
- **Widgets can open article links** in your browser (`luna.openLink`).
- **A widget made for a newer Luna** says so in the gallery (`needsLuna`) and can't be added.
- **A widget's last error** shows on its Settings card, with **Clear**.
- **Each widget has one bubble.** Once it has one, its gallery tile is dimmed.
- **Delete** in a download's ⋯ menu removes a widget download you don't want.
- **For widget authors:** private preferences (`luna.preferences`), opening ahead and
  staying ready (`preload`, `luna.keepWarm`, `luna.ready`), animations Luna plays on the
  desktop (`animations/`, `luna.animate`), and notices while closed (`desktopNotices`).
  See the [widget guide](ui/kinds/README.md).
- **Add** and **Update** no longer install a widget download that changed after it was
  shown in Settings. Luna refreshes the downloads and asks you to choose again.
- **Settings can't be lost to a bad save.** Luna saves settings and bubbles' lists whole or
  not at all, keeps the last good settings in `config.backup.json`, and if the settings file
  is ever damaged, puts it aside as `config.damaged-<time>.json`, restores the last good
  copy, and says so once. Settings written by a newer Luna are kept by an older one.
- **Luna comes back if her desktop window breaks.** An error in her window rebuilds it where
  she was, with nothing lost, and she says she's back (at most three times a minute).

## 0.1.7

- Luna stands on her own. **Chat** and **Settings** are her only built-in bubbles and
  can't be removed; the built-in **Orca** bubble and tray item are gone. To keep Orca
  handy, add it as an ordinary **App** bubble.
- **To-do is no longer bundled.** Luna installs and updates no widgets on her own. Copies
  and lists you already have are kept; new installs can [download To-do separately](https://github.com/tinkering-mosslax/Luna-widgets/releases/tag/todo-v15).
- **Widget downloads appear by themselves.** Download a `.lunawidget` file and it's in
  **Settings → Bubbles → +**, marked **New** until you hover it. **Add** installs it and
  moves the download to the Recycle Bin, so one copy remains. A newer download of a widget
  you have shows **Update** in the gallery and above **Remove** on its bubble card. Widget authors pack one with `tools/pack-widget.js`.
- **Delete widget** recycles the installed widget folder and removes its active and
  removed bubbles. Your saved lists and notes stay.
- **Settings → Bubbles** is one grid: active bubbles, then removed ones (dimmed), then
  **+**. **Remove** keeps a bubble as a dimmed tile to **Restore** later; **Delete
  shortcut…** forgets it after a second confirmation, never its app, widget or files.
  Six optional bubbles can be active at once.
- Right-click a bubble for its actions: **Edit widget**, **Customize website…** or
  **Customize app…**, and **Remove**. In **Add a bubble**, a widget's **⋯** offers
  **Edit widget** and **Delete…**.
- Websites open in your browser; **YouTube Music** keeps its player inside Luna. Apps
  launch directly, and Luna won't add an app it can't find.
- **Make your own**, custom website and app bubbles, and **Edit widget** start a new chat
  with an unsent draft for an agent, after you choose a project.
- A widget's file is tied to that widget, not its place in the list, so removing or
  moving another bubble can't redirect it.
- Smoother Settings motion: the details card crossfades between bubbles and closes in
  place, and removed tiles glide to their new place.
- The reply preview over Luna stays where your pointer came in instead of following it.

## 0.1.6

- Center the working dots and ease between status bubbles and reply previews without
  flickering under the pointer. The transition respects Windows' animation setting.
- Click a new-version announcement to open **Settings → Version**. The release page
  still opens only when you choose **Get version …**. Luna waits to announce it if
  she's busy, and a delayed notice click won't override your next panel choice.

## 0.1.5

- Timed **Reply** notices open the conversation that replied. If more than one chat
  is still unread after the notices, the reply count opens a picker. **Needs OK**
  comes first without clearing unread replies or switching chats for you.
- The working dots stay clickable beside Luna’s shortcuts and while another chat is open. They open the most recently viewed chat that is still working, skipping the chat you’re already looking at.
  Switching agents returns to that agent's last viewed open chat in the current
  worktree. **New Conversation** still starts a blank chat.
- Unsent text and attachments stay with their own conversation while Luna is open.
  Only a visible, focused transcript counts as reading its reply.
- Luna's YouTube Music slider remembers the chosen level across tracks and
  restarts and applies it before page volume changes can cause a brief jump.

## [0.1.4](https://github.com/tinkering-mosslax/Luna/releases/tag/v0.1.4) — 2026-12-04

- Removing the current chat from **Open chats** switches to a new conversation, so
  reopening Chat after **Back** or an outside click doesn't bring back the removed chat.
  Its saved history is not deleted.

## [0.1.3](https://github.com/tinkering-mosslax/Luna/releases/tag/v0.1.3) — 2026-12-04

- Open to-dos sort by due time by default. Drag a task's six-dot grip or right-click to
  move it up or down and save a custom order for that tab. Choose **Sort by time** to switch
  back. New timed tasks insert by date and time even in custom tabs, and new untimed
  tasks go last. Times and repeat labels align in shared columns. The held task follows
  the pointer while nearby rows glide around its landing slot, unless reduced motion is
  on. The grip hides immediately when released. A brief **Undo** notice can restore
  the last deleted task without rolling back other edits. Click the grip (or **⋯** when a
  task can't move) to find **Delete** and the other task actions.
- Right-click highlighted text in a chat message to copy just that selection. Without a
  selection, **Copy message** still copies the whole message.
- Secondary text and destructive confirmations are easier to read. Menus and search
  results are solid over the glass, and widget menus open with keyboard focus and a
  short glide rather than scaling. The bubble gallery gives To-do its own checklist icon.

## [0.1.2](https://github.com/tinkering-mosslax/Luna/releases/tag/v0.1.2) — 2026-12-03

- Luna takes out a little laptop and types while any chat's agent works, chat open or
  not, and puts it away when every chat is done. Nothing else (hovering, her menu, a
  reminder) interrupts it.
- A chat you're not looking at shows a "Reply" pill on Luna when it finishes, with a
  teaser of that reply; clicking it opens that chat. Several finished chats queue.
- Unread replies survive a restart: **New reply** in Open chats and the dot on her
  **Chat** bubble. A chat counts as read only once it's actually on screen.
- Right-click a message for **Copy message**; clicking anywhere in the chat lets you type
  straight into the message box.
- The chat opens quickly every time: its window is prepared, hidden, at startup and kept
  ready while Luna runs (it used to be freed when unused, so a later open was slow).
  Every panel uses the same opening motion.
- Clicking Luna while her chat is open keeps it open. Clicking elsewhere closes a panel
  with the same motion as **Back**.
- Quitting always finishes her goodbye; a "Reply" pill can no longer appear over it.
- Choosing **Paste** (or anything) from the message box's right-click menu no longer
  closes the chat.
- **Make your own** bubble asks the agent to follow strict rules in the kinds how-to:
  build in one new folder and change nothing else (other bubbles, the to-do list, Luna's
  kit, settings or code).
- Removed an unused helper in the chat page and fixed the Clippy warnings in tests.
- On a busy machine the closing motion could be cut off halfway, so the bubble just
  vanished; it now hides only once the motion has played to the end.
- `player-size.js`, `carry.js`, `sink.js` and `tidy.js` wait for the motion they measure
  (or time against it) instead of a fixed delay, so they pass on a busy machine too.

**Release checks:** From the release commit in a clean worktree, 110 Rust tests passed (8
opt-in checks skipped), Clippy was clean for the Windows and Linux builds, and all 29
browser tests passed. The Windows zip was extracted and checked for the expected files
and executable version, and its SHA-256 matched the uploaded asset. In Windows test
builds the laptop, "Reply" pills, the unread dot after a restart, quitting, the closing
motion after a click elsewhere, and Paste keeping the chat open were confirmed. The
isolated installer harness was not run.

## [0.1.1](https://github.com/tinkering-mosslax/Luna/releases/tag/v0.1.1) — 2026-12-03

- Keep multiple conversations running in one Chat bubble. Each chat owns its queue,
  transcript, status, approvals and questions. Send and Stop act on the intended chat.
- Keep **Open chats** visible in the picker. Opening a saved conversation or sending
  the first message in a new one lists it; blank chats aren't listed. Reopenable
  entries survive restart, and the startup conversation is listed immediately.
  Removing an entry doesn't stop its reply or delete its history.
- Close the picker and switch directly into a conversation selected from the dropdown
  or search results. Combine local projects into one list, with a remove action that
  hides a project without deleting data. Stop importing Orca's projects; keep the
  explicit handoff to Orca.
- Fix the first **Chat** click from Luna's hover menu by creating the Chat window on
  demand. Reuse a window that has been tucked away.
- Remove the obsolete Orca project database reader and SQLite dependency. Keep
  test-only agent helpers out of the release binary.
- Add chat, persistence, project and launch regression coverage. Make the browser
  runner check the process exit and final result, account for frame timing in the
  resize test, and use 1× scaling for headless to-do iframe pointer tests.

**Release checks:** The clean Windows release candidate source passed 101 Rust tests
(8 opt-in checks skipped) and all 29 browser tests. The Windows zip was extracted and
checked for the expected files and executable version; its SHA-256 matched the
uploaded asset. The first Chat click and startup entry were checked in the Windows
test app. A local update to 0.1.1 was confirmed by checking the running executable
and Windows sign-in task target; the isolated installer harness was not run.

See [Architecture](docs/architecture.md) for implementation details and
[Releasing](docs/releasing.md) for the update process.
