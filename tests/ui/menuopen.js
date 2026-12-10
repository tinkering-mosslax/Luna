// choosing from her menu while the chat is out: it changes to what you chose (the chat
// too, from Settings); choosing what it already shows changes nothing (no pop again)
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__m.html';
  const items = JSON.stringify([{ id: 1, role: 'user', text: 'hi', meta: {} }, { id: 2, role: 'assistant', text: 'Hey! What can I help you with?', meta: {} }]);
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';window.__LUNA_PREWARM=location.search==='?warm';${mock};window.__TAURI__.event.emit=async(e)=>{if(e==='bubble-ready')window.__warmed=true;};</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 } })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto('file://' + page);
  await p.waitForTimeout(900);
  check('a fresh Chat shows without waiting for a bubble-show event',
    await p.locator('#bubble.live #input').isVisible() && await p.locator('#messages').getByText('hi', { exact: true }).isVisible(), errs);
  const pops = () => p.evaluate(() => { window.__pops = 0; document.getElementById('bubble').addEventListener('animationstart', (e) => { if (e.animationName === 'bubble-in') window.__pops++; }); });
  await pops();
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
  await p.waitForTimeout(400);
  check('Chat chosen while the chat shows: nothing changes, no pop', (await p.evaluate(() => window.__pops)) === 0 && (await p.evaluate(() => document.activeElement.id)) === 'input', await p.evaluate(() => window.__pops));
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
  await p.waitForTimeout(600);
  check('Settings chosen: Settings', !(await p.$eval('#settings', (e) => e.hidden)), '');
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
  await p.waitForTimeout(400);
  check('Settings again: stays, no pop again', (await p.evaluate(() => window.__pops)) === 1, await p.evaluate(() => window.__pops));
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
  await p.waitForTimeout(600);
  check('then Chat: back to the chat', (await p.$eval('#settings', (e) => e.hidden)) && !(await p.$eval('#bubble', (e) => e.classList.contains('solo'))), '');
  // Settings left with its own Back: choosing Settings again opens it
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
  await p.waitForTimeout(600);
  await p.click('#btn-settings-close');
  await p.waitForTimeout(600);
  const hiddenAfterBack = await p.$eval('#settings', (e) => e.hidden);
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
  await p.waitForTimeout(600);
  check('left with Back, chosen again: it opens', !hiddenAfterBack || !(await p.$eval('#settings', (e) => e.hidden)), { hiddenAfterBack });
  check('no errors', !errs.length, errs);
  await p.goto('file://' + page + '?warm');
  await p.waitForFunction(() => window.__warmed);
  check('prewarm announces readiness without showing or marking read',
    !(await p.locator('#bubble').evaluate((el) => el.classList.contains('live'))) &&
    !(await p.evaluate(() => window.__calls.some(([name]) => name === 'mark_read'))));
  await p.evaluate(() => {
    window.__openDurations = [];
    document.getElementById('bubble').addEventListener('animationstart', (e) => {
      if (e.animationName === 'bubble-in') window.__openDurations.push(getComputedStyle(e.target).animationDuration.split(',')[0]);
    });
    window.__emit('bubble-show', { mode: 'settings' });
  });
  await p.waitForFunction(() => window.__openDurations.length === 1);
  check('first warm request opens the requested panel, not Chat', await p.locator('#settings').isVisible());
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
  await p.waitForFunction(() => window.__openDurations.length === 2);
  const durations = await p.evaluate(() => window.__openDurations);
  check('Chat and Settings use one opening duration', durations.every((duration) => duration === '0.7s'), durations);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
