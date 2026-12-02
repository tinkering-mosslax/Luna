// "Needs OK" from Luna: a card with just what's waiting; answered, it tucks back into her
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__a.html';
  const items = JSON.stringify([
    { id: 1, role: 'user', text: 'clean up the logs', meta: {} },
    { id: 2, role: 'permission', text: 'rm -rf logs/old\nDelete old logs', meta: { requestId: 'p1', tool: 'Bash', status: 'pending', canAlways: true } },
    { id: 3, role: 'question', text: 'Keep a backup?', meta: { questionId: 'pi:q', status: 'pending', fields: [{ key: 'answer', kind: 'yesno' }] } },
  ]);
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='approve';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 520 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(1000);
    const cards = await p.$$eval('#approve-body > *', (l) => l.map((e) => e.querySelector('.perm-title').textContent));
    check('it shows just what is waiting', JSON.stringify(cards) === JSON.stringify(['Pi wants to use Bash — Delete old logs', 'Keep a backup?']), cards);
    check('and not the chat', await p.$eval('#approve', (e) => !e.hidden) && (await p.$eval('#content', (e) => getComputedStyle(e).opacity)) === '0', 'chat showing');
    await p.screenshot({ path: OUT + `/approve-${scheme}.png` });
    await p.click('#approve-body >> text=Allow');
    await p.click('#approve-body >> text=Yes');
    await p.waitForTimeout(100);
    const calls = await p.evaluate(() => window.__calls.filter((c) => ['answer_permission', 'answer_question'].includes(c[0])).map((c) => c[0]));
    check('its buttons answer', JSON.stringify(calls) === JSON.stringify(['answer_permission', 'answer_question']), calls);
    // the agent confirms both: the card is done and tucks back into Luna
    await p.evaluate(() => {
      window.__emit('chat', { kind: 'item', item: { id: 2, role: 'permission', text: 'rm -rf logs/old', meta: { requestId: 'p1', tool: 'Bash', status: 'allowed' } } });
      window.__emit('chat', { kind: 'item', item: { id: 3, role: 'question', text: 'Keep a backup?', meta: { questionId: 'pi:q', status: 'answered', answer: 'Yes' } } });
    });
    await p.waitForTimeout(1100);
    check('all answered: back into Luna', await p.evaluate(() => window.__calls.some((c) => c[0] === 'tuck_away')), 'no tuck_away');
    check(`${scheme} no errors`, !errs.length, errs);
  }
  // "Open the chat" from the card
  const p = await (await b.newContext({ viewport: { width: 380, height: 520 } })).newPage();
  await p.goto('file://' + page);
  await p.waitForTimeout(1000);
  await p.click('#btn-approve-chat');
  await p.waitForTimeout(400);
  check('the chat is one tap away', (await p.$eval('#approve', (e) => e.hidden)) && (await p.$$('#messages .perm')).length === 2, 'not switched');
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
