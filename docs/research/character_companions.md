# Character-driven companions and the etiquette of an always-present companion

Context: notes for a desktop pet cat ("Luna") that roams the screen and talks: greetings by time of day, "your agent finished" alerts, gentle wellbeing nudges. Research date 2026-11-29. Source dates are given where known.

## 1. What makes Tolan, Finch, Duolingo, Headspace, Tamagotchi-style pets and similar characters feel alive?

### Takeaway
The best character products layer independent animation channels (pose/body, eyes, brows, mouth) in a state machine. They add a non-repeating idle (breathing, blinks, small head and body variations) and make waits look intentional (a "thinking" or "pondering" pose). Every user action gets a quick, legible reaction. Liveliness also comes from time: real-time clocks and a world that changes while you are away. Speed matters a lot. Tolan found that more than about 2 seconds of latency breaks immersion.

### Cited Findings
**Duolingo World Characters (Rive), Nov 10, 2022**
- Duolingo could not hand-animate mouths for 10 characters across 40+ languages and 100+ courses, so it chose Rive. Rive files are compact and run on Android, iOS and Web. — [Duolingo blog: World character visemes](https://blog.duolingo.com/world-character-visemes)
- The Rive State Machine is "a visual representation of the logic that connects the animations." Engineers call states, control transitions and blend them, so a small set of assets yields many combinations. — [Duolingo blog](https://blog.duolingo.com/world-character-visemes)
- Lip-sync pipeline: TTS audio goes through in-house speech recognition and pronunciation models to get word and phoneme timings. Each phoneme maps to a viseme (mouth shape). Tools let staff audit and correct the timings. The app receives timing data, not video, which keeps the payload small. — [Duolingo blog](https://blog.duolingo.com/world-character-visemes)
- Each character has its own set of 20+ mouth shapes, designed to fit that character's personality. Mouth states run in parallel with the general pose states. — [Duolingo blog](https://blog.duolingo.com/world-character-visemes)
- Idle behaviours are head nods, blinking and eyebrow movement. A character speaks a word when the user taps it, stops talking if the user finishes early, and ends on a reaction state for a right or wrong answer. — [Duolingo blog](https://blog.duolingo.com/world-character-visemes)
- Rive has no built-in automatic text-to-lip-sync. Developers build viseme states and drive them with a number input from code. — [Rive community forum](https://rive.app/community/forums/support/fsnLLkXUaA62/lip-sync/ftyrdnSzhsd7)

**Duolingo "Video Call with Lily" (Rive case study, byline Mar 20, 2025)**
- Idle: 8 head animations and 8 body animations combine into 64+ neutral variations, so the loop never visibly repeats. Subtle head bobs and expressions keep her from looking robotic. — [Rive blog: Lily](https://rive.app/blog/duolingo-s-ai-powered-video-call-brings-lily-to-life)
- Listening: she leans in or furrows her brows while the learner speaks, and her expression adapts when they mumble or pause. — [Rive blog](https://rive.app/blog/duolingo-s-ai-powered-video-call-brings-lily-to-life)
- Latency masking: "if there's any processing delay, it looks like she's pondering what you said" (head tilt, pondering pose). — [Rive blog](https://rive.app/blog/duolingo-s-ai-powered-video-call-brings-lily-to-life)
- Reactions: a squint or head shake when confused, a raised eyebrow and nod when impressed, an exaggerated eye-roll when unimpressed. — [Rive blog](https://rive.app/blog/duolingo-s-ai-powered-video-call-brings-lily-to-life)
- Calibration: users read wide eyes as wrong for her personality ("Why is she so happy?"), so the team narrowed them. — [Rive blog](https://rive.app/blog/duolingo-s-ai-powered-video-call-brings-lily-to-life)
- Architecture: modular layers (eyes, brows and mouth combine "like a risograph"), nested artboards so head and body move independently, and event-triggered expressions synced to AI responses. The final file is under 1 MB. — [Rive blog](https://rive.app/blog/duolingo-s-ai-powered-video-call-brings-lily-to-life)
- Third-party tutorials describe typical inputs such as `isSpeaking`, a numeric `mouthShape`, and thinking or reaction triggers. They come from a freelance animator selling services, so treat them as illustrative, not Duolingo internals. — [dev.to example](https://dev.to/uianimation/how-duolingo-uses-rive-for-their-character-animation-and-how-you-can-build-a-similar-rive-mascot-5d19)

**Tolan (Portola)**
- Designing Tolan: Characters (Ajay Mehta, Feb 26, 2025):
  - The team chose an alien over a humanoid (which would attract romantic roleplay) or a robot (too on the nose). The alien backstory also explains the AI's limits, such as dated Earth knowledge and occasional awkwardness. — [Tolan Relay: Designing Tolan part 1](https://www.tolans.com/relay/designing-tolan-part-1-characters)
  - Early designs borrowed Tamagotchi and Pokémon cuteness. Testers saw Tolans as peers, so the team "aged up" the look, "keeping the cute factor but making them feel and look more like an intelligent friend." — [Tolan Relay](https://www.tolans.com/relay/designing-tolan-part-1-characters)
  - Eyebrows were added for expressiveness. Fingers were debated because they push the design toward humanoid. — [Tolan Relay](https://www.tolans.com/relay/designing-tolan-part-1-characters)
  - Animation is a state machine that blends inverse-kinematic procedural motion with hand-made keyframes, built to work across many kinds of conversation. Models were not yet fast enough at reading emotion to drive animation directly. Influences: Iorama and Lucas Zanotto's "Loop" series. — [Tolan Relay](https://www.tolans.com/relay/designing-tolan-part-1-characters)
- Every AI & I podcast (Apr 17, 2025):
  - Response speed was critical. "Anything beyond a two-second loop, you essentially lose the feeling of immersion." Adding a second evaluation pass pushed median latency to about 2.5 s and "Tanked literally every metric in the product." — [Every podcast transcript](https://every.to/podcast/transcript-this-ai-alien-will-bring-in-4-million-a-year-in-revenue)
  - Tolans start conversations on their own and "come to you now with a list of things they wanna do today." — [Every transcript](https://every.to/podcast/transcript-this-ai-alien-will-bring-in-4-million-a-year-in-revenue)

**Generic idle-animation craft**
- A subtle breathing cycle plus irregular blinks, small head turns or sway, and secondary follow-through (cloth, tail) is the core of a convincing idle. Overlapping small fidgets keeps the character from ever fully freezing and hides the loop seam. — [AnimSchool blog, Jun 14, 2024](https://blog.animschool.edu/2024/06/14/breathing-life-into-idle-animations); [Game Developer: "Stand firmly, breathe deeply"](https://gamedeveloper.com/design/stand-firmly-breathe-deeply-the-two-secrets-that-make-your-game-character-looks-alive)
- Mascot state checklist: idle, blink, wave, think, celebrate, success, error and loading, all managed in one state machine. Idle loops during waiting states ease impatience. — [LottieFiles blog](https://lottiefiles.com/blog/design-inspiration/lottie-character-animation-bring-your-brand-mascot-to-life)
- Starting values from one practitioner skill file (low authority): breath cycle 3–5 s, blink every 3–4 s. Play UI chrome animations once and do not loop them. — [ui-skills.com motion skill](https://www.ui-skills.com/skills/rossark0/rossark-motion-skill)

**Tamagotchi and Animal Crossing (time as aliveness)**
- The 1996 Tamagotchi was the first virtual pet with an internal clock and needed regular check-ins. The real-time mechanic creates a feeling of connection. — [Game Informer, 2012](https://gameinformer.com/b/features/archive/2012/07/27/how-tamagotchi-changed-the-world.aspx); [Game Developer: Tamagotchi, FarmVille and "fun pain"](https://gamedeveloper.com/design/tamagotchi-farmville-and-quot-fun-pain-quot-)
- Animal Crossing's real-time clock means weeds, mail and villager news build up while you are away. Reviewers credit this with making the world "feel alive," though coming back to a neglected town can feel discouraging. — [CheatCC: The wall clock is the game](https://www.cheatcc.com/articles/the-wall-clock-is-the-game-how-animal-crossing-tells-time/); [UX Collective: The value of time in Animal Crossing](https://uxdesign.cc/the-value-of-time-in-animal-crossing-14f80dfcde8d)

**Headspace (third-party analyses, low-to-medium authority)**
- The characters are said to be more recognizable than the logo. Slow easing and long transitions set a calm mood, and breathing exercises use an expanding and contracting shape synced to the guidance. — [blakecrosley.com Headspace design study](https://blakecrosley.com/guides/design/headspace)
- 2024 rebrand by Italic Studio, with a custom typeface by Colophon. — [It's Nice That, 2024](https://itsnicethat.com/articles/italic-studio-headspace-graphic-design-project-250424)

**Finch**
- Reminders are framed as caring for the pet, not as self-care demands. Example: feed or grow the bird by finishing wellness tasks. This comes from a messaging vendor's teardown, so treat it as interpretation. — [Reteno gallery: Finch push flows](https://gallery.reteno.com/flows/push-notifications-finch)
- Users praise the lack of leaderboards and the empathetic tone. A missed day "feels like a pause." — [Finch App Store listing](https://apps.apple.com/app/1528595748); [Headway Finch review](https://makeheadway.com/blog/finch-app-review/)

### Inferences
- For Luna, use separate Rive (or similar) layers for body pose, tail, ears, eyes and mouth, driven by a state machine. Combine a few head, body and tail idle clips into many permutations, Lily-style, so the cat never visibly loops.
- Cat-specific liveliness: slow breathing, irregular blinks (including the "slow blink" cats use for affection), ear flicks, tail swishes, occasional grooming or stretching, and gaze that sometimes follows the cursor (not always, which would feel surveillant).
- Map "agent running" to a visible pondering or watching pose, as Lily does, so waits look intentional. Map "agent finished" to a short anticipation, action and settle sequence.
- Model time of day as Animal Crossing does: sleepy in the evening, curled up at night, a stretch at morning greeting. Do not punish absence. Finch shows that "pause, not failure" framing is what users value.

### Gaps
- I found no primary source on Nintendo's character feedback techniques (e.g. Mario or Kirby squash-and-stretch documentation). This is general animation lore, not cited here.
- I found no published Finch team post on animation or copy. Information is limited to App Store text, reviews and third-party teardowns.
- I found no first-party Headspace or Calm design write-up on character animation in 2022–2026.
- Cursor-tracking gaze in desktop pets: I found no published design study.

## 2. What guidance exists on notification etiquette and interruption (calm technology, Apple/Microsoft, Focus, DND during fullscreen and presentations, batching)?

### Takeaway
Every major source says the same thing: be honest about urgency, default to quiet delivery, respect the OS focus state, and let people turn things off. Calm technology adds two ideas: work in the periphery and communicate without speaking. Microsoft explicitly offers an API to detect Focus Sessions. Windows auto-enables Do Not Disturb for fullscreen apps, games and duplicated displays. Interruptions have real costs: interrupted work resumed after about 23 minutes on average.

### Cited Findings
**Calm Technology (Amber Case; Calm Tech Institute site launched May 2024).** The eight principles, verbatim — [calmtech.com](https://calmtech.com/):
1. "Technology should require the smallest possible amount of attention"
2. "Technology should inform and create calm"
3. "Technology should make use of the periphery"
4. "Technology should amplify the best of technology and the best of humanity"
5. "Technology can communicate, but doesn't need to speak"
6. "Technology should work even when it fails"
7. "The right amount of technology is the minimum needed to solve the problem"
8. "Technology should respect social norms"

**Apple HIG: Managing notifications (copyright 2026)** — [Apple HIG](https://developer.apple.com/design/human-interface-guidelines/managing-notifications)
- There are four interruption levels: Passive ("view at their leisure"), Active (the default), Time Sensitive (immediate attention) and Critical (health and safety, needs an entitlement). Only Time Sensitive and Critical break through Focus or scheduled summaries.
- "Build trust by accurately representing the urgency of each notification… You don't want people to feel that a notification uses a high level of urgency to interrupt them with low-priority information."
- Time Sensitive is only for events "happening now or will happen within an hour." The system will offer users a chance to turn it off.
- Delivery scheduling lets people receive alerts in a summary at times they choose. This is the OS-level batching model.
- Apps must provide in-app notification settings. Marketing content needs explicit opt-in and may never use Time Sensitive.
- Passive notifications are added to the list without lighting the screen or playing a sound. — [Apple UNNotificationInterruptionLevel docs](https://developer.apple.com/tutorials/data/documentation/usernotifications/unnotificationinterruptionlevel.md); [WWDC21 "Send communication and Time Sensitive notifications"](https://developer.apple.com/videos/play/wwdc2021/10091)

**Microsoft: Notifications design basics (ms.date Jul 28, 2025; updated Apr 2026)** — [Microsoft Learn](https://learn.microsoft.com/en-us/windows/apps/design/shell/tiles-and-notifications/toast-ux-guidance)
- "Notifications should not be noisy… Too many interruptions leads to users turning off this critical communication channel for your app."
- Suppress, don't pop: a notification can go straight into Notification Center without an alert.
- On Windows 11, use the `FocusSessionManager` API to detect a Focus Session and adjust notification behaviour.
- Tidy up: remove stale notifications once the user has seen the content elsewhere.
- Notifications "should allow the user to save time, but shouldn't distract or create more work."

**Windows Do Not Disturb automatic rules (third-party guides; labels vary by build)**
- Under Settings > System > Notifications > "Turn on do not disturb automatically," the rules include during specific hours, when duplicating your display, when playing a game, and when using an app in full-screen mode. — [Pureinfotech](https://pureinfotech.com/enable-do-not-disturb-mode-stop-notifications-windows-11/); [ElevenForum](https://www.elevenforum.com/t/manage-focus-assist-automatic-rules-in-windows-11.1363/latest)
- Sharing a single window in a video call does not count as duplicating the display. Borderless windows, browser playback and VMs may not trigger the fullscreen rule. — [SlashGear](https://www.slashgear.com/1858117/do-not-disturb-keeps-turning-on-windows-11-fix); [NinjaOne](https://www.ninjaone.com/blog/windows-do-not-disturb-notifications/)

**Interruption cost**
- In Gloria Mark's field study, 81.9% of interrupted work was resumed the same day, after an average of 23 min 15 s, with about two intervening tasks. Subjects switched devices every 2 min 11 s on average. The popular "23 minutes to fully recover" wording overstates her finding. — [Gallup Business Journal interview with Gloria Mark](https://news.gallup.com/businessjournal/23146/too-many-interruptions-work.aspx)

**Clippy lessons**
- Clippy's invasiveness drove people away more than its personality did, especially "knocking on your screen if you were idle." Power users found it condescending. It repeated the same unhelpful answers and never learned names or preferences. — [CommandBar: What Clippy taught us all, Dec 1, 2022](https://www.commandbar.com/blog/what-clippy-taught-us-all); [The New Stack](https://thenewstack.io/humanity-vs-clippy-lessons-from-microsofts-failed-virtual-assistant/)
- Alan Cooper called Clippy a "tragic misunderstanding" of Reeves and Nass's *Media Equation* research, which found that people respond to computers socially. — [Wikipedia: Office Assistant](https://en.wikipedia.org/wiki/Office_Assistant)
- "Optimize for repeated use, not just first time use." — [Medium/TwentyBN: 5 lessons from Clippy](https://medium.com/twentybn/5-lessons-from-clippys-failure-efc69297eac1)

### Inferences
Suggested quiet rules for Luna:
- Give every message an internal urgency tier (passive, active, time-sensitive) on Apple's model.
  - "Agent finished" is active, because the user started that work.
  - Wellbeing nudges and greetings are passive. They show as a non-speaking posture change (calm-tech principle 5) or wait until the user is idle.
- Go silent and hidden, or stay as a small sleeping cat in a corner, when any of these is true: the OS is in DND or Focus (Windows `FocusSessionManager`, macOS Focus status), a fullscreen app is in front, the display is duplicated or screen sharing is active, or the camera or microphone is in use. Queue messages and deliver them as one summary afterwards.
- Never animate toward the user or "knock" because they are idle. That was Clippy's most-hated behaviour.
- Rate-limit unsolicited speech. Back off when the user dismisses messages, and remember the dismissals.
- Prefer peripheral cues (a tail flick, an ear twitch, a small badge near the cat) over speech bubbles for low-priority things.
- Avoid interrupting during typing bursts. Given Mark's data, deliver at natural breakpoints such as app switches or idle moments after typing stops.

### Gaps
- I did not fetch Apple's macOS-specific guidance on detecting Focus status (the INFocusStatusCenter API). Its existence comes from general knowledge, not a cited source.
- I found no published research on interruption tolerance specifically for on-screen pets or agents.
- I found no official Microsoft page listing the Windows 11 DND automatic rules. The rule list relies on third-party guides.

## 3. How do these products write short in-character copy (tone, length, variety, avoiding repetition)?

### Takeaway
Duolingo has a written character bible: traits, always in character, brief, active voice. Each character also has an audio voice and distinct quirks, such as Lily's deadpan sarcasm. Tolan avoids scripts. It improvises from memory, calls back to earlier conversations, and is willing to push back gently rather than only validate. Finch frames nudges as caring for the pet and never shames.

### Cited Findings
- Duo's writing guide describes him as social, a great communicator, rather emotional, persistent, positive and slightly awkward. He always stays in character, and copy is attributed to him (e.g. "Hi, it's Duo"). — [Duolingo design: Writing for Duo](https://design.duolingo.com/writing/duo) (now redirects to [Duolingo design hub](https://blog.duolingo.com/hub/design/))
- Duolingo's brand voice is brief, uses active voice, and is direct and excited. The playful register is friendly and avoids gendered language. — [Duolingo design: Voice](https://design.duolingo.com/writing/voice)
- Duolingo spent "many months" on character personalities, backstories and relationships, and built custom TTS voices per character. — [Duolingo blog: Character voices](https://blog.duolingo.com/character-voices)
- Lily's personality is built on self-protective sarcasm. Her voice direction for a positive line was "monotone disdain." — [Duolingo blog: Female character origin stories](https://blog.duolingo.com/duolingo-female-character-origin-stories)
- Tolan does not use a fixed profile: "their memories become their character sheet." The aim is "the best improv actor possible." Scripted choose-your-own-adventure stories were a "total failure." Lore seeds enable callbacks "that make it feel totally connected." — [Every podcast transcript, Apr 17, 2025](https://every.to/podcast/transcript-this-ai-alien-will-bring-in-4-million-a-year-in-revenue)
- Tolan avoids pure validation. Example pushback: "this is the third time you've talked to me about your boyfriend being a jerk to you." Tone adapts, sometimes "a short, quippy, improv-like response." — [Every transcript](https://every.to/podcast/transcript-this-ai-alien-will-bring-in-4-million-a-year-in-revenue)
- Finch's tagline is "Take care of your pet by taking care of yourself." Its tone is empathetic and non-competitive, with no leaderboards. — [Medium: The $12M mental health app](https://medium.com/@jashsak/the-12m-mental-health-app-that-broke-every-silicon-valley-rule-bd9d06e725f8); [Finch App Store](https://apps.apple.com/app/1528595748)
- Clippy repeated identical unhelpful answers and never learned preferences, which is the classic failure mode. — [CommandBar, 2022](https://www.commandbar.com/blog/what-clippy-taught-us-all)
- Windows guidance: a sound's tone should be coordinated with the tone of the text, because pleasant text is undermined by harsh audio. — [Microsoft Win32 UX guide: Sound](https://learn.microsoft.com/en-us/windows/win32/uxguide/vis-sound)

### Inferences
- Write a short Luna character bible covering traits (e.g. curious, a little aloof, affectionate on her own terms), things she never does (nag, guilt-trip, use urgent language for non-urgent things), and her vocabulary.
- Keep bubbles to about 3–10 words. Use pools of variants per situation, with no-repeat memory (don't reuse a line within N days). Vary by time of day and by context, such as how long the agent ran or what it did.
- Cat framing makes nudges low-pressure. "Luna is stretching. Maybe you should too?" works like Finch's "care for the pet" device.
- If an LLM generates lines, keep guardrails for length and tone, and keep latency low or pre-generate. Tolan's data shows latency above about 2 s hurts.

### Gaps
- I did not retrieve the live text of Duolingo's Duo writing page (the URL now 301-redirects). The trait list comes from a search-result summary.
- I found no data on optimal message length or rotation frequency for character copy.

## 4. Sound: do companion apps use subtle sounds, and what are good practices?

### Takeaway
Industry guidance agrees: "when in doubt, don't use sound." Sounds should be supplemental and never the only cue. Keep them short (under 1 s), soft, mid-to-high frequency (600 Hz to 2 kHz), non-repetitive and themed. Frequent events should have no sound by default. The more often a sound plays, the quieter and shorter it should be.

### Cited Findings
**Microsoft Win32 UX guide: Sound** (Windows 7 era, doc updated Mar 2025, still the most specific guidance) — [Microsoft Learn](https://learn.microsoft.com/en-us/windows/win32/uxguide/vis-sound)
- "When in doubt, don't use sound." Users "will turn off their sound completely if they become annoyed by frequent, repetitive, jarring, disrupting, poorly designed sounds."
- Desirable characteristics: mid-to-high frequency (600 Hz to 2 kHz), short (under 1 s), soft or moderate, meaningful, pleasant, non-verbal, non-repetitive. "The ideal sound effect is one that users barely notice, but they would miss if it were absent."
- Sound should never be the only method of communication. Users may be in noisy or quiet places, have hearing loss, or have no speakers.
- "Don't repeat a sound more than two times consecutively." For a sequence of related events, play a sound only on the first.
- "Consider not assigning sounds to frequently occurring events by default. Don't require users to configure their way out of an annoying initial experience."
- Match the system volume level. Users dislike adjusting volume "especially in public environments such as meetings and presentations."
- Use soft fade-in and fade-out edges. Design sounds as variations on a theme, and coordinate them with the visual design and the text tone. "Action completion" (a long user-initiated task finishing) is a named, legitimate use of sound.
- Avoid animal sounds and speech in system sounds. This is the Windows aesthetic and is not a hard rule for character apps.
- Register sounds with the OS mixer and don't build a separate in-app volume control. This is Win32-specific advice. Modern apps often offer a mute toggle anyway.

**Other sources**
- Material Design: building silence into a UI is as important as knowing when to add sound, and each sound should reflect its level in the UI hierarchy. — [Material 2: Applying sound to UI](https://m2.material.io/design/sound/applying-sound-to-ui.html); [Material 2: Sound choreography](https://m2.material.io/design/sound/sound-choreography.html)
- "The more frequently a sound occurs in a product, the more subtle, shorter, and warmer it needs to be." — [Toptal UX sounds guide](https://www.toptal.com/designers/ux/ux-sounds-guide)
- Make UI sounds easy to turn off, and consider off by default on the web. — [UX Planet: Do's and Don'ts of sound in UX](https://uxplanet.org/dos-and-don-ts-of-sound-in-ux-766178f1ae95)
- Duolingo gives each character a custom TTS voice, so voice is part of the personality. — [Duolingo blog: Character voices](https://blog.duolingo.com/character-voices)
- Tolan uses deliberately "slightly offbeat" voices to signal otherworldliness. — [Tolan Relay](https://www.tolans.com/relay/designing-tolan-part-1-characters)

### Inferences
- Luna's sounds should be opt-in, or at most limited to a single soft "agent finished" chirp, with greetings and nudges silent by default.
- Use a tiny family of cues: a soft trill for done, a quieter mrrp for a greeting, and a purr for idle (only if the user opts in). Keep each under 1 s with soft edges.
- Auto-mute when the OS is in DND or Focus, during fullscreen, screen sharing or calls, and when the system is muted.
- Collapse multiple agent completions into one sound.

### Gaps
- I found no published sound-design write-up from Finch, Tolan or Duolingo describing UI cue levels or opt-in defaults.
- Apple HIG "Playing audio" was not fetched.

## 5. Accessibility guidance for animated characters and auto-dismissing messages

### Takeaway
Several rules apply to an always-animated character with transient bubbles:
- WCAG 2.2.2: anything that moves automatically for more than 5 s alongside other content needs pause, stop or hide.
- WCAG 2.2.1: time limits must be adjustable, so auto-dismissing bubbles need a way to linger or reopen.
- WCAG 4.1.3: status messages must be exposed via role=status without stealing focus, and role=alert is only for important, time-sensitive content.
- WCAG 2.3.3 (AAA): motion from interactions should be disableable.
- Apple HIG: make motion optional and never the only channel, and avoid sustained oscillation around 0.2 Hz.

### Cited Findings
- **WCAG 2.2.2 Pause, Stop, Hide (Level A):** moving, blinking or scrolling content that starts automatically, lasts more than 5 s and is shown alongside other content needs a mechanism to pause, stop or hide it. — [W3C Understanding 2.2.2](https://www.w3.org/WAI/WCAG22/Understanding/pause-stop-hide)
- **WCAG 2.2.1 Timing Adjustable (Level A):** users must be able to turn off, adjust or extend time limits. — [W3C Understanding 2.2.1](https://www.w3.org/WAI/WCAG22/Understanding/timing-adjustable.html)
- **WCAG 2.3.3 Animation from Interactions (Level AAA in WCAG 2.1/2.2):** motion triggered by interaction can be disabled unless it is essential. — [W3C wiki: Animation caused by user interaction](https://www.w3.org/WAI/GL/wiki/Animation_caused_by_user_interaction); [Yale: Animated content and timing](https://usability.yale.edu/digital-accessibility/accessibility-resources/accessibility-articles/animated-content-and-timing)
- **WCAG 4.1.3 Status Messages (Level AA):**
  - Status messages "can be programmatically determined through role or properties" so they are presented "without receiving focus." — [W3C Understanding 4.1.3](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html)
  - The recommended technique is ARIA22 (`role=status`). — [W3C Understanding 4.1.3](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html)
  - Using `role="alert"` or `aria-live="assertive"` on content that is not important and time-sensitive is a listed failure. — [W3C Understanding 4.1.3](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html)
  - Live regions can make an app too "chatty" for screen-reader users. — [W3C Understanding 4.1.3](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html)
- **Apple HIG: Motion (change log to Sep 9, 2025)** — [Apple HIG: Motion](https://developer.apple.com/design/human-interface-guidelines/motion)
  - "Make motion optional… avoid using it as the only way to communicate important information."
  - "Gratuitous or excessive animation can distract people and may make them feel… physically uncomfortable."
  - "Let people cancel motion."
  - "In apps, generally avoid adding motion to UI interactions that occur frequently."
  - Avoid sustained oscillation near 0.2 Hz (in visionOS guidance, but the physiology generalises). Motion in peripheral vision is particularly distracting.
- Sound must not be the only cue, because of hearing loss. — [Microsoft Win32 UX: Sound](https://learn.microsoft.com/en-us/windows/win32/uxguide/vis-sound)

### Inferences
Luna accessibility checklist:
- Respect OS Reduce Motion (`prefers-reduced-motion` in web views, or the macOS and Windows "show animations" settings). Under reduced motion: no roaming across the screen. Luna sits in one docked spot, with idle reduced to rare blinks or a static pose. Use crossfades instead of walking and jumping.
- Provide an obvious pause, hide or "nap" control (tray menu plus hotkey) to satisfy 2.2.2.
- Speech bubbles should:
  - persist until dismissed, or have a generous, configurable timeout that pauses on hover or focus;
  - be reachable afterwards in a message history (2.2.1);
  - be announced via a polite status region or OS accessible notification, never assertive except for genuine failures;
  - never steal keyboard focus from the user's active app.
- Keep the breathing cycle (about 3–5 s, roughly 0.2–0.33 Hz) very low amplitude, given Apple's 0.2 Hz oscillation caution.
- Colour contrast for bubble text: 4.5:1 for normal text (WCAG 1.4.3 AA) and 3:1 for meaningful graphics and the bubble boundary (1.4.11). The cat must stay distinguishable on both light and dark desktops, for example with an outline or soft shadow. These thresholds come from WCAG general knowledge and were not fetched in this session. Verify at https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html and https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html
- The cat window should be click-through or easily moved so it never blocks content. Give it an accessible name and role for screen readers.

### Gaps
- I did not fetch the exact text of the WCAG 2.2.1 numeric rules (the 20-second warning and the 20-hour exception) or of the contrast criteria (1.4.3 and 1.4.11).
- I found no specific guidance from accessibility bodies on desktop overlay characters (always-on-top windows) for screen readers.
- I did not fetch the MDN page on `prefers-reduced-motion` or the Windows "Animation effects" setting API documentation.
