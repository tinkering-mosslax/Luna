# Google Tasks

An [optional widget](../examples/google-tasks/) in development previews shows and changes your
Google tasks. It doesn't check for changes while closed unless you turn that on from the
**Widget Settings → Accounts**.

1. Open **Google Tasks** and choose **Use** for your Google account (or add it). Turn on what the
   widget may do, then choose **Save Access**. Google asks for consent only if the sign-in
   doesn't already cover it.
2. Choose up to ten lists in Luna. Change them later in **Widget Settings → Accounts**.
3. **Remove…**, beside **Manage** there, takes the account off this widget only, or out of Luna completely.
   **Settings → Accounts** can remove it from Luna too. Other services don't grant Tasks access.

| Permission | What it allows | Google right |
| --- | --- | --- |
| **See your tasks** | Titles, notes, due dates, completion, subtasks and order in the chosen lists | `tasks.readonly` |
| **Add and edit tasks** | Add, edit, complete, move and reorder tasks; add or rename lists | `tasks` |
| **Delete tasks** | Delete a task or a whole list. Luna asks each time | `tasks` |

## What Google's Tasks API leaves out

- Repeating a task, starring it, or giving it a time of day.
- Attached files.

## Rules

Google's rights cover every list of the account; Luna enforces the narrower choice of widget,
account, lists and actions. Only the trusted chat WebView can list your lists. A change needs a
click or key press in the open widget and has to name a task Luna last showed there. Deleting
takes Luna's own confirmation. Luna sends each change once. If Google doesn't confirm it, the
widget says so, and you check before trying again. Sign-in tokens never reach the widget.

Luna reads up to 100 tasks per list. Due dates are dates and aren't moved between time zones. **Refresh**
and every change read the list again. Otherwise Luna checks it about every 30 seconds while the
widget is open and, if you turned on **Check While Closed**, about every 5 minutes while it's closed.
Opening shows a list read in the last 45 seconds, or the last closed check, at once. The widget then
checks straight away if that is more than 30 seconds old. See [Accounts](accounts.md#automatic-updates).

**Limit before a public release:** Google allows [50,000 Tasks requests a day](https://developers.google.com/workspace/tasks/limits)
for all users of Luna's registration together. A list of up to 100 tasks takes one request: up to 288 a
day while closed, and up to 120 an hour on screen. About 170 lists checked while closed all day would
use the whole quota, so a wide release needs a larger one.

The maintainer enables the [Google Tasks API](https://console.cloud.google.com/apis/library/tasks.googleapis.com)
and adds both rights in the existing [OAuth project](../src-tauri/registration/README.md).
Ordinary users need no Cloud project or registration file.

## Verified so far

The maintainer saw live consent, reading, Refresh, sign-in tab closing and checking while closed
work in the isolated preview with one list. Several lists and every change have been tested with
made-up data only.
