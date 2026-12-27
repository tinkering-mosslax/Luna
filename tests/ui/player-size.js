// A widget that fits its content (kind.json `fitContent`, as YouTube Music's does): as big as
// its page to start with, yours to size (a size of its own, kept apart from the other
// bubbles'), and a double-click on an edge fits the page again. A synthetic package.
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
const fixtures = path.join(__dirname, 'fixtures');
const policy = fs.readFileSync(path.join(__dirname, '../../src-tauri/src/kinds.rs'), 'utf8').match(/pub const PAGE_POLICY: &str = "([^"]+)"/)[1];
const handle = `(cmd, a) => {
  const st = window.__st || (window.__st = { customAgents: [], extraProjects: [] });
  if (cmd === 'get_settings') return { ...st };
  if (cmd === 'save_settings') { Object.assign(st, a.settings); return null; }
  if (cmd === 'widget_info') {
    const id = a.index ? 'other' : 'tunes', url = a.index ? 'https://second.example/' : 'https://tunes.example.com/';
    return { name: 'Tunes', target: url, kindVersion: 1, fitContent: true, options: [], site: { host: 'tunes.example.com', allowed: true },
      label: 'web-1', state: null, widget: { kind: 'kind', id, url: 'http://luna-kind.localhost/' + id + '/' } };
  }
}`;
const STATE = { title: 'Tunes', site: 'tunes.example.com' };
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__ps.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:860};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: 'dark' })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  await p.route('http://luna-kind.localhost/**', (route) => {
    const headers = { 'Content-Security-Policy': policy, 'Access-Control-Allow-Origin': '*' };
    const resource = new URL(route.request().url()).pathname;
    if (resource === '/tunes/' || resource === '/other/') return route.fulfill({ headers, contentType: 'text/html',
      body: fs.readFileSync(path.join(fixtures, 'site-kind.html'), 'utf8').replace('<head>', '<head><link rel="stylesheet" href="/_luna/kit.css"><script src="/_luna/kit.js"></script>') });
    const files = { '/_luna/kit.js': path.join(UI, 'kinds/kit.js'), '/_luna/kit.css': path.join(UI, 'kinds/kit.css') };
    if (files[resource]) return route.fulfill({ headers, path: files[resource] });
    return route.fulfill({ status: 404 });
  });
  await p.goto('file://' + page);
  await p.waitForTimeout(900);
  const h = () => p.evaluate(() => Math.round(document.getElementById('glass').getBoundingClientRect().height));
  const st = () => p.evaluate(() => ({ ...window.__st }));
  // the bubble's size eases to its new height: wait until it has stopped (the same for
  // three samples, longer than one slow frame), not for a fixed time
  const settled = async () => {
    await p.evaluate(() => { window.__lastHeight = undefined; window.__heightRun = 0; });
    await p.waitForFunction(() => {
      const now = document.getElementById('glass').getBoundingClientRect().height;
      window.__heightRun = window.__lastHeight === now ? window.__heightRun + 1 : 0;
      window.__lastHeight = now;
      return window.__heightRun >= 3;
    }, null, { polling: 120 });
  };
  const show = async (mode) => {
    await p.evaluate((m) => window.__emit('bubble-show', { mode: m }), mode);
    await p.waitForTimeout(700);
    await settled();
    if (mode.startsWith('widget:')) {
      await p.evaluate((s) => window.__emit('widget-state', { label: 'web-1', state: s }), STATE);
      await p.waitForTimeout(900);
    }
  };
  await show('widget:0');
  const fitted = await h();
  const grip = () => p.$eval('.grip[data-edge="n"]', (e) => { const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2, getComputedStyle(e).display]; });
  const [x, y, shown] = await grip();
  check('to start with: as big as its page (not the others\' size), with its edges to size it', fitted > 120 && fitted < 440 && shown !== 'none', [fitted, shown]);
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
  const key = JSON.stringify(['widget', 'tunes', 'https://tunes.example.com/']);
  check('let go: kept as this widget’s own size', s.pageSizes?.[key]?.[1] === fitted + 100 && !s.chatHeight, s);
  await show('widget:1');
  check('another widget does not inherit the first one’s resized panel', Math.abs(await h() - fitted) <= 1, await h());
  await show('chat');
  check('Chat keeps its own size', (await h()) === 488, await h());
  await show('widget:0');
  check('the widget again: the size you gave it', Math.abs((await h()) - (fitted + 100)) <= 1, await h());
  // double-click an edge: as big as its page again
  const [x2, y2] = await grip();
  await p.mouse.dblclick(x2, y2);
  await p.waitForFunction(k => !window.__st.pageSizes?.[k] && !!window.__st.pageSizes, key);
  await settled();
  s = await st();
  check('double-click: as big as its page again', Math.abs((await h()) - fitted) <= 1 && !s.pageSizes?.[key], [await h(), s]);
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  const passed = results.every((r) => r.startsWith('PASS'));
  console.log(passed ? 'ALL PASS' : 'SOME FAILED');
  if (!passed) process.exitCode = 1;
  fs.unlinkSync(page);
  await b.close();
})();
