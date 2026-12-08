// Back: the bubble glides into Luna, smoothly, and its window goes the moment it's in
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__sink.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:[{id:'1',role:'user',text:'hello'},{id:'2',role:'assistant',text:'Hi there.'}]};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: 'dark' })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto('file://' + page);
  await p.waitForTimeout(1200);
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  // Timed against the motion itself (when its animation ends), not the wall clock, so a
  // busy machine that runs it a little late doesn't fail it. Traced until the window goes.
  const { trace, motionEnd } = await p.evaluate(() => new Promise((res) => {
    const b = document.getElementById('bubble'), out = [], t0 = performance.now();
    let motionEnd = null;
    b.addEventListener('animationend', (e) => {
      if (e.target === b && e.animationName === 'morph-out') motionEnd = Math.round(performance.now() - t0);
    });
    const calls = (name) => (window.__calls || []).filter((c) => c[0] === name).length;
    const f = () => {
      const cs = getComputedStyle(b), m = /inset\(([\d.]+)px/.exec(cs.clipPath);
      const now = Math.round(performance.now() - t0);
      out.push([now, m ? +m[1] : -40, +(+cs.opacity).toFixed(2), calls('show_luna_menu'), calls('back_to_menu')]);
      const gone = out.find((r) => r[4] > 0);
      if (now < 3000 && !(gone && now > gone[0] + 60)) requestAnimationFrame(f);
      else res({ trace: out, motionEnd });
    };
    document.getElementById('btn-back').click();
    requestAnimationFrame(f);
  }));
  console.log(trace.map((r) => r.join(' ')).join('\n'), '\nmotion ends', motionEnd);
  const tops = trace.map((r) => r[1]);
  const steps = tops.slice(1).map((v, i) => v - tops[i]);
  check('it shrinks into her steadily: never back out, no sudden jump', steps.every((s) => s >= -0.01) && Math.max(...steps) < 110, steps.map(Math.round));
  const menuAt = trace.find((r) => r[3] > 0), goneAt = trace.find((r) => r[4] > 0);
  check('her bubbles start coming out as it reaches her (not at once, before it is in)',
    menuAt && menuAt[0] > 200 && motionEnd !== null && menuAt[0] <= motionEnd, { menuAt, motionEnd });
  check('its window goes once it is all the way in (and faded), not on a late guess',
    goneAt && motionEnd !== null && goneAt[0] >= motionEnd && goneAt[0] - motionEnd < 100 && trace.find((r) => r[0] >= goneAt[0] - 20)[2] < 0.1,
    { goneAt, motionEnd });
  // Opening an embedded website uses the same exit: a busy frame must not make
  // the separate page replace the bubble before the bubble has finished shrinking.
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0', showing: 2,
    ready: { widget: { name: 'Music', widget: { kind: 'web', url: 'https://music.youtube.com/' } } } }));
  await p.locator('#bubble.live:not(.pop) #btn-widget-open').waitFor();
  const handoff = await p.evaluate(() => new Promise(resolve => {
    const b = document.getElementById('bubble');
    let ended = false;
    b.addEventListener('animationend', e => { if (e.target === b && e.animationName === 'morph-out') ended = true; });
    const start = window.__calls.length;
    const frame = () => {
      const calls = window.__calls.slice(start).map(([name]) => name);
      if (calls.includes('tuck_away') || calls.includes('widget_page')) resolve({ calls, ended });
      else requestAnimationFrame(frame);
    };
    document.getElementById('btn-widget-open').click();
    requestAnimationFrame(frame);
  }));
  check('Open full page waits for the same sink animation to finish', handoff.ended, handoff);
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
