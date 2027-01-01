# Google Calendar widget

A separate example package that shows what's coming up in the next 30 days in a Google
calendar you choose. It only reads: it can't add, change or delete events.

Luna owns the sign-in, the calendar picker and every request to Google. The page gets event
titles and times and the chosen calendar's name. It gets no descriptions, guests, places,
links, calendar IDs or list of your other calendars. The package contains no credentials or
real events.

To package it, run
`node tools/pack-widget.js examples/google-calendar <output folder>`.
Install `google-calendar.lunawidget` in a test profile with a Luna build that supports it. Then open the bubble,
choose an account, turn on **See your events** and pick a calendar. To pick another one, use
**Widget Settings → Accounts → Manage Account Access**.

See [Accounts in widgets](../../ui/kinds/README.md#accounts-in-widgets) for the API. The
browser check in [calendar.js](../../tests/ui/calendar.js) uses made-up events.
