// Installed widget: opens sealed off, has settings of its own, and keeps Luna's look; the
// to-do list keeping its Markdown file, ticked off with a paw, agents' changes showing up
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const workspace = require('./fixtures/customize.cjs');
const UI = path.join(__dirname, '..', '..', 'ui');
const KINDS = UI + '/kinds';
const LOCAL_KINDS = process.env.LUNA_TEST_KINDS;
if (!LOCAL_KINDS || !fs.existsSync(path.join(LOCAL_KINDS, 'todo', 'view.html'))) {
  throw new Error('Set LUNA_TEST_KINDS to a folder containing todo/view.html');
}
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__k2.html';
  const handle = `(c, a) => {
    const s = window.__kept || (window.__kept = { text: '# Today\\n- [ ] Reply to Sam about the venue\\n- [ ] Renew passport\\nnotes stay as they are\\n- [x] Set up Tavily\\n', stamp: 5 });
    const prefs = window.__prefs ||= { maxShortcuts: 6, customAgents: [], extraProjects: [], widgetWorkspaces: 'D:/Luna/workspaces',
      shortcuts: [{ name: 'To-do list', target: 'C:\\\\x\\\\To-do.md', kind: 'todo' }] };
    const draft = (${workspace.toString()})(c, a, prefs);
    if (draft !== undefined) return draft;
    if (c === 'get_agents') return [
      { id: 'pi', name: 'Pi', available: true }, { id: 'claude', name: 'Claude Code', available: true }
    ];
    if (c === 'get_settings') return { ...prefs, pageSizes: window.__pageSizes };
    if (c === 'save_settings' && a.settings.pageSizes) { window.__pageSizes = a.settings.pageSizes; return null; }
    if (c === 'list_kinds') return { kinds: [{ id: 'todo', name: 'To-do list', about: 'Keep tasks, with tabs and reminders', ext: '.md' }], keepIn: 'C:\\\\Users\\\\me\\\\Documents\\\\Luna', folder: 'C:\\\\Users\\\\me\\\\AppData\\\\Roaming\\\\luna\\\\kinds' };
    if (c === 'get_projects') return { projects: [{ path: 'Old', name: 'Old' }, { path: 'D:/Widget Project', name: 'Widget Project' }] };
    if (c === 'get_worktrees') return [{ path: a.path, name: a.path }];
    if (c === 'get_snapshot') return { selection: { project: 'Old', worktree: 'Old', agent: 'pi', conversation: 'previous-session' }, chat: 1, items: [] };
    if (c === 'select') return { selection: a.selection, chat: 1, items: [] };
    if (c === 'pick_folder') return 'D:\\\\Notes';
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

    // Only choosing Widget settings in the popup opens this region.
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0:settings' }));
    await p.getByRole('region', { name: 'Widget settings' }).getByText('Saved File', { exact: true }).waitFor();
    await p.waitForFunction(() => document.activeElement?.id === 'btn-widget-back');
    check(`${scheme}: widget settings open independently of global Settings and Chat`,
      await p.locator('#bubble').evaluate(el => el.classList.contains('solo')) &&
      await p.locator('#settings').evaluate(el => el.hidden) &&
      (await p.locator('#widget-prefs .widget-detail').filter({ hasText: 'Saved File' }).locator('.widget-path').textContent()) === 'C:\\x\\To-do.md', await p.locator('#widget-prefs').innerText());
    const controls = p.locator('#widget-prefs');
    check(`${scheme}: compact settings show Edit, Archive and Delete without Chat controls`,
      await controls.getByRole('button', { name: 'New Chat', exact: true }).count() === 1 &&
      await controls.getByRole('button', { name: 'Chats', exact: true }).count() === 1 &&
      await controls.getByRole('button', { name: 'Archive', exact: true }).count() === 1 &&
      await controls.getByRole('button', { name: 'Delete…', exact: true }).count() === 1 &&
      await controls.getByRole('button', { name: 'Customize', exact: true }).count() === 0 &&
      await p.locator('#widget').evaluate(el => el.classList.contains('fills')) &&
      await p.locator('#glass').evaluate(el => el.offsetHeight === 488), '');
    await p.locator('#btn-widget-back').click();
    await p.locator('#widget-body').waitFor({ state: 'visible' });

    // ---- the bubble: its page, sealed off, looking like Luna
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
    await p.waitForTimeout(1200);
    const frame = p.frame({ url: /luna-kind/ });
    check(`${scheme}: its page shows in her bubble, sealed off`, !!frame && (await p.$eval('.kind-frame', (f) => f.getAttribute('sandbox'))) === 'allow-scripts', '');
    await frame.evaluate(() => document.fonts.ready);
    const fontOk = await frame.evaluate(() => document.fonts.check('500 14px Manrope') && [...document.fonts].some((f) => f.family.replace(/"/g, '') === 'Manrope' && f.status === 'loaded'));
    check(`${scheme}: her own font loads in the sealed page`, fontOk, fontOk);
    const look = await frame.evaluate(() => ({ luna: document.documentElement.dataset.luna, text: getComputedStyle(document.body).color, font: getComputedStyle(document.body).fontFamily, parent: (() => { try { return !!parent.__TAURI__; } catch (_) { return 'blocked'; } })() }));
    const want = await p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--text').trim());
    check(`${scheme}: in her colours and font`, look.luna === scheme && look.font.startsWith('Manrope'), { look, want });
    check(`${scheme}: and it can't reach Luna's insides`, look.parent === 'blocked', look.parent);
    const open = () => frame.$$eval('#open li .text', (l) => l.map((e) => e.textContent));
    check(`${scheme}: what's left to do, from the Markdown file`, JSON.stringify(await open()) === JSON.stringify(['Reply to Sam about the venue', 'Renew passport']), await open());
    check(`${scheme}: what's done, out of the way`, (await frame.$eval('#done-toggle', (e) => e.textContent)) === '1 done', '');
    const fits = await p.evaluate(() => { const f = document.querySelector('.kind-frame').getBoundingClientRect(), g = document.getElementById('glass').getBoundingClientRect(), grip = document.querySelector('.grip[data-edge="n"]'); return [Math.round(g.height), Math.round(g.bottom - f.bottom), getComputedStyle(grip).display]; });
    check(`${scheme}: its page takes her bubble's size, and its edges are there to size it`, Math.abs(fits[0] - 488) < 2 && fits[1] >= 0 && fits[1] < 30 && fits[2] !== 'none', fits);
    const box = await frame.evaluate(() => innerHeight - document.getElementById('add').getBoundingClientRect().bottom);
    check(`${scheme}: the box sits at the bottom, like the chat's`, box >= 10 && box <= 20, box);
    await p.screenshot({ path: OUT + `/kinds-todo-${scheme}.png` });

    check(`${scheme}: the widget has no Chat entry`,
      await p.locator('#widget').getByText('Change with Luna', { exact: true }).count() === 0 &&
      await p.locator('#widget').getByRole('button', { name: 'Change with Luna', exact: true }).count() === 0, '');

    // add one: under the last to-do, the rest of the file untouched
    await frame.fill('#add', 'Call the dentist');
    await frame.press('#add', 'Enter');
    await p.waitForTimeout(300);
    let text = await p.evaluate(() => window.__kept.text);
    check(`${scheme}: adding one writes it in, nothing else touched`, text === '# Today\n- [ ] Reply to Sam about the venue\n- [ ] Renew passport\n- [ ] Call the dentist\nnotes stay as they are\n- [x] Set up Tavily\n', text);
    // tick one off: struck through, the paw, gone; saved as done
    await frame.click('#open li:first-child .check');
    await p.waitForTimeout(500);
    check(`${scheme}: ticked: the paw knocks it off`, await frame.$eval('#open li:first-child', (e) => e.classList.contains('knocked')), '');
    await p.waitForTimeout(900);
    text = await p.evaluate(() => window.__kept.text);
    check(`${scheme}: and it's saved as done`, text.includes('- [x] Reply to Sam about the venue') && JSON.stringify(await open()) === JSON.stringify(['Renew passport', 'Call the dentist']), text);
    // an agent changes the file meanwhile: the list shows it
    await p.evaluate(() => { window.__kept.text += '- [ ] Book the train\n'; window.__kept.stamp += 7; });
    await p.waitForTimeout(1500);
    check(`${scheme}: a change made elsewhere shows up`, (await open()).includes('Book the train'), await open());
    // the last one done: she hops and says so
    for (let i = 0; i < 3; i++) {
      await frame.click('#open li:first-child .check');
      await p.waitForTimeout(1300);
    }
    check(`${scheme}: all done: Luna hops and says so`, (await p.evaluate(() => window.__calls.some((c) => c[0] === 'widget_hop'))) && (await p.$eval('#widget .note-line', (e) => e.textContent)) === 'All done.' && (await frame.$eval('#empty', (e) => !e.hidden)), '');
    await p.screenshot({ path: OUT + `/kinds-done-${scheme}.png` });
    // Esc from inside the page: back to Luna, like everywhere in her bubble
    await frame.press('#add', 'Escape');
    await p.waitForTimeout(500);
    check(`${scheme}: Esc goes back to Luna`, await p.$eval('#bubble', (e) => e.classList.contains('settle') || e.classList.contains('closing') || !e.classList.contains('live')), '');
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
    const footer = p.locator('#chat-footer');
    check(`${scheme}: Chat names the project and does not invent a context reading`,
      await p.locator('#chat-project').textContent() === 'Project: Old' &&
      await p.locator('#chat-context').textContent() === 'Context: —' &&
      await footer.getByRole('button').count() === 0, await footer.textContent());
    await p.evaluate(() => window.__emit('chat', { kind: 'status', chat: 1,
      selection: { agent: 'pi', conversation: 'previous-session' }, model: 'Chosen Model', context: { used: 12000, limit: 200000 } }));
    check(`${scheme}: Chat shows Project and Model on the left and the reported Context bar on the right`,
      await p.locator('#chat-model').textContent() === 'Model: Chosen Model' &&
      await p.locator('#chat-context').textContent() === 'Context: 6%' &&
      await p.locator('#chat-context-tokens').textContent() === '12k / 200k' &&
      await footer.evaluate(el => el.querySelector('.chat-metrics').getBoundingClientRect().left < el.querySelector('#chat-context').getBoundingClientRect().left) &&
      await p.locator('#chat-context-bar').evaluate(el => {
        const bar = el.getBoundingClientRect(), count = document.querySelector('#chat-context-tokens').getBoundingClientRect();
        return !el.hidden && el.value === 12000 && el.max === 200000 &&
          bar.right <= count.left && Math.abs(bar.top + bar.height / 2 - count.top - count.height / 2) < 2;
      }), await footer.textContent());
    await p.evaluate(() => window.__emit('chat', { kind: 'status', chat: 99,
      selection: { agent: 'pi', conversation: 'other-session' }, model: 'Other Model', context: { used: 5000, limit: 8000 } }));
    check(`${scheme}: a different chat cannot overwrite the visible footer`,
      (await p.locator('#chat-model').textContent()) === 'Model: Chosen Model', await footer.textContent());
    check(`${scheme}: Chat has no widget edit launcher`, await p.locator('#context').getByText('Change with Luna', { exact: true }).count() === 0, '');
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0:settings' }));
    const prefs = p.getByRole('region', { name: 'Widget settings' });
    await prefs.getByText('Saved File', { exact: true }).waitFor();
    await p.locator('#glass').screenshot({ path: OUT + `/grouped-widget-settings-${scheme}.png` });
    const edit = prefs.getByRole('button', { name: 'New Chat', exact: true });
    const width = () => p.locator('#glass').evaluate(e => e.offsetWidth);
    const dimensions = () => p.locator('#glass').evaluate(e => [e.offsetWidth, e.offsetHeight]);
    const prefsSize = await dimensions();
    const keptBefore = await p.evaluate(() => window.__kept.text);
    await edit.click();
    const editRequest = p.getByRole('textbox', { name: 'Message', exact: true });
    await editRequest.waitFor();
    check(`${scheme}: Customize opens at To-do Settings' size`, JSON.stringify(await dimensions()) === JSON.stringify(prefsSize));
    const chip = p.locator('#context-summary');
    await chip.click();
    const widgetAgents = p.locator('#sel-agent');
    check(`${scheme}: Customize lists only connected agents`,
      JSON.stringify(await widgetAgents.getByRole('radio').allTextContents()) === JSON.stringify(['Pi', 'Claude Code']), '');
    await widgetAgents.getByRole('radio', { name: 'Claude Code' }).click();
    await p.locator('#summary-text').getByText(/Claude/).waitFor();
    await p.locator('#btn-picker-close').click();
    await editRequest.fill('Discuss the open file button');
    await editRequest.press('Enter');
    const editReply = p.getByText('Discuss the open file button', { exact: true }).first();
    await editReply.waitFor();
    check(`${scheme}: Customize leaves its widget data untouched`,
      await p.locator('#widget').evaluate(el => el.hidden) && await p.evaluate(() => window.__kept.text) === keptBefore, '');
    await p.waitForTimeout(450);
    const grip = await p.locator('.grip[data-edge="ne"]').boundingBox();
    const x = grip.x + grip.width / 2, y = grip.y + grip.height / 2;
    await p.mouse.move(x, y);
    await p.mouse.down();
    await p.mouse.move(x + 45, y - 160, { steps: 10 });
    await p.mouse.up();
    await p.waitForFunction(() => Object.keys(window.__pageSizes || {}).some(k => JSON.parse(k)[0] === 'widget'));
    const editSize = await dimensions();
    const sizeKeys = await p.evaluate(() => Object.keys(window.__pageSizes || {}).map(key => JSON.parse(key)));
    check(`${scheme}: resizing Customize writes only To-do's main size key`,
      editSize[0] > prefsSize[0] && editSize[1] > prefsSize[1] &&
      sizeKeys.length === 1 && sizeKeys[0][0] === 'widget' && sizeKeys[0][1] === 'todo', { prefsSize, editSize, sizeKeys });
    check(`${scheme}: the composer is at the bottom of a manually enlarged edit chat`,
      await p.locator('.composer').evaluate(form =>
        document.querySelector('#glass').getBoundingClientRect().bottom - form.getBoundingClientRect().bottom < 45), '');
    await p.screenshot({ path: OUT + `/kinds-edit-chat-${scheme}.png` });
    await p.locator('#btn-back').click();
    await p.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'New Chat');
    check(`${scheme}: Back returns to the original widget's settings and focuses New Chat`,
      await edit.evaluate(el => document.activeElement === el), '');
    check(`${scheme}: the new size carries back into Settings`, JSON.stringify(await dimensions()) === JSON.stringify(editSize));
    await p.locator('#btn-widget-back').click();
    await p.locator('.kind-frame').waitFor();
    check(`${scheme}: the new size carries into the main To-do widget`, JSON.stringify(await dimensions()) === JSON.stringify(editSize));
    await p.locator('#btn-widget-settings').click();
    await edit.click();
    await editRequest.waitFor();
    // Customize opens a fresh chat; the earlier one waits under the chip
    await p.waitForFunction(() => document.querySelector('#bubble.widget-chat') && !document.querySelector('#messages')?.textContent.includes('Discuss the open file button'));
    check(`${scheme}: Customize opens a fresh chat each time`, !(await editReply.isVisible()), '');
    check(`${scheme}: Customize keeps the new widget size`, JSON.stringify(await dimensions()) === JSON.stringify(editSize));
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    await p.getByRole('button', { name: /^New Widget/ }).click();
    const newName = p.getByRole('textbox', { name: 'Bubble name' });
    await newName.waitFor();
    check(`${scheme}: the desktop plus opens a fresh new draft even if an edit chat is open`,
      await newName.inputValue() === '' && !await editReply.isVisible() && await width() === 340, '');
    check(`${scheme}: no errors`, !errs.length, errs);
    await ctx.close();
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
  if (results.some((r) => r.startsWith('FAIL'))) process.exitCode = 1;
})();
