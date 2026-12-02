// typing never makes the chat bounce: frame by frame, the glass, the messages and the box
// only move when a line is added (once, smoothly), never back and forth
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__b.html';
  const long = 'May I save the one-line soccer Python snippet as `%TEMP%\\soccer-demo.py`? I will only create the file if it does not already exist. '.repeat(2);
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const [label, count, size] of [['a long chat, made small', 8, { chatWidth: 340, chatHeight: 300 }], ['a long chat, its own size', 8, {}], ['a short chat', 1, {}], ['a long chat, made big', 12, { chatWidth: 500, chatHeight: 700 }]]) {
    const items = JSON.stringify(Array.from({ length: count }, (_, i) => ({ id: i + 1, role: i % 2 ? 'user' : 'assistant', text: long, meta: {} })));
    const handle = `(c) => { if (c === 'get_settings') return { customAgents: [], extraProjects: [], ...${JSON.stringify(size)} }; }`;
    fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items},handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 } })).newPage();
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    await p.focus('#input');
    // record every frame while typing
    await p.evaluate(() => {
      window.__rec = [];
      const m = document.getElementById('messages'), g = document.getElementById('glass'), box = document.querySelector('.composer-box'), head = document.querySelector('.chat-head');
      const f = () => {
        const last = m.lastElementChild && m.lastElementChild.getBoundingClientRect();
        window.__rec.push([g.getBoundingClientRect().top, head.getBoundingClientRect().top, box.getBoundingClientRect().top, last ? last.top : 0, m.scrollTop, m.clientHeight, m.getBoundingClientRect().bottom, document.getElementById('content').offsetHeight, m.scrollHeight]);
        window.__raf = requestAnimationFrame(f);
      };
      f();
    });
    await p.keyboard.type('regarding all of the papers that you mentioned earlier that are good to look at, could you', { delay: 45 });
    await p.waitForTimeout(500);
    const rec = await p.evaluate(() => { cancelAnimationFrame(window.__raf); return window.__rec; });
    // a bounce: something goes one way and then back again
    const bounces = (k) => {
      let n = 0, dir = 0;
      for (let i = 1; i < rec.length; i++) {
        const d = rec[i][k] - rec[i - 1][k];
        if (Math.abs(d) < 0.5) continue;
        const s = Math.sign(d);
        if (dir && s !== dir) n++;
        dir = s;
      }
      return n;
    };
    const lines = await p.$eval('#input', (e) => e.offsetHeight);
    const names = ['glass', 'header', 'box', 'last message', 'scroll'];
    const b0 = names.map((n, k) => [n, bounces(k)]);
    check(`${label}: nothing goes back and forth while typing`, b0.every(([, n]) => n === 0), b0);
    const jumps = rec.slice(1).map((r, i) => Math.abs(r[3] - rec[i][3])).filter((d) => d > 0.5);
    check(`${label}: the messages move only when a line is added`, jumps.length <= 12, { jumps: jumps.map(Math.round), lines });
    if (process.env.DBG) console.log(label, JSON.stringify(rec.slice(1).map((r, i) => [Math.round(r[3] - rec[i][3]), Math.round(r[2] - rec[i][2]), Math.round(r[4]), r[5], Math.round(r[6]), r[7], r[8]]).filter((x) => x[0] || x[1])));
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
