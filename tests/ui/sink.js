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
  const trace = await p.evaluate(() => new Promise((res) => {
    const b = document.getElementById('bubble'), out = [], t0 = performance.now();
    const f = () => {
      const cs = getComputedStyle(b), m = /inset\(([\d.]+)px/.exec(cs.clipPath);
      const call = (window.__calls || []).find((c) => c[0] === 'back_to_menu' || c[0] === 'show_luna_menu');
      out.push([Math.round(performance.now() - t0), m ? +m[1] : -40, +(+cs.opacity).toFixed(2), (window.__calls || []).filter((c) => c[0] === 'show_luna_menu').length, (window.__calls || []).filter((c) => c[0] === 'back_to_menu').length]);
      if (performance.now() - t0 < 700) requestAnimationFrame(f);
      else res(out);
    };
    document.getElementById('btn-back').click();
    requestAnimationFrame(f);
  }));
  console.log(trace.map((r) => r.join(' ')).join('\n'));
  const tops = trace.map((r) => r[1]);
  const steps = tops.slice(1).map((v, i) => v - tops[i]);
  check('it shrinks into her steadily: never back out, no sudden jump', steps.every((s) => s >= -0.01) && Math.max(...steps) < 110, steps.map(Math.round));
  const menuAt = trace.find((r) => r[3] > 0), goneAt = trace.find((r) => r[4] > 0);
  check('her bubbles start coming out as it reaches her', menuAt && menuAt[0] > 200 && menuAt[0] < 360, menuAt);
  check('its window goes once it is all the way in (and faded)', goneAt && goneAt[0] >= 390 && goneAt[0] < 520 && trace.find((r) => r[0] >= goneAt[0] - 20)[2] < 0.1, goneAt);
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
