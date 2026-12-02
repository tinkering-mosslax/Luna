// to-do tabs: made from the file's headings; a tab can start afresh every day
// to-do list keeping its Markdown file, ticked off with a paw, agents' changes showing up
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
const KINDS = UI + '/kinds';
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__k3.html';
  const handle = `(c, a) => {
    const s = window.__kept || (window.__kept = { text: '- [ ] Reply to Sam\\n- [ ] Renew passport\\n', stamp: 5 });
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
      const html = fs.readFileSync(KINDS + '/todo/view.html', 'utf8');
      const tag = '<meta charset="utf-8"><meta name="color-scheme" content="light dark"><link rel="stylesheet" href="/_luna/kit.css"><script src="/_luna/kit.js"></script>';
      return route.fulfill({ contentType: 'text/html', headers, body: html.replace('<head>', '<head>' + tag) });
    }
    // a file beside the page (its scripts, its pictures)
    const beside = KINDS + path;
    if (/^\/[a-z0-9-]+\/[\w.-]+$/.test(path) && fs.existsSync(beside)) return route.fulfill({ contentType: path.endsWith('.js') ? 'text/javascript' : 'application/octet-stream', headers, body: fs.readFileSync(beside) });
    route.fulfill({ status: 404, body: '' });
  });


  for (const scheme of ['dark', 'light']) {
    const ctx = await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: scheme, deviceScaleFactor: 2 });
    await serveKinds(ctx);
    const p = await ctx.newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(800);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
    await p.waitForTimeout(1200);
    const f = p.frame({ url: /luna-kind/ });
    f.on = undefined;
    const file = () => p.evaluate(() => window.__kept.text);
    const pills = () => f.$$eval('#tabs > *', (l) => l.map((e) => (e.tagName === 'INPUT' ? '[' + e.value + ']' : e.getAttribute('aria-selected') === 'true' ? '*' + e.innerText.replace(/\s+/g, ' ').trim() : e.innerText.replace(/\s+/g, ' ').trim() || '+')));
    const open = () => f.$$eval('#open li .text', (l) => l.map((e) => e.textContent));
    check(`${scheme}: a plain list: just the list, no tabs (a quiet "New tab" at its foot)`, (await f.$eval('#tab-bar', (e) => e.hidden)) && (await f.$eval('#new-tab', (e) => !e.hidden)), '');
    // a new tab: Daily
    await f.click('#new-tab');
    await f.fill('#tabs .field', 'Daily');
    await f.press('#tabs .field', 'Enter');
    await p.waitForTimeout(300);
    check(`${scheme}: + makes a tab: a heading in the file (the loose ones get one too)`, (await file()) === '## To-do\n- [ ] Reply to Sam\n- [ ] Renew passport\n\n## Daily\n', await file());
    check(`${scheme}: now there are tabs: you're on the new one, + for more`, JSON.stringify(await pills()) === JSON.stringify(['To-do 2', '*Daily', '+']) && (await f.evaluate(() => document.activeElement.id)) === 'add' && (await f.$eval('#new-tab', (e) => e.hidden)), await pills());
    const day = await f.evaluate(() => new Date().toLocaleDateString('en-CA'));
    // a to-do that repeats, said as you'd say it: understood under the box as you type
    await f.fill('#add', 'Stretch every day by 9am');
    await p.waitForTimeout(100);
    check(`${scheme}: typing a repeat and a time: understood under the box`, (await f.$eval('#when-line', (e) => e.textContent)) === 'By 9am · Daily', await f.$eval('#when-line', (e) => e.textContent));
    await f.press('#add', 'Enter');
    await f.fill('#add', 'Drink water');
    await f.press('#add', 'Enter');
    await p.waitForTimeout(300);
    check(`${scheme}: to-dos go in the tab you're on, each with its own repeat`, (await file()).endsWith('## Daily\n- [ ] Stretch (every day) (by 09:00)\n- [ ] Drink water\n'), await file());
    const chip = (n) => f.$eval(`#open li:nth-child(${n}) .every`, (e) => (e.hidden ? '' : e.textContent));
    check(`${scheme}: it shows it repeats, quietly`, (await chip(1)) === 'Daily' && (await chip(2)) === '', [await chip(1), await chip(2)]);
    // choosing one's repeat: its row's repeat button, the choices just under it
    await f.hover('#open li:nth-child(2)');
    await f.click('#open li:nth-child(2) .rp');
    await p.waitForTimeout(200);
    const chips = () => f.$$eval('.repeat button', (l) => l.map((e) => (e.getAttribute('aria-checked') === 'true' ? '*' : '') + e.textContent));
    check(`${scheme}: its choices: Never, Daily, Weekdays, Weekly, Monthly`, JSON.stringify(await chips()) === JSON.stringify(['*Never', 'Daily', 'Weekdays', 'Weekly', 'Monthly']), await chips());
    await f.click('.repeat button:nth-child(4)');
    await p.waitForTimeout(120);
    const mid = await f.evaluate(() => { const r = document.querySelector('.repeat'), cs = getComputedStyle(r, '::before'); return [parseFloat(cs.left), r.children[0].offsetLeft, r.children[3].offsetLeft]; });
    check(`${scheme}: the raised chip flows from one to the other`, mid[0] > mid[1] + 1 && mid[0] < mid[2] - 1, mid);
    await p.waitForTimeout(600);
    check(`${scheme}: chosen: written on it, and the choices fold away`, (await file()).includes('- [ ] Drink water (every week)\n') && !(await f.$('.repeat')) && (await chip(2)) === 'Weekly', await file());
    // ticked: done for now, the day noted, and when it's back
    await f.click('#open li:first-child .check');
    await p.waitForTimeout(1300);
    check(`${scheme}: ticked, one that repeats notes the day`, (await file()).includes(`- [x] Stretch (every day, done ${day}) (by 09:00)`), await file());
    await f.click('#done-toggle');
    await p.waitForTimeout(150);
    check(`${scheme}: done, it says when it's back`, (await f.$eval('#done li .back', (e) => e.textContent)) === 'Back tomorrow', '');
    await p.screenshot({ path: OUT + `/tabs-${scheme}.png` });
    await f.click('#done li .check');
    await p.waitForTimeout(300);
    check(`${scheme}: unticked: just as it was`, (await file()).includes('- [ ] Stretch (every day) (by 09:00)'), await file());
    // all done: with daily ones in it, "Done for today."
    for (let i = 0; i < 2; i++) {
      await f.click('#open li:first-child .check');
      await p.waitForTimeout(1300);
    }
    check(`${scheme}: the last one, with daily ones: "Done for today."`, (await p.$eval('#widget .note-line', (e) => e.textContent)) === 'Done for today.', await p.$eval('#widget .note-line', (e) => e.textContent));
    // the other tab: the raised pill flows to it, and its list comes in from that side
    await f.click('#tabs button:first-child');
    await p.waitForTimeout(100);
    const flow = await f.evaluate(() => { const r = document.getElementById('tabs'), cs = getComputedStyle(r, '::before'); return [parseFloat(cs.left), r.children[0].offsetLeft, r.children[1].offsetLeft, document.getElementById('page').className]; });
    check(`${scheme}: switching tabs: the pill flows over, the list comes in from the left`, flow[0] > flow[1] + 1 && flow[0] < flow[2] && flow[3] === 'from-left', flow);
    await p.waitForTimeout(500);
    check(`${scheme}: switching tabs: its own to-dos`, JSON.stringify(await open()) === JSON.stringify(['Reply to Sam', 'Renew passport']), await open());
    // right-click a tab: Rename, Delete (red); Esc while naming leaves it be
    const menu = () => f.$$eval('.menu:not(.closing) button', (l) => l.map((e) => (e.classList.contains('danger') ? '!' : '') + e.textContent));
    await f.click('#tabs [aria-selected="true"]', { button: 'right' });
    await p.waitForTimeout(200);
    check(`${scheme}: right-click a tab: Rename, and Delete in red`, JSON.stringify(await menu()) === JSON.stringify(['Rename', '!Delete']), await menu());
    const red = await f.$eval('.menu .danger', (e) => getComputedStyle(e).color);
    check(`${scheme}: delete is red`, /rgb\((2[0-9]{2}), ([0-9]{2,3}), ([0-9]{2,3})\)/.test(red) && +red.match(/\d+/g)[0] > +red.match(/\d+/g)[1] + 80, red);
    await f.press('body', 'Escape');
    await p.waitForTimeout(250);
    check(`${scheme}: Esc puts the menu away (and stays in the bubble)`, (await menu()).length === 0 && (await p.$eval('#bubble', (e) => e.classList.contains('live') && !e.classList.contains('settle'))), await menu());
    await f.click('#more');
    await p.waitForTimeout(200);
    check(`${scheme}: "⋯" gives the same`, JSON.stringify(await menu()) === JSON.stringify(['Rename', '!Delete']), await menu());
    await f.click('.menu button:first-child');
    await p.waitForTimeout(100);
    await f.press('#tabs .field', 'Escape');
    await p.waitForTimeout(300);
    check(`${scheme}: Esc while naming: leaves it be (and stays in the bubble)`, JSON.stringify((await pills()).slice(0, 1)) === JSON.stringify(['*To-do 2']) && (await p.$eval('#bubble', (e) => e.classList.contains('live') && !e.classList.contains('settle'))), await pills());
    await f.click('#tabs [aria-selected="true"]', { button: 'right' });
    await f.click('.menu button:first-child');
    await f.fill('#tabs .field', 'Home');
    await f.press('#tabs .field', 'Enter');
    await p.waitForTimeout(300);
    check(`${scheme}: Rename: its heading`, (await file()).startsWith('## Home\n- [ ] Reply to Sam'), await file());
    // right-click a to-do: Rename, Repeat, Delete
    await f.click('#open li:first-child .text', { button: 'right' });
    await p.waitForTimeout(200);
    check(`${scheme}: right-click a to-do: Rename, Repeat, Delete`, JSON.stringify(await menu()) === JSON.stringify(['Rename', 'Repeat', '!Delete']), await menu());
    await f.click('.menu button:first-child');
    await p.waitForTimeout(100);
    await f.fill('#open li:first-child .field', 'Reply to Sam about the venue');
    await f.press('#open li:first-child .field', 'Enter');
    await p.waitForTimeout(300);
    check(`${scheme}: Rename a to-do`, (await file()).includes('- [ ] Reply to Sam about the venue\n'), await file());
    await f.click('#open li:nth-child(2) .text', { button: 'right' });
    await f.click('.menu button.danger');
    await p.waitForTimeout(500);
    check(`${scheme}: Delete a to-do`, !(await file()).includes('Renew passport'), await file());
    // an agent adds a tab: it's there
    await p.evaluate(() => { window.__kept.text += '\n## Work\n- [ ] Send the invoice\n'; window.__kept.stamp += 3; });
    await p.waitForTimeout(1600);
    check(`${scheme}: a tab an agent adds shows up`, (await pills()).includes('Work 1'), await pills());
    // Delete: straight away
    await f.click('#tabs [aria-selected="true"]', { button: 'right' });
    await p.waitForTimeout(200);
    await p.screenshot({ path: OUT + `/menu-${scheme}.png` });
    await f.click('.menu button.danger');
    // (it goes once its poof is done: wait for that, not a guess at how long it takes)
    await p.waitForFunction(() => !window.__kept.text.includes('## Home'), null, { timeout: 2000 }).catch(() => {});
    check(`${scheme}: then it's gone, the rest as it was`, !(await file()).includes('Home') && (await file()).startsWith('## Daily\n') && (await file()).includes('## Work'), await file());
    check(`${scheme}: no errors`, !errs.length, errs);
    await ctx.close();
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
