// the chat's size is yours: drag its far edge and sides, it follows smoothly, gives a little
// at its limits, is kept, and a double-click gives it its own size again
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__r.html';
  const long = 'A long reply about the news, with a few lines of detail so the messages fill the bubble. '.repeat(3);
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  const make = (count, side, saved) => {
    const items = JSON.stringify(Array.from({ length: count }, (_, i) => ({ id: i + 1, role: i % 2 ? 'assistant' : 'user', text: long, meta: {} })));
    const handle = `(c) => { if (c === 'get_settings') return { customAgents: [], extraProjects: [], ...${JSON.stringify(saved)} }; }`;
    fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items},handle:${handle}};window.__LUNA_ANCHOR={side:'${side}',tail:300,room:700};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  };
  const geo = (p) => p.evaluate(() => {
    const g = document.getElementById('glass').getBoundingClientRect();
    const h = document.querySelector('.chat-head').getBoundingClientRect();
    const box = document.querySelector('.composer-box').getBoundingClientRect();
    const t = document.getElementById('tail').getBoundingClientRect();
    return { w: Math.round(g.width), h: Math.round(g.height), left: Math.round(g.left), top: Math.round(g.top), bottom: Math.round(g.bottom), fits: h.top >= g.top - 1 && box.bottom <= g.bottom + 1 && h.bottom <= g.bottom && box.top >= g.top, tail: Math.round(t.left + t.width / 2) };
  });
  const grip = (p, edge) => p.$eval(`.grip[data-edge="${edge}"]`, (e) => { const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
  // drag, sampling the glass every frame on the way
  const drag = async (p, edge, dx, dy, steps = 12) => {
    const [x, y] = await grip(p, edge);
    await p.mouse.move(x, y);
    await p.mouse.down();
    const seen = [];
    for (let i = 1; i <= steps; i++) {
      await p.mouse.move(x + (dx * i) / steps, y + (dy * i) / steps);
      seen.push(await geo(p));
    }
    return { seen, up: async () => { await p.mouse.up(); } };
  };
  const frames = (p, ms) => p.evaluate((ms) => new Promise((res) => {
    const out = [], t0 = performance.now();
    const f = (t) => {
      const g = document.getElementById('glass').getBoundingClientRect();
      out.push([g.width, g.height, t - t0]);
      if (t - t0 < ms) requestAnimationFrame(f);
      else res(out);
    };
    requestAnimationFrame(f);
  }), ms);
  // Done opening or springing: live, no entrance running, and the glass unchanged for
  // three drawn frames. Sample per frame: under load the renderer can stall, and timer
  // samples taken while no frame is drawn would look still mid-motion.
  const settled = (p) => p.waitForFunction(() => {
    const b = document.getElementById('bubble'), r = document.getElementById('glass').getBoundingClientRect();
    const key = [r.width, r.height, r.left, r.top].join();
    const still = b.classList.contains('live') && !b.classList.contains('pop') && window.__settleKey === key;
    window.__settleRun = still ? (window.__settleRun || 0) + 1 : 0;
    window.__settleKey = key;
    return window.__settleRun >= 3;
  }, null, { polling: 'raf' });
  // A size the bubble should reach: wait for it (bounded), then check what it is.
  // Under load, input and frames can be handled well after the action returns.
  const until = async (p, ok, ms = 5000) => {
    const end = Date.now() + ms;
    for (;;) {
      await settled(p);
      const g = await geo(p);
      if (ok(g) || Date.now() > end) return g;
      await p.waitForTimeout(100);
    }
  };
  const saved = (p) => p.evaluate(() => (window.__calls || []).filter((c) => c[0] === 'save_settings').map((c) => c[1].settings));

  for (const scheme of ['dark', 'light']) {
    make(10, 'above', {});
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await settled(p);
    let g = await until(p, (g) => g.w === 340 && g.h === 488);
    check('its own size, in the middle of its window, the tail on her', g.w === 340 && g.h === 488 && g.left === 170 && g.tail === 300, g);
    // the handle shows only when you point at the edge
    const pill = () => p.$eval('.grip[data-edge="n"]', (e) => +getComputedStyle(e, '::after').opacity);
    check('no handle until you point at it', (await pill()) === 0, await pill());
    // taller: the edge follows the pointer
    let d = await drag(p, 'n', 0, -150);
    check('taller: the edge follows the pointer, frame by frame', d.seen.every((s, i) => Math.abs(s.h - (488 + Math.round((150 * (i + 1)) / 12))) <= 1), d.seen.map((s) => s.h));
    check('the handle shows while you hold it', (await pill()) > 0.3, await pill());
    check('and it all stays in the bubble', d.seen.every((s) => s.fits), '');
    await p.screenshot({ path: OUT + `/resize-tall-${scheme}.png` });
    await d.up();
    await settled(p);
    g = await until(p, (g) => g.h === 638);
    check('let go: it stays that tall (a long chat fills it)', g.h === 638 && g.fits, g);
    check('and it is kept', JSON.stringify((await saved(p)).pop()) === JSON.stringify({ chatWidth: 0, chatHeight: 638 }), await saved(p));
    // wider: both sides move, it stays around her
    d = await drag(p, 'e', 60, 0);
    await d.up();
    await settled(p);
    g = await until(p, (g) => g.w === 460);
    check('wider: both sides move together (it stays in the middle; the tail stays on her)', g.w === 460 && g.left === 110 && g.tail === 300 && g.fits, g);
    // a corner does both
    d = await drag(p, 'nw', -20, -20);
    await d.up();
    await settled(p);
    g = await until(p, (g) => g.w === 500 && g.h === 658);
    check('a corner sizes both ways', g.w === 500 && g.h === 658, g);
    // past the screen: it gives a little, then springs back to the most there is
    d = await drag(p, 'n', 0, -300);
    const most = d.seen[d.seen.length - 1].h;
    check('past the screen it gives only a little', most > 680 && most <= 694, most);
    await d.up();
    // (sampled until the spring has settled, bounded: its steps are capped per frame,
    // so a stalled renderer takes longer in wall time, never jumps)
    const back = await p.evaluate(() => new Promise((res) => {
      const out = [], t0 = performance.now();
      const f = (t) => {
        out.push([0, document.getElementById('glass').getBoundingClientRect().height]);
        const still = out.length > 4 && out.slice(-4).every((s) => Math.abs(s[1] - out.at(-1)[1]) < 0.01);
        if (still || t - t0 > 3000) res(out); else requestAnimationFrame(f);
      };
      requestAnimationFrame(f);
    }));
    const hs = back.map((f) => f[1]);
    check('then springs back smoothly (no jumps, no overshoot)', hs.every((h, i) => i === 0 || (h <= hs[i - 1] + 0.01 && hs[i - 1] - h < 6)) && Math.abs(hs[hs.length - 1] - 680) < 0.5, hs.map(Math.round));
    // smaller than it can be: it stops at its smallest
    d = await drag(p, 'e', -400, 0);
    await d.up();
    await settled(p);
    g = await until(p, (g) => g.w === 300);
    check('never smaller than it can be read in', g.w === 300 && g.fits, g);
    // double-click an edge: its own size again, smoothly
    const startHeight = g.h;
    const [x, y] = await grip(p, 'n');
    await p.mouse.dblclick(x, y);
    const reset = await frames(p, 800);
    g = await until(p, (g) => g.w === 340 && g.h === 488);
    check('double-click: its own size again', g.w === 340 && g.h === 488, g);
    // A delayed frame can move farther. Allow for elapsed time up to the spring's 32 ms step cap.
    const smooth = reset.every(([w, h, t], i) => {
      if (!i) return true;
      const [prevW, prevH, prevT] = reset[i - 1];
      const scale = Math.max(1, Math.min(32, t - prevT) / (1000 / 60));
      return Math.abs(w - prevW) < 12 * scale && prevH - h < 40 * scale && h <= prevH + 0.01;
    });
    const intermediateHeights = new Set(reset.filter(([, h]) => h > g.h + 1 && h < startHeight - 1).map(([, h]) => Math.round(h)));
    check('getting there smoothly', smooth && intermediateHeights.size >= 3, reset.map((f) => f.map(Math.round)));
    check('and its own size is what is kept', JSON.stringify((await saved(p)).pop()) === JSON.stringify({ chatWidth: 0, chatHeight: 0 }), '');
    // the place you can take hold of it is clickable (inside the region Luna's app is told)
    const reg = await p.evaluate(() => (window.__calls || []).filter((c) => c[0] === 'bubble_region').pop()[1]);
    g = await geo(p);
    check('its edges are inside what takes the mouse', reg.x <= g.left - 7 && reg.x + reg.w >= g.left + g.w + 7 && reg.y <= g.top - 7, { reg, g });
    // no text gets selected by a drag
    check('dragging selects nothing', (await p.evaluate(() => String(getSelection()))) === '', await p.evaluate(() => String(getSelection())));
    check(`${scheme} no errors`, !errs.length, errs);
  }

  // a short chat is the size you made it too: drag it bigger, let go, it stays
  make(2, 'above', { chatWidth: 420, chatHeight: 600 });
  let p = await (await b.newContext({ viewport: { width: 680, height: 900 }, deviceScaleFactor: 1 })).newPage();
  await p.goto('file://' + page);
  await settled(p);
  let g = await until(p, (g) => g.w === 420 && g.h === 600);
  const short = g.h;
  check('a short chat: the size you kept comes back, all of it', g.w === 420 && short === 600, g);
  let d = await drag(p, 'n', 0, -40);
  check('while you size it, it shows the size you give it', Math.abs(d.seen[d.seen.length - 1].h - 640) <= 1, d.seen.map((s) => s.h));
  await d.up();
  await settled(p);
  g = await until(p, (g) => g.h === 640);
  check('let go: it stays that size', g.h === 640 && g.fits, g);
  check('its messages sit at the bottom, by the box', await p.evaluate(() => { const m = document.getElementById('messages'), last = m.lastElementChild.getBoundingClientRect(); return m.getBoundingClientRect().bottom - last.bottom < 12; }), '');
  // nothing said yet: the size you made it all the same (like Settings and every bubble)
  await p.evaluate(() => window.__emit('chat', { kind: 'reset', snapshot: { selection: { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: '' }, busy: false, items: [] } }));
  await settled(p);
  check('nothing said yet: the size you made it, its edges there to size it', (await geo(p)).h === 640 && (await p.$eval('.grip[data-edge="n"]', (e) => getComputedStyle(e).display)) !== 'none', await geo(p));

  // a short chat, sized bigger than it needs: a click on its edge leaves it be; a
  // double-click (two clicks in a row) gives it its own size again
  make(2, 'above', { chatWidth: 480, chatHeight: 600 });
  p = await (await b.newContext({ viewport: { width: 680, height: 900 }, deviceScaleFactor: 1 })).newPage();
  await p.goto('file://' + page);
  await settled(p);
  g = await geo(p);
  const [ex, ey] = await grip(p, 'e');
  await p.mouse.click(ex, ey);
  await settled(p);
  let g2 = await geo(p);
  check('a click on its edge leaves it as it is', g2.h === g.h && g2.w === g.w, [g, g2]);
  const [nx, ny] = await grip(p, 'n');
  await p.mouse.click(nx, ny);
  await p.waitForTimeout(120);
  await p.mouse.click(nx, ny);
  await settled(p);
  g2 = await until(p, (g) => g.w === 340 && g.h === 488);
  check('a short chat: double-click its edge, its own size again', g2.w === 340 && g2.h === 488, g2);
  check('and that is kept', JSON.stringify((await saved(p)).pop()) === JSON.stringify({ chatWidth: 0, chatHeight: 0 }), await saved(p));

  // on Windows, letting go outside the chat may never reach it: while an edge is held the
  // whole window keeps the mouse, and if the release is lost anyway it still ends
  {
    const [hx, hy] = await grip(p, 'n');
    const before = (await geo(p)).h;
    await p.mouse.move(hx, hy);
    await p.mouse.down();
    await p.waitForTimeout(60);
    const held = await p.evaluate(() => window.__calls.filter((c) => c[0] === 'bubble_region').pop()[1]);
    check('holding an edge: the whole window takes the mouse', held.x === 0 && held.y === 0 && held.w === 680 && held.h === 900, held);
    await p.mouse.move(hx, hy - 120, { steps: 6 });
    const dragged = await until(p, (g) => g.h > before + 100);
    check('and it sizes as you drag', dragged.h > before + 100, dragged);
    // the release is lost: the next move says no button is down
    await p.evaluate(() => document.querySelector('.grip[data-edge="n"]').dispatchEvent(new PointerEvent('pointermove', { bubbles: true, buttons: 0, clientX: 300, clientY: 100, pointerId: 1 })));
    await settled(p);
    const after = await geo(p);
    check('a lost release still ends it, at the size it got to', after.h > before + 100 && !(await p.$eval('#bubble', (e) => e.classList.contains('sizing'))), { before, after });
    // (the region is sent on a later frame; wait for it, bounded)
    await p.waitForFunction(() => window.__calls.filter((c) => c[0] === 'bubble_region').pop()[1].w < 680, null, { polling: 'raf', timeout: 5000 }).catch(() => {});
    const freed = await p.evaluate(() => window.__calls.filter((c) => c[0] === 'bubble_region').pop()[1]);
    check('and only the bubble takes the mouse again', freed.w < 680, freed);
    await p.mouse.up();
    // the window losing focus mid-drag ends it too
    await p.mouse.move(hx, hy);
    await p.mouse.down();
    await p.mouse.move(hx, hy - 80, { steps: 4 });
    await p.evaluate(() => window.dispatchEvent(new Event('blur')));
    await settled(p);
    check('losing focus mid-drag ends it too', !(await p.$eval('#bubble', (e) => e.classList.contains('sizing'))), await geo(p));
    await p.mouse.up();
    // and the browser's own double-click resets it as well
    await p.evaluate(() => window.__emit('settings-changed', { chatWidth: 500, chatHeight: 0 }));
    await settled(p);
    await p.dispatchEvent('.grip[data-edge="e"]', 'dblclick');
    await settled(p);
    const reset = await until(p, (g) => g.w === 340);
    check("Windows' own double-click resets it too", reset.w === 340, reset);
  }

  // below her: the far edge is the bottom one
  make(10, 'below', {});
  p = await (await b.newContext({ viewport: { width: 680, height: 900 }, deviceScaleFactor: 1 })).newPage();
  await p.goto('file://' + page);
  await settled(p);
  d = await drag(p, 'n', 0, 100);
  await d.up();
  await settled(p);
  g = await until(p, (g) => g.h === 588);
  check('below her: drag the bottom edge down for taller', g.h === 588 && g.top <= 13 && g.fits, g);
  await p.screenshot({ path: OUT + '/resize-below.png' });

  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
