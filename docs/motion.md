# Luna's motion

The rules every animation around Luna follows, and where they come from.

## Design stance

Take the best ideas from anyone who does motion and interface well: Apple, and just as much
independent studios and individuals (Linear, Raycast, Vercel, Rauno Freiberg, Emil Kowalski,
game animators). Borrow aspects, never a whole look: Luna should look like Luna, not like
iOS or any one product.

Monochrome, in light or dark (your choice in Settings, or as Windows is set). The one
colour is red, and it marks delete or remove actions (`--danger`, `.danger`). Use
**Remove** for taking an entry off a list, and **Delete** when the action deletes its
underlying data. For example, removing a project or an Open chats entry does not
delete the folder or conversation.

Luna is one system, not a set of separate parts. Every surface behaves the same way: the
same words, the same controls, the same motion, the same rules. Settings apply the moment
you change them, everywhere (switches and choices on the tap, typed values when you leave
the box or press Enter); nothing waits for a Save button. When one part changes, the
parts that work like it change with it.

## Rules

1. **No bounce unless you flung something.** Things that simply appear (menus, bubbles,
   panels, the chat growing) settle without overshoot: CSS `--enter` / `--move`, and
   `settle()` in `cat_native/paint.rs` (a critically damped spring). The flick-glide keeps its
   bounce off the screen edge, because your gesture gave it momentum.
2. **Enter decelerates, exit accelerates and is quicker.** `--enter`
   `cubic-bezier(0.05, 0.7, 0.1, 1)`, `--exit` `cubic-bezier(0.3, 0, 0.8, 0.15)`, with exits at
   roughly 70-75% of the entrance.
3. **Short.** Presses ~160 ms, small changes ~200-240 ms, entrances ~300 ms.
4. **Text never scales while it moves.** Scaling resamples letters and they shimmer. Text
   fades and moves by whole pixels. The chat opens by its outline growing out of Luna (a
   small rounded tab at the tail expanding to the full panel, on a no-bounce spring) and
   closes back into her the same way, a little quicker. Every panel (chat, Settings, a
   widget) opens with the same motion (`--bubble-open-time`, 0.7 s) and closes with the same
   sink (0.42 s), whether you press Back, click elsewhere, or open the full page from an
   embedded website panel. Its window hides when that motion has ended (`sinkIntoLuna`
   in `chat.js`), not on a fixed timer that can cut the animation short.
5. **Interruptible.** Height, hover and position follow their targets continuously, so a
   change mid-flight bends the motion instead of restarting it.
6. **Luna moves like a cat, at pixel scale.** Anticipation before actions (a crouch before
   a jump, a bottom-wiggle before a pounce), follow-through after them (a one-pixel settle
   on landing), and no breathing loop (on a sprite her size it reads as jitter). Her
   laptop comes out in three quick steps (80 ms each: hugged, swept down, lid open) and
   goes back quicker (60 ms each); she types in bursts with pauses, not a steady loop.
7. **Respect "Show animations in Windows".** When it's off, things appear in place.

Menus and conversation search use a solid inner surface so the outer glass never puts
background words behind menu text. Menus appear with a short vertical translation and
fade, without scaling the labels. Widget menus move focus to the first action, use arrow
keys within the menu, and return focus to the opener on Esc.

Native status bubbles use a roughly 220 ms changeover between dots, labels and
reply previews. The same glass surface stays visible and clickable as it resizes.
It makes room for the incoming words before crossfading the unscaled content, then
settles to the new size. Dots, labels and previews share one centre over Luna's
resting position (an even width on whole pixels), so nothing steps sideways when one
replaces another or during the changeover. A hovered preview fits to the pointer's
entry point once per hover, not to every pointer movement: it moves up or down to take
the pointer, and sideways only if the pointer is beyond its side. The carried chat is
likewise kept to an even width centred on her. Windows' reduced-motion setting skips
the changeover.

**Review request** doesn't change its words on hover. Its shadow begins to deepen as the pointer lands, then after a 35 ms pause the pill sinks into
Luna (90 ms,
accelerating: it shrinks toward its tail and fades) as Luna opens the original
approval panel in its own window. It measures the cards before the entrance,
fits the compact window to the monitor's work area, and anchors the tail to Luna
independently of WebView resizing. It grows out on its final side rather than
crossing afterward. If the chat must
tuck away to make room, the approval waits for the tuck to finish. A new pill waits
until the chat has finished closing, but an already visible pill stays on its side
through the tuck. Luna sends the initial cards with the approval window so its
first layout does not wait for a separate snapshot call. At startup, after the
Chat page is ready, Luna prepares one hidden review window and waits for its
renderer to report ready. No pending cards are loaded until an actual request.
The window stays loaded for later opens. Review request uses the same 700 ms entrance as
the other bubbles, including the same glass and text reveal. Opening Chat
while a review is up still uses a separate 100 ms
entrance with no delayed text reveal; the floating review hides as soon as the
requesting transcript is shown. Moving the pointer out of the review tucks it
back into Luna with the normal close motion, with a short grace period to get
from the pill into the panel. Reduced motion skips the entrance and tuck.

When a panel reopens, it lays out on Luna's current side before it appears, even if
an earlier close or side-crossing was still in progress. A panel that is already
visible still fades across when Luna carries it to the other side. On every opening,
the WebView waits for visibility and a transparent frame before starting the entrance.
It can wait one more frame when the renderer resumes with a long gap. The hidden
startup window is sized and zoomed on its actual monitor before the first reveal.
The glass grows from the tail using a transform; the unscaled contents fade in after the
glass has reached its full size. Only transforms and opacity animate on opening, so the
browser can composite the entrance without a new outline to paint on each frame.
The animation no longer waits for JavaScript to advance after a missed frame. The
nominal entrance is still 700 ms; this cannot guarantee frames if the system compositor
itself stalls. Closing still uses the clip animation. Reduced motion skips the entrance.
A press inside the final glass footprint during the entrance is not an outside click.

In the separately distributed To-do widget, rows that change position glide vertically for 220 ms with `--move`, starting from
where they are on screen. During a drag, the held row follows the pointer vertically
and the other rows glide around an outlined landing slot. Dropping or canceling settles
the held row from where it was released, without bounce or scale. The grip hides
immediately on pointer release, independent of the landing glide. It can reappear when
the pointer moves again or the user returns to keyboard navigation. With reduced motion,
the list previews and applies the new order in place. Task deletion keeps its pixel
dust; the Undo notice then enters with a short fade and translation above the add field.

## Settings bubbles

The grid, its details card and the action menus in Settings → Bubbles follow the rules
above. With reduced motion, every change below applies in place.

- **Card.** It opens with the existing short entrance. Switching tiles keeps the one card:
  the old content fades out (90 ms), the new fades in (130 ms) without scaling text, and
  the card eases to its new height (200 ms, `--move`). Closing disables its controls at
  once, then fades and collapses it in place (180 ms); a new selection overrides a
  pending close.
- **Action menus.** Tile and gallery menus use the dropdowns' surface, rows and entrance
  (`list-in`, sliding from the side they open on). A grid tile's menu (active or removed)
  is centered in the panel; a gallery item's is right-aligned to its row. Confirmation replaces the
  actions in the same menu, which stays in place.
- **Remove and Restore.** The grid moves on the click and saves in the background; a
  failed save glides it back. Each tile keeps its identity and icon while it moves,
  dimming or brightening on the way. Within a row, tiles glide sideways (300 ms,
  `cubic-bezier(0.4, 0, 0.2, 1)`, gentler at the start than `--move` over a tile's
  width). A tile changing rows slips 14 px out the way it is going while fading, then
  slips in from the other side at its new place, so nothing sweeps diagonally across the
  grid. The grid's height eases too, so nothing below it jumps. Removing is not
  deleting, so it has no pixel dust. Fresh icons follow once the tiles settle. Adding a
  bubble glides its new tile in the same way while the card crossfades to it.
- **The gallery, refreshed.** A download arriving or going, or a widget installed, while
  **Add a bubble** is open rebuilds the gallery where it stands, never by crossfade: tiles
  that stay glide to their new place with the grid's glide (`GLIDE` in chat.js: 300 ms,
  `cubic-bezier(0.4, 0, 0.2, 1)`), a new tile fades and slides down 4 px into place
  (220 ms, `--enter`), a gone one fades where it was (160 ms, `--exit`), and the card
  eases to its new height with the same glide. No tile moves more than a few pixels a
  frame.
- **Update on a bubble card.** When a newer download arrives, **Update** fades in above
  **Remove** and the card eases to fit it without rebuilding the other controls.
- **New and Update marks.** A widget download's mark sits beside its name in Luna's
  accent. Hovering a **New** tile fades the mark in place (160 ms, `--exit`); nothing
  moves, and it stays seen. A mark that goes in a refresh (an update installed) fades the
  same way; one that arrives fades in.
- **Delete.** Deleting a shortcut or a gallery entry uses Luna's pixel dust, as deleting
  does everywhere. A shortcut fades (150 ms, `--exit`) before the grid closes the gap.
  After a widget is recycled, its gallery row fades out and the remaining rows and
  bubble tiles glide into place.
- **One shade.** A removed tile keeps one opacity; hover and focus show on its outline,
  as on active tiles.

## Sources

- Emil Kowalski, [Great animations](https://emilkowal.ski/ui/great-animations) and
  [7 practical animation tips](https://emilkowal.ski/ui/7-practical-animation-tips): ease-out,
  under ~300 ms, never from `scale(0)`.
- web.dev, [Choosing the right easing](https://web.dev/articles/choosing-the-right-easing) and
  [Asymmetric animation timing](https://web.dev/asymmetric-animation-timing/): exits faster.
- Material Design 3 easing tokens (emphasized decelerate / accelerate), as implemented in
  [Flutter's Easing](https://api.flutter.dev/flutter/material/Easing-class.html).
- Apple, [Designing Fluid Interfaces (WWDC18)](https://developer.apple.com/videos/play/wwdc2018/803/):
  interruptible, redirectable motion; springs without bounce by default.
- [12 principles for game animation](https://www.gamedeveloper.com/game-platforms/12-principles-for-game-animation)
  and [Pixelblog 8: Intro to Animation](https://www.slynyrd.com/blog/2018/8/19/pixelblog-8-intro-to-animation):
  anticipation, follow-through, one-pixel moves.

## Size changes never relayout what's inside

When the bubble grows or shrinks (the picker opening, a widget appearing), only the glass, a
plain rounded shape, changes size. Everything on it is laid out once at full size. The clip's
edge follows the glass by a translate, and its contents move back by the same amount, so the
GPU reveals and hides them and they never move or get laid out again. That took the picker's
repaints from about 250 to about 130 per opening, and the text no longer moves at all. The
words of a panel that's leaving fade first (0.1 s), so the glass shrinks back over nothing.
