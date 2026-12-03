// A site's player: as big as the player to start with, yours to size (a size of its own,
// kept apart from the other bubbles'), and a double-click on an edge fits the player again
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
const handle = `(cmd, a) => {
  const st = window.__st || (window.__st = { customAgents: [], extraProjects: [] });
  if (cmd === 'get_settings') return { ...st };
  if (cmd === 'save_settings') { Object.assign(st, a.settings); return null; }
  if (cmd === 'widget_info') return { name: 'YouTube Music', widget: { kind: 'web', url: 'https://music.youtube.com/' }, label: 'web-1', state: null };
}`;
const STATE = { title: 'YouTube Music', site: 'music.youtube.com', media: { title: 'Midnight City', artist: 'M83', album: 'Hurry Up', art: '', playing: true, t: 42, dur: 243, volume: 0.6, canPrev: true, canNext: true } };
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__ps.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:860};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: 'dark' })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  await p.goto('file://' + page);
  await p.waitForTimeout(900);
  const h = () => p.evaluate(() => Math.round(document.getElementById('glass').getBoundingClientRect().height));
  const st = () => p.evaluate(() => ({ ...window.__st }));
  // the bubble's size eases to its new height: wait until it has stopped (the same for
  // three samples, longer than one slow frame), not for a fixed time
  const settled = () => p.waitForFunction(() => {
    const now = document.getElementById('glass').getBoundingClientRect().height;
    window.__heightRun = window.__lastHeight === now ? (window.__heightRun || 0) + 1 : 0;
    window.__lastHeight = now;
    return window.__heightRun >= 3;
  }, null, { polling: 120 });
  const show = async (mode) => {
    await p.evaluate((m) => window.__emit('bubble-show', { mode: m }), mode);
    await p.waitForTimeout(700);
    await settled();
    if (mode === 'widget:0') {
      await p.evaluate((s) => window.__emit('widget-state', { label: 'web-1', state: s }), STATE);
      await p.waitForTimeout(900);
    }
  };
  await show('widget:0');
  const fitted = await h();
  const grip = () => p.$eval('.grip[data-edge="n"]', (e) => { const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2, getComputedStyle(e).display]; });
  const [x, y, shown] = await grip();
  check('to start with: as big as the player (not the others\' size), with its edges to size it', fitted > 200 && fitted < 440 && shown !== 'none', [fitted, shown]);
  // sized: it takes the size you give it, kept as the player's own
  await p.mouse.move(x, y);
  await p.mouse.down();
  await p.mouse.move(x, y - 50, { steps: 5 });
  await p.mouse.move(x, y - 100, { steps: 5 });
  await p.waitForTimeout(100);
  check('dragged: it follows from where it was', Math.abs((await h()) - (fitted + 100)) <= 2, [await h(), fitted]);
  await p.mouse.up();
  await p.waitForTimeout(600);
  let s = await st();
  check('let go: kept as the player\'s own size, the others\' untouched', s.playerHeight === fitted + 100 && !s.chatHeight, s);
  // the chat: the size the others share
  await show('chat');
  check('the chat: the size the others share', (await h()) === 488, await h());
  await show('widget:0');
  check('the player again: the size you gave it', Math.abs((await h()) - (fitted + 100)) <= 1, await h());
  // double-click an edge: as big as the player again
  const [x2, y2] = await grip();
  await p.mouse.dblclick(x2, y2);
  await p.waitForTimeout(800);
  s = await st();
  check('double-click: as big as the player again', Math.abs((await h()) - fitted) <= 1 && !s.playerHeight, [await h(), s]);
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
