// a question from the agent: a tap, your own words, or a form; then it shows the answer
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__q.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 620 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    const answers = () => p.evaluate(() => window.__calls.filter((c) => c[0] === 'answer_question').map((c) => c[1]));
    const item = (id, text, meta) => p.evaluate((it) => window.__emit('chat', { kind: 'item', item: it }), { id, role: 'question', text, meta: { status: 'pending', ...meta } });
    await item(1, 'Deploy where?', { questionId: 'pi:q1', fields: [{ key: 'answer', kind: 'choice', options: [{ value: 'Staging', label: 'Staging' }, { value: 'Production', label: 'Production' }] }] });
    await item(2, 'Database', { questionId: 'r1', fields: [{ key: 'Which database?', label: 'Which database?', kind: 'choice', other: true, options: [{ value: 'Postgres', label: 'Postgres', detail: 'Relational' }, { value: 'SQLite', label: 'SQLite', detail: 'A file' }] }] });
    await item(3, 'Acme has a question', { questionId: 'acp:70', message: 'A few details', fields: [
      { key: 'size', label: 'Size', kind: 'choice', options: [{ value: 'small', label: 'small' }, { value: 'large', label: 'large' }] },
      { key: 'tests', label: 'Run tests', kind: 'yesno' }, { key: 'count', label: 'How many', kind: 'number' }] });
    await p.waitForTimeout(400);
    await p.screenshot({ path: OUT + `/questions-${scheme}.png` });
    const cards = await p.$$('.question');
    await (await cards[0].$('text=Staging')).click();
    await p.waitForTimeout(100);
    check('one choice: a tap answers', JSON.stringify((await answers())[0]) === JSON.stringify({ id: 'pi:q1', answer: { answer: 'Staging' } }), await answers());
    await (await cards[1].$('.q-text')).fill('DuckDB');
    await (await cards[1].$('.q-text')).press('Enter');
    await p.waitForTimeout(100);
    check('your own words answer it too', JSON.stringify((await answers())[1].answer) === JSON.stringify({ 'Which database?': 'DuckDB' }), await answers());
    await (await cards[2].$('text=large')).click();
    await (await cards[2].$('text=Yes')).click();
    await (await cards[2].$('.q-text')).fill('3');
    await (await cards[2].$('text=Send')).click();
    await p.waitForTimeout(100);
    check('a form: choose, type, Send', JSON.stringify((await answers())[2].answer) === JSON.stringify({ size: 'large', tests: true, count: '3' }), await answers());
    await p.evaluate(() => window.__emit('chat', { kind: 'item', item: { id: 1, role: 'question', text: 'Deploy where?', meta: { status: 'answered', answer: 'Staging' } } }));
    await p.waitForTimeout(200);
    const shown = await p.$eval('.question .perm-result', (e) => e.textContent);
    check('answered: it shows the answer', shown === 'Staging', shown);
    check(`${scheme} no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
