# Accounts

Luna needs no account of her own. In **Settings → Accounts**, or in a widget that asks, you can connect Google and Microsoft accounts without configuring a developer project yourself. Use the widget for its own access; use Settings for the shared connection, account-wide limits, or disconnecting it everywhere. You can also see and disconnect the websites your widgets use. YouTube Music's website sign-in is separate from the Google account connection used by Mail, Calendar and Tasks.

**Status:** development only; no release includes this. The browser test uses synthetic accounts and a stand-in native service. The maintainer saw an inbox in one isolated Google test using an External registration in Testing. The maintainer also saw events from a real Google calendar in that isolated test. Reading one list of a real Google Tasks account, and checking while closed, worked there too. Everything that changes something (tasks, events, emails), search, folders, files, several calendars and lists, all of Microsoft, a public Google rollout and refresh across expiry have been tested with made-up data only.

## Connecting

1. **Choose Add Google Account or Add Microsoft Account.** Luna opens the provider's page in your own browser and waits up to five minutes for the answer at a local address. She never sees your password. After an accepted return from the browser, Luna tries to close that tab. Browsers can refuse to let a page close a tab that was opened from outside, so she also tries the tab's own close button through Windows' accessibility interface ([`tab.rs`](../src-tauri/src/accounts/tab.rs)). The tab's title has a one-time name in it, and she presses only if exactly one tab in that window has it. The close-button method was tested in Chrome and Edge with a simulated return page, and worked in one live Google sign-in. If it can't be done, or you went to another tab first, the tab stays and tells you to return to Luna. Luna, not the tab, decides whether the sign-in succeeded.
2. **Choose the widget and its access.** Open the widget (such as [Mail](../examples/mail-widget/)), choose an existing account or add one, and select its permissions. Nothing is checked for a new grant. In Accounts, **Manage** controls the maximum any widget may use; turning something on there doesn't give a widget access on its own.
3. **Several accounts** can be connected, also at one service. Each has its own sign-in, switches and **Remove From Luna**.

Luna is registered with Google and Microsoft by her maintainer, and official builds [include that](../src-tauri/registration/README.md). An ordinary launch doesn't offer a provider without a packaged registration. A maintainer can point an isolated Windows preview at the original Desktop app file without including it in a build snapshot.

## Permissions

| Switch | What it allows | Asked from Google | Asked from Microsoft |
| --- | --- | --- | --- |
| (none) | Knowing which account it is | `openid`, `userinfo.email` | `openid`, `profile`, `email`, `offline_access` |
| See your inbox | Sender, recipients, subject, time, unread and starred, 25 at a time up to 200, in your inbox and other folders | `gmail.metadata` | `Mail.ReadBasic` |
| Open emails | The text of an email you click, saving its files, and searching | `gmail.readonly` | `Mail.Read` |
| Send emails | A widget can request a send; Luna shows the exact email and asks you first | `gmail.send` | `Mail.Send` |
| Sort emails | Mark as read or unread, star, archive, mark as spam, and move to a folder or label. A click is enough | `gmail.modify` | `Mail.ReadWrite` |
| Delete emails | A widget can request moving a listed email to Trash; Luna asks you first | `gmail.modify` | `Mail.ReadWrite` |
| See your events | Titles, times, places, notes and how many guests, in up to ten calendars you choose for the widget | `calendar.events.owned.readonly`, `calendar.calendarlist.readonly` | Not available |
| Add and edit events | Add, edit and move events between those calendars. A click is enough | `calendar.events.owned` | Not available |
| Delete events | A widget can request it; Luna asks you first | `calendar.events.owned` | Not available |
| See your tasks, Add and edit tasks, Delete tasks | See [Google Tasks](google-tasks.md) | `tasks.readonly`, `tasks` | Not available |

- Turning something on asks for it in your browser. If you say no, close the page or choose another account, everything stays as it was.
- Turning something off counts at once, without the browser. The provider still lists the wider right until you disconnect, but Luna doesn't use it. Turning it on again needs no browser.
- Luna asks for the fewest rights that cover your switches. Some are wider than the switch: Google's right to move an email to the trash also covers reading and sending. Luna still does only what is switched on.
- Opening, changing and deleting need the list, so they turn it on as well.
- Calendar, Tasks and email have separate permissions. None grants the others.
- An email is shown as plain text: no pictures or clickable links. An answer goes to the people the provider names in the original email, whatever the widget says. If Luna can't show one of them as they are, she doesn't offer to answer everyone.
- Files: you pick what to send in Windows' own window, and the widget only hears names and sizes. At most 10 files go with one email, 18 MB in all with Gmail and 2.5 MB with Outlook. A file that came with an email is saved to Downloads after Luna asks you, never over another file, and marked as coming from the internet. Luna never opens it. Agents and other programs can read Downloads.

## Staying signed in

You stay signed in until you disconnect. Restarting Luna, being offline or a busy file doesn't end it. Providers drop a sign-in that isn't used for months, so while Luna runs she renews each one twice a day. That reads no mail. She also renews one that's about to run out when her menu comes out, so a widget you open next doesn't wait for it.

Some things end it at the provider, and Luna can't prevent them. Then the account says **Signed out** with a **Sign In** button:

- You remove Luna on your account's page.
- You change your Google password. Google ends sign-ins that can read Gmail when you do.
- Luna hasn't run for a long time: six months for Google, about 90 days for Microsoft.
- Your organization's rules say so.
- Luna's Google project is still in **Testing**, where Google ends every sign-in after seven days. The project has to be **In production**.

## Widgets

A widget declares the actions it can use in `kind.json` (see the [widget guide](../ui/kinds/README.md#accounts-in-widgets)). Choose each account and action from that widget. **Widget Settings → Accounts** edits access, adds an account, or removes one: **Remove…** asks whether from just that widget or from Luna completely, and names the other widgets that use it. **Settings → Accounts** is for disconnecting an account from Luna entirely. The choice belongs to that bubble and exact code: **Update** in Widget Library says that it keeps the access you chose, and carries exactly that over to the new code; anything new it asks for stays off. If its code changed any other way (in a chat, or by hand), the widget can't read anything until you press **Keep Access**. A saved calendar or task list is kept then, but closed-widget checking needs a fresh opt-in. An account-level switch can block a widget's existing choice without granting it to another widget.

Mail owns the inbox, reader and composer. With inbox access, the widget gets list metadata and IDs for the messages to which actions apply. Opening a message takes a separate grant and gives the widget plain text. Sending, Trash and saving a file take their own grants and Luna's confirmation for each action. Sorting takes a grant and a click in the widget, as it can be undone. Luna shows the provider account, recipients (or selected email), and content of the request independently of the widget. The widget never gets tokens, passwords or an authenticated fetch endpoint.

### Automatic updates

The Mail inbox and Calendar check about every five seconds while their widget is
open, and Tasks about every 30 seconds, as Google allows fewer Tasks requests. They keep the current list on screen and update it when the
answer changes. Clicking another app can close the widget. Returning shows the
cached list where possible and starts an early check. Mail does not replace an
open message or draft. **Refresh**
still asks the provider immediately.

To also keep a list ready while its widget is closed, turn on **Check While Closed** under **Widget Settings → Accounts**. It is
off by default and does not ask for new Google or Microsoft scopes. Luna runs
one native check cycle about every 15 seconds (each task list: about every 5 minutes), uses a shared memory cache,
skips repeated reads of the same resource, and waits longer after errors. The
closed widget does not run or receive data. Checks stop when Luna quits or
access is removed, or when the widget's code changes other than by **Update**. A request already sent
may finish, but turning off background checking prevents its result from
warming the cache. Timing is approximate, not instant.

**Google Tasks** ([example widget](../examples/google-tasks/)): choose up to ten lists per widget and account. **See your tasks**, **Add and edit tasks** and **Delete tasks** are separate permissions, all off at first. Luna asks you before a task or list is deleted. See the [Google Tasks guide](google-tasks.md).

**Google Calendar** ([example widget](../examples/google-calendar/)): after you turn on **See your events**, Luna lists the calendars Google says you own, and you choose up to ten for that widget and account. She asks Google for the list only then, and the widget never gets it. The widget gets titles, times, places, notes, how many guests there are, and the chosen calendars' names and IDs: not who the guests are, and no links. At most 100 events come from each calendar at a time, for the next 30 days or for up to a year that the widget asks for. A shared calendar you don't own isn't listed.

With **Add and edit events**, a click in the widget adds, edits or moves an event. Only ordinary events that you made can be edited. One event of a series can be changed alone; for the whole series, only the title, place and notes. Luna asks before an event or a series is deleted. She has Google email nobody about changes, and can't invite people, answer invitations, or set reminders, colors or video calls. Google may still send some emails by itself.

A widget using accounts can't declare `network`, `site` or `background`. Luna doesn't accept its file/preference operations, web requests, links, agent error notes, desktop messages or animations.

## Keeping mail from agents

- **Agents are paused while mail, events or your list of calendars show.** An agent could read the screen. Luna ends idle Pi and Claude Code processes first, and their chats continue with your next message. If an agent is busy, waiting for you, or can't be resumed, the mail stays closed. Agents may start again only after the mail is off the page.
- **Saved sign-ins** are encrypted for your Windows account, in `%APPDATA%\luna\accounts`, in files agents can't open. The same goes for the choices you made for widgets. Where the computer has a usable security chip, a Google sign-in is also tied to it.
- **Loading.** A fresh Gmail inbox read asks Gmail for the current inbox list. Beside it she asks which of those are unread and which are starred, as the list doesn't say. She reuses the sender, recipients, subject and arrival time already in memory for that connection, but only for message IDs Gmail still lists. It asks for up to 25 missing headers in one [batch](https://developers.google.com/workspace/gmail/api/guides/batch), skipping the batch entirely when no headers are missing. Gmail may turn some of them down for coming too fast; those are asked for again one by one. The list is delivered after the final access check. When you open a widget, Luna starts reading while its page loads. Unless you opt in to closed-widget checks, she reads nothing before you open it. The **Refresh** button asks the provider now rather than using the recent list. Gmail still reuses known message headers. Luna logs total widget reads of 700 ms or more. For an uncached account read of 450 ms or more, she also records how much time went to sign-in, provider requests (list and details), and the remaining Luna work. The timing lines contain no account identifiers, request URLs or private contents.
- **No cached mail, events or drafts on disk.** Luna reuses a list in memory for up to 45 seconds (a task list checked while closed: until its next check) and drops it on disconnect. The names and IDs of the calendars and task lists you chose are saved with the widget's other choices, encrypted in the same way. The example widget loses an unsent draft when it closes. Luna keeps only a protected fingerprint and outcome per attempted send, so closing or restarting doesn't silently forget a confirmed or uncertain attempt.
- **Requests** go only to a fixed list of addresses at the account's own provider, with no redirects and limits on size and time. Reading and changing have separate lists. Nothing that changes something is tried twice by itself.
- **Agents, chats and previews can't open, change, send or delete.** An active, granted widget can request an action right after you click in it; only Luna's own confirmation can authorize a send, a deletion or saving a file. Provider acceptance is not a guarantee of delivery. Without confirmation, Luna never retries automatically: check Sent before asking Luna to try again.

This covers agents that Luna starts, on Windows builds with the agent guard. Other builds don't offer accounts. It does not protect against other programs running as you, screenshots, or someone at your computer.

## Disconnecting

**Remove From Luna** is in **Settings → Accounts**, under the account, and behind **Remove…** in **Widget Settings → Accounts**. Luna removes the saved sign-in and every widget's choice for that account. She also ends the sign-in at Google when she can reach it. Microsoft offers apps no such request: remove Luna under your account's app permissions. Disconnecting a website stops widgets from using it, but doesn't sign you out there.

## How it's built

Separate state machines, without network calls or secrets in them. An answer that comes too late, or belongs to something replaced, changes nothing.

| Machine | States |
| --- | --- |
| Connection ([`connection.rs`](../src-tauri/src/accounts/connection.rs)) | Disconnected → Awaiting Consent → Exchanging → Connected; then Refreshing, Reconnect Required or Disconnecting |
| Allowing more (same file, beside a connection in use) | No → Awaiting Consent → Exchanging → No. Only a full yes replaces the session |
| Permission ([`google_connections/`](../src-tauri/src/google_connections/mod.rs)) | Not granted → Granted → Revoked, per account and reader. Checked before asking the provider and before handing over |
| Sending ([`change.rs`](../src-tauri/src/accounts/change.rs)) | Idle → Sending → Applied, Failed or Unknown. Applied blocks an identical request, even after restart; Unknown requires a Sent check before a user-confirmed retry. Interrupted attempts are Unknown. |

The rest of [`accounts/`](../src-tauri/src/accounts/) signs in, stores grants, and exposes commands to Luna's own bubble. [`write_scope.rs`](../src-tauri/src/write_scope.rs) pauses agents for private views. `ui/chat.js` draws Settings → Accounts, the widget permission picker and trusted confirmation. The optional [Mail widget](../examples/mail-widget/) draws mail using the widget kit.

## Adding something

- **A permission or service** (such as Google Drive): declare its action IDs, dependencies and provider scopes in [`permissions.rs`](../src-tauri/src/accounts/permissions.rs). The same account UI can render those choices without asking users to sign in again just to add another service. The service still needs a dedicated provider adapter with fixed routes, any resource picker (such as which calendar), a widget API and UI, and checks for read and write boundaries. Mail grants never grant Calendar access.
- **A provider**: add it to `Provider` in [`provider.rs`](../src-tauri/src/accounts/provider.rs) with its sign-in addresses, register Luna there once, and name its rights in the same list.
- **Any website, without changing Luna**: a [website widget](../ui/kinds/README.md#working-with-a-website). You sign in on the site itself.
