// Copy code, whole messages, or just the highlighted text.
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
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items},handle(cmd){if(cmd==='list_conversations')return new Promise(r=>{window.__releaseHistory=()=>r([]);});}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${mock};Object.defineProperty(navigator,'clipboard',{value:{writeText:async(t)=>{window.__copied=t;}}});</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 520 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.locator('#bubble.live .msg.assistant').waitFor();
    await p.waitForFunction(() => typeof window.__releaseHistory === 'function');
    check('chat is shown and ready to type while history is pending', await p.locator('#input').evaluate((el) => document.activeElement === el));
    await p.evaluate(() => window.__releaseHistory());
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
    const menu = p.getByRole('button', { name: 'Copy message' });
    for (const [selector, expected] of [['.msg.user', 'a snippet please'], ['.msg.assistant p', reply]]) {
      await p.locator(selector).first().click({ button: 'right' });
      await menu.waitFor();
      await menu.click();
      await p.waitForFunction((text) => window.__copied === text, expected);
      check(`right-click copies the whole ${selector} message`, !(await menu.isVisible()));
    }
    const selected = 'with python soccer.py';
    const point = await p.locator('.msg.assistant p').last().evaluate((p) => {
      const range = document.createRange();
      range.setStart(p.firstChild, 7); // "with " + the rendered inline code (without backticks)
      range.setEnd(p.querySelector('code').firstChild, 'python soccer.py'.length);
      const selection = getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      const { x, y, height } = range.getClientRects()[0];
      return { x: x + 3, y: y + height / 2 };
    });
    await p.mouse.click(point.x, point.y, { button: 'right' });
    const copySelection = p.getByRole('button', { name: 'Copy selection' });
    await copySelection.click();
    await p.waitForFunction((text) => window.__copied === text, selected);
    check('right-click copies just the highlighted text across inline Markdown', !(await copySelection.isVisible()));
    await p.evaluate(() => getSelection().removeAllRanges());
    await p.locator('.msg.user').click({ button: 'right' });
    await menu.waitFor();
    check('Copy takes focus when it opens', await menu.evaluate((el) => document.activeElement === el));
    await p.keyboard.press('Escape');
    check('Escape dismisses Copy and returns to the composer', !(await menu.isVisible()) &&
      await p.locator('#input').evaluate((el) => document.activeElement === el));
    await p.locator('.msg.user').click();
    await p.keyboard.type('ready to type');
    check('plain click focuses composer and keeps the first keystroke', (await p.locator('#input').inputValue()) === 'ready to type');
    await p.evaluate(() => {
      const row = document.querySelector('.msg.user');
      const range = document.createRange();
      range.selectNodeContents(row);
      getSelection().removeAllRanges();
      getSelection().addRange(range);
      row.click();
    });
    check('a text selection is preserved', await p.evaluate(() => getSelection().toString()) === 'a snippet please');
    // right-click in the message box opens the browser's own menu: choosing Paste from it
    // (a click outside the bubble) mustn't close the chat; the next click outside does
    await p.locator('#input').click({ button: 'right' });
    await p.evaluate(() => { window.dispatchEvent(new Event('blur')); window.__emit('bubble-close', { outside: true }); });
    await p.waitForTimeout(700);
    const afterMenu = await p.locator('#bubble').evaluate((el) => el.classList.contains('closing'));
    await p.evaluate(() => window.__emit('bubble-close', { outside: true }));
    await p.waitForTimeout(200);
    check('choosing from the right-click menu keeps the chat; the next click outside closes it',
      !afterMenu && await p.locator('#bubble').evaluate((el) => el.classList.contains('closing')), afterMenu);
    check(`${scheme} no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
