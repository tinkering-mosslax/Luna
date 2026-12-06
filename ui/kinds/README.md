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
```

The folder's name is the kind's id: lowercase letters, digits and dashes only.

## Rules for agents making or changing a kind

You are adding or changing one bubble, not changing Luna. Follow these exactly:

1. **A new kind: one new folder.** Make a new folder here whose name isn't taken yet, and
   create files only inside it: `kind.json`, `view.html`, `icon.png`, and any scripts,
   styles or pictures the page needs.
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
  "version": 1
}
```

- `name`: what it's called in Settings, and a new bubble's name.
- `about`: one short line for the gallery.
- `file`: the file a bubble of this kind keeps. A new bubble's file goes in Documents\Luna
  under this name, unless you choose another place. Plain text (Markdown, a list, JSON) is
  best: you, an editor and the agents can all read and change it.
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
| `await luna.read()` | the file's text ("" if there isn't one yet) |
| `await luna.write(text)` | save the file |
| `luna.changed(fn)` | `fn(text)` when the file changes elsewhere (an agent, an editor) |
| `luna.say(text)` | a few words from Luna, under the page |
| `luna.hop()` | Luna hops, for something worth a little celebration |
| `await luna.poof(el)` | deleting: `el` goes up in a puff of her pixel dust and its space closes up (then take it out) |
| `luna.menu(at, items)` | a small menu at the pointer (`at`: a right-click's event) or under a button (`at`: the element); items `{ label, act, danger }`, a danger one (deleting) in red. Arrow keys move through actions; Esc closes the menu and returns focus to its opener. |

Your page is sealed off. It can't reach the internet, other files or the agents, and it can
only read and write its own bubble's file. Put everything it needs (scripts, styles,
pictures) in the page or in its folder; refer to files beside it by name (`pic.png`).

Keep it like the rest of Luna: few words, no emojis, her colours only, and calm motion that
means something.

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
