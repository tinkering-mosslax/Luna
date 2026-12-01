# Ambient / Anchored AI Chat Surfaces: interaction design, motion and small details (for a desktop-pet-cat agent UI)

Research date: 2026-11-29. Sources are mostly 2024-2026. Every claim carries a link. Anything I could not source is under Gaps.

> **Most relevant finding:** OpenAI shipped almost exactly this concept in the 2026 ChatGPT desktop app, as "Pets". An animated pet floats above other windows and works as the Quick Chat and agent-status surface. It has four states (Running, Needs input, Ready, Blocked), an activity tray and Option+Space. Users complain about one specific thing: the overlay cannot be fully dismissed. Details are in Q1 and Q4.

---

## Q1. What exactly happens visually and interaction-wise in each product?

### Takeaway
Every surface follows the same pattern. A global shortcut summons a compact, always-on-top input near a fixed anchor (the notch, the island, the taskbar, or a pet). The answer streams in that small surface, and one keystroke or button hands it off to the full app. OpenAI's 2026 "Pets" is the closest prior art for a cat-as-interface: the pet is the anchor, the Quick Chat entry point and the multi-task status indicator.

### Cited Findings

**ChatGPT desktop: Chat Bar / Companion Window (2024-2025) and Pets + Quick Chat (2026)**
- Release notes (dated Aug 6, 2024) describe the companion window as side-by-side access that stays in front of other windows, opened with Option+Space. Users can place the window and reassign its shortcut. — [OpenAI desktop release notes](https://help.openai.com/en/articles/9703738-chatgpt-for-desktop)
- Chat Bar: the default shortcut is ⌥+Space, and it can also be opened from the menu-bar item "Open Chat Bar". "You can click and drag the Chat Bar window anywhere on the desktop." The prompt is submitted with Return. A "+" menu offers Upload File / Upload Photo / Take Screenshot. — [OpenAI Help: How to launch the Chat Bar](https://help.openai.com/en/articles/9295241-how-to-launch-the-chat-bar)
- 2026 Pets are "optional animated companions for following work". Choosing one "changes its appearance, not how ChatGPT completes tasks". — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Placement and controls:**
  - The pet floats above other windows on macOS and Windows.
  - Its controls let you start a chat by typing or speaking and follow activity while you work elsewhere.
  - "Mini" mode shows only the chat controls, with no pet.
  - — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Showing, hiding and moving:**
  - Show it with `/pet` or "Show pet". Hide it by right-clicking the pet and choosing Hide, or with `/pet` again.
  - The pet's position and selection persist. Size is adjustable under Settings > Pets > Customize, with a Reset option.
  - Drag the pet or move it with the **arrow keys**. **Escape returns it** (to its place).
  - — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Shortcut:** the default is Option+Space on macOS and Win+Alt+P on Windows. "Pressing it again keeps the controls open and focuses Quick Chat." — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Quick Chat flow:**
  - Pencil icon, then type and press Enter. `@` adds context and `$` picks a skill. A voice icon lets you speak instead.
  - A **bell icon** follows progress in your threads. Selecting a thread opens it in the main app, and a chevron collapses the list.
  - Chats started from the pet sit outside any project.
  - — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Appshots and Computer Use:**
  - Pressing both ⌘ keys sends an "Appshot" of the current app to the visible pet and starts a new chat.
  - The Computer Use picture-in-picture window can **attach to the pet and follow it**. Sending that window to a hidden pet makes the pet appear.
  - — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Custom pets:** "Create pet" installs a bundled `hatch-pet` skill and opens a chat where you describe the pet. Web sprite sheets must be transparent PNG or WebP, exactly 1536×1872 px, at most 20 MiB. — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Codex CLI terminal pets:**
  - `/pets`, `/pets <name>` and `/pets off` control them.
  - They show the same four states for the session, with no multi-chat tray.
  - They need iTerm2 3.6+ or a terminal with Kitty graphics or Sixel support, and don't work in tmux or Zellij.
  - — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- In the new (2026) Mac app, Quick Chat is tied to the Pets overlay, so Chat and Voice buttons stay on the desktop even in Mini. The old app is now "ChatGPT Classic". — [OpenAI Community, Sep 21, 2026](https://community.openai.com/t/allow-quick-chat-to-completely-hide-when-dismissed/1399635)
- A July 2026 user report says Option+Space began opening Codex rather than a ChatGPT chat after an update. A Sep 2026 report says companion-window settings disappeared and the window opens in inconvenient positions. These are user reports, not official statements. — [OpenAI Community: Companion window for ChatGPT](https://community.openai.com/t/companion-window-should-stay-available-for-chatgpt-not-only-codex/1386295); [OpenAI Community: restore companion window settings](https://community.openai.com/t/please-restore-the-missing-companion-window-settings-on-macos/1387341)

**Claude desktop: Quick Entry (macOS)**
- **Opening:** double-tap Option from any app, type in the box that appears, and send.
  - The shortcut can be double-tap Option (the default), Option+Space or a custom shortcut, set under Settings > General.
  - Claude Desktop must be running, but it can run in the background. Quick Entry is macOS only.
  - — [Claude Help Center: Quick Entry](https://support.claude.com/en/articles/12626668-use-quick-entry-with-claude-desktop-on-mac)
- **Context capture:** after opening, you can drag to screenshot an area, or click a window to attach its contents. — [Claude Help Center](https://support.claude.com/en/articles/12626668-use-quick-entry-with-claude-desktop-on-mac)
- A third-party guide says Claude replies in a compact window that stays on top as you switch apps. This is secondary and unverified against official docs. — [ai.zenken guide](https://ai.zenken.co.jp/en/post/claude-desktop-guide/)

**Raycast: Quick AI and AI Chat**
- **Quick AI triggers:** from Root Search, type a question and press **Tab**, and "Raycast hands your text to Quick AI and submits it". It can also be set as the fallback command, so unmatched text goes to AI on ↵. — [Raycast Manual: Quick AI](https://manual.raycast.com/ai/quick-ai)
- **Answers:** "Quick AI streams the answer back in the same window", meaning the launcher becomes the answer surface. Code blocks get a copy button. — [Raycast Manual: Quick AI](https://manual.raycast.com/ai/quick-ai)
- **Defaults and shortcuts:**
  - ↵ on a response **pastes it into the previously focused app** by default. Copy is an alternative.
  - ⌘K opens actions. ⌘J moves the conversation to full AI Chat with its history, model and attachments.
  - ⌘R regenerates and ⇧⌘R regenerates with another model. ⌘N starts a new chat. ⌘[ and ⌘] cycle recent chats.
  - ⌃M toggles dictation, and Esc cancels it.
  - — [Raycast Manual: Quick AI](https://manual.raycast.com/ai/quick-ai)
- AI Chat lives in its own resizable, floating window that is always on top by default (2023 changelog). A later release fixed a bug where it lost Always on Top when opened from a notification. — [Raycast changelog 1.50](https://raycast.com/changelog/1-50-0); [Raycast AI Chat manual](https://manual.raycast.com/ai/ai-chat)
- Screen context: an "Add Context" menu left of the composer offers focused window, selected text, an area or the entire screen (2026). — [9to5Mac, Aug 12, 2026](https://9to5mac.com/2026/08/12/raycast-adds-a-new-way-to-ask-ai-about-whatever-is-on-your-screen/); [Raycast Manual: Screen Awareness](https://manual.raycast.com/ai/screen-awareness)

**Microsoft Copilot on Windows**
- **Quick view:** a compact floating window opened with **Alt+Space** or the tray icon. It floats above the taskbar, on top of other apps, until closed with X or Alt+Space again. A button at top-left goes to the main window. — [Windows Insider Blog, Dec 10, 2024](https://blogs.windows.com/windows-insider/2024/12/10/update-for-copilot-for-windows-begins-rolling-out-to-windows-insiders/); [Microsoft Support: Access Copilot on Windows](https://support.microsoft.com/windows/675708af-8c16-4675-afeb-85a5a476ccb0)
- **Shortcut handling:**
  - The dedicated Copilot key opens the main window, not quick view.
  - Because Alt+Space conflicts with other apps, whichever app launched first claims it.
  - Shortcut behaviour is configurable under Account > Settings > Copilot Keyboard Shortcuts.
  - — [Microsoft Support](https://support.microsoft.com/windows/675708af-8c16-4675-afeb-85a5a476ccb0); [Windows Insider Blog, Mar 3, 2025](https://blogs.windows.com/windows-insider/2025/03/03/update-for-copilot-on-windows-begins-rolling-out-to-windows-insiders-with-new-features-and-improvements)
- At Ignite 2025 (Nov 18, 2025), Microsoft announced an "Ask Copilot" composer built into the taskbar. The AI entry point moves into a persistent shell element. — [Windows IT Pro Blog, Ignite 2025](https://techcommunity.microsoft.com/blog/windows-itpro-blog/evolving-windows-new-copilot-and-ai-experiences-at-ignite-2025/4469466)

**Apple Dynamic Island and Live Activities (HIG; page change log updated Oct 13, 2026)**
- **Compact:** used when one activity is active. Two elements sit either side of the TrueDepth camera and must "read as a single piece of information". Content should be snug against the camera with no padding, and the two sides balanced. — [Apple HIG: Live Activities](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Minimal:** used when several activities are active. Up to three show: one attached to the island, the others detached, as a circle or oval depending on content. Show live data, not just a logo; for example, Timer shows the remaining time. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Expanded:** appears on touch-and-hold. It is "an enlarged version of the compact or minimal presentation". "Maintain the relative placement of elements" so it "expand[s] predictably". Wrap content tightly around the camera. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Tap vs. hold:** tap opens the app at the related location (deep link), and touch-and-hold expands. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **StandBy:** a tap transitions minimal to the Lock Screen presentation scaled 2x. A custom background extends full-screen. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Mac:** Live Activities appear in the **menu bar** of a paired Mac using compact, minimal and expanded. Clicking one launches iPhone Mirroring. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- iOS 27 (WWDC 2026): Live Activities show in the Dynamic Island in both portrait and landscape. A "limited width" layout must fit a **28pt circle**. — [WWDC26 session 223](https://developer.apple.com/videos/play/wwdc2026/223/); [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)

**Apple Intelligence Siri edge glow (iOS 18.1+, Oct 2024)**
- A glowing light wraps the screen edge when Siri is active on iPhone, iPad and CarPlay. It responds to your voice. You can keep scrolling, typing or navigating while Siri is up, so it is non-modal. It appears only on Apple Intelligence devices; older devices keep the orb. — [9to5Mac, Nov 3, 2024](https://9to5mac.com/2024/11/03/new-apple-intelligence-siri-looks-different-works-the-same/); [9to5Mac, Jul 30, 2024](https://9to5mac.com/2024/07/30/this-is-the-new-siri-with-apple-intelligence-in-ios-181-beta-1/); [SlashGear](https://www.slashgear.com/1865686/iphone-glowing-around-edges-reason/)
- TechRadar reported details from Apple's design work suggesting the next Siri "will make it look like you're squishing your phone". This is a headline claim that I did not verify in the body. — [TechRadar](https://techradar.com/phones/ios/the-next-siri-will-make-it-look-like-youre-squishing-your-phone-and-other-secrets-of-apple-intelligence-you-may-have-missed)

**Mac notch apps: NotchNook, Boring Notch, Alcove, MediaMate**
- **NotchNook, hover:** the notch "lightly pulses outward, with a drop shadow giving it a sense of presence on your display".
- **NotchNook, open and close:** opening, "its dimensions expand before gently bouncing back into place". On cursor exit, "the notch quickly returns to its former shape". Live Activities animate their edges smoothly outward when a song starts.
- — [Digital Trends, Jul 29, 2024](https://digitaltrends.com/computing/macbook-notch-redeemed)
- **NotchNook, ambient and drag states:**
  - While music plays, artwork and a waveform sit on each side of the notch, like an iOS Live Activity. The notch expands further into widgets (Media, Calendar, Shortcuts, Mirror webcam).
  - Dragging a file onto the notch expands it into a **Tray**, which holds files temporarily, plus an **AirDrop** area. The expanded state is chosen by the drag context.
  - — [MacStories, ~Aug 2024](https://www.macstories.net/reviews/notchnook-and-mediamate-two-apps-to-add-a-dynamic-island-to-the-mac/)
- **Boring Notch (open source, GPL-3.0):** "Hover over the notch to see it expand and reveal all its secrets." Features include:
  - a music live activity with a visualizer;
  - a file shelf with AirDrop;
  - replacement HUDs for volume, brightness and backlight;
  - a charging indicator, calendar and reminders, a mirror, customizable gestures, and notch sizing per display.
  - — [Boring Notch README](https://cdn.jsdelivr.net/gh/theboredteam/boring.notch@main/README.md); [GitHub](https://github.com/TheBoredTeam/boring.notch)
- **MediaMate:** the notch "slightly expand[s]" to show a volume or brightness slider on the hardware keys, or on track change and play/pause. **Users set how long the UI stays on screen.** Notch style can be set per display, and a Focus Filter can hide it. — [MacStories](https://www.macstories.net/reviews/notchnook-and-mediamate-two-apps-to-add-a-dynamic-island-to-the-mac/)
- **Alcove:** MacStories headline: "An Excellent Notch Utility with Beautiful Animations" (~Dec 2024; body paywalled). A summary of that review says its animations are "buttery smooth" and "very close to the iPhone's Dynamic Island". — [MacStories Club](https://www.macstories.net/club/alcove-an-excellent-notch-utility-with-beautiful-animations); [AlternativeTo](https://alternativeto.net/software/alcove/about)

### Inferences
- The canonical flow for a cat is: summon (shortcut, or a click on the cat) → compact input that grows out of the cat → streaming answer in place → handoff to an expanded view (the Raycast ⌘J or ChatGPT "open in main app" pattern). Here the expanded view would be a larger bubble or card attached to the cat, since there is no app window.
- Anchoring to a persistent, movable object is proven. ChatGPT persists the pet's position, supports arrow-key nudging, and lets the Computer Use window attach to and follow the pet. A cat surface should make chat bubbles and task cards attach to and follow the cat.
- The context-driven expanded state (NotchNook's drag-a-file → tray) maps onto dropping a file or folder on the cat to hand it to an agent.

### Gaps
- No official Claude Quick Entry documentation on reply-window behaviour, size or dismissal.
- I found no reliable source for a floating or compact Copilot Vision mode. I did not verify how Copilot Vision presents on screen.
- ChatGPT companion-window dismissal (Esc or click-outside) is not documented in official help. The behaviour comes from forum reports only.
- The body of the Alcove review was paywalled, so specifics of its interaction design are unverified.

---

## Q2. Documented motion specs and design rationale

### Takeaway
Apple is the only vendor that publishes concrete motion rules. Live Activity animations last at most 2 s, and layout changes should move existing elements rather than remove and re-add them. Apple's spring model uses perceptual duration plus bounce, with bounce 0 as the default, ~0.15 brisk, ~0.3 noticeable, and >0.4 "too exaggerated" for UI. No notch or AI app publishes durations.

### Cited Findings
- "Live Activities use system and custom animations with a **maximum duration of two seconds**." The system doesn't animate on Always-On reduced-luminance displays. — [Apple HIG: Live Activities](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Use motion to carry meaning:** "Use animations to reinforce the information you're communicating and to bring attention to updates." Allowed tools are the default content-replace transition, or custom scale, opacity and movement. Examples: numeric content transitions for scores, or a timer that fades out at zero. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Animating layout changes:** "preserve as much of the existing layout as possible by animating existing elements to their new positions rather than removing and animating them back in." Avoid overlap: in lists, animate only the item that moves and fade the others. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Height follows content:** height should change dynamically with the content. A rideshare activity starts compact while locating a driver and grows as details arrive. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Geometry:**
  - Use even margins and concentric placement. Match the corner radius with `ContainerRelativeShape` rather than hard-coding it. Don't draw content to the island edge.
  - Separate content with an inset rounded container or a thick line.
  - Tip: blur your content in the design tool to check it aligns with the rounded perimeter.
  - — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Colour and type:**
  - The island background is opaque black and can't be customized. Express identity with bold text and object colours.
  - Tint the key line (the outline shown in dark mode) to match the content.
  - Use medium weight or heavier, with large text.
  - — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Dimensions (pt):**

  | Element | 430×932 screen | 393×852 screen |
  |---|---|---|
  | Compact (leading/trailing) | 62.33×36.67 | 52.33×36.67 |
  | Minimal | 36.67–45×36.67 | 36.67–45×36.67 |
  | Expanded | 408×84–160 | 371×84–160 |
  | Lock Screen | 408×84–160 | 371×84–160 |

  - The limited-width layout is 28×28, and the Lock Screen margin is 14pt.
  - — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Springs (WWDC23 "Animate with springs"):**
  - Springs are "the only type of animation that maintains continuity both for static cases and cases with an initial velocity". Ease curves "jerk to a halt" when a gesture hands off to them.
  - Parameters are perceptual **duration** and **bounce**, with bounce from −1 to 1. Bounce 0 is the default, "a great general purpose spring". ~0.15 is "a little more brisk", ~0.3 is "noticeable bounciness", and >0.4 "may feel too exaggerated for a UI element".
  - Add bounce for playful or physical feel, especially after a gesture.
  - A retargeted spring keeps its current velocity.
  - Examples: `.spring(duration: 0.6, bounce: 0.2)`, `.snappy(duration: 0.4)`. Conversion: stiffness = (2π/duration)², and damping = 1 − 4π·bounce/duration for bounce ≥ 0.
  - — [WWDC23 session 10158](https://developer.apple.com/videos/play/wwdc2023/10158/)
- **Dynamic Island physics (third-party):** a UX Collective teardown argues its motion feels natural because it mimics real-world physics, its first principle. This is secondary and member-only. — [UX Collective](https://uxdesign.cc/apples-dynamic-island-animations-dissected-into-4-principles-b3bfdf546d9a)
- **Reduced motion:** ChatGPT pets follow the OS setting and "show a still frame instead of animating". — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)

### Inferences
- **Starting values for the cat's bubble morph:** a spring with perceptual duration ~0.35–0.5 s. Use bounce ~0.15–0.25 for expand, since a pet can be playful, and bounce 0 for collapse. Animate scale from the cat's anchor point plus opacity. This mirrors the NotchNook pattern of a gentle bounce on open and a quick return on close.
- Treat compact → expanded as one shape growing. Keep the elements visible in compact (status icon, short label) in the same relative position when expanded, as the HIG requires.
- Keep any status animation under 2 s and don't loop attention-grabbing motion. A still frame under Reduced Motion is the precedent.

### Gaps
- Apple does not publish the actual spring values or durations for Dynamic Island expansion. Neither does OpenAI for pets, nor any notch app. Numbers above for the cat are my extrapolations.
- No published motion spec for the Siri edge glow.

---

## Q3. How "working" and "done" are communicated without noise

### Takeaway
The quiet pattern is a glanceable persistent state, not interruptions. Update only when something changes, alert only when the user's attention is truly needed, and let a finished summary linger briefly before going away. ChatGPT Pets formalises four agent states and ranks them, with Needs input first.

### Cited Findings
- **Pet states:** **Running** (actively working), **Needs input** (approval, answer or decision needed), **Ready** (finished with unread activity) and **Blocked** (failed or system error). — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Priority with many chats:** "Needs input, then Blocked, Ready, and Running". The activity tray (bell) is separate from OS notifications. — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- "Update a Live Activity only when new content is available. If the underlying content or status remains the same, maintain the same display." — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Alerting:**
  - "Alert people only for essential updates that require their attention." An alert lights the screen, plays the sound, and shows the expanded island on its own.
  - Don't alert too often, and "don't use push notifications alongside Live Activities for the same updates".
  - — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **One activity for many tasks:** prefer a single Live Activity that rotates through events over many separate ones. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Ending:**
  - End immediately when the task ends. The island removes it at once, while the Lock Screen and Mac menu bar keep it for up to 4 hours.
  - Choose a dismissal time proportional to the task, "In most cases, 15 to 30 minutes is adequate". Example: a rideshare summary stays 30 minutes so the user can tip.
  - — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Duration and interaction:** Live Activities suit tasks with a defined start and end and work best for activities under 8 hours. Offer a single, direct action where a response is possible, for example contacting the driver. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Minimal still shows data:** even the smallest presentation should carry live data, such as remaining time, rather than just a logo. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Notch apps:** NotchNook shows artwork and a waveform at the notch sides as ambient "playing" state. MediaMate lets users set how long the UI stays on screen after an event. — [MacStories](https://www.macstories.net/reviews/notchnook-and-mediamate-two-apps-to-add-a-dynamic-island-to-the-mac/)
- **Siri glow:** a responsive edge light signals listening and processing without blocking the UI. — [9to5Mac](https://9to5mac.com/2024/11/03/new-apple-intelligence-siri-looks-different-works-the-same/)

### Inferences
- **Map agent states to cat behaviours:**
  - Running → subtle loop (kneading or tail flick) plus a tiny progress or label badge.
  - Needs input → the one "alerting" state: the cat looks at the user, raises its paw, and a bubble pops out with the question and a single primary action.
  - Ready → content pose plus a small unread dot, auto-fading after a bounded period.
  - Blocked → distinct but calm, such as ears back and a red dot.
- With several agents, show one aggregated "minimal" indicator sorted by ChatGPT's priority, not several cats or bubbles.
- Don't fire OS notifications and the cat's alert for the same event, per Apple's no-duplicate rule.

### Gaps
- No public data on the exact pet animations per state, for example what "Ready" looks like visually.

---

## Q4. Dismissal, keyboard shortcuts, and what reviewers praise or criticize

### Takeaway
Users want a single toggle shortcut that fully shows and fully hides the surface. The biggest complaint about ChatGPT's 2026 pet overlay is that it won't go away. Reviewers praise animation polish above everything else for notch apps, and complain about surfaces covering content (fullscreen video), wrong placement, and fiddly controls.

### Cited Findings
- **Toggle semantics:**
  - Copilot quick view closes with X or Alt+Space again, so the same key toggles it. — [Microsoft Support](https://support.microsoft.com/windows/675708af-8c16-4675-afeb-85a5a476ccb0)
  - On ChatGPT Mac, pressing the shortcut again *keeps the controls open and focuses Quick Chat* rather than hiding them. — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
  - Users say this leaves the Chat and Voice buttons on screen permanently, even in Mini, and ask for an independent off switch. Commenters say a second press on Windows dismisses everything. Replies run Oct–Nov 2026: one calls it "ridiculous", others stayed on ChatGPT Classic or switched to Claude over the lost hideable Quick Chat. — [OpenAI Community](https://community.openai.com/t/allow-quick-chat-to-completely-hide-when-dismissed/1399635)
- **Esc:** in ChatGPT, Esc returns the pet after it is moved with the keyboard. — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Hiding the pet:** right-click → Hide. — [ChatGPT docs: Pets](https://learn.chatgpt.com/docs/pets)
- **Raycast keyboard-first details:**
  - Tab escalates search to AI. ↵ pastes the answer into the previous app. ⌘J escalates to full chat with history.
  - ⌘[ and ⌘] browse recent quick chats. ⌘R regenerates.
  - — [Raycast Manual: Quick AI](https://manual.raycast.com/ai/quick-ai)
- **Shortcut choices:** Claude offers double-tap Option to avoid shortcut conflicts, with Option+Space and custom as alternatives. — [Claude Help Center](https://support.claude.com/en/articles/12626668-use-quick-entry-with-claude-desktop-on-mac)
- **Shortcut conflict:** Copilot's Alt+Space goes to whichever app launched first. — [Microsoft Support](https://support.microsoft.com/windows/675708af-8c16-4675-afeb-85a5a476ccb0)
- **Placement complaint:** a 2026 report says the ChatGPT companion window opens in inconvenient positions after settings disappeared. — [OpenAI Community](https://community.openai.com/t/please-restore-the-missing-companion-window-settings-on-macos/1387341)
- **Praise for NotchNook's hover pulse:** "a small touch, but one that I really appreciate". The reviewer felt it came close to the iPhone Dynamic Island. — [Digital Trends](https://digitaltrends.com/computing/macbook-notch-redeemed)
- **NotchNook complaints from Digital Trends:** repositioning widgets requires "repeatedly clicking arrows" instead of dragging, which "feels a little unpolished". — [Digital Trends](https://digitaltrends.com/computing/macbook-notch-redeemed)
- **NotchNook complaints from MacStories:**
  - It always looks like a notch even on external displays ("visually jarring"); the reviewer suggests a floating island look there.
  - The Now Playing preview stays visible over fullscreen apps and videos, covering content.
  - Stability "isn't perfect".
  - The favourite feature was the file Tray.
  - — [MacStories](https://www.macstories.net/reviews/notchnook-and-mediamate-two-apps-to-add-a-dynamic-island-to-the-mac/)
- **MediaMate:** praised as "stable and well-designed" and "set up once and then forget". Per-display style and Focus Filter hiding are noted positives. — [MacStories](https://www.macstories.net/reviews/notchnook-and-mediamate-two-apps-to-add-a-dynamic-island-to-the-mac/)
- **Alcove:** praised for "buttery smooth" animations close to Dynamic Island, and called the "most native-looking notch app". One user docked it for slow updates and later restored the rating. — [AlternativeTo](https://alternativeto.net/software/alcove/about); [MacStories Club](https://www.macstories.net/club/alcove-an-excellent-notch-utility-with-beautiful-animations)
- **Siri glow critique:** 9to5Mac argued Apple should have held back the "very noticeable" new design until more new functionality shipped, because the look promised more than it delivered. — [9to5Mac, Nov 3, 2024](https://9to5mac.com/2024/11/03/new-apple-intelligence-siri-looks-different-works-the-same/)
- **Live Activity control:** unexpected activities are "surprising or even unwanted". Offer in-app off switches, or people disable the feature entirely in Settings. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)
- **Privacy:** prominent ambient surfaces can be seen by onlookers, so show an innocuous summary and redact sensitive content. — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/live-activities)

### Inferences
- **Dismissal rules for the cat:**
  1. The global shortcut toggles: first press opens the bubble and focuses the input, second press collapses the bubble completely, leaving only the cat.
  2. Esc collapses the bubble and returns focus to the previous app.
  3. A click outside collapses a bubble that has no unsent text; keep any draft.
  4. Offer a "hide cat entirely" option, plus auto-hide over fullscreen apps and video, which answers the two most-cited complaints.
- Make the bubble reposition itself so it stays on screen relative to the cat (flip side near screen edges), avoiding the "opens in inconvenient positions" complaint.
- Small details worth copying:
  - a hover "pulse" plus shadow on the cat to signal it is interactive;
  - drag-a-file onto the cat to attach context;
  - ↵ to paste a result into the previous app;
  - a one-key escalate to a bigger view;
  - `@` and `$`-style inline pickers;
  - recent-chat cycling;
  - a still frame under Reduced Motion.
- Since the cat is always visible, apply the HIG privacy guidance: the default bubble preview of agent output should be a summary, not raw code or secrets.

### Gaps
- No official docs found on click-outside behaviour for ChatGPT Quick Chat, Claude Quick Entry or Raycast Quick AI.
- No hands-on reviews yet from major outlets (The Verge, MacStories) of ChatGPT's 2026 Pets. Sentiment comes from forum posts only, which are self-selected complainers.
