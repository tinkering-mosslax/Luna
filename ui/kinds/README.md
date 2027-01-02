# Kinds of bubble

A widget kind lives in its own folder. To test a manual widget in LunaV2, build a
`.lunawidget` from a separate working copy, put it in Downloads, and choose **Settings
→ Bubbles → Install widget file…**. See [Sharing a kind](#sharing-a-kind). The new
in-app authoring UI is still a preview; it does not grant agents access to these folders.

```
kinds/
  your-kind/
    kind.json      what it's called
    view.html      what it shows in Luna's bubble
    icon.png       its picture in her menu (optional)
    animations/    things Luna herself can act out for it (optional: see Animations)
```

The folder's name is the kind's id: lowercase letters, digits and dashes only.

## Rules for making or updating a kind outside Customize

Luna's bounded Customize preview sends a single staged HTML page and a brief to
its supported model, not this package-development directory. For the disposable
editor test, use an unshared widget with an un-attributed label, e.g.
`<p>Old label</p>`, before scripts and styles. Keep switches only the reviewed
revision and doesn't rewrite its saved file.

When developing or packing a widget separately, you are adding or changing one bubble, not changing Luna. Follow these exactly:

1. **A new kind: one new folder.** Make a new folder here whose name isn't taken yet, and
   create files only inside it: `kind.json`, `view.html`, `icon.png`, any
   `animations/`, and any scripts, styles or pictures the page needs.
2. **Changing a kind: use a separate working copy.** Keep its folder name (its id)
   and `file`, so existing bubbles and their files keep working, and raise its
   `version` before packing an update. Never use the installed folder as a draft.
3. **Touch nothing else.** Don't change, move or delete any other kind's folder, this
   README, Luna's kit, her settings (`config.json` one folder up), the files bubbles keep
   in Documents\Luna, or Luna's own program or source code. If the kind seems to need
   something from Luna that the kit below doesn't offer, say so instead of changing Luna.
4. **Check it.** Pack and test the widget against disposable data before using it
   with a live file. Tell the user its folder name and package version.

## kind.json

```json
{
  "name": "Habit tracker",
  "about": "Days in a row, one tap a day",
  "file": "Habits.md",
  "reminders": "checklist",
  "desktopNotices": false,
  "bubble": false,
  "version": 1
}
```

- `name`: what it's called in Settings, and a new bubble's name.
- `about`: one short line describing what this widget does.
- `file`: the file a bubble of this kind keeps. A new bubble's file goes in Documents\Luna
  under this name, unless you choose another place. Plain text (Markdown, a list, JSON) is
  best: you, an editor and the agents can all read and change it. Each widget has one
  bubble, so one file: keep several lists or pages inside it (tabs, say), not in several bubbles.
- `reminders` (optional): `"checklist"` if its file is a Markdown checklist whose to-dos may
  have a time, written at their end: `(by 2026-12-05 17:00)`, `(by 2026-12-05)` or
  `(by 17:00)` (today). Luna minds those times even while the bubble is closed: she says
  so an hour before; from ten minutes before she leaps at your pointer and swats at it
  until it's ticked off; and she shows "Due" over her head until it's done (your widget can
  say that itself: see [Messages over Luna's head](#messages-over-lunas-head)). Luna reads
  only these written forms; a page that accepts times as people say them ("by friday
  5pm") turns them into these forms itself. A to-do can repeat, written before its time: `(every day)`, `(every weekday)`, `(every week)` or
  `(every month)`. Ticked, Luna notes the day (`(every day, done 2026-12-01)`) and brings
  it back unticked the next time round, with any date it has moved on, open or not. Her
  menu bubble shows how many are left to do.
- `desktopNotices` (optional, Windows): `true` lets a separate program of yours tell Luna
  something for this kind's bubbles while they're closed (see [Notices while it's
  closed](#notices-while-its-closed)).
- `bubble` (optional, Windows): `true` lets the widget put short messages of its own over
  Luna's head (see [Messages over Luna's head](#messages-over-lunas-head)).
- `preload` (optional): `true` to let Luna load the page out of sight before its bubble
  is chosen (when her bubble is first prepared and each time her menu comes out), so it
  opens with its content drawn. If it keeps a file, Luna reads it while the page loads. The page must call
  `luna.keepWarm` and `luna.ready()`. Opening is never delayed: an open before the page
  is ready shows it as it is. Leave it off unless the page is slow to fill.
- `needsLuna` (optional): oldest stable Luna release you support, in `major.minor.patch` form.
  A Luna that understands this field refuses to install or open an incompatible widget.
  Builds predating this field cannot enforce it; feature-detect bridge methods when supporting them.
- `network` (optional): up to eight exact HTTPS domain names, for example
  `["api.example.com"]`. Settings shows these before **Allow and add**. People can
  review or revoke access on the widget's card. Subdomains need separate entries.
- `background` (optional): a page in its folder, such as `"worker.html"`,
  that keeps working while Luna runs, even with the bubble closed (see [Working while
  it's closed](#working-while-its-closed)). It's allowed together with any `network` sites.
  (Older Lunas run it only if it names at least one site.)
- `version`: a whole number, 1 or more. Raise it whenever you change the kind: a download
  with a higher version offers **Update** on the installed widget's card in Settings.
  Luna never changes kinds on her own, and app updates never replace kind files.

## view.html

Luna checks for external kept-file changes only while the widget is visible, without overlapping checks for the same view. These checks do not run for private account widgets or website widgets without a kept file.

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
| `await luna.mail()` | The latest emails in the accounts you chose for this widget (see [Accounts in widgets](#accounts-in-widgets)) |
| `luna.openLink(url)` | Open an HTTP(S) article in the default browser directly from a click. |
| `luna.open()` | Open the original website or app attached to this widget. Requires a click in the live page; does nothing in Preview. |
| `luna.reportError(message)` | Show a short diagnostic on this bubble's Settings card. Don't include secrets or full URLs. |
| `luna.version` | Luna's host version, available after the initial host handshake. |
| `luna.background(fn)` | a background page only: `fn()` each time Luna gives it a moment to work, every 10 seconds or so |
| `luna.cache.write(name, text)`, `.read(name)`, `.list(folder)`, `.fetch(url, name)` | a background page only: its own files beside the widget (see [Working while it's closed](#working-while-its-closed)) |
| `await luna.notify(notices)` | a background page only: replace its bubble's desktop notices (with `desktopNotices`) |
| `await luna.bubble.set(message)`, `await luna.bubble.clear(id)` | show, change or clear a short message of this widget's own over Luna's head (with `bubble`: see [Messages over Luna's head](#messages-over-lunas-head)) |
| `await luna.poof(el)` | deleting: `el` goes up in a puff of her pixel dust and its space closes up (then take it out) |
| `luna.menu(at, items)` | a small menu at the pointer (`at`: a right-click's event) or under a button (`at`: the element); items `{ label, act, danger }`, a danger one (deleting) in red. Arrow keys move through actions; Esc closes the menu and returns focus to its opener. |

Your page is sealed off. It can't use the network directly or reach other files or agents, and it can
only read and write its own bubble's file and private preferences. Preferences stay with
its kind ID and file target when you close the bubble or update the kind. Put everything it needs (scripts, styles,
pictures) in the page or in its folder; refer to files beside it by name (`pic.png`).

Keep it like the rest of Luna: few words, no emojis, her colours only, and calm motion that
means something.

## Accounts in widgets

List the providers and exact permission IDs the widget will ask for. For example, a read-only inbox:

```json
"connect": { "services": ["google", "microsoft"], "uses": ["mail.see", "mail.open"], "why": "Read recent emails here" }
```

Luna shows the account and permission picker before it loads your page. The
**Accounts** part of Widget Settings is native Luna UI: a widget cannot grant or revoke
its own access. Pressing **Update** in Widget Library keeps the access already chosen and adds
none; code changed by Customize or by hand has to be allowed again before it can read anything. The [Mail widget example](../../examples/mail-widget/) also requests
`mail.send`, `mail.change` and `mail.delete`. `calendar.see`, `calendar.change` and `calendar.delete`
(Google only) cover the calendars the person chooses in Luna's own list; see the [Google Calendar example](../../examples/google-calendar/).
`tasks.see`, `tasks.change` and `tasks.delete` (Google only) cover the lists chosen in Luna's own picker; see the
[Google Tasks example](../../examples/google-tasks/). Other service IDs require separate integrations.

Use `{ refresh: true }` with `luna.mail()`, `luna.calendar()` or `luna.tasks()` on an
explicit Refresh action to check the provider instead of using the recent in-memory
result. Keep the default for ordinary opening. For visible updates, the
optional `luna.watchAccount(read, apply, ready)` helper schedules one check at
a time and backs off on errors; use `ready` to protect drafts and other local
interaction. Luna asks Google for a task list at most about every 30 seconds this way;
checks in between get the last answer. Checking while closed is a native, user-owned setting, not a widget
API. Neither mode changes access permissions.

- `await luna.tasks()` returns `{ accounts, tasks, problems, more }`. Accounts are
  `{ id, email, service, can, lists: [{ id, title }] }`. Tasks are `{ account, list, id, title,
  notes, due, completed, parent, position }`, where `due` is a date (`YYYY-MM-DD`) or null and
  `position` sorts as text among tasks with the same `parent`.
- `luna.taskAdd({ account, list, title, notes, due, completed, parent, previous })`,
  `luna.taskEdit({ account, list, id, … })` (only the fields you pass change; `""` clears `notes`
  or `due`), `luna.taskMove({ account, list, id, parent, previous, to })`, `luna.taskDelete({ account,
  list, id })`, `luna.taskListAdd({ account, title })`, `luna.taskListRename({ account, list, title })`
  and `luna.taskListDelete({ account, list })`. Each works only right after a click or key press in
  your page and resolves to `{ state, why }`: `applied`, `failed`, `cancelled`, or `unknown` when
  Google never confirmed it. Luna never repeats one by herself; neither should you. A new list
  has to be turned on under **Widget Settings → Accounts** before the widget sees it.
- Each `luna.tasks()` problem has `{ account, list, why }`; `more` means part of a list was beyond Luna's read limit.

- `await luna.mail()` returns `{ accounts, mail, problems, more }`. Accounts are
  `{ id, email, service, can }`, where `can` lists the enabled IDs. The list is newest first:
  `{ account, id, from, to, subject, at, unread, starred }`. `account` refers to the account ID and
  `at` is epoch milliseconds. Problems are `{ account, why }`. Pass `folder` (`inbox`, `unread`,
  `starred`, `sent`, `archive`, `spam`, `trash`, or an id from `luna.mailFolders()`, together with its
  `account`), `search` (needs `mail.open`) and `pages` (1 to 8, of 25) for other emails.
- `await luna.mailOpen(account, id)` requires an open grant and a click on a listed message.
  It returns `{ text, files: [{ name, size }], to, others, subject }`. `others` is null when Luna
  can't answer everyone. Use text nodes; never inject message data as HTML.
- `await luna.mailMark({ account, id, as, to? })` (`mail.change`, from a click) marks a listed email
  `read`, `unread`, `star`, `unstar`, `archive`, `inbox` or `spam`, or with `move` puts it in the
  folder `to`. The result is `{ state, why }`.
- `await luna.mailAttach()` opens Windows' file window, from a click, and returns
  `[{ id, name, size }]` to pass as `files: [id]`. Luna keeps the files until the widget closes.
- `await luna.mailSend({ account, to, cc, bcc, subject, text, files })`,
  `await luna.mailSave({ account, id, file })` (`file` is its place in `files`) and
  `await luna.mailTrash(account, id)` ask Luna to show her own confirmation.
  Call from the widget's button, not an automatic retry. To answer or pass on an email, give its ID
  as `answers`, `answersAll` or `forwards`; Luna resolves who an answer goes to. The result is
  `{ state, why }`, with `applied`, `cancelled`, `failed` or `unknown`. On unknown send,
  keep the draft and tell the user to check Sent. Luna will require confirmation of that check.
- `await luna.calendar()` returns `{ accounts, events, more, problems }` for the next 30 days, or from
  `from` to `to` (times with their offset, at most 366 days apart).
  Accounts are `{ id, email, service, can, calendars: [{ id, title }] }`.
  Events are `{ account, calendar, id, title, start, end, allDay, location, notes, repeats, yours,
  guests }`, in order within each calendar. Timed
  events have ISO times with an offset. All-day events have dates (`2026-04-03`): read them as
  local days, and `end` is the day after the last. `more` says Google has others. Only events that
  are `yours` can be edited or moved.
- `luna.eventAdd({ account, calendar, title, start, end, zone, location, notes, repeat })`,
  `luna.eventEdit({ account, calendar, id, all, … })` (only the fields you pass change),
  `luna.eventMove({ account, calendar, id, to })` and `luna.eventDelete({ account, calendar, id, all })`
  work like the task calls above. `start` and `end` go together: two dates, or two times like
  `2026-04-03T18:30` in `zone` (`Intl.DateTimeFormat().resolvedOptions().timeZone`). `repeat` is
  `{ every: "day" | "weekday" | "week" | "month" | "year", times? }`. `all` means every event of a
  series; its days and times can't change that way.
- Drafts and authoring previews have no live account access. Use an independent fake service in tests.
  Account widgets can't declare `network`, `site`, or `background`; their bridge only
  accepts account actions and basic rendering messages. See [Accounts](../../docs/accounts.md).

## Working with a website

A package can declare `"site": { "home": "https://example.com/", "script": "bridge.js" }`.
Use an HTTPS origin with no credentials or custom port, and a UTF-8 script inside the
package (at most 256 KiB). A site-only package can set `"file": ""`; its target is a URL,
not a data file. The signed-in **site** grant is distinct from `network`, which may permit
credential-free requests and image display. The package owns its view, controls and
site-specific script; Luna owns consent, the website window and message delivery.
The website signs the user in inside WebView2. Widgets using the same origin may
share that website session, not each other's bridge or grant. This does not grant
access to Google APIs or turn cookies into API credentials.
An optional `"connect": { "why": "Play your music here" }` puts your own words (at most 90
characters) on the widget's Connect page.

After consent, Luna can warm a website window using its WebView2 profile. It injects the
bridge only in the top-level page at the declared origin. The script defines
`window.__luna.receive(message)` and can call the injected `luna.report(state)` and
`luna.icon(png)`. Support `{action: "report", force: true}` to return a fresh state.
The sandboxed widget page subscribes with `luna.site.state(fn)` and sends bounded JSON with
`luna.site.send(message)` while it is open. `luna.open()` shows the full website from
a click. `luna.site.signOut()` requires a click and tries only cookies applicable to
the site's page; it does not clear unrelated browsing data. A bridge can act on the
signed-in page, so only grant access to packages you trust.
An allowed site widget can optionally register `luna.site.account(fn)` for the Account
button beside Widget Settings. Pass `null` to hide it. Only the active widget body
gets the button; its callback opens the widget's account UI and grants no new access.
Keep sign-out as a separate, confirmed action. **Back** or **Escape** in the Windows website panel returns to its widget and stops watching any unfinished sign-in. The YouTube Music bridge reports `signIn: null` while the account state is unknown, and pairs `signIn: false` with `signedIn: true` only when YouTube confirms it. A missing sign-in button alone is not proof; Luna treats older Music reports without that confirmation as unknown.

Declare `fitContent: true` for height to follow the page until the user resizes it.
Declare boolean `options` as `{id, label, default}` entries. Read `luna.options` and
subscribe with `luna.optionsChanged(fn)`; choices are stored on the bubble.

Revoking the site grant closes the site window. Installing a replacement package requires
site permission again. Customize cannot change the site declaration. Preview never runs
the signed-in bridge, and keeping a package revision with signed-in access requires
review and consent.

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
while Luna runs. A page that contacts no sites can leave `network` out. Luna then keeps
that page running out of sight, with her kit, while she
runs and the bubble is on her (not taken off). Revoking the sites (or **Stop background
work**, when there are none), removing the bubble or deleting the widget stops it; an update restarts it, and an update that newly adds a
background page says so and asks with **Allow and update**.

One press updates and allows: the button reads **Allow and update** when the new version
needs a yes (its website again, since its script may have changed, or anything newly asked
for, which the card lists first). Access someone turned off stays off after an update.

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
- `luna.bubble`: with `bubble`, messages over Luna's head (next).

It can't speak, hop, open links or show menus: nothing on it is seen.

## Messages over Luna's head

With `"bubble": true` in `kind.json`, a widget can keep a short message in the bubble
above Luna: "Due", "3 new", "Rain at 5". It stays while the widget is closed. For news said
once, use a notice instead (below).

```js
await luna.bubble.set({
  id: "due",                 // yours: the same id changes the message
  text: "Due",               // in the bubble
  detail: "Renew passport was due at 5pm",  // said in its place with the pointer on it
  stayOnHover: true,
  clear: "widget",
});
await luna.bubble.clear("due");   // or clear() for all of this widget's
```

- `id`: lowercase letters, digits and dashes, at most 40, not beginning with `luna-`.
- `text`: at most 24 characters. `detail` (optional): at most 120; without it, pointing at
  the bubble says `text` again. Both are plain text on one line: markup shows as typed.
- `stayOnHover` (`true` unless you say `false`): whether it stays with the pointer on Luna
  and her menu out. If it stays, her menu keeps clear of it. If not, it comes back when the
  pointer leaves.
- `clear`, when it goes:
  - `"widget"` (the default): only when the widget clears it. It's out of sight while the
    widget is open, and back when it closes if you haven't cleared it.
  - `"open"`: when the widget is opened.
  - `{ after: 60 }`: after that many seconds, up to a day. Setting it again starts over.
- Clicking the message opens the widget.
- A widget has at most three at once, and at most 20 changes in 10 seconds. Luna shows one
  at a time: the newest whose widget isn't open. A request for your OK, a reply and the
  dots of a working chat come first, and it returns after them.
- You can only change or clear your own. Luna knows which widget is asking.
- They go when the bubble is archived or deleted, or its background page isn't allowed to
  run. Luna forgets them when she quits: set them again from your background page's first
  run. A call that's refused rejects with the reason, so `catch` it.
- To support older Lunas too, check `luna.bubble` exists.

The bubble's page can set messages while it's open; to do it while it's closed, use a
[background page](#working-while-its-closed). A `reminders: "checklist"` widget with
`bubble` and an allowed background page says "Due" itself, and Luna leaves that to it. She
still says it for every other checklist, and still does the rest of `reminders`.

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

Put the `.lunawidget` directly in Downloads. Choose **+ → Install
Widget File…** and select it. Picking only inspects the file; **Add** installs the
widget and adds its bubble, then recycles the download. A later download with a
higher `version` offers **Update** at the top of the Widget Library and in the widget's card. The files its
bubbles keep stay at their existing paths, including saved files inside the widget
folder. A package that conflicts with a saved file is rejected. If the download's
fingerprint changes after selection, choose it again. Invalid packages cannot be
installed.
