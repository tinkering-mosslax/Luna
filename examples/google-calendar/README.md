# Google Calendar widget

A separate example package that shows your events in the Google calendars you choose, 30 days at a
time, and, if you allow it, adds, edits, moves and deletes them.

Luna owns the sign-in, the calendar picker and every request to Google. She asks you herself
before an event is deleted. The page never learns who your guests are or which other calendars you
have. The package contains no credentials or real events.

To package it, run
`node tools/pack-widget.js examples/google-calendar <output folder>`.
Install `google-calendar.lunawidget` in a test profile with a Luna build that supports it. Then open
the bubble, choose an account, turn on what the widget may do and pick your calendars. Change them
later in **Widget Settings → Accounts**.

See [Accounts in widgets](../../ui/kinds/README.md#accounts-in-widgets) for the API and
[Accounts](../../docs/accounts.md) for the limits. The
browser check in [calendar.js](../../tests/ui/calendar.js) uses made-up events.
