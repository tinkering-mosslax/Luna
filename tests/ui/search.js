// the Conversation list searches everywhere: here by title or by what was said, the rest below
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__f.html';
  const handle = `(c, a) => {
    if (c === 'list_conversations') return [
      { id: 'L1', title: 'Weekly groceries', updatedMs: Date.now() - 7200e3, recent: false },
      { id: 'L2', title: 'Shipping labels', updatedMs: Date.now() - 9000e3, recent: false }];
    if (c === 'search_conversations') return a.query === 'zzz' ? [] : [
      { agent: 'pi', cwd: 'F:/Tinkering/Mosslax', id: 'L1', title: 'Weekly groceries', updatedMs: Date.now() - 7200e3, snippet: '…order the shipping boxes too' },
      { agent: 'claude', cwd: 'F:/Tinkering/Purrca', id: 'c-1', title: 'Fix the checkout total', updatedMs: Date.now() - 3600e3, snippet: '…the total forgot the shipping fee; fixed in cart.rs.' },
      { agent: 'pi', cwd: 'F:/Elsewhere/notes', id: 'F:/p/s.jsonl', title: 'Shipping notes', updatedMs: Date.now() - 86400e3 * 3, snippet: '' }];
    if (c === 'get_worktrees') return [{ path: a.path, name: a.path.split('/').pop(), isMain: true }];
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 620 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    await p.click('#context-summary');
    await p.waitForTimeout(500);
    check('no search box of its own any more', !(await p.$('#conv-search')), 'still there');
    await p.click('#conversation-row .select-btn');
    await p.waitForTimeout(300);
    check('the Conversation list has the search, always', (await p.$eval('.select-list .list-search input', (e) => e.placeholder)) === 'Search all conversations', '');
    await p.type('.select-list .list-search input', 'shipping');
    await p.waitForTimeout(80);
    const visible = () => p.$$eval('.select-list .opt, .select-list .grp, .select-list .list-none', (l) => l.filter((e) => !e.hidden).map((e) => e.innerText.replace(/\s+/g, ' ').trim()));
    let v = await visible();
    check('at once: this folder by title, and it says it is looking further', v[0].startsWith('Shipping labels') && v.some((t) => t === 'Looking everywhere…'), v);
    await p.waitForTimeout(500);
    v = await visible();
    check('then: what was said here too, and everywhere else under Elsewhere', v[0].startsWith('Weekly groceries') && v[1].startsWith('Shipping labels') && v[2].toLowerCase() === 'elsewhere' && v[3] === 'Fix the checkout total Claude Code · Purrca · 1h ago …the total forgot the shipping fee; fixed in cart.rs.' && v[4].startsWith('Shipping notes Pi · notes · 3d ago'), v);
    const surface = await p.locator('.select-list').evaluate((el) => getComputedStyle(el).backgroundColor);
    check(`${scheme}: search results use a solid surface`, /^rgb\(/.test(surface), surface);
    await p.screenshot({ path: OUT + `/search-${scheme}.png` });
    await p.fill('.select-list .list-search input', 'zzz');
    await p.waitForTimeout(500);
    v = await visible();
    check('nothing anywhere: it says so', JSON.stringify(v) === JSON.stringify(['Nothing matches']), v);
    // pick one from elsewhere, with the keyboard
    await p.fill('.select-list .list-search input', 'shipping');
    await p.waitForTimeout(500);
    for (let i = 0; i < 3; i++) await p.keyboard.press('ArrowDown');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(500);
    const chosen = await p.evaluate(() => window.__calls.filter((c) => c[0] === 'select').pop()[1].selection);
    check('it opens where it lives', chosen.agent === 'pi' && chosen.project === 'F:/Elsewhere/notes' && chosen.worktree === 'F:/Elsewhere/notes' && chosen.conversation === 'F:/p/s.jsonl', chosen);
    const after = await p.evaluate(() => ({
      listOpen: !!document.querySelector('.select-list'),
      pickerOpen: document.querySelector('#context').classList.contains('open'),
      summary: document.querySelector('#context-summary').textContent.trim(),
    }));
    check('it closes the picker and shows the new folder in the chat header', !after.listOpen && !after.pickerOpen && /\bnotes\b/.test(after.summary), after);
    check(`${scheme} no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
