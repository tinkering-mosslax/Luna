// up to six bubbles of your own: Settings says so, takes six, and then says she's full
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const p = await (await b.newContext({ viewport: { width: 380, height: 620 } })).newPage();
  const page = UI + '/__6.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto('file://' + page);
  await p.waitForTimeout(800);
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
  await p.waitForTimeout(700);
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  const cap = () => p.$eval('#shortcut-cap', (e) => e.textContent);
  check('it says how to use it', (await cap()) === 'Drag one to move it. Tap one to see it.', await cap());
  for (let i = 1; i <= 7; i++) {
    if (!(await p.$('#menu-row .mb.add'))) break;
    if (!(await p.$('#bubble-card .tile'))) await p.click('#menu-row .mb.add .mb-face');
    await p.click('#bubble-card .tile:nth-child(1)');
    await p.keyboard.type(`site${i}.example.com`);
    await p.keyboard.press('Enter');
    await p.waitForTimeout(120);
  }
  const n = await p.$$eval('#menu-row .mb:not(.add)', (l) => l.length);
  check('it takes six (nine in her menu with Chat, Orca and Settings)', n === 9, n);
  check('and then says she is full, with no + any more', (await cap()).startsWith("That's the most she can hold") && !(await p.$('#menu-row .mb.add')), await cap());
  const saved = await p.evaluate(() => (window.__calls || []).filter((c) => c[0] === 'save_settings' && c[1].settings.shortcuts).pop()[1].settings.shortcuts.length);
  check('all six are kept', saved === 6, saved);
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
