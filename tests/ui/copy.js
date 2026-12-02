// code in a reply has a Copy: there when you point at it, copies exactly the code, ticks
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__c.html';
  const code = 'import random\nprint(random.choice(["goal", "save"]))  # <b>not bold</b>';
  const reply = 'Here it is:\n\n```python\n' + code + '\n```\n\nRun it with `python soccer.py`.';
  const items = JSON.stringify([{ id: 1, role: 'user', text: 'a snippet please', meta: {} }, { id: 2, role: 'assistant', text: reply, meta: {} }]);
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${mock};Object.defineProperty(navigator,'clipboard',{value:{writeText:async(t)=>{window.__copied=t;}}});</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 520 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    const op = () => p.$eval('.msg pre .copy', (e) => +getComputedStyle(e).opacity);
    check('no Copy until you point at the code', (await op()) === 0, await op());
    await p.hover('.msg pre');
    await p.waitForTimeout(250);
    check('point at it: Copy shows', (await op()) === 1, await op());
    await p.screenshot({ path: OUT + `/copy-${scheme}.png` });
    await p.click('.msg pre .copy');
    await p.waitForTimeout(250);
    check('it copies exactly the code', (await p.evaluate(() => window.__copied)) === code, await p.evaluate(() => window.__copied));
    check('and ticks', await p.$eval('.msg pre .copy', (e) => e.classList.contains('done') && e.title === 'Copied'), '');
    await p.screenshot({ path: OUT + `/copied-${scheme}.png` });
    await p.mouse.move(5, 5);
    await p.waitForTimeout(1500);
    check('then is a Copy again, out of the way', (await op()) === 0 && !(await p.$eval('.msg pre .copy', (e) => e.classList.contains('done'))), await op());
    check(`${scheme} no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
