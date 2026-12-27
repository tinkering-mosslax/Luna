// An empty Projects list is independent of provider history. Adding a linked checkout
// loads its terminal chats, not the first/main checkout's. No agent or provider is run.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const file = path.join(ui, '__terminal-history.html');
const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
const setup = `window.__prefs = { extraProjects: [], hiddenProjects: [] };
  const main = 'C:/repos/main', linked = 'C:/checkouts/linked', session = 'C:/fixtures/terminal.jsonl';
  const selected = { project:'', worktree:'', agent:'pi', conversation:'' };
  const resume = new URL(location.href).searchParams.has('resume');
  const terminal = { ...selected, project: linked, worktree: linked, conversation: session };
  const transcript = [{id: 12, role:'user', text:'Written earlier in a terminal'}];
  window.__MOCK = { handle(cmd, args) {
    if (cmd === 'get_snapshot') return { chat: 1, selection: resume ? terminal : selected, items: resume ? transcript : [], chats: [] };
    if (cmd === 'get_agents') return [{ id: 'pi', name: 'Pi', available: true, conversations: true }];
    if (cmd === 'get_settings') return window.__prefs;
    if (cmd === 'save_settings') { Object.assign(window.__prefs, args.settings); return null; }
    if (cmd === 'get_projects') return { projects: window.__prefs.extraProjects.map(path => ({ name: 'Linked checkout', path })) };
    if (cmd === 'pick_folder') return linked;
    if (cmd === 'get_worktrees') return [{ name: 'Main', path: main, isMain: true }, { name: 'Linked', path: linked }];
    if (cmd === 'list_conversations') return args.cwd === linked && args.agent === 'pi' ? [{ id: session, title: 'Earlier terminal chat' }] : [];
    if (cmd === 'select') return { chat: args.selection.conversation ? 3 : 2, selection: args.selection,
      items: args.selection.conversation === session ? transcript : [], chats: [] };
  }};`;
(async () => {
  const browser = await chromium.launch();
  try {
    const html = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    fs.writeFileSync(file, html.replace('<script src="chat.js"></script>', () => `<script>${setup}${mock}</script><script src="chat.js"></script>`));
    const url = pathToFileURL(file).href;
    const p = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    await p.goto(url);
    await p.locator('#picker').waitFor();
    const project = p.locator('#sel-project'), worktree = p.locator('#sel-worktree');
    assert.deepEqual(await project.locator('option').allTextContents(), ['No projects yet. Add one below']);
    await p.getByRole('button', {name: 'Add a Project', exact: true}).click();
    const convo = p.locator('#sel-conversation');
    await convo.locator('option[value="C:/fixtures/terminal.jsonl"]').waitFor({ state: 'attached' });
    assert.equal(await project.inputValue(), 'C:/checkouts/linked');
    assert.equal(await worktree.inputValue(), 'C:/checkouts/linked');
    await p.waitForFunction(() => window.__calls.some(([c,a]) => c === 'select' && a.selection.worktree === 'C:/checkouts/linked'));
    assert(!await p.evaluate(() => window.__calls.some(([c,a]) => c === 'list_conversations' && a.cwd === 'C:/repos/main')));
    await convo.selectOption('C:/fixtures/terminal.jsonl');
    await p.getByText('Written earlier in a terminal', { exact: true }).waitFor();
    await p.goto(url + '?resume');
    await p.getByText('Written earlier in a terminal', { exact: true }).waitFor();
    assert.deepEqual(await p.evaluate(() => window.__prefs.extraProjects), []);
    assert.equal(await project.inputValue(), '');
    assert(!await p.evaluate(() => window.__calls.some(([c]) => c === 'select')), 'do not replace an existing chat on startup');
    console.log('ALL PASS');
  } finally { fs.rmSync(file, { force: true }); await browser.close(); }
})().catch(e => { console.error(e); process.exitCode = 1; });
