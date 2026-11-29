# Desktop Pets and AI Desktop Companions: Interaction, Motion and Small Details (for "Luna")

Research date: 2026-11-29. Comment dates on itch.io are relative ("N days ago") to when the page was captured, so they are approximate. Several sources (VaporLens) are AI-generated review summaries and are marked as secondary.

## What do existing desktop pets and companions do well or badly in interaction and motion?

### Takeaway
The most-loved pets mix a small set of physical, readable behaviours (walking, sitting on windows or the taskbar, chasing the cursor, sleeping) with low system cost and quick, obvious off-switches. The most criticised ones either take control from the user (Desktop Goose stealing the cursor, Shimeji multiplying) or cost a lot of money and resources (Desktop Mate's DLC and GPU use). oneko's source gives a concrete timing model to copy.

### Cited Findings

**oneko.js (a modern JS port of the classic Neko) has exact motion and idle constants**
- It moves at 10 px per frame and its loop runs every 100 ms (10 fps). The loop stops if the element leaves the DOM. — [oneko.js source](https://raw.githubusercontent.com/adryd325/oneko.js/main/oneko.js)
- It stops chasing when the cursor is within 48 px, so it never sits under the pointer. — [oneko.js source](https://raw.githubusercontent.com/adryd325/oneko.js/main/oneko.js)
- **"Alert" beat.** When the cat has been idle and the cursor moves away, it shows an `alert` sprite for a frame before it starts running. It caps idleTime at 7 and counts down, so there is a small "notice, then react" delay. — [oneko.js source](https://raw.githubusercontent.com/adryd325/oneko.js/main/oneko.js)
- **Idle trigger.** An idle animation fires only when idleTime > 10 ticks, with a 1/200 chance per tick (about 20 s on average, per the code comment). The pool is `sleeping` and `scratchSelf`, plus a wall-scratch variant (`scratchWallW/N/E/S`) when the cat is within 32 px of a screen edge. — [oneko.js source](https://raw.githubusercontent.com/adryd325/oneko.js/main/oneko.js)
- **Sleep sequence.** It shows `tired` for 8 frames (about 0.8 s), then `sleeping` alternating every 4 ticks, and resets after about 192 frames (about 19 s). Scratch animations last 10 ticks (about 1 s). — [oneko.js source](https://raw.githubusercontent.com/adryd325/oneko.js/main/oneko.js)
- It exits completely if `prefers-reduced-motion: reduce` is set. It is an accessibility respect baked into a joke pet. — [oneko.js source](https://raw.githubusercontent.com/adryd325/oneko.js/main/oneko.js)
- Forks add petting and moving the cat with the scroll wheel. It is distributed as a userscript, a Vencord plugin and a Spicetify extension. — [oneko.js README](https://github.com/adryd325/oneko.js)

**Desktop Goose (Sam Chiet / samperson; Windows v0.31, Mac v0.22; Autumn update Oct 7 2022)**
- It steals your mouse, tracks mud across the screen, leaves notes in "Goose Notepad" windows, drags memes and GIFs onto the desktop (the user can add their own to an assets folder), and attacks if poked. — [itch.io page](https://samperson.itch.io/desktop-goose)
- It has a modding API (v0.3). The Autumn mod adds leaf piles. A devlog was titled "HE CAN BE IN YOUR WALLS NOW!" (Sep 23 2022). — [itch.io page](https://samperson.itch.io/desktop-goose)
- **Aggression is configurable.** Users edit a text config `config.goos` in Notepad, and there are toggles to silence audio. — [itch.io page](https://samperson.itch.io/desktop-goose)
- **Escape hatch.** Users say you hold Esc to close it, or run "Close_Goose". — [itch.io comments](https://samperson.itch.io/desktop-goose)
- Left running unattended, memes and notes pile up. One user reported endless memes and lag after an overnight run. — [search summary of reviews, GamesRadar/LaptopMag/PC Gamer coverage](https://pcgamer.com/the-horrible-goose-can-now-live-on-your-desktop-and-steal-your-cursor)
- Windows security flagged it for potential viruses, so it should be downloaded only from the official source. — [Kotaku](https://kotaku.com/untitled-goose-fan-game-unleashes-havoc-on-your-desktop-1841351806)

**Shimeji / Shimeji-ee**
- Shimeji are "little desktop companions that run around your computer screen". The Kilkakon build requires Java and runs only on Windows. — [Kilkakon Shimeji](https://kilkakon.com/shimeji/)
- **Behaviour engine.** Behaviour comes from two XML files: an actions file, and a behaviours file whose entries (e.g. `ClimbAlongCeiling`) have a `frequency` weight and a `condition` such as being on the ceiling. Java code interprets the XML. — [DeviantArt comment thread](https://comments.deviantart.com/1/187115885/4208186499); [guide on multiplying](https://art.cleberg.net/post/strawberrysunday12/Shimeji-One-How-to-stop-them-from-multiplying-629838334)
- **Multiplication.** Splitting and pulling up more mascots is gated by `mascot.totalCount` conditions. Users stop it by setting the frequency to 0. You can still split by right-clicking and choosing "split into two" or "pull up shimeji". Settings let you choose which windows they may climb. — [guide](https://art.cleberg.net/post/strawberrysunday12/Shimeji-One-How-to-stop-them-from-multiplying-629838334)

**VS Code Pets (vscode-pets, Anthony Shaw)**
- A pet appears in the editor via the "Start pet coding session" command. Pets include "a small, bored cat, an enthusiastic dog, a feisty snake, a rubber duck, or Clippy", plus a fox, horse, turtle, frog, panda and skeleton. You can "throw a ball and play with the pets". Themes include winter, forest and castle. — [GitHub README](https://github.com/tonybaloney/vscode-pets)
- Personality is conveyed through a one-word temperament per pet ("bored", "enthusiastic", "feisty"). — [GitHub README](https://github.com/tonybaloney/vscode-pets)

**Bongo Cat (Steam, released 5 March 2025, free, by Marcel Zurawka et al.)**
- A cat in a hat sits on the Windows taskbar and smacks it like a bongo drum when you type. — [PC Gamer headline](https://www.pcgamer.com/games/life-sim/one-of-the-biggest-games-on-steam-right-now-is-bongo-cat-a-cat-with-a-hat-who-smacks-your-windows-taskbar-like-a-bongo-drum-when-you-type)
- It is rated "Overwhelmingly Positive" from about 101,800 reviews. — [Steam via search](https://store.steampowered.com/app/3419430/Bongo_Cat/)
- **Praise.** It is called an unassuming idle clicker with minimal impact on system resources that rewards passive play. **Complaints.** It is repetitive, you can't wear multiple hats at once, and rare cosmetics are hard to get. — [VaporLens summary (secondary)](https://vaporlens.app/app/3419430/bongo_cat)
- The Emoji Update (1 Oct 2025) added 100 collectibles to the drop pool. Players objected that this diluted rare drops, and within about 24 h the developer apologised and split it into two chests (skins/hats vs emojis). The fix was scheduled for Monday to avoid a rushed weekend change. — [GameGrin](https://www.gamegrin.com/news/bongo-cat-developer-changes-controversial-update-after-player-feedback-promptly/)
- The developer is praised for responding directly in Discord and on Steam. — [Gamepressure](https://www.gamepressure.com/newsroom/bongo-cat-a-cozy-companion-with-a-developer-who-truly-listens/z37ab9)

**Desktop Mate (Steam, released 7 Jan 2025, free base app with paid DLC)**
- "Drag a character onto a window, and they'll sit right on top of it." Characters also jump between windows, chase and play with the cursor, react to clicks and head pats with voice lines, and tuck away at the screen edge when not in use. It has a built-in alarm that the character announces. — [Steam store](https://store.steampowered.com/app/3301060/Desktop_Mate/)
- There are 48 DLC characters at $7.49 to $14.99, or $674.54 for all of them. Multi-character display is beta-only. Some pairs (Rin/Len) trigger special actions. — [Steam store](https://store.steampowered.com/app/3301060/Desktop_Mate/)
- It is rated Mixed (61% of 5,422 English reviews), with recent reviews Mostly Positive (75% of 113). — [Steam store](https://store.steampowered.com/app/3301060/Desktop_Mate/)
- Common complaints are high resource use (GPU memory, high FPS), DLC pricing, a shift from mod support to paid DLC, and no Linux or Steam Deck support. Some also say it runs fine on low-spec PCs. — [VaporLens (secondary)](https://vaporlens.app/app/3301060/desktop_mate)

**Mate Engine (open source, a free Desktop Mate alternative)**
- Features include window sitting and taskbar sitting, a dragging animation (the avatar "floats gently" while moved), idle loops, "Dance to Music" (experimental, reacting to Spotify or Firefox audio), touch regions with head and face reactions, and AI chat. — [GitHub README](https://github.com/shinyflvre/Mate-Engine)
- Right-click the avatar or press `M` to open settings, which include an FPS limit, an always-on-top toggle, chibi mode, big-screen mode and a debug menu. — [GitHub README](https://github.com/shinyflvre/Mate-Engine)
- Performance: CPU and RAM are rated "Very Good" and GPU "Good". RAM depends on texture size; the example model uses about 200 MB. The Japanese roadmap lists window and taskbar sitting as "under consideration", which contradicts the English table. — [GitHub README](https://github.com/shinyflvre/Mate-Engine)
- It topped Steam charts as free software that is "not a game". — [Notebookcheck](https://www.notebookcheck.net/This-free-software-tops-the-Steam-charts-but-it-s-not-a-game.945113.0.html)

**VPet-Simulator (Steam, free, open source)**
- It is rated Overwhelmingly Positive and has 200+ animations and feeding interactions. Its code is on GitHub and moddable. — [Steam](https://store.steampowered.com/app/1920960/VPet_Simulator/); [GG.deals](https://gg.deals/game/vpet-simulator/)
- **Complaint.** It is disruptive during gameplay and other tasks, and users recommend putting it on a second monitor. Dot Esports called it "terribly annoying and fulfilling at the same time". — [VaporLens (secondary)](https://vaporlens.app/app/1920960/v_pet_simulator); [Dot Esports](https://dotesports.com/general/news/an-anime-girl-is-taking-over-pcs-everywhere)

**Felix Rieseberg's Clippy (2025)**
- It runs local GGUF models via llama.cpp (`node-llama-cpp`, which auto-picks Metal, CUDA or Vulkan) and offers one-click Gemma 3, Llama 3.2, Phi-4 and Qwen3. The only network call is an update check, and it can be disabled. — [GitHub](https://github.com/felixrieseberg/clippy)
- It is a "simple, familiar, and classic" chat window with Windows 98 styling by Jordan Scales. Per-frame lengths were extracted from the original Kevan Atteberry spritesheet, so timing matches the original animation. It is framed as "software art" and a reference implementation for `@electron/llm`, not "the best chatbot". — [GitHub](https://github.com/felixrieseberg/clippy)

**AI coding-agent pets (2025-2026), the closest analogues to Luna**
- **Clawd on Desk** (pixel crab, AGPL-3.0, Mac/Win/Linux). Its states map to agent events: thinking (reading the codebase), working/typing (edit and shell tools), juggling (parallel sub-agents), permission (needs approval), celebrating (done) and sleeping (user away). A permission bubble lets you allow or deny without returning to the terminal. Themes are a `theme.json` plus one GIF, APNG or WebP per state (thinking, working, error, happy, notification, sleeping, waking). It auto-registers Claude Code and Codex hooks on first launch, and doesn't react to browser chat. — [Scale Us article, Oct 9 2026](https://scaleus.in/blogs/clawd-on-desk-desktop-pet-ai-coding-agents)
- **AgentPet / "Noodle" (hsanjebri; cat; Win10+, macOS, Linux)**:
  - **States:** sleeping with tail wrapped (agent idle), tail holding a coffee mug (working), meowing and hopping toward you (needs approval), tail drawing a heart (done), sweating while holding a coin at 50, 80 and 95% session usage, lying flat crying (error), and a puffed "hiss" for risky actions such as `.env` edits, `rm -rf`, force pushes, deleted tests or 25+ file changes. — [GitHub](https://github.com/hsanjebri/agentpet)
  - **Rarity and growth:** about 1 in 50 tasks triggers a rare moment (golden rainbow, sleeping on the keyboard). It grows from kitten to cat to senior, unlocks accessories, and gives a fish per finished task. Click and hold makes it purr. — [GitHub](https://github.com/hsanjebri/agentpet)
  - **Approval:** an Approve / Deny bubble with an "Answer in terminal" handback. If unanswered after 2 minutes, it falls back to the normal terminal prompt. — [GitHub](https://github.com/hsanjebri/agentpet)
  - **Hover and click:** hover shows a status line (project, current file, tool count, elapsed time). A click jumps to the terminal or IDE running the agent. — [GitHub](https://github.com/hsanjebri/agentpet)
  - **Roaming:** idle wandering along the bottom of the screen, and it walks over and sits on a blocked window as a distraction guard. — [GitHub](https://github.com/hsanjebri/agentpet)
  - **Settings:** right-click the pet or the tray icon. Every feature can be toggled live. Focus mode shows it only when needed. Auto-hide on Windows covers fullscreen apps, meetings and Do Not Disturb. An optional phone ping via ntfy fires when Claude has waited several minutes or a long task finishes. — [GitHub](https://github.com/hsanjebri/agentpet)
- **Other projects:**
  - KClat (cat; alerts for permission, input or task finished; hooks installed from settings). — [GitHub](https://github.com/Meow-Knight/KClat)
  - Vibe Cat (macOS; sits on the Dock; speech-bubble reminders when you need to step in). — [GitHub](https://github.com/gogoswift/vibe-cat)
  - Clawed Code (one cat per Claude Code session, always-on-top). — [site](https://www.clawedcode.ai/)
  - ntd4996/agentpet (tokens as food, levelling, leaderboard). — [GitHub](https://github.com/ntd4996/agentpet)
  - CodeMon ($3, Windows; alerts on input, finish or error). — [site](https://www.codemon.pro/)
  - cat-companion (pixel cat in the Claude desktop Code tab whose pose reflects context-window fullness). — [GitHub](https://github.com/mightymauls/cat-companion)
  - AgentCat and xiangking/agent-pet (Codex-compatible sprite sheets, WebSocket-driven animations). — [AgentCat](https://github.com/LRainner/AgentCat); [agent-pet](https://github.com/xiangking/agent-pet)

### Inferences
- oneko's constants are a good baseline for Luna's "feel":
  - a 10 fps sprite tick, which reads as pixel-art charm, not jank
  - a stop radius around the cursor (about 48 px), so the cat never covers the click target
  - a 1-frame "alert" beat before reacting
  - idle variety that is randomised (roughly 1 in 20 s) and context-aware (wall-scratch only near edges)
  - a tired-to-sleep transition, not an instant sleep
- Window and taskbar sitting is now a table-stakes feature (Desktop Mate, Mate Engine, Bongo Cat's taskbar perch, Vibe Cat's Dock). Users treat the taskbar edge as the pet's natural "home".
- Agent pets converge on a shared state vocabulary: idle/sleep, thinking, working, needs-you, done, error. The best ones add:
  - risk-aware states (a "hiss" for destructive commands)
  - budget states (sweating at usage thresholds)
  - rare variants (about 1 in 50) to keep it surprising
  - click-to-jump-to-terminal
  - an approval bubble with a timeout fallback to the terminal
- Desktop Goose shows the line between charming and hostile: harmless mess (mud, memes) is loved, but taking the cursor during real work is the top complaint.

### Gaps
- I couldn't retrieve the vscode-pets docs (the usage page returned 404). Click, hello and ball mechanics are not verified beyond the README.
- I found no primary Shimeji-ee docs on exact climb, fall and throw-window physics. Only community posts describe the XML structure.
- I didn't retrieve the Bongo Cat article body or chest timing (the PC Gamer page body didn't load).

## How do they surface text, speech and notifications, and how do they decide when to interrupt?

### Takeaway
Text near the character is short and usually tied to an event the user caused or needs to act on. Examples are an alarm (Desktop Mate), an approval bubble (Clawd, AgentPet), a hover status line (AgentPet) and notes as a joke (Goose). Good agent pets escalate in steps, from animation to a bubble to a phone ping after minutes of waiting, and hide during fullscreen, meetings and Do Not Disturb.

### Cited Findings
- Desktop Mate speaks voice lines on click or head pat, and announces alarms. Otherwise it "tucks away at the edge of the screen" when not in use. — [Steam](https://store.steampowered.com/app/3301060/Desktop_Mate/)
- **AgentPet's ladder of escalation:**
  - It first animates (hops toward you and meows) with an Approve / Deny bubble.
  - After 2 minutes without an answer, it defers to the terminal.
  - An optional phone ping fires only when Claude has waited "several minutes" or a long task finishes.
  - Hover-only status text keeps the details out of view until asked for.
  - A risky action shows a hiss plus an explanation.
  - Focus mode shows it only when needed, and auto-hide covers fullscreen, meetings and Do Not Disturb. — [GitHub](https://github.com/hsanjebri/agentpet)
- Clawd on Desk uses a permission bubble so "long-running jobs don't stall", and a celebrate animation signals you can return. — [Scale Us](https://scaleus.in/blogs/clawd-on-desk-desktop-pet-ai-coding-agents)
- Vibe Cat pops speech-bubble reminders only "when you need to step in". — [GitHub](https://github.com/gogoswift/vibe-cat)
- Desktop Goose surfaces text by dragging Notepad windows onto the screen, and the text can be customised. Users asked for an option to stop it dragging in new windows. — [itch.io](https://samperson.itch.io/desktop-goose)
- Felix Rieseberg's Clippy confines text to a classic chat window rather than unsolicited pop-ups. — [GitHub](https://github.com/felixrieseberg/clippy)

### Inferences
- For Luna, a three-tier model is well supported by prior art:
  1. Ambient animation only (thinking, working).
  2. An attention pose plus a short bubble near the cat for needs-you or errors, with action buttons.
  3. An OS toast or phone ping only after a wait threshold (minutes).
- Always provide a path back to the canonical surface: "Answer in terminal" or click to focus the IDE.
- Suppress everything below urgent when a fullscreen app, meeting or Do Not Disturb (Windows Focus Assist) is active, as AgentPet does.

### Gaps
- I found no published research or creator write-ups on exact bubble durations or typography for pixel pets. Clawd and AgentPet don't state bubble timeouts other than AgentPet's 2-minute fallback.

## What does the Clippy / Microsoft Agent / BonziBuddy era teach about "the Clippy problem", and what do modern products do differently?

### Takeaway
Clippy came from sound Bayesian research (Lumiere), but it shipped as an always-present, animated social character. It interrupted with poorly adapted advice and celebrated trivial actions. Modern companions invert this: they are opt-in, quiet by default, speak only for events the user cares about, and are easy to silence or hide.

### Cited Findings
- **Origins.** The Office Assistant grew out of Microsoft Research's Lumiere project (started 1993), which aimed at "Bayesian models for reasoning about the time-varying goals of computer users", including persistent profiles of user expertise. Lumiere prototypes were the basis of the Office '97 assistant. — [Microsoft Research](https://www.microsoft.com/en-us/research/?p=321350); [Wikipedia](https://en.wikipedia.org/wiki/Office_Assistant)
- **Classic trigger.** Typing an address followed by "Dear" brought up "It looks like you're writing a letter. Would you like help?" — [Wikipedia](https://en.wikipedia.org/wiki/Office_Assistant)
- **Alan Cooper's critique.** Clippy was based on a misreading of Nass and Reeves's research on computers as social actors. Microsoft concluded a human-like face would help, but it became an annoying distraction. — [Wikipedia](https://en.wikipedia.org/wiki/Office_Assistant)
- **The core complaints.** Critics said it interrupted users and gave poorly adapted advice. It was criticised even inside Microsoft (its codename was "TFC"). Smithsonian called it one of the worst software design blunders, and Time put it on its 50 worst inventions list (2010). — [Wikipedia](https://en.wikipedia.org/wiki/Office_Assistant)
- **Celebrating trivia.** Most characters did a little dance when the user saved a file, which was distracting and annoying over time. Pop-ups suspended the user's operations. — [Wikipedia (Clippy) via search](https://en.wikipedia.org/wiki/Office_Assistant)
- **Timeline.**
  - Off by default in Office XP (2001), with marketing built around that change (officeclippy.com cartoons of an "unemployed" Clippy, and Gilbert Gottfried voicing it at the May 31 2001 launch).
  - Office 2003 was the last version with it, and Office 2007 removed it.
  - Teams stickers were pulled within three days in 2019 and returned on 1 Nov 2021.
  - The Windows 11 paperclip emoji became Clippy in November 2021.
  - In August 2025, Louis Rossmann urged Clippy profile pictures as a protest against AI data harvesting. — [Wikipedia](https://en.wikipedia.org/wiki/Office_Assistant)
- Clippy's technology lineage runs from Microsoft Bob to Microsoft Agent (Office 2000 switched to the Agent .acs format). — [Wikipedia](https://en.wikipedia.org/wiki/Office_Assistant)
- **Modern revival.** Felix Rieseberg's Clippy keeps the character but removes unsolicited interruptions. It is a user-initiated chat, runs locally and is private. — [GitHub](https://github.com/felixrieseberg/clippy)

### Inferences
- The Clippy problem comes down to four things:
  1. Interrupting work.
  2. Low-confidence guesses about intent, presented as help.
  3. Motion and celebration on events the user didn't care about (saving a file).
  4. Being hard to dismiss.
- Agent pets avoid this because their triggers are ground truth, not guesses (the agent really is waiting for permission). Luna should keep unprompted speech limited to real agent events and never comment on what the user is doing.
- Celebrations should scale with the event. A short animation fits a finished long task; nothing fits routine saves or tool calls.

### Gaps
- I couldn't retrieve primary sources on how the shipped Assistant diverged from Lumiere (e.g. claims that it dropped the persistent user model and confidence thresholds), or on Luke Swartz's "Why People Hate the Paperclip" findings. These are cited on Wikipedia but not summarised.
- I found no sources on BonziBuddy in this pass. Its spyware and adware reputation is widely known but unsourced here.

## What do users complain about most?

### Takeaway
The recurring complaints are:
- the pet taking control of input (cursor theft)
- disappearing or misbehaving across multiple monitors
- runaway spawning that floods the PC
- getting in the way during games and focus work
- resource use and FPS on 3D companions
- feeling creepy (screen-watching)
- monetisation that dilutes rewards or paywalls characters

### Cited Findings
- **Cursor theft at the worst moments.** "How do I fix a computer when a goose tries to steal my mouse cursor whenever I try to change someone's password?" Users asked for a config option to stop window-dragging and cursor stealing. A Mac user had to use Terminal to stop it holding the pointer. — [itch.io comments](https://samperson.itch.io/desktop-goose)
- **Multi-monitor problems.** "It becomes invisible when it goes to a different monitor pls fix it", and "the goose is limited to only one monitor". Coverage notes the goose can vanish on a second screen while still grabbing the cursor. — [itch.io comments](https://samperson.itch.io/desktop-goose)
- **Runaway instances.** "If you open too many autumn mod geese (3 for me) you cant use your computer without restarting." Memes and lag pile up overnight. — [itch.io comments](https://samperson.itch.io/desktop-goose)
- **Creepiness.** "Is it supposed to see my screen? it is kinda creepy." — [itch.io comments](https://samperson.itch.io/desktop-goose)
- **Shimeji multiplication.** Users must edit XML frequencies to 0 to stop it. — [guide](https://art.cleberg.net/post/strawberrysunday12/Shimeji-One-How-to-stop-them-from-multiplying-629838334)
- **Disruption during games and tasks.** VPet users recommend a second monitor. — [VaporLens (secondary)](https://vaporlens.app/app/1920960/v_pet_simulator)
- **Resources.** Desktop Mate has high GPU memory use and high FPS. Mate Engine exposes an FPS limit and documents texture RAM because of this. — [VaporLens (secondary)](https://vaporlens.app/app/3301060/desktop_mate); [Mate Engine README](https://github.com/shinyflvre/Mate-Engine)
- **Praise on the other side.** Bongo Cat's "minimal impact on system resources" and passive, background-friendly design. — [VaporLens (secondary)](https://vaporlens.app/app/3419430/bongo_cat)
- **Monetisation and reward dilution.** Bongo Cat's emoji pool backlash (Oct 2025). Desktop Mate's $674 DLC total and its move away from mods. — [GameGrin](https://www.gamegrin.com/news/bongo-cat-developer-changes-controversial-update-after-player-feedback-promptly/); [Steam](https://store.steampowered.com/app/3301060/Desktop_Mate/)
- **Trust and security.** Antivirus flagged Desktop Goose. — [Kotaku](https://kotaku.com/untitled-goose-fan-game-unleashes-havoc-on-your-desktop-1841351806)

### Inferences
Luna's non-negotiables:
- never capture or move the cursor
- make the sprite window click-through except for the opaque cat pixels
- support multiple monitors and DPI scaling correctly
- run a single instance with a capped count of sub-entities
- give a visible "hide for N minutes" and a hotkey off-switch
- auto-hide during fullscreen and Do Not Disturb
- limit the frame rate (pixel art at about 10 fps sprite cadence fits)
- be explicit about what the cat can and cannot see on screen

### Gaps
- I didn't retrieve Reddit threads or GitHub issue trackers (e.g. Shimeji-ee or vscode-pets issues on click-blocking or CPU) in this pass.
- I found no concrete CPU or RAM measurements for Shimeji (Java) or Desktop Goose.
- I found no primary sources on Windows-specific click-through techniques (WS_EX_TRANSPARENT / per-pixel hit testing) as used by these apps.
