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
   widget) opens with the same motion (`--bubble-open-time`, 0.5 s) and closes with the same
   sink (0.42 s), whether you press Back or click elsewhere. Its window hides when that
   motion has ended (`sinkIntoLuna` in `chat.js`), never on a timer that could cut it off.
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
settles to the new size. Windows' reduced-motion setting skips the changeover.

To-do rows that change position glide vertically for 220 ms with `--move`, starting from
where they are on screen. During a drag, the held row follows the pointer vertically
and the other rows glide around an outlined landing slot. Dropping or canceling settles
the held row from where it was released, without bounce or scale. The grip hides
immediately on pointer release, independent of the landing glide. It can reappear when
the pointer moves again or the user returns to keyboard navigation. With reduced motion,
the list previews and applies the new order in place. Task deletion keeps its pixel
dust; the Undo notice then enters with a short fade and translation above the add field.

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
