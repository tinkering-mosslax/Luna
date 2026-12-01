# Motion Design Craft: Concrete Specs for a Desktop Companion (WebView2 UI + Win32 layered pixel-art cat)

Scope note: about 20 primary-source fetches (Apple WWDC transcripts, Emil Kowalski's articles and Vaul source, interfaces.rauno.me, Material Components Android token docs, the Fluent UI token source on GitHub, motion.dev docs, Microsoft Learn Win32 docs, Rive docs, benji.org, web.dev). Anything not verified against a source is in Gaps or labelled as an inference.

## 1. What Apple specifies (WWDC23 "Animate with springs", WWDC18 "Designing Fluid Interfaces")

### Takeaway
Apple models springs with two parameters: a **perceptual duration** and a **bounce** from -1 to 1. Bounce 0 is the recommended default. Above about 0.4, bounce feels exaggerated for UI. When a spring is interrupted it keeps its current velocity, so retargeting is seamless. WWDC18 adds the behavioural rules: respond at touch-down, track 1:1, project from momentum, rubber-band at limits, and add bounce only when the gesture had momentum.

### Cited Findings
- **Springs are the SwiftUI default animation.** Calling `withAnimation` gives you a spring. "When you're not sure, use a spring with bounce 0, which is also what you get if you don't specify the bounce." — [WWDC23 Animate with springs](https://developer.apple.com/videos/play/wwdc2023/10158/)
- **The model is `duration` plus `bounce`.** Duration is "a perceptual duration that is chosen to be predictable and not move around, even as the other parameters of a spring change." Bounce runs from -1.0 to 1.0:
  - above 0 is underdamped and overshoots;
  - 0 is critically damped, a smooth long tail;
  - below 0 is overdamped, a flatter tail.
  — [WWDC23](https://developer.apple.com/videos/play/wwdc2023/10158/)
- **Bounce guidance:**
  - 0: smooth.
  - About 0.15: small bounce with a "slightly more brisk tail".
  - About 0.3: noticeably bouncy.
  - Above about 0.4: "may feel too exaggerated for a UI element".
  — [WWDC23](https://developer.apple.com/videos/play/wwdc2023/10158/)
- **Example calls:**
  - `.spring(duration: 0.6, bounce: 0.2)`
  - `.snappy`, `.snappy(duration: 0.4)`, `.snappy(extraBounce: 0.1)`
  - UIKit: `UIView.animate(duration: 0.6, bounce: 0.2)`
  - Core Animation: `CASpringAnimation(perceptualDuration: 0.6, bounce: 0.2)`

  — [WWDC23](https://developer.apple.com/videos/play/wwdc2023/10158/)
- **Converting to physical parameters** (portable to any JS or C++ spring solver):
  - mass = 1
  - stiffness = (2π ÷ duration)²
  - damping = 1 − 4π × bounce ÷ duration when bounce ≥ 0
  - damping = 4π ÷ (duration + 4π × bounce) when bounce < 0

  — [WWDC23](https://developer.apple.com/videos/play/wwdc2023/10158/)
- **Interruption keeps velocity.** "A spring animation uses the velocity it had when it was retargeted as the initial velocity towards its new destination." Ease-in-out and linear curves cannot represent an initial velocity, so they cannot hand off from a gesture smoothly. — [WWDC23](https://developer.apple.com/videos/play/wwdc2023/10158/)
- **Settling vs perceptual duration.** Settling duration is "a bit unpredictable", so you "shouldn't wait for the settling duration for user-facing changes". Fire completion logic at the perceptual duration instead. — [WWDC23](https://developer.apple.com/videos/play/wwdc2023/10158/)
- **Immediate feedback.** Respond immediately and "look for delays everywhere". Highlight a button on touch-down and commit on touch-up. Dragging off the button cancels; dragging back on re-arms. Double-tap recognition delays single taps by about 0.5 s, so use it only where needed. — [WWDC18 Designing Fluid Interfaces](https://developer.apple.com/videos/play/wwdc2018/803/)
- **1:1 tracking.** Track the grab point relative to the content, not the content's centre. Use touch history (velocity) at release. Use about 10 pt of hysteresis before committing to a swipe. — [WWDC18](https://developer.apple.com/videos/play/wwdc2018/803/)
- **Momentum and projection.** Pick the destination from a projected resting point (velocity plus deceleration rate), not the nearest snap point. Apple reuses `UIScrollView.DecelerationRate` for this. Projection also applies to scale and rotation. — [WWDC18](https://developer.apple.com/videos/play/wwdc2018/803/)
- **Rubber-band at limits.** Soften boundaries while still tracking the finger, and never stop at a hard wall. A frozen UI is indistinguishable from a hung one. — [WWDC18](https://developer.apple.com/videos/play/wwdc2018/803/)
- **Damping by momentum.** Start with no overshoot and add bounce only when the gesture carried momentum:
  - Music "Now Playing" opened by tap: 100% damping.
  - Swipe to dismiss: 80% damping.

  — [WWDC18](https://developer.apple.com/videos/play/wwdc2018/803/)
- **"Dynamic, not canned."** Springs are "always moving, and ready to move somewhere else". Exits and entries should be spatially consistent: leave and return on the same side. Use motion stretching or blur to reduce strobing on fast moves. — [WWDC18](https://developer.apple.com/videos/play/wwdc2018/803/)

### Inferences
- **Cat dragging.** When the user drags the cat window and lets go, project the landing point from release velocity, then spring there with bounce about 0.15 to 0.2, since the gesture had momentum. Programmatic moves should use bounce 0.
- **Worked conversion** for `duration 0.35, bounce 0`: stiffness ≈ (2π / 0.35)² ≈ 322, damping = 1 − 0 = 1.
  - On reading the formula: it yields a damping *ratio* (1 = critical) relative to mass 1, not a raw damping coefficient c.
  - For an engine like Motion, which takes raw c, use c = ratio × 2√(stiffness × mass) ≈ 2 × √322 ≈ 35.9.
  - This reading should be validated numerically before use.

### Gaps
- The exact preset values for `.smooth`, `.snappy` and `.bouncy` were not confirmed from a primary page; Apple's documentation pages are JS-rendered and returned empty.
  - Commonly cited, but unverified: all three at duration 0.5; bounce 0 for smooth, about 0.15 for snappy, about 0.3 for bouncy.
- The WWDC18 transcript did not include the projection code or the numeric deceleration rate.
  - From memory, unverified: the code is the well-known `project(initialVelocity:decelerationRate:)`, which returns `(v/1000) * r / (1 - r)` with r = 0.998 (normal).

## 2. What recognised craftspeople and teams publish

### Takeaway
The independent practitioners largely agree:
- keep durations under 200 to 300 ms;
- ease-out for UI that enters;
- start scale at 0.9 to 0.97, never 0;
- press scale 0.96 to 0.97;
- origin at the trigger;
- CSS transitions (interruptible) rather than keyframes;
- little or no animation on high-frequency actions.

The design systems publish tokens you can copy directly: Material duration and easing values and spring stiffness/damping pairs, and Fluent's 50 to 500 ms durations and curves.

### Cited Findings

**Emil Kowalski (Sonner, Vaul)**
- "Your animations should also usually be shorter than 300ms." Use `ease-out` ("starts fast and slows down at the end") as the default for responsiveness. Never animate keyboard-initiated actions repeated many times a day; Raycast uses no animations and still feels right. — [emilkowal.ski/ui/great-animations](https://emilkowal.ski/ui/great-animations)
- Animate only `transform` and `opacity`, which trigger only composite; padding and margin trigger layout, paint and composite. Under a busy main thread, prefer CSS or WAAPI, which are hardware-accelerated, over rAF-driven JS such as Framer Motion, which can drop frames. — [great-animations](https://emilkowal.ski/ui/great-animations)
- **Reduced motion:** use `@media (prefers-reduced-motion: reduce)` to swap a bounce or movement for an opacity fade. In Framer Motion, use `useReducedMotion()`. — [great-animations](https://emilkowal.ski/ui/great-animations)
- **Interruptibility:** CSS transitions "can be interrupted and retargeted, even before the first transition has finished", but keyframes cannot. Sonner moved from keyframes to transitions because rapid toasts made older ones jump. — [Building a toast component](https://emilkowal.ski/ui/building-a-toast-component)
- **Seven practical tips** — [7 practical animation tips](https://emilkowal.ski/ui/7-practical-animation-tips):
  1. Press feedback: `scale(0.97)` on `:active`.
  2. Don't animate from `scale(0)`. Start at 0.9 or above; the demo uses **0.93**. "scale(0) feels wrong because it looks like the element comes out of nowhere."
  3. Tooltips: the first one keeps its delay, later ones open instantly with no animation.
     - Transition: `transform 0.125s ease-out, opacity 0.125s ease-out`.
     - From and to: `opacity: 0; transform: scale(0.97)`.
     - Origin: `transform-origin: var(--transform-origin)`.
     - Instant mode: `[data-instant] { transition-duration: 0ms }`.
  4. Use ease-out for entering *and* exiting elements. In a 300 ms test, ease-in feels slower. Built-in CSS easings are "usually too weak", so use a custom ease-out curve.
  5. Origin-aware popovers: the default `transform-origin: center` is usually wrong. Use Radix's `--radix-dropdown-menu-content-transform-origin` or Base UI's `--transform-origin`.
  6. A 180 ms select feels more responsive than a 400 ms one.
  7. When the crossfade still feels off, add `filter: blur(2px)` during the transition to blend the states.
- **Sonner specs** — [Building a toast component](https://emilkowal.ski/ui/building-a-toast-component):
  - Enter: `transform 400ms ease`, from `translateY(100%)` to `translateY(0)`. The mount is set via `data-mounted` after the first render; `@starting-style` could replace this.
  - Stack: offset 14 px per index; scale = 1 − 0.05 × index (1, 0.95, 0.9); every toast takes the front toast's height.
  - Swipe dismiss: when the distance threshold is reached or velocity > **0.11** px/ms; friction when dragging the wrong way; pointer capture during the drag.
  - Timers pause on hover and on `document.hidden`. An `:after` pseudo-element bridges the gaps so hover isn't lost.
  - Default auto-dismiss is 4 s.
- **Vaul drawer constants** — [vaul/src/constants.ts](https://raw.githubusercontent.com/emilkowalski/vaul/main/src/constants.ts):
  - `TRANSITIONS = { DURATION: 0.5, EASE: [0.32, 0.72, 0, 1] }`
  - velocity threshold 0.4
  - close threshold 0.25 (fraction of height)
  - scroll lock timeout 100 ms
  - border radius 8, nested displacement 16, window top offset 26

**Rauno Freiberg ("Web Interface Guidelines")** — [interfaces.rauno.me](https://interfaces.rauno.me/)
- "Animation duration should not be more than 200ms for interactions to feel immediate."
- Don't scale dialogs from 0 to 1. Fade opacity and scale from about 0.8. Button press scale should be about 0.96 or 0.9, not 0.8.
- Use no extra animation on frequent actions: right-click menus, adding or deleting list items, hovering trivial buttons. The native macOS context menu animates only on exit.
- Disable transitions temporarily when switching light/dark theme. Pause looping animations when off-screen.
- Open dropdowns on `mousedown`, not `click`. Toggles take effect immediately. Wrap hover styles in `@media (hover: hover)`.
- Large `blur()` or `backdrop-filter` values may be slow. Scaling or blurring flat rectangles causes banding, so use radial gradients.
- `will-change` is a last resort: toggle it only for the duration of a janky animation. Use `translateZ(0)` sparingly.
- Write real-time values through refs and direct DOM updates, bypassing the React render cycle.
- Nested menus need a "prediction cone" so the pointer can cross other items.

**Material 3 tokens** (Material Components Android motion doc) — [Motion.md](https://raw.githubusercontent.com/material-components/material-components-android/master/docs/theming/Motion.md)

Easing:
- Standard: `cubic-bezier(0.2, 0, 0, 1)`
- Standard decelerate: `(0, 0, 0, 1)`
- Standard accelerate: `(0.3, 0, 1, 1)`
- Emphasized decelerate (enter): `(0.05, 0.7, 0.1, 1)`
- Emphasized accelerate (exit): `(0.3, 0, 0.8, 0.15)`
- Emphasized: a path, not a cubic-bezier — `M 0,0 C 0.05,0 0.133333,0.06 0.166666,0.4 C 0.208333,0.82 0.25,1 1,1`
- Linear: `(0, 0, 1, 1)`

Durations:

| Group | Steps |
|---|---|
| Short 1–4 | 50, 100, 150, 200 ms |
| Medium 1–4 | 250, 300, 350, 400 ms |
| Long 1–4 | 450, 500, 550, 600 ms |
| Extra long 1–4 | 700, 800, 900, 1000 ms |

Spring tokens (damping ratio / stiffness):

| Speed | Spatial | Effects |
|---|---|---|
| Fast | 0.9 / 1400 | 1.0 / 3800 |
| Default | 0.9 / 700 | 1.0 / 1600 |
| Slow | 0.9 / 300 | 1.0 / 800 |

Spatial springs (position and size) may overshoot slightly. Effects springs (opacity and colour) never overshoot.

Caveat: the same doc's container-transform table lists `motionEasingStandard` as `cubic-bezier(0.4, 0.0, 0.2, 1)`, the older Material 2 value, which conflicts with the token list.

**Microsoft Fluent 2** — durations [tokens source](https://raw.githubusercontent.com/microsoft/fluentui/master/packages/tokens/src/global/durations.ts), curves [tokens source](https://raw.githubusercontent.com/microsoft/fluentui/master/packages/tokens/src/global/curves.ts)

Durations:

| Token | Value |
|---|---|
| UltraFast | 50 ms |
| Faster | 100 ms |
| Fast | 150 ms |
| Normal | 200 ms |
| Gentle | 250 ms |
| Slow | 300 ms |
| Slower | 400 ms |
| UltraSlow | 500 ms |

Curves:

| Token | Value |
|---|---|
| DecelerateMax | `(0.1, 0.9, 0.2, 1)` |
| DecelerateMid | `(0, 0, 0, 1)` |
| DecelerateMin | `(0.33, 0, 0.1, 1)` |
| AccelerateMax | `(0.9, 0.1, 1, 0.2)` |
| AccelerateMid | `(1, 0, 1, 1)` |
| AccelerateMin | `(0.8, 0, 0.78, 1)` |
| EasyEaseMax | `(0.8, 0, 0.2, 1)` |
| EasyEase | `(0.33, 0, 0.67, 1)` |
| Linear | `(0, 0, 1, 1)` |

- Fluent principles — [fluent2.microsoft.design/motion](https://fluent2.microsoft.design/motion):
  - Scale duration with element size and travel distance.
  - Use linear only for things like rotation.
  - Use a quick fade for top-level page changes rather than sliding large elements.
  - Stagger with short offsets, but skip staggering for very large groups.
  - Important elements get more prominent motion and longer durations.
  - Provide a "no motion" setting.
  - Constrain motion to the focused element.

**Motion (Framer Motion) defaults** — [motion.dev transitions](https://motion.dev/docs/react-transitions), [motion.dev spring](https://motion.dev/docs/spring)
- Tween: default duration 0.3 s, or 0.8 s with multiple keyframes.
- Spring docs list damping 10, mass 1, bounce 0.25, restDelta 0.01, restSpeed 0.1, and duration 800 ms when calling `spring()` directly.
- Setting `visualDuration` (seconds) overrides `duration`. This is Motion's equivalent of Apple's perceptual duration.
- Inertia: power 0.8, timeConstant 700, bounceStiffness 500, bounceDamping 10.
- Orchestration: `delay`, `delayChildren`, and `stagger`, which runs first to last by default and accepts `from` and `grid`.
- **Conflict:** both fetched pages render the default stiffness as `1`, which looks like an extraction or doc error. The long-standing Framer Motion default is stiffness 100, damping 10, mass 1 (from memory, unverified here). Verify against the source before relying on it.

**Family / Benji Taylor** — [benji.org/family-values](https://benji.org/family-values)

No numeric values are given. The techniques:
- Trays grow from their trigger button and vary in height so each transition is visible.
- Text morphs between labels, keeping shared letters stable (for example "Con" in Continue → Confirm).
- Only the changed part of a sentence animates; persistent components travel between screens instead of being duplicated.
- Tabs slide in the direction of the tapped tab.
- A pending spinner moves into the nav to show where the task lives.
- The "Delight-Impact Curve": delight should rise as feature frequency falls.

**Rive** — [Rive state machine docs](https://rive.app/docs/editor/state-machine/state-machine)
- State machines have Entry, Any State and Exit states, with transitions gated by conditions.
- Layers play in parallel, for example one layer for walk/idle and another for blinking. When two layers animate the same property, the lower layer wins.
- Listeners handle pointer and keyboard input.
- Data binding to view-model properties is now recommended over legacy inputs.
- Exit time lets a timeline finish, or reach a set point, before a transition.

### Inferences
- **Cat behaviour.** The Rive model maps cleanly onto a sprite cat: independent layers for locomotion, blinking, ears/tail, and expression, plus an "Any State" edge for interrupts such as being picked up. Use exit time only for animations that must complete (a landing pose) and let everything else interrupt immediately.
- **Suggested token set** for the WebView UI, synthesised from the above:
  - Press: 100 ms, `scale(0.97)`.
  - Tooltip or popover: 125–150 ms ease-out from `scale(0.95–0.97)` with origin at the trigger.
  - Panel or dialog enter: 200–250 ms, curve `cubic-bezier(0.2, 0, 0, 1)` or `(0.32, 0.72, 0, 1)`.
  - Exit: about 60–75% of the enter duration, opacity-led (exit-only animation, as macOS menus do).
  - Layout and size changes: a spring with bounce 0 and visual duration about 0.3 s.

### Gaps
- **Linear:** official redesign posts ([part II](https://linear.app/blog/how-we-redesigned-the-linear-ui), [design refresh](https://linear.app/blog/behind-the-latest-design-refresh)) did not surface motion specs in search snippets, and I did not fetch them in full.
- **Arc (The Browser Company) and Things 3 (Cultured Code):** I found and fetched no primary-source motion specs. Not covered.
- Emil's recommended custom ease-out cubic-bezier values were not given on the fetched pages; he points to easings.co. Sonner's swipe distance threshold value was also not stated.

## 3. Rules of thumb, consolidated

### Takeaway
- Fast: 150–250 ms for most UI and no more than about 300 ms.
- Ease-out (decelerate) for enter.
- Accelerate or shorter, opacity-led motion for exit.
- Start scale at 0.9–0.97, never 0.
- Origin at the trigger.
- Animate only transform and opacity.
- Use interruptible transitions or springs.
- No animation for high-frequency or keyboard actions.
- Always honour `prefers-reduced-motion`.

### Cited Findings
- **Duration ceiling:** under 300 ms ([Emil](https://emilkowal.ski/ui/7-practical-animation-tips)); no more than 200 ms for interactions ([Rauno](https://interfaces.rauno.me/)). Fluent's middle band is 150–300 ms ([Fluent tokens](https://raw.githubusercontent.com/microsoft/fluentui/master/packages/tokens/src/global/durations.ts)).
- **Enter easing** is ease-out or decelerate, e.g. M3 emphasized decelerate `(0.05, 0.7, 0.1, 1)`. **Exit easing** is accelerate, e.g. `(0.3, 0, 0.8, 0.15)` ([M3](https://raw.githubusercontent.com/material-components/material-components-android/master/docs/theming/Motion.md)).
  - **Disagreement:** Emil recommends ease-out for exits too, so the exit starts responsively ([Emil](https://emilkowal.ski/ui/7-practical-animation-tips)).
- **Scale starts:** 0.93 ([Emil](https://emilkowal.ski/ui/7-practical-animation-tips)); about 0.8 for dialogs ([Rauno](https://interfaces.rauno.me/)). Press scale: 0.97 ([Emil](https://emilkowal.ski/ui/7-practical-animation-tips)); 0.96 or 0.9 ([Rauno](https://interfaces.rauno.me/)).
- **Frequency rule:** frequent actions get less animation ([Rauno](https://interfaces.rauno.me/), [Emil](https://emilkowal.ski/ui/great-animations)), while rare features can carry delight ([Benji](https://benji.org/family-values)).
- **Stagger:** short offsets, none for very large groups ([Fluent](https://fluent2.microsoft.design/motion)).
- **Instant feedback** on press-down or mousedown ([WWDC18](https://developer.apple.com/videos/play/wwdc2018/803/), [Rauno](https://interfaces.rauno.me/)).

### Inferences
- **Text streaming presentation** (no primary source found; extrapolated from Family's "animate only the part that changes" and Emil's blur tip):
  - Fade in each new chunk (opacity 0→1 over about 150 ms, optionally `blur(2px)`→0) rather than revealing characters one at a time.
  - Never re-animate text that has already rendered.
  - Animate bubble height growth with a bounce-0 spring, or snap it per line, to avoid jitter.
  - Under reduced motion, show text immediately.
- **Stagger value** (inferred): about 20–40 ms per item, capped at roughly 5–8 items. No source gave a number.

### Gaps
- No primary source gave a numeric stagger offset.
- No primary source covered text-streaming animation specifically. No source on "haptic-like" visual feedback beyond press scale and bounce cues (WWDC18's flashlight bounce hint).

## 4. Keeping it smooth on Windows (WebView2, layered windows, vsync)

### Takeaway
In the WebView2 (Chromium) UI, animate only transform and opacity, and promote layers (`will-change`) only temporarily. For the cat, `UpdateLayeredWindow` updates position, size and per-pixel alpha content in one call, and the system repaints whatever is uncovered underneath. Keep that window as small as possible. `DwmFlush` blocks until the DWM's next present and can serve as a crude vsync pacing primitive.

### Cited Findings
- Limit animations to `transform` and `opacity` so they stay on the compositor. Use translate, not top/left. Add `will-change` from JS shortly before an occasional change and remove it afterwards; promotion has costs, so apply it only when there's a measured problem. — [web.dev animations guide](https://web.dev/articles/animations-guide)
- **Verify** with the DevTools Performance panel (any nonzero Rendering time means layout or paint work), the Rendering-tab FPS meter, and paint flashing. — [web.dev](https://web.dev/articles/animations-guide). In WebView2 these DevTools can be opened on the hosted page (inference).
- **UpdateLayeredWindow:**
  - "Updates the position, size, shape, content, and translucency of a layered window" in one call; `pptDst`, `psize` and `hdcSrc` are each optional.
  - Windows underneath "do not need to be repainted… the system will automatically repaint them. This permits seamless animation of the layered window."
  - It "always updates the entire window".
  - "For best drawing performance… the layered window should be as small as possible."
  - Use the `ULW_ALPHA` flag with a `BLENDFUNCTION`.
  - Since Windows 8, `WS_EX_LAYERED` also works on child windows.
  - Re-create layered windows when display colour depth changes.

  — [Microsoft Learn: UpdateLayeredWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-updatelayeredwindow)
- **DwmFlush** "blocks the caller until the next call to a Present method", waiting for the app's queued DirectX changes to be drawn. It "does not flush the entire session rendering batch". — [Microsoft Learn: DwmFlush](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmflush)
- Pause looping animations when off-screen ([Rauno](https://interfaces.rauno.me/)). Sonner pauses timers on `document.hidden` ([Emil](https://emilkowal.ski/ui/building-a-toast-component)).

### Inferences
- **One update per frame.** Move and redraw the cat with a single `UpdateLayeredWindow` call per frame, passing `pptDst` and `hdcSrc` together, so position and sprite never tear apart. Avoid mixing `SetWindowPos` with separate content updates.
- **Keep the frame small.** Size the layered bitmap tightly to the sprite bounds, since updates are whole-window.
- **Pre-render frames.** Pre-scale pixel art (nearest-neighbour) into premultiplied 32-bpp DIB sections at load time.
- **Pace the loop on wall-clock time.** Advance spring and sprite state from QueryPerformanceCounter deltas, not frame counts, so a dropped frame doesn't change speed. Optionally wait on `DwmFlush` to align with composition.
- **Pixel art and springs.** Sprite frames should step at a fixed art rate (e.g. 8–12 fps) while window position interpolates at display rate. This is an inference; no source covered it.

### Gaps
- No WebView2-specific performance doc was fetched (GPU compositing flags, `CoreWebView2Controller` transparency cost, or the frame-rate effect of a transparent `DefaultBackgroundColor`).
- No primary source was found that confirms the `DwmFlush` frame-pacing pattern or compares it against `DwmGetCompositionTimingInfo` or DXGI waitable swap chains. Per-monitor high-refresh-rate behaviour for layered windows is also unverified.
