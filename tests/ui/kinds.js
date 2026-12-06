// kinds of bubble: added from Settings, shown sealed off in her bubble with her look, the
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
  const page = UI + '/__k2.html';
  const handle = `(c, a) => {
    const s = window.__kept || (window.__kept = { text: '# Today\\n- [ ] Reply to Sam about the venue\\n- [ ] Renew passport\\nnotes stay as they are\\n- [x] Set up Tavily\\n', stamp: 5 });
    if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], shortcuts: window.__shortcuts || [] };
    if (c === 'list_kinds') return { kinds: [{ id: 'todo', name: 'To-do list', about: 'Keep tasks, with tabs and reminders', ext: '.md' }], keepIn: 'C:\\\\Users\\\\me\\\\Documents\\\\Luna', folder: 'C:\\\\Users\\\\me\\\\AppData\\\\Roaming\\\\luna\\\\kinds' };
    if (c === 'get_projects') return { projects: [{ path: 'Old', name: 'Old' }, { path: 'D:/Widget Project', name: 'Widget Project' }] };
    if (c === 'get_worktrees') return [{ path: a.path, name: a.path }];
    if (c === 'get_snapshot') return { selection: { project: 'Old', worktree: 'Old', agent: 'pi', conversation: 'previous-session' }, chat: 1, items: [] };
    if (c === 'select') return { selection: a.selection, chat: 2, items: [] };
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

    // ---- Settings: + → the to-do list → its name → added
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
    await p.waitForTimeout(700);
    await p.click('#menu-row .mb.add .mb-face');
    await p.waitForTimeout(200);
    await p.getByRole('button', { name: /^To-do list / }).click();
    await p.waitForTimeout(150);
    await p.click('#bubble-card .btn.primary');
    await p.waitForTimeout(200);
    const saved = await p.evaluate(() => window.__calls.filter((c) => c[0] === 'save_settings' && c[1].settings.shortcuts).pop()[1].settings.shortcuts);
    check(`${scheme}: added from the gallery: a bubble of that kind, its file named after it`, JSON.stringify(saved) === JSON.stringify([{ name: 'To-do list', target: 'C:\\Users\\me\\Documents\\Luna\\To-do list.md', kind: 'todo' }]), saved);
    // Attach a draft file before opening the setup.
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
    await p.locator('#input').waitFor({ state: 'visible' });
    await p.evaluate(() => window.__emit('tauri://drag-drop', { paths: ['D:/Reference.png'] }));
    await p.locator('#attachments').getByText('Reference.png').waitFor();
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
    await p.locator('#settings').waitFor({ state: 'visible' });
    // Make your own: the chat, with a start on asking an agent
    await p.click('#menu-row .mb.add .mb-face');
    await p.waitForTimeout(200);
    await p.click('#bubble-card .tile.make');
    await p.getByRole('button', { name: 'Back', exact: true }).and(p.locator('#bubble-card button')).click();
    check(`${scheme}: backing out leaves Settings open`, await p.locator('#settings').isVisible(), '');
    await p.click('#bubble-card .tile.make');
    await p.getByRole('button', { name: 'Project', exact: true }).click();
    await p.getByRole('listbox').getByRole('option', { name: /Widget Project/ }).click();
    check(`${scheme}: setup has no attachment picker`, await p.locator('#bubble-card input[type=checkbox]').count() === 0, '');
    await p.getByRole('button', { name: 'Continue in new chat' }).click();
    await p.waitForFunction(() => document.querySelector('#input').value.includes('Make me a new kind'));
    const selected = await p.evaluate(() => window.__calls.filter(([c]) => c === 'select').at(-1)?.[1]);
    check(`${scheme}: chosen folder opens a fresh chat without resume`, selected?.selection?.worktree === 'D:/Widget Project' &&
      selected.selection.project === 'D:/Widget Project' && selected.selection.conversation === '' && !selected.resume, selected);
    const draft = await p.$eval('#input', (e) => e.value);
    check(`${scheme}: Make your own starts asking an agent, pointing at the how-to`, draft === 'Read C:\\Users\\me\\AppData\\Roaming\\luna\\kinds\\README.md and follow its rules for agents. Work only in one new folder there, and change nothing else.\nMake me a new kind of bubble for Luna: ' && (await p.evaluate(() => document.activeElement.id)) === 'input', draft);
    check(`${scheme}: new chat does not copy the previous draft's file`, await p.locator('#attachments .file-chip').count() === 0, await p.locator('#attachments').textContent());
    await p.fill('#input', '');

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
    check(`${scheme}: no errors`, !errs.length, errs);
    await ctx.close();
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
