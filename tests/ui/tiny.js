// at its smallest, everything in the chat still fits its bubble: the "/" list, /model,
// files, questions, an approval, the note line, Settings, the picker and its lists.
// Anything showing must be inside the glass (or scroll inside something that is).
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__t.html';
  const long = 'A reply with a few lines of detail so the messages fill the bubble. '.repeat(3);
  const items = JSON.stringify(Array.from({ length: 6 }, (_, i) => ({ id: i + 1, role: i % 2 ? 'assistant' : 'user', text: long, meta: {} })));
  const handle = `(c, a) => {
    if (c === 'get_settings') return { customAgents: [], extraProjects: [], chatWidth: 300, chatHeight: 260 };
    if (c === 'list_commands') return [{ name: 'model', description: 'Select a model', hint: '[provider/model]', current: 'p0/m0',
      choices: Array.from({ length: 60 }, (_, i) => ({ value: 'p/m' + i, name: 'Model ' + i, detail: 'openai' })) },
      ...Array.from({ length: 40 }, (_, i) => ({ name: 'cmd' + i, description: 'Command number ' + i }))];
    if (c === 'list_conversations') return Array.from({ length: 30 }, (_, i) => ({ id: 'c' + i, title: 'Conversation ' + i, updatedMs: Date.now() - i * 3600e3 }));
  }`;
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  const cut = (p) => p.evaluate(() => {
    const g = document.getElementById('glass').getBoundingClientRect();
    const roots = [...document.querySelectorAll('#clip-inner > *')].filter((e) => getComputedStyle(e).visibility !== 'hidden' && +getComputedStyle(e).opacity > 0.5 && e.offsetHeight);
    const out = [];
    for (const root of roots) for (const el of [root, ...root.querySelectorAll('*')]) {
      if (!el.offsetWidth && !el.offsetHeight) continue;
      const cs = getComputedStyle(el);
      if (cs.visibility === 'hidden' || +cs.opacity === 0) continue;
      let r = el.getBoundingClientRect();
      let t = r.top, bt = r.bottom;
      for (let a = el.parentElement; a && a !== root.parentElement; a = a.parentElement) {
        const s = getComputedStyle(a);
        if (s.overflowY !== 'visible' && a !== el) { const ar = a.getBoundingClientRect(); t = Math.max(t, ar.top); bt = Math.min(bt, ar.bottom); }
      }
      if (bt - t < 1) continue; // scrolled out of sight inside something
      if (t < g.top - 1 || bt > g.bottom + 1) out.push((el.id || el.className || el.tagName) + ` ${Math.round(t)}-${Math.round(bt)} glass ${Math.round(g.top)}-${Math.round(g.bottom)}`);
    }
    return out.slice(0, 4);
  });
  for (const side of ['above', 'below']) {
    fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items},handle:${handle}};window.__LUNA_ANCHOR={side:'${side}',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    const g = await p.$eval('#glass', (e) => [e.offsetWidth, e.offsetHeight]);
    check(`${side}: it is as small as it gets`, g[0] === 300 && g[1] === 260, g);
    let c = await cut(p);
    check(`${side}: the chat fits`, !c.length, c);
    await p.type('#input', '/');
    await p.waitForTimeout(400);
    c = await cut(p);
    check(`${side}: the "/" list fits (it gives way and scrolls)`, !c.length, c);
    const head = await p.evaluate(() => { const g = document.getElementById('glass').getBoundingClientRect(), h = document.querySelector('.chat-head').getBoundingClientRect(); return h.top >= g.top - 1; });
    check(`${side}: its header still shows`, head, '');
    const rows = await p.$$eval('#cmd-list .opt', (l) => { const c = document.getElementById('cmd-list').getBoundingClientRect(); return l.filter((r) => { const a = r.getBoundingClientRect(); return a.top >= c.top && a.bottom <= c.bottom + 1; }).length; });
    check(`${side}: and a couple of its rows at least`, rows >= 2, rows);
    await p.screenshot({ path: OUT + `/tiny-slash-${side}.png` });
    await p.type('#input', 'model ');
    await p.waitForTimeout(300);
    c = await cut(p);
    check(`${side}: /model's list fits`, !c.length, c);
    await p.screenshot({ path: OUT + `/tiny-model-${side}.png` });
    await p.fill('#input', '');
    await p.dispatchEvent('#input', 'input');
    await p.evaluate(() => window.__emit('tauri://drag-drop', { paths: ['C:\\a\\one.pdf', 'C:\\a\\two.png', 'C:\\a\\three-with-a-long-name.txt', 'C:\\a\\four.md'] }));
    await p.waitForTimeout(300);
    c = await cut(p);
    check(`${side}: files waiting fit`, !c.length, c);
    await p.evaluate(() => window.__emit('chat', { kind: 'item', item: { id: 99, role: 'question', text: 'Which one?', meta: { questionId: 'q', status: 'pending', fields: [{ key: 'a', kind: 'choice', options: [1, 2, 3, 4, 5, 6].map((n) => ({ value: n, label: 'Option ' + n })) }] } } }));
    await p.waitForTimeout(400);
    c = await cut(p);
    check(`${side}: a question fits`, !c.length, c);
    // an approval with a long command
    await p.evaluate(() => window.__emit('chat', { kind: 'permission', request: { id: 'p1', tool: 'Bash', title: 'Run a command', detail: 'npm run build && npm test -- --coverage\n'.repeat(12), options: [] } }));
    await p.waitForTimeout(400);
    c = await cut(p);
    check(`${side}: an approval fits`, !c.length, c);
    // Settings and the picker
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
    await p.waitForTimeout(600);
    c = await cut(p);
    check(`${side}: Settings fits (it scrolls)`, !c.length, c);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
    await p.waitForTimeout(500);
    await p.click('#context-summary').catch(() => {});
    await p.waitForTimeout(500);
    c = await cut(p);
    check(`${side}: the picker fits`, !c.length, c);
    await p.click('#conversation-row .select-btn').catch(() => {});
    await p.waitForTimeout(400);
    c = await cut(p);
    check(`${side}: its list fits`, !c.length, c);
    await p.screenshot({ path: OUT + `/tiny-picker-${side}.png` });
    check(`${side}: no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
