// carrying Luna about with the chat open: the bubble stays put in its window (the window
// moves with her), only its tail slides near a screen edge; when it must go to her other
// side it is out of sight while it does, says so (so the window follows), then comes back
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__k.html';
  const long = 'A reply with a few lines of detail. '.repeat(4);
  const items = JSON.stringify(Array.from({ length: 6 }, (_, i) => ({ id: i + 1, role: i % 2 ? 'assistant' : 'user', text: long, meta: {} })));
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 } })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto('file://' + page);
  await p.waitForTimeout(900);
  // (opened, and done easing to its size, before it is measured)
  await p.waitForFunction(() => {
    const b = document.getElementById('bubble'), h = document.getElementById('glass').getBoundingClientRect().height;
    window.__openRun = window.__openHeight === h && !b.classList.contains('pop') ? (window.__openRun || 0) + 1 : 0;
    window.__openHeight = h;
    return window.__openRun >= 3;
  }, null, { polling: 100 });
  // (the glass spring and fades run on frames: wait until nothing has changed for
  // three frames, bounded, rather than a wall-clock guess a stalled renderer outruns)
  const settle = () => p.waitForFunction(() => {
    const g = document.getElementById('glass').getBoundingClientRect(), b = document.getElementById('bubble');
    const key = [g.height, g.top, getComputedStyle(b).opacity, document.getElementById('stage').dataset.side].join();
    window.__settle = key === window.__settleKey ? (window.__settle || 0) + 1 : 0;
    window.__settleKey = key;
    return window.__settle >= 3 && !b.getAnimations().some((m) => m.playState === 'running');
  }, null, { polling: 'raf', timeout: 5000 }).catch(() => {});
  const geo = () => p.evaluate(() => { const g = document.getElementById('glass').getBoundingClientRect(), t = document.getElementById('tail').getBoundingClientRect(); return { left: g.left, w: g.width, top: g.top, h: g.height, tail: t.left + t.width / 2 }; });
  const g0 = await geo();
  const reg = () => p.evaluate(() => (window.__calls || []).filter((c) => c[0] === 'bubble_region').pop()[1]);
  let r = await reg();
  check('it tells Luna its width and side (she carries the window by them)', r.width === 340 && r.side === 'above', r);
  // near a screen edge: only the tail moves, the bubble stays where it is in its window
  const seen = [];
  for (const tail of [360, 400, 440, 470, 490]) {
    await p.evaluate((tail) => window.__emit('bubble-anchor', { side: 'above', tail, room: 800 }), tail);
    await p.waitForTimeout(40);
    seen.push(await geo());
  }
  check('near an edge: the bubble stays put, only its tail slides', seen.every((s) => s.left === g0.left && s.w === g0.w && s.h === g0.h), seen.map((s) => s.left));
  await p.waitForTimeout(300);
  // (the tail eases there: wait until it has stopped, the same for three samples, longer
  // than one slow frame, not for a fixed time)
  await p.waitForFunction(() => {
    const t = document.getElementById('tail').getBoundingClientRect().left;
    window.__tailRun = window.__lastTail === t ? (window.__tailRun || 0) + 1 : 0;
    window.__lastTail = t;
    return window.__tailRun >= 3;
  }, null, { polling: 100 });
  check('the tail ends up as near her as the corner allows', Math.abs((await geo()).tail - (g0.left + g0.w - 28)) < 1, await geo());
  // less room above as she's carried up: it gets smaller, smoothly
  await p.evaluate(() => window.__emit('bubble-anchor', { side: 'above', tail: 340, room: 400 }));
  await settle();
  let g = await geo();
  check('carried up, less room: it fits the room left', g.h <= 400 - 12 - 8 + 0.5 && g.h > 300, g);
  // no room above at all: it goes to her other side, out of sight while it does
  const before = (await p.evaluate(() => window.__calls.length));
  await p.evaluate(() => {
    window.__ops = [];
    const bub = document.getElementById('bubble');
    const f = () => { window.__ops.push([+getComputedStyle(bub).opacity, document.getElementById('stage').dataset.side]); window.__raf = requestAnimationFrame(f); };
    f();
    window.__emit('bubble-anchor', { side: 'below', tail: 340, room: 700 });
  });
  await p.waitForTimeout(300);
  await settle();
  const ops = await p.evaluate(() => { cancelAnimationFrame(window.__raf); return window.__ops; });
  check('it is out of sight while it changes side', ops.filter((o) => o[1] === 'below').length > 0 && ops.every((o, i) => i === 0 || o[1] === ops[i - 1][1] || o[0] < 0.02), ops.filter((o, i) => i && o[1] !== ops[i - 1][1]));
  check('and fades back in on the other side', ops[ops.length - 1][0] === 1 && ops[ops.length - 1][1] === 'below', ops.slice(-2));
  const calls = await p.evaluate((n) => window.__calls.slice(n).filter((c) => c[0] === 'bubble_region').map((c) => c[1].side), before);
  check('it tells Luna once it is laid out there (only then does the window move)', calls[calls.length - 1] === 'below', calls);
  g = await geo();
  check('below her: it hangs from the top of its window', g.top <= 13, g);
  // several anchors while crossing: the latest counts
  await p.evaluate(() => { window.__emit('bubble-anchor', { side: 'above', tail: 340, room: 800 }); window.__emit('bubble-anchor', { side: 'above', tail: 380, room: 800 }); });
  // (the crossing waits for its fade to end: bounded wait for where it lands)
  await p.waitForFunction(() => {
    const g = document.getElementById('glass').getBoundingClientRect(), t = document.getElementById('tail').getBoundingClientRect();
    return document.getElementById('stage').dataset.side === 'above' && Math.abs(t.left + t.width / 2 - 380) < 1 && g.top > 13;
  }, null, { polling: 'raf', timeout: 5000 }).catch(() => {});
  g = await geo();
  check('crossing back with more anchors on the way: the latest wins', Math.abs(g.tail - 380) < 1 && (await p.$eval('#stage', (e) => e.dataset.side)) === 'above', g);
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
