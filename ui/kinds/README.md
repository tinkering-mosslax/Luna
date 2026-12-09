# Kinds of bubble

Every bubble in Luna's menu is either a link (a website or an app) or one of these
kinds. Each kind is a folder here. Make a new folder, and the kind is in **Settings, Bubbles,
Add a bubble** the next time you open it. Kinds other people share arrive as downloads
instead (see [Sharing a kind](#sharing-a-kind)).

```
kinds/
  your-kind/
    kind.json      what it's called
    view.html      what it shows in Luna's bubble
    icon.png       its picture in her menu (optional)
    animations/    things Luna herself can act out for it (optional: see Animations)
```

The folder's name is the kind's id: lowercase letters, digits and dashes only.

## Rules for agents making or changing a kind

You are adding or changing one bubble, not changing Luna. Follow these exactly:

1. **A new kind: one new folder.** Make a new folder here whose name isn't taken yet, and
   create files only inside it: `kind.json`, `view.html`, `icon.png`, any
   `animations/`, and any scripts, styles or pictures the page needs.
2. **Changing a kind: only the folder you were asked to change.** Settings' **Edit
   widget** names it. Keep its folder name (its id) and `file`, so existing bubbles and
   their files keep working, and raise its `version`.
3. **Touch nothing else.** Don't change, move or delete any other kind's folder, this
   README, Luna's kit, her settings (`config.json` one folder up), the files bubbles keep
   in Documents\Luna, or Luna's own program or source code. If the kind seems to need
   something from Luna that the kit below doesn't offer, say so instead of changing Luna.
4. **Check it.** The kind is listed in **Settings, Bubbles, Add a bubble** (Luna reads
   this folder each time it opens). Tell the user its folder's name.

## kind.json

```json
{
  "name": "Habit tracker",
  "about": "Days in a row, one tap a day",
  "file": "Habits.md",
  "reminders": "checklist",
  "desktopNotices": false,
  "version": 1
}
```

- `name`: what it's called in Settings, and a new bubble's name.
- `about`: one short line for the gallery.
- `file`: the file a bubble of this kind keeps. A new bubble's file goes in Documents\Luna
  under this name, unless you choose another place. Plain text (Markdown, a list, JSON) is
  best: you, an editor and the agents can all read and change it. Each widget has one
  bubble, so one file: keep several lists or pages inside it (tabs, say), not in several bubbles.
- `reminders` (optional): `"checklist"` if its file is a Markdown checklist whose to-dos may
  have a time, written at their end: `(by 2026-12-05 17:00)`, `(by 2026-12-05)` or
  `(by 17:00)` (today). Luna minds those times even while the bubble is closed: she says
  so an hour before; from ten minutes before she leaps at your pointer and swats at it
  until it's ticked off; and she shows "Due" over her head until it's done. Luna reads
  only these written forms; a page that accepts times as people say them ("by friday
  5pm") turns them into these forms itself. A to-do can repeat, written before its time: `(every day)`, `(every weekday)`, `(every week)` or
  `(every month)`. Ticked, Luna notes the day (`(every day, done 2026-12-01)`) and brings
  it back unticked the next time round, with any date it has moved on, open or not. Her
  menu bubble shows how many are left to do.
- `desktopNotices` (optional, Windows): `true` lets a separate program of yours tell Luna
  something for this kind's bubbles while they're closed (see [Notices while it's
  closed](#notices-while-its-closed)).
- `preload` (optional): `true` to let Luna load the page out of sight before its bubble
  is chosen (when her bubble is first prepared and each time her menu comes out), so it
  opens with its content drawn. Its file is read while the page loads. The page must call
  `luna.keepWarm` and `luna.ready()`. Opening is never delayed: an open before the page
  is ready shows it as it is. Leave it off unless the page is slow to fill.
- `needsLuna` (optional): oldest stable Luna release you support, in `major.minor.patch` form.
  A Luna that understands this field refuses to install or open an incompatible widget.
  Builds predating this field cannot enforce it; feature-detect bridge methods when supporting them.
- `network` (optional): up to eight exact HTTPS domain names, for example
  `["api.example.com"]`. Settings shows these before **Allow and add**. People can
  review or revoke access on the widget's card. Subdomains need separate entries.
- `background` (optional, with `network`): a page in its folder, such as `"worker.html"`,
  that keeps working while Luna runs, even with the bubble closed (see [Working while
  it's closed](#working-while-its-closed)). It's allowed together with the sites.
- `version`: a whole number, 1 or more. Raise it whenever you change the kind: a download
  with a higher version shows **Update** in **Add a bubble**. Luna never changes kinds on her
  own, and app updates never replace kind files.

## view.html

A normal web page, filling Luna's bubble (whatever size you've made it: lay it out in the
window's height, with anything long scrolling inside). Before your page runs, Luna puts in
her kit:

- her look: her font and colours (light and dark), and ready-made pieces: `.rows` (a list),
  `.tabs` (a row of pill tabs: buttons with `aria-selected="true"` on the one you're on),
  `.check` (her on/off light), `.field` (a text box), `.btn`, `.btn.small` and
  `.btn.primary`, `.icon-btn`, `.muted`, `.empty`, and `.danger` for deleting (red, the one
  colour in Luna). Or style your own on her colours: `var(--text)`, `var(--muted)`,
  `var(--hair)`, `var(--well)`, `var(--accent)`, `var(--danger)`.
- `luna`, the one way the page talks to her:

| | |
| --- | --- |
| `luna.ready()` | say your first view is drawn (including empty or error states); a `preload` page is paused out of sight after this |
| `await luna.read()` | the file's text ("" if there isn't one yet) |
| `await luna.write(text)` | save the file |
| `await luna.preferences()` / `await luna.preferences(text)` | read or save a separate, private string (32 KiB max; empty until saved). Use it when another program owns the bubble's file. Wait for the save to finish before showing it as saved. |
| `luna.changed(fn)` | `fn(text)` when the file changes elsewhere (an agent, an editor) |
| `luna.keepWarm(fn)` | opt in to keeping this page, paused out of sight, while the bubble is closed or another panel is shown (requires a versioned kind). `fn(false)` when it's put away; `fn(true)` when it's shown again. While put away, stop timers, polling and alerts; you may still finish loading and drawing, but saves, `say` and `hop` are ignored. Opening another widget, or a new version, still recreates it. |
| `luna.say(text)` | a few words from Luna, under the page |
| `luna.hop()` | Luna hops, for something worth a little celebration |
| `await luna.animate(name, text)` | Luna herself plays this kind's `animations/<name>` once, then says `text` (optional) beside her. `true` if the animation was found. See [Animations](#animations). |
| `luna.desktopNotices` | `true` if Luna shows notices left for this bubble while it's closed (see [Notices while it's closed](#notices-while-its-closed)) |
| `await luna.fetch(url)` | GET a text reply from an approved public HTTPS site while open. Returns `{ status, ok, contentType, url, text, json() }`. No credentials, custom ports, redirects, cookies, custom headers or request bodies. Max 4 MiB and 60 requests a minute per widget. Only while the bubble is open on screen. |
| `luna.openLink(url)` | Open an HTTP(S) article in the default browser directly from a click. |
| `luna.reportError(message)` | Show a short diagnostic on this bubble's Settings card. Don't include secrets or full URLs. |
| `luna.version` | Luna's host version, available after the initial host handshake. |
| `luna.background(fn)` | a background page only: `fn()` each time Luna gives it a moment to work, every 10 seconds or so |
| `luna.cache.write(name, text)`, `.read(name)`, `.list(folder)`, `.fetch(url, name)` | a background page only: its own files beside the widget (see [Working while it's closed](#working-while-its-closed)) |
| `await luna.notify(notices)` | a background page only: replace its bubble's desktop notices (with `desktopNotices`) |
| `await luna.poof(el)` | deleting: `el` goes up in a puff of her pixel dust and its space closes up (then take it out) |
| `luna.menu(at, items)` | a small menu at the pointer (`at`: a right-click's event) or under a button (`at`: the element); items `{ label, act, danger }`, a danger one (deleting) in red. Arrow keys move through actions; Esc closes the menu and returns focus to its opener. |

Your page is sealed off. It can't use the network directly or reach other files or agents, and it can
only read and write its own bubble's file and private preferences. Preferences stay with
its kind ID and file target when you close the bubble or update the kind. Put everything it needs (scripts, styles,
pictures) in the page or in its folder; refer to files beside it by name (`pic.png`).

Keep it like the rest of Luna: few words, no emojis, her colours only, and calm motion that
means something.

## Animations

A kind can give Luna short pixel animations to act out on the desktop: she plays one in
place of her own picture, then goes back to what she was doing. Each is two files in the
kind's `animations/` folder, named alike:

```
animations/
  cheer.png    the frames, stacked top to bottom, each `width` by `height` pixels
  cheer.json   {"width": 40, "height": 24, "anchor": [10, 6], "frame_ms": 80}
```

- Draw at Luna's own pixel size: her sprite is 19 by 15 pixels; Luna scales the frames up
  exactly as she scales herself. `anchor` is where her own top-left corner is in a frame,
  facing right (Luna mirrors it when she faces left or near a screen edge).
- A frame is 19 to 96 pixels wide and 15 to 48 high, with room for Luna at the anchor.
  At most 48 frames, 32 to 250 ms each, 2.4 seconds in all; the PNG at most 512 KB, not
  animated (APNG). The name is lowercase letters, digits and dashes.
- It's pictures and timing only: nothing in it runs. A file that breaks a rule is skipped
  (her words still appear). With **reduce motion** on in Windows, she shows only the words.

The page plays one with `luna.animate("cheer", "Done!")` while it's open. While it's
closed, a program can ask for one in a notice (below). The files stay in the kind's
folder, never in Luna: removing the bubble stops any it's playing, and deleting or
updating the kind takes its animations with it.

## Working while it's closed

The bubble's page runs only while it's open. A widget that must keep something current
(scores, a feed) can name a background page in `kind.json`:

```json
{ "network": ["api.example.com"], "background": "worker.html", "desktopNotices": true }
```

People allow it together with the sites: **Allow and add** says the widget keeps working
while Luna runs. Luna then keeps that page running out of sight, with her kit, while she
runs and the bubble is on her (not taken off). Revoking the sites, removing the bubble or
deleting the widget stops it; an update restarts it, and an update that newly adds a
background page asks again before it runs.

The page may use `luna.read`, `luna.write`, `luna.preferences`, `luna.fetch` (the allowed
sites; the same 60 requests a minute as the open page) and `luna.reportError`, and
these, which only a background page has:

- `luna.background(fn)`: Luna calls `fn()` every 10 seconds or so. Do the work then, or
  when it's due; a hidden page's own timers may be slowed to once a minute.
- `luna.cache`: files of its own beside the widget, kept through updates and deleted
  with it. `write(name, text)` and `read(name)` (`null` if missing) for text;
  `list(folder)` gives the names in one folder; `fetch(url, name)` downloads a picture
  from an allowed site straight into the cache and keeps it only if it really is one
  (PNG, JPEG, GIF or WebP, at most 256 KB, matching its name's ending). Names are
  lowercase, at most three parts (`logos/123.png`), ending in `.png`, `.jpg`, `.gif`,
  `.webp`, `.js` or `.json`; at most 2 MB a file, 64 MB in all. **The widget's pages
  load cache files by name like their own** (`<img src="logos/123.png">`, a script),
  although the widget's own files of the same name come first.
- `luna.notify(notices)`: with `desktopNotices`, replace the bubble's notices with this
  list, in the form below (without the `version` wrapper).

It can't speak, hop, open links or show menus: nothing on it is seen.

## Notices while it's closed

A background page (above), or a separate program of yours, can leave Luna a note for
news while the bubble is closed (a parcel arrived, a build finished). Luna never starts,
installs or updates a separate program. Set `"desktopNotices": true` in `kind.json`, then have the
program write the bubble's notices, replacing the file in one step (write a new file, then
rename it over the old):

```
%APPDATA%\luna\widget-notices\<key>.json
{"version": 1, "notices": [{"id": "arrived", "issuedAt": 1780000000000, "text": "Your parcel is here", "animation": "cheer"}]}
```

- `<key>` is the lowercase hex SHA-256 of the compact JSON array `["<kind id>", "<bubble's
  target>"]` (the target as saved in Luna's `config.json`), so each bubble has its own file.
- `id`: lowercase letters, digits and dashes, at most 40. `issuedAt`: when, in Unix
  milliseconds. `text`: at most 120 characters. `animation` (optional): a name from the
  kind's `animations/`.
- Luna checks every few seconds and shows each notice once (by `id` and `issuedAt`), one at
  a time. She ignores notices from before she started, older than 30 seconds or from the
  future, and any for a bubble that was removed or a kind without `desktopNotices`. The
  file is at most 16 KB and 24 notices.
- She shows them beside an open chat or panel without taking the focus, and for a moment in
  place of her working dots; the agent's work carries on. Replies and requests for your OK
  come first. Windows only.

## icon.png

About 64 by 64 pixels, on a transparent background. Luna redraws it in her line style: she
keeps its outline, and anything inside it in a clearly lighter or darker colour. A solid
shape with light marks in it works well.

## Sharing a kind

A kind is shared as one file, `<id>.lunawidget`, packed from its folder by Luna's
[`tools/pack-widget.js`](../../tools/pack-widget.js):

```
node tools/pack-widget.js path\to\your-kind [output folder]
```

The folder's name is the id. Everything in it goes in (subfolders too) except hidden files;
it needs `kind.json` with a `version` and `view.html`, at most 64 files and 4 MB packed.
Inside, the file is JSON: `{ "luna": 1, "id": "your-kind", "files": { "kind.json": "<base64>", ... } }`.
`luna` is the format's version, the key Luna looks for.

Whoever downloads it needs to know nothing about this folder. Their browser saves the file
in Downloads; while **Settings, Bubbles, Add a bubble** is open, Luna lists it there, by name,
marked **New** (the mark fades once hovered). **Add** installs it into this folder, adds the
bubble, and moves the download to the Recycle Bin, so one copy remains. A later download
with a higher `version` shows **Update** and replaces the kind's folder; the files its
bubbles keep stay at their existing paths, including files saved inside the widget folder.
If the package tries to supply a file at a saved file's path, Luna rejects the update.
If a download changes after Luna shows it, Add or Update waits for you to choose again.
A download Luna can't read, or one
whose files would land outside its own folder, never appears.
