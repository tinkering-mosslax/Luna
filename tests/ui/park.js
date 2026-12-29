// Before Luna hides the chat window the page is parked: transparent, with no state
// classes and nothing animating, and that frame drawn. A hidden WebView keeps its styles
// and last frame; a bubble hidden mid-close restarted its close when shown again (the
// chat shrank from full size, then opened: "it opened twice"), and one hidden while still
// drawn (Reduced Motion) could flash on the next show.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const file = path.join(ui, '__park.html');
const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
const setup = `
  window.__LUNA_PREWARM = true;
  window.__frames = 0;
  (function count() { window.__frames++; requestAnimationFrame(count); })();
  // (a busy computer: frames come late, timers don't)
  const raf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (f) => raf(function g(t) { window.__hold ? setTimeout(() => raf(g), 30) : f(t); });
  window.__parkedAt = null;
  new MutationObserver(() => {
    const b = document.getElementById('bubble');
    if (b && !b.classList.contains('live') && window.__parkedAt == null && window.__closing) window.__parkedAt = window.__frames;
  }).observe(document.documentElement, { subtree: true, attributes: true, attributeFilter: ['class'] });
  window.__tucks = [];
  window.__MOCK = { handle(cmd) {
    if (cmd === 'tuck_away' || cmd === 'back_to_menu') {
      const b = document.getElementById('bubble');
      window.__tucks.push({ cmd, cls: b.className, anims: b.getAnimations().length,
        opacity: getComputedStyle(b).opacity, frames: window.__frames - (window.__parkedAt ?? window.__frames) });
    }
  } };
  ${mock};
  const emit = window.__TAURI__.event.emit;
  window.__TAURI__.event.emit = (e, ...a) => { if (e === 'bubble-ready') window.__warmed = true; return emit(e, ...a); };`;

(async () => {
  const browser = await chromium.launch();
  const results = [];
  const check = (ok, name, detail = '') => results.push(`${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : ' :: ' + detail}`);
  try {
    fs.writeFileSync(file, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8')
      .replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));
    for (const reducedMotion of ['no-preference', 'reduce']) {
      const p = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion });
      const errors = [];
      p.on('pageerror', e => errors.push(e.message));
      await p.goto(pathToFileURL(file).href);
      await p.waitForFunction(() => window.__warmed);
      const tag = reducedMotion === 'reduce' ? 'reduced' : 'animated';
      for (const [mode, showing] of [['chat', 1], ['settings', 2]]) {
        await p.evaluate(([mode, showing]) => window.__emit('bubble-show', { mode, showing,
          ready: { settings: { maxShortcuts: 6, shortcuts: [], customAgents: [] } } }), [mode, showing]);
        await p.waitForSelector('#bubble.live');
        await p.waitForTimeout(reducedMotion === 'reduce' ? 200 : 900);
        await p.evaluate(() => { window.__closing = true; window.__parkedAt = null; window.__emit('bubble-close', {}); });
        await p.waitForFunction(n => window.__tucks.length === n, showing, { timeout: 3000 });
        const t = await p.evaluate(() => window.__tucks.at(-1));
        await p.evaluate(() => { window.__closing = false; });
        const stale = /\b(live|pop|closing|settle|away|back|nudge)\b/.test(t.cls);
        check(!stale && t.anims === 0 && Number(t.opacity) === 0, `${tag} ${mode}: parked (transparent, no state, still) when hidden`, JSON.stringify(t));
        check(t.frames >= 2, `${tag} ${mode}: the parked frame is drawn before the hide`, JSON.stringify(t));
      }
      // Opened again during the park: that opening wins and nothing hides it.
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat', showing: 3 }));
      await p.waitForSelector('#bubble.live');
      await p.waitForTimeout(reducedMotion === 'reduce' ? 200 : 900);
      const before = await p.evaluate(() => window.__tucks.length);
      await p.evaluate(() => {
        window.__emit('bubble-close', {});
        // as soon as it starts to park (or close), it's asked for again
        setTimeout(() => window.__emit('bubble-show', { mode: 'chat', showing: 4 }), 0);
      });
      await p.waitForTimeout(800);
      const after = await p.evaluate(() => ({ tucks: window.__tucks.length, live: document.getElementById('bubble').classList.contains('live') }));
      check(after.tucks === before && after.live, `${tag}: reopening while it parks keeps it open, without a stale hide`, JSON.stringify(after));
      const late = await p.evaluate(() => new Promise((done) => {
        const before = window.__tucks.length;
        window.__emit('bubble-close', {});
        const look = setInterval(() => {
          if (document.getElementById('bubble').classList.contains('live')) return;
          clearInterval(look);
          window.__hold = true; // (parked: its cleared frame isn't drawn yet)
          setTimeout(() => {
            const early = window.__tucks.length > before;
            window.__hold = false;
            setTimeout(() => done({ early, hidden: window.__tucks.length > before }), 300);
          }, 600);
        }, 1);
      }));
      check(!late.early && late.hidden, `${tag}: on a busy computer it's hidden only once the cleared frame is drawn`, JSON.stringify(late));
      check(!errors.length, `${tag}: no errors`, errors.join(' | '));
      await p.close();
    }
  } finally {
    fs.rmSync(file, { force: true });
    await browser.close();
  }
  console.log(results.join('\n'));
  console.log(results.every(r => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  if (results.some(r => r.startsWith('FAIL'))) process.exitCode = 1;
})();
