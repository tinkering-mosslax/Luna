// deadlines on to-dos: shown as you'd say them, typed as you'd say them, picked from the clock, changed in place
// to-do list keeping its Markdown file, ticked off with a paw, agents' changes showing up
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
const KINDS = UI + '/kinds';
const LOCAL_KINDS = process.env.LUNA_TEST_KINDS;
if (!LOCAL_KINDS || !fs.existsSync(path.join(LOCAL_KINDS, 'todo', 'view.html'))) {
  throw new Error('Set LUNA_TEST_KINDS to a folder containing todo/view.html');
}
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__k4.html';
  const handle = `(c, a) => {
    const s = window.__kept || (window.__kept = { text: window.__start != null ? window.__start : '- [ ] Renew passport (by 2026-12-01 15:00)\\n- [ ] Reply to Sam (by 2026-12-01 14:00)\\n- [ ] Plan the trip (by 2026-12-04)\\n', stamp: window.__start === '' ? 0 : 5 });
    if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], shortcuts: window.__shortcuts || [] };
    if (c === 'list_kinds') return { kinds: [{ id: 'todo', name: 'To-do list', about: 'Things to do, ticked off as you go', file: 'C:\\\\Users\\\\me\\\\Documents\\\\Luna\\\\To-do.md' }], folder: 'C:\\\\Users\\\\me\\\\AppData\\\\Roaming\\\\luna\\\\kinds' };
    if (c === 'widget_info') return { name: 'To-do list', target: 'C:\\\\x\\\\To-do.md', widget: { kind: 'kind', id: 'todo', path: 'C:\\\\x\\\\To-do.md', url: 'http://luna-kind.localhost/todo/' } };
    if (c === 'widget_read') return { text: s.text, stamp: s.stamp };
    if (c === 'widget_write') { s.text = a.text; return ++s.stamp; }
    if (c === 'widget_stamp') return s.stamp;
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  // Luna's sealed address, as kinds.rs serves it: the kit, and the page with the kit put in
  const POLICY = (fs.readFileSync(path.join(__dirname, '..', '..', 'src-tauri', 'src', 'kinds.rs'), 'utf8').match(/pub const PAGE_POLICY: &str = "([^"]+)"/) || [])[1];
  const headers = { 'Content-Security-Policy': POLICY, 'Access-Control-Allow-Origin': '*' };
  const serveKinds = (ctx) => ctx.route('http://luna-kind.localhost/**', (route) => {
    const path = new URL(route.request().url()).pathname;
    const kit = { '/_luna/kit.js': ['text/javascript', KINDS + '/kit.js'], '/_luna/kit.css': ['text/css', KINDS + '/kit.css'], '/_luna/fonts/manrope-500.woff2': ['font/woff2', UI + '/fonts/manrope-latin-500-normal.woff2'], '/_luna/fonts/manrope-600.woff2': ['font/woff2', UI + '/fonts/manrope-latin-600-normal.woff2'], '/_luna/fonts/manrope-700.woff2': ['font/woff2', UI + '/fonts/manrope-latin-700-normal.woff2'] };
    if (kit[path]) return route.fulfill({ contentType: kit[path][0], headers, body: fs.readFileSync(kit[path][1]) });
    if (path === '/todo/') {
      const html = fs.readFileSync(LOCAL_KINDS + '/todo/view.html', 'utf8');
      const tag = '<meta charset="utf-8"><meta name="color-scheme" content="light dark"><link rel="stylesheet" href="/_luna/kit.css"><script src="/_luna/kit.js"></script>';
      return route.fulfill({ contentType: 'text/html', headers, body: html.replace('<head>', '<head>' + tag) });
    }
    // a file beside the page (its scripts, its pictures)
    const beside = LOCAL_KINDS + path;
    if (/^\/[a-z0-9-]+\/[\w.-]+$/.test(path) && fs.existsSync(beside)) return route.fulfill({ contentType: path.endsWith('.js') ? 'text/javascript' : 'application/octet-stream', headers, body: fs.readFileSync(beside) });
    route.fulfill({ status: 404, body: '' });
  });



  for (const scheme of ['dark', 'light']) {
    const ctx = await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: scheme, deviceScaleFactor: 1 });
    await ctx.clock.install({ time: new Date(2026, 11, 1, 14, 30) });
    await serveKinds(ctx);
    const p = await ctx.newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(800);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
    await p.waitForTimeout(1200);
    const f = p.frame({ url: /luna-kind/ });
    const file = () => p.evaluate(() => window.__kept.text);
    const rows = () => f.$$eval('#open li', (l) => l.map((li) => `${li.querySelector('.text').textContent}|${li.querySelector('.due').hidden ? '' : li.querySelector('.due').textContent + ':' + li.querySelector('.due').className.replace('due', '').trim()}`));
    check(`${scheme}: each to-do's time, as you'd say it, and how near`, JSON.stringify(await rows()) === JSON.stringify(['Reply to Sam|2pm:late', 'Renew passport|3pm:soon', 'Plan the trip|Fri:']), await rows());
    await p.screenshot({ path: OUT + `/due-${scheme}.png` });
    // typed as you'd say it: understood, and shown before you add it
    await f.fill('#add', 'Call Sam by 5pm');
    await p.waitForTimeout(150);
    check(`${scheme}: what it understood, under the box as you type`, (await f.$eval('#when-line', (e) => !e.hidden && e.textContent.trim())) === 'By 5pm', await f.$eval('#when-line', (e) => e.textContent));
    await f.press('#add', 'Enter');
    await p.waitForTimeout(300);
    check(`${scheme}: a new dated task is displayed and saved by date then time`, (await rows()).map((row) => row.split('|')[0]).join() === 'Reply to Sam,Renew passport,Call Sam,Plan the trip' &&
      (await file()).includes('- [ ] Call Sam (by 2026-12-01 17:00)\n- [ ] Plan the trip (by 2026-12-04)\n'), await file());
    check(`${scheme}: nothing else to it: no buttons by the box`, !(await f.$('#when-btn')) && (await f.$eval('#add', (e) => e.placeholder)) === 'Add a to-do · by 5pm, every day', '');
    check(`${scheme}: no tab bar for a plain list`, (await f.$eval('#tab-bar', (e) => getComputedStyle(e).display === 'none')), '');
    // changed in place: double-click, say a new time
    await f.locator('#open').getByText('Plan the trip', { exact: true }).dblclick();
    await p.waitForTimeout(100);
    check(`${scheme}: double-click: its words to change, time and all`, (await f.$eval('#open .text.field', (e) => e.value)) === 'Plan the trip (by 2026-12-04)', '');
    await f.fill('#open .text.field', 'Plan the whole trip by sat');
    await f.press('#open .text.field', 'Enter');
    await p.waitForTimeout(300);
    check(`${scheme}: changed, the new time understood`, (await file()).includes('- [ ] Plan the whole trip (by 2026-12-05)\n'), await file());
    await f.dblclick('#open li:first-child .text');
    await f.fill('#open .text.field', 'nope');
    await f.press('#open .text.field', 'Escape');
    await p.waitForTimeout(300);
    check(`${scheme}: Esc: left as it was (and still in the bubble)`, (await file()).startsWith('- [ ] Reply to Sam (by 2026-12-01 14:00)') && (await p.$eval('#bubble', (e) => e.classList.contains('live') && !e.classList.contains('settle'))), await file());
    // ticking off still works
    await f.click('#open li:first-child .check');
    await p.waitForTimeout(1300);
    check(`${scheme}: the earliest task was ticked off`, (await file()).includes('- [x] Reply to Sam (by 2026-12-01 14:00)\n') && (await rows())[0] === 'Renew passport|3pm:soon', await file());
    check(`${scheme}: no errors`, !errs.length, errs);
    await ctx.close();
  }
  // a brand-new list: it starts with a note of how it's written (for anyone reading it)
  {
    const ctx = await b.newContext({ viewport: { width: 680, height: 900 } });
    await serveKinds(ctx);
    await ctx.addInitScript(() => (window.__start = ''));
    const p = await ctx.newPage();
    await p.goto('file://' + page);
    await p.waitForTimeout(800);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
    await p.waitForTimeout(1200);
    const f = p.frame({ url: /luna-kind/ });
    check('a new list: nothing to do, and no tabs yet beyond its own', (await f.$eval('#empty', (e) => !e.hidden)), '');
    await f.fill('#add', 'First thing');
    await f.press('#add', 'Enter');
    await p.waitForTimeout(300);
    const text = await p.evaluate(() => window.__kept.text);
    check('its first save starts with a note of how it is written', text.startsWith("<!-- Luna's to-do list.") && text.endsWith('-->\n- [ ] First thing\n'), text);
    await ctx.close();
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
