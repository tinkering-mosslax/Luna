# Interface tests

Each script opens a page of Luna's bubble (`ui/`) in a real browser, with Luna's side
mocked (`mock.js`), uses it the way you would, and prints `PASS` or `FAIL` for each check,
then `ALL PASS`. Screenshots go to `out/`.

```bash
cd tests/ui
npm install
npx playwright install chromium
node run.js          # all of them
node open-chats.js   # just the Open chats behavior
```

The suite reports a pass only if the script exits successfully and ends with
`ALL PASS`. Run an individual script for the full error if the summary is not enough.

- `open-chats.js` checks switching, chat-specific actions, work continuing in the
  background, project removal, and the list staying visible when empty.
- `search.js` checks choosing a result closes the picker and shows the destination.
- `menuopen.js` checks first render without a show event and switching between panels.
- `resize.js` checks intermediate sizes, lack of overshoot, and the final size;
  limits on per-frame movement account for elapsed time.

These tests use real Chromium input and fake app commands. They don't verify a Windows
cold launch, live agent processes, persisted settings after a real quit, or the
installer. See [Architecture](../../docs/architecture.md#verification-boundaries)
and [Releasing](../../docs/releasing.md) for those checks.

`tabs.js`, `due.js`, and `kinds.js` use 1× device scaling for pointer tests inside the
to-do list's sandboxed iframe. On Windows, the headless Chromium runs at 2× scaling
lost clicks before they reached the frame, even with the full Chromium binary. These
tests still send real browser clicks; high-DPI interaction in the Windows app should
be checked separately in WebView2.
