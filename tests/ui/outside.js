const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const results = [];
  for (const mode of ['chat', 'settings', 'widget:0']) {
    const handle = `(cmd,a)=>{ if(cmd==='widget_info') return {name:'YouTube Music',widget:{kind:'web',url:'https://music.youtube.com/'},label:'web-1',state:null}; return undefined; }`;
    fs.writeFileSync(UI + '/__ou.html', fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='${mode}';${mock}</script><script src="chat.js"></script>`));
    const p = await (await b.newContext({ viewport: { width: 380, height: 520 } })).newPage();
    const errs = []; p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + UI + '/__ou.html');
    // (opened and done with its entrance before it's clicked)
    await p.locator('#bubble.live:not(.pop)').waitFor({ timeout: 10000 });
    await p.waitForTimeout(200);
    const tucked = () => p.evaluate(() => window.__calls.filter((c) => c[0] === 'tuck_away').length);
    // on the bubble: stays
    const box = await p.evaluate(() => { const r = document.getElementById('glass').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + 30 }; });
    await p.mouse.click(box.x, box.y); await p.waitForTimeout(600);
    const stayed = (await tucked()) === 0;
    // in the clear space above it: closes
    await p.mouse.click(6, 300);
    // (it tucks away once its closing motion ends: wait for that, bounded)
    await p.waitForFunction(() => window.__calls.filter((c) => c[0] === 'tuck_away').length >= 1, null, { timeout: 5000 }).catch(() => {});
    await p.waitForTimeout(200);
    const closed = (await tucked()) === 1;
    results.push(stayed && closed);
    console.log(mode.padEnd(10), 'click on it stays:', stayed, '| click beside it closes:', closed, '| errors', errs);
    await p.close();
  }
  // a dropdown open in the picker: choosing from it doesn't close the bubble
  fs.writeFileSync(UI + '/__ou.html', fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const p = await (await b.newContext({ viewport: { width: 380, height: 520 } })).newPage();
  await p.goto('file://' + UI + '/__ou.html'); await p.waitForTimeout(900);
  await p.click('#context-summary'); await p.waitForTimeout(500);
  await p.click('.select-wrap:has(#sel-project) .select-btn'); await p.waitForTimeout(200);
  await p.click('.select-list .opt:nth-of-type(2)'); await p.waitForTimeout(500);
  const ok = (await p.evaluate(() => window.__calls.filter((c) => c[0] === 'tuck_away').length)) === 0;
  console.log('choosing from a dropdown keeps it open:', ok);
  console.log(results.every(Boolean) && ok ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(UI + '/__ou.html'); await b.close();
})();
