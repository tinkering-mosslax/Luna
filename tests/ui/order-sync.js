// Her bubbles dragged into a new order around her: Settings' row shows it at once
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__os.html';
  const handle = `(c, a) => {
    const st = window.__st || (window.__st = { shortcuts: [{ name: 'YouTube Music', target: 'https://music.youtube.com/', kind: '' }], menuOrder: ['chat', 'https://music.youtube.com/', 'orca', 'settings'], hiddenBubbles: [] });
    if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st };
    if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 } })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  await p.goto('file://' + page);
  await p.waitForTimeout(800);
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
  await p.waitForTimeout(700);
  await p.getByRole('button', { name: /^Widget Library/ }).click();
  const row = () => p.$$eval('#menu-row .library-entry strong', (l) => l.map((e) => e.textContent));
  check('Settings shows her order', JSON.stringify(await row()) === JSON.stringify(['YouTube Music']), await row());
  // dragged around her: Luna saves it and tells the chat
  await p.evaluate(() => window.__emit('settings-changed', { ...window.__st, menuOrder: ['orca', 'chat', 'settings', 'https://music.youtube.com/'], maxShortcuts: 6, customAgents: [], extraProjects: [] }));
  await p.waitForTimeout(200);
  check('rearranged around her: Settings shows the new order at once', JSON.stringify(await row()) === JSON.stringify(['YouTube Music']), await row());
  await p.evaluate(() => {
    const [sc] = window.__st.shortcuts;
    window.__emit('settings-changed', { ...window.__st, maxShortcuts: 6,
      menuOrder: ['orca', 'chat', 'settings', sc.target], shortcuts: [], archivedShortcuts: [sc] });
  });
  await p.locator('#menu-row .library-entry.removed').waitFor();
  check('a native archive refreshes Settings without changing the saved order',
    await p.locator('#menu-row .library-entry.removed strong').textContent() === 'YouTube Music');
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  const passed = results.every((r) => r.startsWith('PASS'));
  console.log(passed ? 'ALL PASS' : 'SOME FAILED');
  if (!passed) process.exitCode = 1;
  fs.unlinkSync(page);
  await b.close();
})();
