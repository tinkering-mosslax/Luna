# Interface tests

Each script opens a page of Luna's bubble (`ui/`) in a real browser, with Luna's side
mocked (`mock.js`), uses it the way you would, and prints `PASS` or `FAIL` for each check,
then `ALL PASS`. Screenshots go to `out/`.

```bash
cd tests/ui
npm install
npx playwright install chromium
node run.js          # all of them
node bubbles.js      # one
```

`tabs.js`, `due.js`, and `kinds.js` use 1× device scaling for pointer tests inside the
to-do list's sandboxed iframe. On Windows, the headless Chromium runs at 2× scaling
lost clicks before they reached the frame, even with the full Chromium binary. These
tests still send real browser clicks; high-DPI interaction in the Windows app should
be checked separately in WebView2.
