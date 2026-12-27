// to-do tabs: made from the file's headings; a tab can start afresh every day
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
    await serveKinds(ctx);
    const p = await ctx.newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(800);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
    // (the list drawn: its page is ready for input)
    await p.waitForFunction(() => !!document.querySelector('iframe.kind-frame'), null, { timeout: 10000 });
    const f = await (await p.$('iframe.kind-frame')).contentFrame();
    await f.locator('#open li .text').first().waitFor({ timeout: 10000 });
    // and the bubble's entrance done: until then a click doesn't reach the page
    await p.locator('#bubble.live:not(.pop)').waitFor({ timeout: 10000 });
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
    // Sample once the pill has left its tab (a loaded renderer may start late).
    await f.waitForFunction(() => {
      const r = document.getElementById('tabs');
      return parseFloat(getComputedStyle(r, '::before').left) < r.children[1].offsetLeft - 1;
    }, null, { polling: 'raf', timeout: 3000 }).catch(() => {});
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
    const [redChannel, green, blue] = red.match(/\d+/g).map(Number);
    check(`${scheme}: delete is red`, redChannel > Math.max(green, blue) + 80, red);
    await f.press('body', 'Escape');
    await p.waitForTimeout(250);
    check(`${scheme}: Esc puts the menu away (and stays in the bubble)`, (await menu()).length === 0 && (await p.$eval('#bubble', (e) => e.classList.contains('live') && !e.classList.contains('settle'))), await menu());
    await f.locator('#more').press('Enter');
    const focus = () => f.evaluate(() => [document.activeElement.id, document.activeElement.textContent]);
    check(`${scheme}: keyboard opens "⋯" and focuses the first action`, JSON.stringify(await menu()) === JSON.stringify(['Rename', '!Delete']) &&
      (await focus())[1] === 'Rename' && await f.locator('#more').getAttribute('aria-expanded') === 'true', await focus());
    await p.keyboard.press('ArrowDown');
    check(`${scheme}: ArrowDown moves through the menu`, (await focus())[1] === 'Delete', await focus());
    await p.keyboard.press('Home');
    check(`${scheme}: Home goes back to the first item`, (await focus())[1] === 'Rename', await focus());
    await p.keyboard.press('Escape');
    check(`${scheme}: Escape closes the menu and returns focus to its opener`, (await menu()).length === 0 &&
      (await focus())[0] === 'more' && await f.locator('#more').getAttribute('aria-expanded') === 'false', await focus());
    await f.locator('#more').press('Enter');
    await f.locator('#tabs').hover();
    await p.mouse.wheel(0, 160);
    await f.locator('.menu:not(.closing)').waitFor({ state: 'detached' });
    check(`${scheme}: scrolling dismisses the widget context menu`,
      await f.locator('#more').getAttribute('aria-expanded') === 'false');
    await f.locator('#more').press('Enter');
    await p.keyboard.press('Enter');
    await f.locator('#tabs .field').waitFor();
    await f.press('#tabs .field', 'Escape');
    await p.waitForTimeout(300);
    check(`${scheme}: Esc while naming: leaves it be (and stays in the bubble)`, JSON.stringify((await pills()).slice(0, 1)) === JSON.stringify(['*To-do 2']) && (await p.$eval('#bubble', (e) => e.classList.contains('live') && !e.classList.contains('settle'))), await pills());
    await f.click('#tabs [aria-selected="true"]', { button: 'right' });
    await f.click('.menu button:first-child');
    await f.fill('#tabs .field', 'Home');
    await f.press('#tabs .field', 'Enter');
    await p.waitForTimeout(300);
    check(`${scheme}: Rename: its heading`, (await file()).startsWith('## Home\n- [ ] Reply to Sam'), await file());
    // right-click a to-do: only the move directions available in its tab
    await f.click('#open li:first-child .text', { button: 'right' });
    await p.waitForTimeout(200);
    check(`${scheme}: first to-do can move down but not up`, JSON.stringify(await menu()) === JSON.stringify(['Rename', 'Repeat', 'Move down', '!Delete']), await menu());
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
    // An older, unsorted list is displayed in time order without rewriting it on read.
    const original = await file();
    await p.evaluate(() => {
      window.__kept.text += '- [ ] Late (every day) (by 22:00)\n<!-- keep this -->\n- [x] Finished (by 05:00)\n- [ ] Early (every day) (by 10:30)\n';
      window.__kept.stamp += 3;
    });
    await f.getByRole('tab', { name: 'Work 3' }).click();
    check(`${scheme}: timed tasks sort earliest-first, above untimed tasks`, (await open()).join() === 'Early,Late,Send the invoice', await open());
    check(`${scheme}: opening a list does not rewrite it`, (await file()).startsWith(original + '- [ ] Late'), await file());
    const add = async (text) => { await f.fill('#add', text); await f.press('#add', 'Enter'); };
    await add('Lunch every day by 1pm');
    await add('Also lunch every day by 1pm');
    const auto = 'Early,Lunch,Also lunch,Late,Send the invoice';
    check(`${scheme}: adding timed tasks saves in time order with stable ties`, (await open()).join() === auto && (await file()).includes('## Work\n- [ ] Early (every day) (by 10:30)\n- [ ] Lunch (every day) (by 13:00)\n<!-- keep this -->\n- [x] Finished (by 05:00)\n- [ ] Also lunch (every day) (by 13:00)\n- [ ] Late (every day) (by 22:00)\n- [ ] Send the invoice\n'), await file());
    const act = async (task, action) => {
      await f.locator('#open').getByText(task, { exact: true }).click({ button: 'right' });
      await f.locator('.menu:not(.closing)').getByRole('menuitem', { name: action, exact: true }).click();
    };
    const observeGlides = () => f.evaluate(() => {
      const animate = Element.prototype.animate;
      window.reorderGlides = [];
      Element.prototype.animate = function (frames, options) {
        if (this.matches('#open > li')) window.reorderGlides.push({ frames, ...options });
        return animate.call(this, frames, options);
      };
    });
    await observeGlides();
    await act('Lunch', 'Move up');
    const glides = await f.evaluate(() => window.reorderGlides);
    check(`${scheme}: both rows glide without scaling, using Luna's easing`, glides.length === 2 &&
      glides.every(({ frames, duration, easing }) => duration === 220 && easing.startsWith('cubic-bezier') &&
        /^translateY\(-?\d+px\)$/.test(frames[0].transform) && frames[1].transform === 'translateY(0)'), glides);
    await f.locator('#open').getByText('Late', { exact: true }).click({ button: 'right' });
    await f.locator('.menu:not(.closing)').getByRole('menuitem', { name: 'Sort by time' }).waitFor();
    await p.screenshot({ path: OUT + `/task-order-${scheme}.png`, animations: 'disabled' });
    await f.locator('.menu:not(.closing)').getByRole('menuitem', { name: 'Move down' }).click();
    const custom = 'Lunch,Early,Also lunch,Send the invoice,Late';
    check(`${scheme}: moving up and down saves a custom order for this tab`, (await open()).join() === custom && (await file()).includes('## Work\n<!-- Luna: manual order -->\n- [ ] Lunch'), await file());
    await f.evaluate(() => location.reload());
    await f.getByRole('tab', { name: 'Work 5' }).click();
    check(`${scheme}: reopening restores the custom order`, (await open()).join() === custom, await open());
    await add('Morning every day by 6am');
    check(`${scheme}: a new timed task inserts by time without rearranging manual rows`, (await open()).join() === 'Morning,' + custom &&
      (await file()).includes('<!-- Luna: manual order -->\n- [ ] Morning (every day) (by 06:00)\n- [ ] Lunch'), await file());
    await act('Lunch', 'Sort by time');
    check(`${scheme}: Sort by time restores automatic order and saves it`, (await open()).join() === 'Morning,' + auto && !(await file()).includes('manual order') && (await file()).slice(0, (await file()).indexOf('## Work')) === original.slice(0, original.indexOf('## Work')), await file());
    await f.getByText('Late', { exact: true }).dblclick();
    await f.fill('#open .field', 'Late every day by 7am');
    await f.press('#open .field', 'Enter');
    check(`${scheme}: changing a time reorders and saves the task`, (await open()).join() === 'Morning,Late,Early,Lunch,Also lunch,Send the invoice' && (await file()).includes('- [ ] Late (every day) (by 07:00)'), await file());
    await p.emulateMedia({ reducedMotion: 'reduce' });
    await observeGlides();
    await act('Late', 'Move up');
    check(`${scheme}: reduced motion changes order without a glide`, (await open())[0] === 'Late' && (await f.evaluate(() => window.reorderGlides)).length === 0, await open());
    await p.emulateMedia({ reducedMotion: 'no-preference' });
    const grip = f.getByRole('button', { name: 'Reorder Late', exact: true });
    const hover = f.locator('#open').getByText('Late', { exact: true });
    const opacity = () => grip.evaluate((el) => Number(getComputedStyle(el).opacity));
    await p.mouse.move(1, 1);
    await f.waitForFunction(() => Number(getComputedStyle(document.querySelector('[aria-label="Reorder Late"]')).opacity) === 0);
    check(`${scheme}: the grip is hidden until the row is hovered or focused`, await opacity() === 0, await opacity());
    await hover.hover();
    await f.waitForFunction(() => Number(getComputedStyle(document.querySelector('[aria-label="Reorder Late"]')).opacity) === 1);
    await p.screenshot({ path: OUT + `/task-grip-${scheme}.png`, animations: 'disabled' });
    const drag = async (destination, checkTracking = false) => {
      const start = await grip.boundingBox();
      const end = await f.locator('#open li').filter({ has: f.getByText(destination, { exact: true }) }).boundingBox();
      const x = start.x + start.width / 2, y = start.y + start.height / 2;
      await p.mouse.move(x, y);
      await p.mouse.down();
      if (checkTracking) {
        await p.mouse.move(x, y + 8);
        await f.waitForFunction(() => Boolean(document.querySelector('#open .dragging')?.style.transform) &&
          document.querySelector('#open').classList.contains('lifted'));
        const moved = await grip.boundingBox();
        check(`${scheme}: the held task follows even within its own slot`, Math.abs(moved.y - start.y - 8) <= 1 &&
          (await open())[0] === 'Late', { start: start.y, moved: moved.y });
        await p.mouse.move(x, y + 14);
        await f.waitForFunction(() => parseFloat(document.querySelector('#open .dragging').style.transform.slice(11)) >= 13);
        await p.locator('#bubble').screenshot({ path: OUT + `/task-lift-${scheme}.png`, animations: 'disabled' });
      }
      await p.mouse.move(x, end.y + end.height * .85, { steps: 12 });
      await f.waitForFunction(() => document.querySelector('#open li:last-child')?.classList.contains('dragging'));
    };
    const beforeDrag = await file();
    await drag('Send the invoice', true);
    check(`${scheme}: drag previews the destination without saving`, (await open()).at(-1) === 'Late' &&
      await f.locator('#open .dragging').count() === 1 && (await file()) === beforeDrag, await open());
    await p.keyboard.press('Escape');
    await p.mouse.up();
    check(`${scheme}: Escape cancels the drag and keeps the file unchanged`, (await open())[0] === 'Late' && (await file()) === beforeDrag, await open());
    await f.waitForFunction(() => !document.querySelector('#open').getAnimations({ subtree: true }).some((a) => a.playState === 'running'));
    await drag('Send the invoice');
    await p.mouse.up();
    const hidden = await f.locator('#open .grip').evaluateAll((grips) => grips.every((grip) => {
      const style = getComputedStyle(grip);
      return style.opacity === '0' && style.transitionDuration === '0s';
    }));
    check(`${scheme}: all grips hide immediately on release without waiting for the pointer to leave`, hidden && await opacity() === 0, await opacity());
    check(`${scheme}: drop moves a task across multiple rows and saves the order`, (await open()).join() === 'Morning,Early,Lunch,Also lunch,Send the invoice,Late' &&
      (await file()).endsWith('- [ ] Late (every day) (by 07:00)\n'), await file());
    await grip.press('ArrowUp');
    check(`${scheme}: keyboard grip moves the task and keeps focus`, (await open()).at(-2) === 'Late' &&
      await grip.evaluate((el) => el === document.activeElement), await open());
    await add('Check alignment by today 9am');
    await add('A longer example task name that wraps every day by 11:59pm');
    await add('No time note');
    check(`${scheme}: a new untimed task goes to the bottom even in a manual tab`, (await open()).at(-1) === 'No time note' && (await file()).endsWith('- [ ] No time note\n'), await file());
    const columns = await f.locator('#open > li').evaluateAll((rows) => rows.map((li) => {
      const time = li.querySelector('.due'), repeat = li.querySelector('.every');
      return {
        title: li.querySelector('.text').getBoundingClientRect().left,
        time: time.hidden ? null : time.getBoundingClientRect().right,
        repeat: repeat.hidden ? null : repeat.getBoundingClientRect().left,
        height: li.offsetHeight
      };
    }));
    const sameColumn = (key) => new Set(columns.map((row) => row[key]).filter((x) => x !== null)).size === 1;
    check(`${scheme}: shared columns align timed, recurring, untimed and wrapped rows`,
      ['title', 'time', 'repeat'].every(sameColumn) && new Set(columns.map((row) => row.height)).size > 1, columns);
    await p.mouse.move(1, 1);
    await p.locator('#bubble').screenshot({ path: OUT + `/task-columns-${scheme}.png`, animations: 'disabled' });
    await grip.click();
    const deleteItem = f.locator('.menu:not(.closing)').getByRole('menuitem', { name: 'Delete', exact: true });
    check(`${scheme}: clicking the grip opens the task menu, including Delete`, await deleteItem.isVisible(), await menu());
    const beforeUndo = await open();
    const late = '- [ ] Late (every day) (by 07:00)\n';
    const undo = f.getByRole('button', { name: 'Undo', exact: true });
    await deleteItem.click();
    await undo.waitFor();
    check(`${scheme}: deleting offers Undo after saving the deletion`, !(await open()).includes('Late') && !(await file()).includes(late), await file());
    await add('Keep the newer addition');
    await undo.press('Enter');
    check(`${scheme}: Undo restores the timed recurring task at its old spot and preserves newer edits`,
      (await open()).join() === [...beforeUndo, 'Keep the newer addition'].join() &&
      (await file()).includes(late) && !(await undo.isVisible()), await file());
    await f.locator('#done-toggle').click();
    const finished = f.locator('#done').getByText('Finished', { exact: true });
    await finished.click({ button: 'right' });
    await deleteItem.click();
    await undo.click();
    check(`${scheme}: Undo restores a completed task as completed`,
      (await file()).includes('- [x] Finished (by 05:00)\n') && await f.locator('#done .check').isChecked(), await file());
    check(`${scheme}: no errors`, !errs.length, errs);
    await ctx.close();
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
