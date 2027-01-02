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
   widget) uses the same 0.7 s entrance once the panel is ready, including **Widget Settings**
   from a bubble's right-click menu. Chat's soft top and bottom edge costs a redraw of the
   whole list in every frame, so it is off while the panel grows and fades in after (0.16 s).
   The menu fades over 110 ms as the panel grows; an ordinary widget page can load while
   the entrance runs. Every panel closes with the same
   sink (0.42 s), whether you press Back, click elsewhere, or open the full page from an
   embedded website panel. Its window hides when that motion has ended (`sinkIntoLuna`
   in `chat.js`), not on a fixed timer that can cut the animation short. Once dismissal
   starts, the glass keeps its layout size even if content is removed or settings reload.
   If you close mid-entrance, the exit takes over at the current glass scale and opacity;
   text fades from its current opacity and is gone before the glass shrinks.
   When Back returns to the row, the host hides the panel first, then
   lets the row appear on the side it will actually occupy. A row that was already out beside
   the panel turns back to its usual side, unless the pointer is on one of its bubbles (resting
   on Luna herself doesn't hold it). It sets off 0.1 s into the panel's sink, easing in and
   out (0.38 s a bubble), so it comes round her as the last of the panel goes in. A turn always
   finishes before another can begin.
   **What's over her head comes out of her and goes back into her** (`cat_native/presence.rs`): the
   working dots, **Reply**, **Review request**, a widget's message and her own words, all alike. It
   grows from a small drop at her head (a no-bounce spring, settled in 0.3 s) and sinks back in
   (0.14 s, accelerating); its ink fades in once there is room and never scales. The moment a panel
   is asked for it sinks in and grows out on Luna's other side (`panel_side`), all within about a
   third of a second, so it is never in two places and never slides across her. As the panel
   closes it sinks in, and it grows out over her head once the window is hidden; if its place is
   the same with and without the panel it doesn't move at all. A clicked one sinks in at the click
   and comes out beside its panel; one that is already beside the panel stays there while you go
   from chat to chat. Opening a chat hides them until it's known which chat, unless several have
   replied: then something is left to show whichever it is. Interrupted, it turns round from
   wherever it is. It shares no spot with the menu's row: it waits inside her until the row has
   tucked in (0.2 s, however many bubbles) or turned to her other side.
   Opening never makes a button look chosen: a focus ring shows only once you use Tab or the
   arrow keys (`by-keys` in `chat.js`), though the focus itself still moves for the keyboard.
5. **Interruptible.** Height, hover and position follow their targets continuously, so a
   change mid-flight bends the motion instead of restarting it.
6. **Luna moves like a cat, at pixel scale.** Anticipation before actions (a crouch before
   a jump, a bottom-wiggle before a pounce), follow-through after them (a one-pixel settle
   on landing), and no breathing loop (on a sprite her size it reads as jitter). Her
   laptop comes out in three quick steps (80 ms each: hugged, swept down, lid open) and
   goes back quicker (60 ms each); she types in bursts with pauses, not a steady loop.
7. **Respect "Show animations in Windows".** When it's off, things appear in place.
   Summoning normally uses a brief crouch, a distance-bounded leap and a landing
   without opening or focusing a panel. Measure the flight and an explicit Chat
   open separately.
8. **Move around an exclusive display without taking focus.** The typing pose ends
   before the laptop closes. Luna runs into view from a nearby screen edge and eases
   to a stop; only the visible arrival is animated because the game owns the original
   display. With Reduced Motion she fades in at the destination instead. The agent
   never pauses for this choreography.

Menus and conversation search use a solid inner surface so the outer glass never puts
background words behind menu text. Floating dropdowns enter with a short translation
and fade, without scaling labels. When dismissed, the Project, Worktree and Conversation
lists stop taking input immediately. Over 190 ms their far edge is clipped in toward
the opener while they fade and drift a few pixels back; labels are never scaled. The
native widget action popup uses the same exit for Escape and outside presses. The inline
command/model list folds and fades in 165 ms, while Library and agent row actions keep
their short inline collapse and widget-kit menus keep their existing fade. Reduced Motion
skips the exits. A panel or window that is being replaced can disappear with its own
transition rather than holding up navigation. Widget menus move focus to the first
action and use arrow keys within the menu; in-widget menus return focus to the opener
on Escape.

The Ctrl+F bar fades down into place at the top right of the transcript (160 ms) and
fades back up on Esc (145 ms). It floats over the transcript; nothing resizes or
moves when it opens. A match in older history crossfades in as a short slice of real chat
bubbles; moving between nearby matches scrolls smoothly, and a match more than a
screen away jumps with the same short fade. Clearing the query or closing the bar
leaves the chat where it is. Reduced Motion swaps at once.

Native status bubbles use a roughly 220 ms changeover for ordinary status changes.
A reply preview times its entrance by the farthest glass edge's travel in logical
pixels (about 150 ms for a short preview, 185 ms for a larger one, capped at 228 ms).
The collapse takes 80% of the equivalent entrance time. The glass responds earlier
but starts and stops without a step, and the unscaled text crossfades while it grows.
The text is softly clipped at the moving edge so no empty, expanded balloon flashes
before the preview. The same surface stays
visible and clickable. Dots, labels and previews share one centre over Luna's
resting position (an even width on whole pixels), so nothing steps sideways when one
replaces another or during the changeover. A hovered reply grows from the resting
pill, not from the pointer's entry point. A one-line label widens it without growing
taller; only extra lines need more height. The reply pill takes the pointer over its
whole resting place from the start of its entrance. The whole pill remains in the preview; monitor edges can constrain the
expansion, but entering from different sides doesn't change the path. If hover
reverses mid-move, the shape and both labels continue from their last painted state.
If a teaser expires during hover, leaving first closes it to **Reply**. Only once
the pill is back does the notice hand off to the unread state or the next reply,
without replaying the pill's entrance. The **Due** pill's hover preview behaves the same
way. The update announcement doesn't fade while the pointer is on it; once its fade has
begun, it finishes. The carried chat is likewise kept to an even
width centred on her. Windows' reduced-motion setting skips the changeover.

**Review request** doesn't change its words on hover. Its shadow begins to deepen as the pointer lands, then after a 35 ms pause the pill sinks into
Luna (0.14 s,
accelerating: it shrinks toward its tail and fades) as Luna opens the original
approval panel in its own window. It measures the cards before the entrance,
fits the compact window to the monitor's work area, and anchors the tail to Luna
independently of WebView resizing. It grows out on its final side rather than
crossing afterward. If the chat must
tuck away to make room, the approval waits for the tuck to finish. A new pill waits
until the chat has finished closing, but an already visible pill stays on its side
through the tuck. Luna sends the initial cards with the approval window so its
first layout does not wait for a separate snapshot call. Once an agent works while
Chat is away, Luna prepares one hidden review window and waits for its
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
The glass and its tail grow and fade as one layer, pointing toward Luna whether
the panel is above or below her. The unscaled contents fade in after the glass
has reached its full size. Only transforms and opacity animate on opening, so the
browser can composite the entrance without a new outline to paint on each frame.
Only the empty glass moves, never the bubble around it: that redrew every word on every frame.
The glass and contents use continuous curves rather than holding at 30 positions per second.
The display and renderer still decide how many frames you see. `bubble-in` and `morph-out`
have no keyframes; they only time the motion for `chat.js`.
When switching pages inside an open panel, the glass evaluates its spring from elapsed time
instead of approximating it one frame at a time. The header uses the same spring rate.
The glass itself fades as it grows or shrinks, instead of fading the entire panel as a layer.
The entrance and exit still animate during games and full-screen video, unless Reduced Motion is on.
The animation no longer waits for JavaScript to advance after a missed frame. The
nominal entrance is 700 ms; this cannot guarantee frames if the system compositor
itself stalls. Closing scales the glass the same way. Reduced motion skips the entrance.
Before any close hides its window, the page is *parked* (`parkBubble` in `chat.js`):
no entrance, close or side classes, nothing animating, transparent, and two frames
so that state is drawn before the hide. A hidden WebView keeps its styles and last
frame; a bubble hidden mid-close could restart its close when shown again (the chat
shrinking from full size, then opening), and one hidden while still drawn (Reduced
Motion's instant close) could flash on the next show. A review that moves inline parks
and hides at once, so it never covers the card.
Chat, the floating review and the widget popup set `DWMWA_TRANSITIONS_FORCEDISABLED`,
so Windows doesn't add its own zoom-fade on a window's first show; with Animation
effects on, that made a panel look like it opened twice.
A press inside the final glass footprint during the entrance is not an outside click.

In the separately distributed To-do widget, rows that change position glide vertically for 220 ms with `--move`, starting from
where they are on screen. During a drag, the held row follows the pointer vertically
and the other rows glide around an outlined landing slot. Dropping or canceling settles
the held row from where it was released, without bounce or scale. The grip hides
immediately on pointer release, independent of the landing glide. It can reappear when
the pointer moves again or the user returns to keyboard navigation. With reduced motion,
the list previews and applies the new order in place. Task deletion keeps its pixel
dust; the Undo notice then enters with a short fade and translation above the add field.

## Widget Library

**+ → Widget Library** is a list, not a draggable copy of the
desktop launcher. Active and archived entries retain their labels and icons during a
change; a failed save restores the previous state. The action menu and confirmation
animate their height on the same surface. Confirmed deletion fades and collapses the
row before the Library removes it; the panel follows the layout while it moves. Dedicated detail and add pages use Luna's existing height
transition; Update can appear without moving keyboard focus. Reduced motion skips
the transitions.

The separate desktop popup holds the native row in place. A press inside Chat closes
only the popup; a press on the desktop outside both also dismisses Chat.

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

## Sending a message

The conversation moves as one block (`glideRows` in `chat.js`). When your message, the
typing dots, a reply, or a new line of a streaming reply joins the end of a conversation
you are following, or the composer shrinks after a long message, every row on screen
moves by the same distance. So the change is applied at once and the whole transcript is
drawn back where it was by one shared offset (`translate` on the rows near the view: FLIP; not an inherited CSS variable,
which would restyle every word in the transcript each frame). Only the part of a streaming
reply after its last finished paragraph is read and drawn again (`updateReply`). A
critically damped spring (ω 15/s) brings it to zero in about 0.3 s, without overshoot. A
change mid-glide adds to the offset and keeps the spring's speed, so a send followed a
few milliseconds later by the typing dots, or a reply wrapping onto new lines while it
streams, bends the motion instead of stalling, snapping or restarting. New rows only fade
in (0.26 s): they rise with the rest from behind the composer. After a long message the
rows wait up to 0.25 s for the sent message, so they go straight to where both changes put
them instead of down and then up. Following the end goes by where rows will sit, never
past the latest message. History, reopened chats and edits never animate (every row of
a transcript put on screen whole is marked `no-anim`: the opening's `.instant` reset
restarts CSS animations inside the bubble, which otherwise replayed each row's entrance
as a second opening); Reduced Motion
moves nothing, and looping indicators (the typing dots, a working dot) stand still: the
global reduced rule runs every animation once, since an infinite loop shortened to
0.01 ms restarts each frame at a random phase and strobes. The transcript reserves space for a layout scrollbar even before it
overflows, so streaming a longer reply doesn't move messages sideways or rewrap
previous lines. `tests/ui/send-motion.js` samples vertical motion and both horizontal edges
as a reply crosses the scroll threshold.

## Moving between pages on the same glass

A widget's page, its Settings, Chats, a Customize conversation, and New Widget's
pages (Chats, naming, Widget Library) all change the same way: `pageTransition` in
`chat.js`. Anything the next page needs (its settings, saved chats, the chat's
selection) is loaded first, while the current page stays as it is. Then the change
is applied in one step inside a View Transition, and the old page's picture
crossfades into the finished new page in 0.16 s (`--move`). There is never a
"Loading" frame, an empty list that fills in, a page that swaps its words halfway
through a fade, or bare glass between pages. If you navigate while the panel is
still opening, the page change takes over; the destination does not replay the
panel's entrance fade. The working dots and **Reply** do the same while the panel is out: the
chat they lead to, a widget's or the ordinary one, crossfades in place of the one on screen
(`swap` in `present`), and counts as read once it's fully there.

Choosing a chat under **Open chats** moves the highlight at once. Everything under **Project** keeps
its place and words until the chat has taken over (`leavingPicker` in `chat.js`).

The page is pictured inside the glass (`.clip-inner`), not with the glass itself.
A change of size still springs as usual, and the pictures are cut to the glass's
live edge (`--page-cut-*`). The old and new pictures
keep their own size, so neither is stretched. The sheets' own CSS transitions are
switched off for the swap (`panel-swap`), so nothing slides underneath the crossfade.
Clicks during it reach the new page. The page header (Back, the title) is its own layer
(`nameHead`): when the glass changes height it rides the glass's edge on the glass's own
spring curve (a CSS `linear()` sampled from it), so Back never fades out in one place and
in at another. The chip, Back, and selecting a row in Open Chats all use the
same page transition. Selecting a row prepares the transcript while the picker is
still visible, then reveals it and focuses the composer, even for the current
chat. Back from Settings → Chats shows the mounted Settings straight away, while
ordinary Chat restores behind it; Back from a conversation's list returns to that
conversation. Removing a row from Open Chats or deleting a chat from a widget's
Chats list fades and folds it in about 200 ms. The other rows close the gap without
a slide sideways, bounce, or a second jump. The row only moves after removal is
confirmed. Reduced Motion skips the fold and swaps pages at once.
`tests/ui/page-motion.js` freezes
these changes every 20 ms and checks for flashes, blank frames, and a dimming Back
control.
