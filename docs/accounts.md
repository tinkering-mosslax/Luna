# Accounts

Luna needs no account of her own. In **Settings → Accounts**, or in a widget that asks, you can connect Google and Microsoft accounts without configuring a developer project yourself. You can also see and disconnect the websites your widgets use.

**Status:** development only; no release includes this. The browser test uses synthetic accounts and a stand-in native service. The maintainer saw an inbox in one isolated Google test using an External registration in Testing. The maintainer also saw events from a real Google calendar in that isolated test. This does not verify Microsoft, public Google rollout, refresh across expiry, or live sends and Trash.

## Connecting

1. **Choose Add Google Account or Add Microsoft Account.** Luna opens the provider's page in your own browser and waits up to five minutes for the answer at a local address. She never sees your password. After an accepted return from the browser, Luna tries to close that tab. Browsers can refuse to let a page close a tab that was opened from outside, so she also tries the tab's own close button through Windows' accessibility interface ([`tab.rs`](../src-tauri/src/accounts/tab.rs)). The tab's title has a one-time name in it, and she presses only if exactly one tab in that window has it. The close-button method was tested in Chrome and Edge with a simulated return page; a live account return with this method has not been verified. If it can't be done, or you went to another tab first, the tab stays and tells you to return to Luna. Luna, not the tab, decides whether the sign-in succeeded.
2. **Choose the widget and its access.** Open the widget (such as [Mail](../examples/mail-widget/)), choose an existing account or add one, and select its permissions. Nothing is checked for a new grant. In Accounts, **Manage** controls the maximum any widget may use; turning something on there doesn't give a widget access on its own.
3. **Several accounts** can be connected, also at one service. Each has its own sign-in, switches and **Disconnect**.

Luna is registered with Google and Microsoft by her maintainer, and official builds [include that](../src-tauri/registration/README.md). An ordinary launch doesn't offer a provider without a packaged registration. A maintainer can point an isolated Windows preview at the original Desktop app file without including it in a build snapshot.

## Permissions

| Switch | What it allows | Asked from Google | Asked from Microsoft |
| --- | --- | --- | --- |
| (none) | Knowing which account it is | `openid`, `userinfo.email` | `openid`, `profile`, `email`, `offline_access` |
| See your inbox | Sender, subject and time of the 25 latest emails | `gmail.metadata` | `Mail.ReadBasic` |
| Open emails | The text of an email you click | `gmail.readonly` | `Mail.Read` |
| Send emails | A widget can request a send; Luna shows the exact email and asks you first | `gmail.send` | `Mail.Send` |
| Delete emails | A widget can request moving a listed email to Trash; Luna asks you first | `gmail.modify` | `Mail.ReadWrite` |
| See your events | Titles and times of the next 30 days, in one calendar you choose for the widget | `calendar.events.owned.readonly`, `calendar.calendarlist.readonly` | Not available |

- Turning something on asks for it in your browser. If you say no, close the page or choose another account, everything stays as it was.
- Turning something off counts at once, without the browser. The provider still lists the wider right until you disconnect, but Luna doesn't use it. Turning it on again needs no browser.
- Luna asks for the fewest rights that cover your switches. Some are wider than the switch: Google's right to move an email to the trash also covers reading and sending. Luna still does only what is switched on.
- Opening and deleting need the list, so they turn it on as well.
- Calendar and email access are separate. Neither brings the other.
- An email is shown as plain text: no pictures, clickable links or files. A reply goes to the recipients that the provider supplies from the original email.

## Staying signed in

You stay signed in until you disconnect. Restarting Luna, being offline or a busy file doesn't end it. Providers drop a sign-in that isn't used for months, so while Luna runs she renews each one twice a day. That reads no mail. She also renews one that's about to run out when her menu comes out, so a widget you open next doesn't wait for it.

Some things end it at the provider, and Luna can't prevent them. Then the account says **Signed out** with a **Sign In** button:

- You remove Luna on your account's page.
- You change your Google password. Google ends sign-ins that can read Gmail when you do.
- Luna hasn't run for a long time: six months for Google, about 90 days for Microsoft.
- Your organization's rules say so.
- Luna's Google project is still in **Testing**, where Google ends every sign-in after seven days. The project has to be **In production**.

## Widgets

A widget declares the actions it can use in `kind.json` (see the [widget guide](../ui/kinds/README.md#accounts-in-widgets)). Choose each account and action from that widget. Edit those choices under **Widget Settings → Accounts → Manage Account Access**. The choice belongs to that bubble and exact code: an update or a Customize change asks again. An account-level switch can block a widget's existing choice, without granting that choice to another widget.

Mail owns the inbox, reader and composer. With inbox access, the widget gets list metadata and IDs for the messages to which actions apply. Opening a message takes a separate grant and gives the widget plain text. Sending and Trash take their own grants and Luna's confirmation for each action. Luna shows the provider account, recipients (or selected email), and content of the request independently of the widget. The widget never gets tokens, passwords or an authenticated fetch endpoint.

**Google Calendar** ([example widget](../examples/google-calendar/)) is read-only. After you turn on **See your events**, Luna lists the calendars Google says you own, and you choose one for that widget and account. She asks Google for the list only then, and the widget never gets it. The widget gets event titles, start and end times, whether an event lasts all day, and the chosen calendar's name: no descriptions, guests, places, links or calendar IDs. At most 100 events come from each calendar. A shared calendar you don't own isn't listed. Change the choice under **Manage Account Access**.

A widget using accounts can't declare `network`, `site` or `background`. Luna doesn't accept its file/preference operations, web requests, links, agent error notes, desktop messages or animations.

## Keeping mail from agents

- **Agents are paused while mail, events or your list of calendars show.** An agent could read the screen. Luna ends idle Pi and Claude Code processes first, and their chats continue with your next message. If an agent is busy, waiting for you, or can't be resumed, the mail stays closed. Agents may start again only after the mail is off the page.
- **Saved sign-ins** are encrypted for your Windows account, in `%APPDATA%\luna\accounts`, in files agents can't open. The same goes for the choices you made for widgets. Where the computer has a usable security chip, a Google sign-in is also tied to it.
- **Loading.** A fresh Gmail inbox read asks Gmail for the current inbox list. Luna reuses the sender, subject and arrival time already in memory for that connection, but only for message IDs Gmail still lists. It asks for up to 25 missing headers in one [batch](https://developers.google.com/workspace/gmail/api/guides/batch), skipping the batch entirely when no headers are missing. Gmail may turn some of them down for coming too fast; those are asked for again one by one. The list is delivered after the final access check. When you open a widget, Luna starts reading while its page loads. She reads nothing before you open it. Luna logs total widget reads of 700 ms or more. For an uncached account read of 450 ms or more, she also records how much time went to sign-in, provider requests (list and details), and the remaining Luna work. The timing lines contain no account identifiers, request URLs or private contents.
- **No cached mail, events or drafts on disk.** Luna reuses a list in memory for up to 45 seconds and drops it on disconnect. The name and ID of a calendar you chose are saved with the widget's other choices, encrypted in the same way. The example widget loses an unsent draft when it closes. Luna keeps only a protected fingerprint and outcome per attempted send, so closing or restarting doesn't silently forget a confirmed or uncertain attempt.
- **Requests** go only to a fixed list of addresses at the account's own provider, with no redirects and limits on size and time. Reading and changing have separate lists. Nothing that changes something is tried twice by itself.
- **Agents, chats and previews can't open, send or delete.** An active, granted widget can request an action; only Luna's own confirmation can authorize a send or Trash. Provider acceptance is not a guarantee of delivery. Without confirmation, Luna never retries automatically: check Sent before asking Luna to try again.

This covers agents that Luna starts, on Windows builds with the agent guard. Other builds don't offer accounts. It does not protect against other programs running as you, screenshots, or someone at your computer.

## Disconnecting

Luna removes the saved sign-in and every widget's choice for that account. She also ends the sign-in at Google when she can reach it. Microsoft offers apps no such request: remove Luna under your account's app permissions. Disconnecting a website stops widgets from using it, but doesn't sign you out there.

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

- **A permission or service** (such as Google Tasks): declare its action IDs, dependencies and provider scopes in [`permissions.rs`](../src-tauri/src/accounts/permissions.rs). The same account UI can render those choices without asking users to sign in again just to add another service. The service still needs a dedicated provider adapter with fixed routes, any resource picker (such as which calendar), a widget API and UI, and checks for read and write boundaries. Mail grants never grant Calendar access.
- **A provider**: add it to `Provider` in [`provider.rs`](../src-tauri/src/accounts/provider.rs) with its sign-in addresses, register Luna there once, and name its rights in the same list.
- **Any website, without changing Luna**: a [website widget](../ui/kinds/README.md#working-with-a-website). You sign in on the site itself.
