// Settings → Bubbles: her menu as it is (her order, her pictures, taken-out ones faded, +),
// tap one to see it, drag one to move it, + is a gallery, each kind asks just one thing
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__bb.html';
  const handle = `(c, a) => {
    const st = window.__st || (window.__st = { shortcuts: [{ name: 'YouTube Music', target: 'https://music.youtube.com/', kind: '' }], menuOrder: ['chat', 'https://music.youtube.com/', 'orca', 'settings'], hiddenBubbles: [] });
    if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st };
    if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
    if (c === 'bubble_looks') return { yours: st.shortcuts.map((s) => ({ icon: s.target.startsWith('http') ? 'globe' : s.kind ? 'open' : s.target.includes('\\\\') ? 'folder' : 'open', glyph: null })), orca: null };
    if (c === 'list_kinds') return { kinds: [{ id: 'todo', name: 'To-do list', about: 'Keep tasks, with tabs and reminders', ext: '.md', glyph: null }], keepIn: 'C:\\\\Users\\\\me\\\\Documents\\\\Luna', folder: 'C:\\\\Users\\\\me\\\\AppData\\\\Roaming\\\\luna\\\\kinds' };
    if (c === 'pick_folder') return a.title === 'A folder for her bubble' ? 'D:\\\\Photos\\\\Trips' : 'D:\\\\Notes';
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(800);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
    await p.waitForTimeout(800);
    const row = () => p.$$eval('#menu-row .mb', (l) => l.map((e) => (e.classList.contains('out') ? '~' : '') + e.querySelector('.mb-name').textContent));
    const card = () => p.$eval('#bubble-card', (e) => (e.hidden ? null : e.innerText.replace(/\s+/g, ' ').trim()));
    const saved = () => p.evaluate(() => window.__st);
    await p.evaluate(() => document.querySelector('#menu-row').scrollIntoView({ block: 'center' }));
    check(`${scheme}: her menu as it is: her order, and + at the end`, JSON.stringify(await row()) === JSON.stringify(['Chat', 'YouTube Music', 'Orca', 'Settings', 'Add']), await row());
    check(`${scheme}: nothing else until you tap one`, (await card()) === null && (await p.$eval('#shortcut-cap', (e) => e.textContent)) === 'Drag one to move it. Tap one to see it.', await card());
    // tap one: what it is, and what can be done with it
    await p.click('#menu-row .mb:nth-child(2) .mb-face');
    await p.waitForTimeout(200);
    check(`${scheme}: tap one: what it is, and Remove`, (await card()) === 'YouTube Music Website · music.youtube.com Remove', await card());
    await p.click('#menu-row .mb:nth-child(1) .mb-face');
    await p.waitForTimeout(200);
    check(`${scheme}: Chat: it can be removed`, (await card()) === 'Chat Talk to your agents Remove', await card());
    await p.click('#bubble-card .btn');
    await p.waitForTimeout(200);
    check(`${scheme}: removed: faded in the row, and it can be added back`, (await row())[0] === '~Chat' && (await card()) === 'Chat Not in her menu Add back' && JSON.stringify((await saved()).hiddenBubbles) === '["chat"]', [await row(), await card()]);
    await p.click('#bubble-card .btn');
    await p.waitForTimeout(200);
    await p.click('#menu-row .mb:nth-child(4) .mb-face');
    await p.waitForTimeout(200);
    check(`${scheme}: Settings: always there`, (await card()) === 'Settings Always in her menu, so you can find your way back', await card());
    await p.click('#menu-row .mb:nth-child(4) .mb-face');
    await p.waitForTimeout(200);
    check(`${scheme}: tap it again: put away`, (await card()) === null, await card());
    // + : the gallery
    await p.click('#menu-row .mb.add .mb-face');
    await p.waitForTimeout(250);
    const tiles = await p.$$eval('#bubble-card .tile strong', (l) => l.map((e) => e.textContent));
    check(`${scheme}: + is a gallery of what a bubble can be`, JSON.stringify(tiles) === JSON.stringify(['Website', 'App', 'To-do list', 'Make your own']), tiles);
    const glyphs = await p.locator('#bubble-card .tile-face svg').evaluateAll((icons) => icons.map((icon) => icon.innerHTML));
    check(`${scheme}: To-do has a checklist icon, distinct from App`, glyphs[2].includes('m5 7') && glyphs[1] !== glyphs[2], glyphs);
    await p.screenshot({ path: OUT + `/bubbles-gallery-${scheme}.png` });
    // a website: its address, that's all
    await p.click('#bubble-card .tile:nth-child(1)');
    await p.waitForTimeout(200);
    check(`${scheme}: a website asks one thing: its address`, (await p.$$('#bubble-card input')).length === 1 && (await p.$eval('#bubble-card input', (e) => e.placeholder)) === 'Its address, like music.youtube.com' && (await p.evaluate(() => document.activeElement.tagName)) === 'INPUT', '');
    await p.keyboard.type('github.com');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(250);
    check(`${scheme}: added: in her row, and shown`, (await row()).includes('github.com') && (await card()) === 'github.com Website · github.com Remove', [await row(), await card()]);
    // a to-do list: its name; kept quietly in Documents › Luna (or wherever you say)
    await p.click('#menu-row .mb.add .mb-face');
    await p.waitForTimeout(200);
    await p.click('#bubble-card .tile:nth-child(3)');
    await p.waitForTimeout(200);
    check(`${scheme}: a to-do list: just its name, and where it's kept`, (await p.$eval('#bubble-card input', (e) => e.value)) === 'To-do list' && (await p.$eval('#bubble-card .keep-line', (e) => e.textContent)) === 'Kept in Documents › Luna · Change', await card());
    await p.screenshot({ path: OUT + `/bubbles-todo-${scheme}.png` });
    await p.fill('#bubble-card input', 'Groceries');
    await p.click('#bubble-card .btn.primary');
    await p.waitForTimeout(250);
    const st = await saved();
    check(`${scheme}: its file named after it`, st.shortcuts.some((s) => s.kind === 'todo' && s.name === 'Groceries' && s.target === 'C:\\Users\\me\\Documents\\Luna\\Groceries.md') && (await card()) === 'Groceries To-do list · Luna › Groceries.md Remove', [st.shortcuts, await card()]);
    // back from a step: the gallery again
    await p.click('#menu-row .mb.add .mb-face');
    await p.click('#bubble-card .tile:nth-child(2)');
    await p.waitForTimeout(150);
    await p.click('#bubble-card .back-link');
    await p.waitForTimeout(150);
    check(`${scheme}: back: the gallery again`, (await p.$$('#bubble-card .tile')).length === 4, '');
    // drag one to move it: the order is kept
    await p.waitForTimeout(600); // (the card's gentle scroll into view has settled)
    await p.evaluate(() => document.querySelector('#menu-row').scrollIntoView({ block: 'center' }));
    await p.waitForTimeout(100);
    const at = (n) => p.$eval(`#menu-row .mb:nth-child(${n}) .mb-face`, (e) => { const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
    const [x1, y1] = await at(1), [x3, y3] = await at(3);
    if (process.env.DBG) console.log('under', await p.evaluate(([x, y]) => { const e = document.elementFromPoint(x, y); return e && (e.className + '|' + (e.closest('.mb') || {}).dataset?.key); }, [x1, y1]), x1, y1);
    await p.mouse.move(x1, y1);
    await p.mouse.down();
    await p.mouse.move(x1 + 20, y1, { steps: 3 });
    await p.mouse.move(x3 + 12, y3, { steps: 8 });
    await p.waitForTimeout(100);
    if (process.env.DBG) console.log('mid-drag', JSON.stringify(await row()), [x1, y1, x3, y3], await p.evaluate(() => [...document.querySelectorAll('#menu-row .mb')].map((o) => [o.offsetLeft, o.offsetTop, o.className])), await p.evaluate(() => { const r = document.getElementById('menu-row'); return [r.offsetLeft, r.getBoundingClientRect().left]; }));
    await p.mouse.up();
    await p.waitForTimeout(300);
    check(`${scheme}: drag one to move it: her order is kept`, JSON.stringify((await saved()).menuOrder.slice(0, 3)) === JSON.stringify(['https://music.youtube.com/', 'orca', 'chat']) && JSON.stringify((await row()).slice(0, 3)) === JSON.stringify(['YouTube Music', 'Orca', 'Chat']), [(await saved()).menuOrder, await row()]);
    // full: no +, and it says so
    for (const t of ['a.com', 'b.com', 'c.com']) {
      if (!(await p.$('#bubble-card .tile'))) await p.click('#menu-row .mb.add .mb-face');
      await p.click('#bubble-card .tile:nth-child(1)');
      await p.keyboard.type(t);
      await p.keyboard.press('Enter');
      await p.waitForTimeout(150);
    }
    check(`${scheme}: six of yours: no +, and it says so`, !(await p.$('#menu-row .mb.add')) && (await p.$eval('#shortcut-cap', (e) => e.textContent)).startsWith("That's the most she can hold"), await row());
    await p.screenshot({ path: OUT + `/bubbles-full-${scheme}.png` });
    check(`${scheme}: no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
