// the chat always fits its bubble: a long "/" list (Pi's 200 models), files, a question
// never push its header out of sight; the messages give way and scroll
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__z.html';
  const long = 'A long reply about the news, with a few lines of detail so the messages fill the bubble. '.repeat(4);
  const items = JSON.stringify(Array.from({ length: 8 }, (_, i) => ({ id: i + 1, role: i % 2 ? 'assistant' : 'user', text: long, meta: {} })));
  const handle = `(c) => {
    if (c === 'list_commands') return [{ name: 'model', description: 'Select a model', hint: '[provider/model]', current: 'p0/m0',
      choices: Array.from({ length: 204 }, (_, i) => ({ value: 'p' + (i % 9) + '/m' + i, name: 'Model ' + i, detail: 'provider ' + (i % 9) })) },
      { name: 'compact', description: 'Compact the context', hint: '[instructions]' }];
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items},handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 520 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    // is the header inside the bubble's glass (not cut off at the top)?
    // (an invariant once it settles: polled per frame, bounded, so a slow machine's
    // late frame can't fail it and a broken layout still does)
    const fits = () => p.waitForFunction(() => {
      const g = document.getElementById('glass').getBoundingClientRect();
      const h = document.querySelector('.chat-head').getBoundingClientRect();
      const box = document.querySelector('.composer-box').getBoundingClientRect();
      return h.top >= g.top - 1 && box.bottom <= g.bottom + 1;
    }, null, { polling: 'raf', timeout: 5000 }).then(() => true, () => false);
    check('long chat: header and box both in the bubble', await fits(), '');
    await p.type('#input', '/model ');
    await p.waitForTimeout(400);
    check('/model open: still all in the bubble', await fits(), '');
    const rows = await p.$$eval('#cmd-list .opt', (l) => l.filter((r) => { const a = r.getBoundingClientRect(), c = document.getElementById('cmd-list').getBoundingClientRect(); return a.top >= c.top && a.bottom <= c.bottom + 1; }).length);
    check('about seven rows at a time', rows >= 6, rows);
    check('it says how many, and that typing narrows it', (await p.$eval('#cmd-list .count', (e) => e.textContent)) === '204 to choose from · type to narrow', '');
    // keyboard to the bottom and back: the active row is always in view, never under the count line
    for (let i = 0; i < 12; i++) await p.keyboard.press('ArrowDown');
    for (let i = 0; i < 11; i++) await p.keyboard.press('ArrowUp');
    await p.waitForTimeout(200);
    const clear = await p.evaluate(() => {
      const a = document.querySelector('#cmd-list .opt.active').getBoundingClientRect();
      const c = document.querySelector('#cmd-list .count').getBoundingClientRect();
      window.__dbg = [a.top, a.bottom, c.top, c.bottom, document.getElementById('cmd-list').scrollTop, document.getElementById('cmd-list').getBoundingClientRect().top];
      return a.top >= c.bottom - 1;
    });
    check('the active row stays clear of the count line', clear, await p.evaluate(() => window.__dbg));
    await p.screenshot({ path: OUT + `/fit-${scheme}.png` });
    await p.type('#input', 'model 13');
    await p.waitForTimeout(150);
    check('typing narrows it', (await p.$$('#cmd-list .opt')).length < 30, (await p.$$('#cmd-list .opt')).length);
    // files waiting and a question: still all in the bubble
    await p.fill('#input', '');
    await p.dispatchEvent('#input', 'input');
    await p.evaluate(() => {
      window.__emit('tauri://drag-drop', { paths: ['C:\\a\\one.pdf', 'C:\\a\\two.png', 'C:\\a\\three-with-a-long-name.txt'] });
      window.__emit('chat', { kind: 'item', item: { id: 99, role: 'question', text: 'Which one?', meta: { questionId: 'q', status: 'pending', fields: [{ key: 'a', kind: 'choice', options: [1, 2, 3, 4].map((n) => ({ value: n, label: 'Option ' + n })) }] } } });
    });
    await p.waitForTimeout(400);
    check('files and a question: still all in the bubble', await fits(), '');
    check(`${scheme} no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
