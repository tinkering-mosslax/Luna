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

`tabs.js` and `due.js` click inside the to-do list's sealed page. The headless browser now
and then doesn't pass a quick second click into it (after a right-click, or within a
double-click), so either can fail once in a while; run it again.
