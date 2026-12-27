// Chats live in Chat, a widget's Customize or New Widget. Notices, working dots and
// the chat lists open each one where it lives, and name the place. Real Chat UI; mock host.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const workspace = require('./fixtures/customize.cjs');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__chat-places.html');

(async () => {
  const browser = await chromium.launch();
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const setup = `
      window.__LUNA_MODE='chat';window.__LUNA_ANCHOR={side:'above',tail:210,room:720};
      const host = ${workspace.toString()};
      const root = 'D:/Luna/workspaces', at = (id) => root + '/' + id;
      const prefs = { maxShortcuts: 6, widgetWorkspaces: root, chatWidth: 380, chatHeight: 460,
        shortcuts: [{ name: 'To-do', kind: 'todo', target: 'D:/To-do.md', workspace: 'w-todo' }],
        archivedShortcuts: [{ name: 'Old', target: 'https://old.test/', workspace: 'w-old' }] };
      const sel = (id, conversation) => ({ project: at(id), worktree: at(id), agent: 'pi', conversation });
      const home = { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: 'home' };
      window.__customize = { focus: 1, next: 10, serial: 0,
        drafts: { 'w-todo': { ws: { id: 'w-todo', path: at('w-todo'), name: 'To-do', adds: false } },
                  'w-new': { ws: { id: 'w-new', path: at('w-new'), name: 'Habits', adds: true } } },
        chats: { 2: { chat: 2, selection: sel('w-todo', 'todo-chat'), items: [{ id: 20, role: 'assistant', text: 'To-do reply' }] },
                 3: { chat: 3, selection: sel('w-new', 'habits-chat'), items: [{ id: 30, role: 'assistant', text: 'Habits reply' }] } } };
      const info = (id, selection, title, flags) => ({ id, selection, title, agentName: 'Pi', busy: false, unread: false, waitingForYou: false, ...flags });
      window.__open = [
        info(1, home, 'Home chat'),
        info(2, sel('w-todo', 'todo-chat'), 'Tidy the list', { unread: true }),
        info(3, sel('w-new', 'habits-chat'), 'Track habits', { busy: true }),
        info(4, { ...home, conversation: 'other' }, 'Other chat', { unread: true }),
        info(5, sel('w-gone', 'gone-chat'), 'Deleted draft', { unread: true }),
        info(6, sel('w-old', 'old-chat'), 'Archived widget', { unread: true }),
      ];
      const ordinary = (id) => ({ chat: id, chats: window.__open, selection: window.__open[id - 1].selection, busy: false,
        items: [{ id: 100 + id, role: 'assistant', text: id === 1 ? 'Home transcript' : 'Other transcript' }] });
      window.__MOCK={handle(c,a){
        if (c === 'show_chat' && (a.chat === 1 || a.chat === 4)) return ordinary(a.chat);
        const result = host(c,a,prefs);
        if (result !== undefined) return result?.chat ? { ...result, chats: window.__open } : result;
        if(c==='get_agents') return [{ id:'pi', name:'Pi', available:true }];
        if(c==='get_settings') return structuredClone(prefs);
        if(c==='get_snapshot') return ordinary(1);
        if(c==='select') return ordinary(1);
        if(c==='widget_info') { const s=prefs.shortcuts[a.index];
          return {...s, widget: {kind:'launchCard', id:s.kind, destination:s.target, actionLabel:'Open'}}; }
      }};${mock}`;
    const source = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    fs.writeFileSync(fixture, source.replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));
    const p = await browser.newPage({ viewport: { width: 540, height: 820 } });
    const errors = [];
    p.on('pageerror', e => { errors.push(e.message); console.error(e); });
    p.setDefaultTimeout(6000);
    await p.goto(pathToFileURL(fixture).href);
    const show = (mode, showing) => p.evaluate(([mode, showing]) => window.__emit('bubble-show', { mode, showing }), [mode, showing]);
    const calls = (cmd) => p.evaluate(c => window.__calls.filter(([n]) => n === c).map(([, a]) => a), cmd);
    const transcript = (text) => p.locator('#bubble.live #messages').getByText(text, { exact: true }).waitFor();
    const inWidgetChat = () => p.evaluate(() => document.getElementById('bubble').classList.contains('widget-chat'));
    const focused = () => p.evaluate(() => document.activeElement?.id);
    await transcript('Home transcript');

    const attention = (value) => p.waitForFunction(expected =>
      document.getElementById('context-summary').classList.contains('attn') === expected, value);
    const setFlags = (id, flags) => p.evaluate(([id, flags]) => {
      Object.assign(window.__open.find(c => c.id === id), flags);
      window.__emit('chat', { kind: 'status', chat: id, chats: window.__open });
    }, [id, flags]);
    const titles = () => p.locator('#open-chats .bubble-name > span').allTextContents();
    await setFlags(4, { unread: false });
    await attention(false);
    await p.click('#context-summary');
    assert.deepEqual(await titles(), ['Home chat', 'Other chat']);
    // Selecting the already-current row must focus the composer, even with no new snapshot.
    await p.locator('#open-chats').getByRole('button', { name: /^Home chat/ }).click();
    assert.equal(await focused(), 'input');
    await p.keyboard.type('first key');
    assert.equal(await p.locator('#input').inputValue(), 'first key');
    await p.click('#context-summary');
    await p.locator('#open-chats').getByRole('button', { name: /^Other chat/ }).click();
    await transcript('Other transcript');
    assert.equal(await focused(), 'input');
    await p.click('#context-summary');
    await p.locator('#open-chats').getByRole('button', { name: /^Home chat/ }).click();
    await transcript('Home transcript');
    await setFlags(4, { unread: true });
    await attention(true);
    console.log('PASS Main Chat lists only its own chats and only its own replies light its header');

    // The widget's own page reflects its reply while it remains outside the transcript.
    await setFlags(2, { unread: false });
    await show('widget:0', 2);
    const settings = p.locator('#btn-widget-settings');
    await settings.waitFor();
    assert.equal(await settings.getAttribute('aria-label'), 'Widget Settings', 'Main Chat unread does not badge a widget');
    await setFlags(2, { unread: true });
    await p.getByRole('button', { name: 'Widget Settings · 1 unread reply' }).waitFor();
    assert.deepEqual(await settings.evaluate(b => {
      const dot = getComputedStyle(b, '::after');
      return [dot.content, dot.right, dot.boxShadow];
    }), ['""', '3px', 'none']);
    await p.waitForFunction(() => document.querySelector('#btn-widget-settings').getBoundingClientRect().width > 0);
    await settings.click();
    const chatsRow = p.locator('#widget-prefs').getByRole('button', { name: 'Chats', exact: true });
    const status = chatsRow.locator('#widget-chat-status');
    await status.filter({ hasText: /^New reply$/ }).waitFor();
    assert.equal(await chatsRow.locator('small').textContent(), 'Browse saved chats');
    assert.equal(await chatsRow.locator('svg').count(), 1, 'leading icon only, no arrow');
    assert(await chatsRow.evaluate(row => {
      const words = row.querySelector('.bubble-name').getBoundingClientRect();
      const status = row.querySelector('.chat-state.unread');
      const dot = getComputedStyle(status, '::before');
      return status.getBoundingClientRect().left > words.right &&
        dot.content === '""' && dot.boxShadow === 'none';
    }), 'the shared dot and text stay separate from the row description');
    await p.evaluate(() => {
      window.__open.push({ ...window.__open[1], id: 9, title: 'Second unread', unread: true });
      window.__emit('chat', { kind: 'status', chat: 9, chats: window.__open });
    });
    await status.filter({ hasText: /^2 new replies$/ }).waitFor();
    await p.evaluate(() => window.__open.pop());
    await setFlags(2, { unread: false });
    await status.waitFor({ state: 'hidden' });
    assert.equal(await chatsRow.locator('small').textContent(), 'Browse saved chats');
    await setFlags(2, { unread: true });
    console.log('PASS widget Settings and its Chats entry reflect only that widget’s unread replies');

    // A reply notice for a Customize chat opens that widget's Customize, at that chat.
    await show('reply:2', 3);
    await transcript('To-do reply');
    assert.equal(await inWidgetChat(), true);
    assert.deepEqual((await calls('widget_workspace')).at(-1).scope, ['todo', 'D:/To-do.md']);
    assert.equal((await calls('select')).at(-1).selection.conversation, 'todo-chat');
    assert.equal(await focused(), 'input', 'ready to type in the widget chat');
    assert.equal(await p.locator('.note-line.show').filter({ hasText: 'no longer available' }).count(), 0);
    await attention(false); // Main Chat still has an unread reply
    await p.click('#context-summary');
    assert.deepEqual(await titles(), ['Tidy the list']);
    const saved = p.locator('#widget-chats .open-chat-pick').first();
    await saved.focus();
    await p.evaluate(() => {
      const selection = window.__open[1].selection;
      window.__emit('chat-title', { selection, title: 'Review To-do Priorities' });
    });
    await saved.getByText('Review To-do Priorities', { exact: true }).waitFor();
    assert(await saved.evaluate(button => document.activeElement === button));
    await p.click('#btn-picker-close');
    await p.evaluate(() => {
      window.__open.push({ ...window.__open[1], id: 8, title: 'Same widget', unread: true });
      window.__emit('chat', { kind: 'status', chat: 8, chats: window.__open });
    });
    await attention(true);
    await setFlags(8, { unread: false });
    await attention(false);
    console.log('PASS Customize opens the exact transcript; its list and dot follow its own widget only');

    // The working dots for a New Widget draft open that draft's chat (from another widget chat).
    await show('working:3', 4);
    await transcript('Habits reply');
    assert.equal(await inWidgetChat(), true);
    assert.equal((await calls('widget_workspace')).at(-1).draft, 'w-new');
    assert.equal(await focused(), 'input');
    console.log('PASS working dots for a New Widget draft open that draft’s chat');

    // An ordinary reply from inside a widget chat goes back to Chat, at that chat.
    await show('reply:4', 5);
    await transcript('Other transcript');
    assert.equal(await inWidgetChat(), false);
    console.log('PASS an ordinary reply leaves the widget chat for Chat');

    // A chat of a deleted draft or an archived widget says so instead of opening the wrong panel.
    for (const [id, showing] of [[5, 6], [6, 7]]) {
      await show(`working:${id}`, showing);
      await p.locator('.note-line.show').filter({ hasText: 'That chat is no longer available.' }).waitFor();
      assert.equal(await inWidgetChat(), false);
    }
    console.log('PASS chats of deleted drafts and archived widgets do not open in the wrong place');

    // Several unread: the reply list includes widget chats and opens each where it lives.
    await show('reply', 8);
    await p.waitForFunction(() => document.getElementById('context').classList.contains('replies-only'));
    assert.deepEqual(await titles(), ['Review To-do Priorities', 'Other chat']);
    assert.match(await p.locator('#open-chats').getByRole('button', { name: /Review To-do Priorities/ }).innerText(), /Customize · To-do/);
    await p.locator('#open-chats').getByRole('button', { name: /Review To-do Priorities/ }).click();
    await transcript('To-do reply');
    assert.equal(await inWidgetChat(), true);
    console.log('PASS the unread list includes widget chats and opens them in place');

    // A generic desktop click, with no timed target or previously loaded draft names,
    // can still recover a reply that belongs to a closed New Widget conversation.
    await p.reload();
    await transcript('Home transcript');
    await setFlags(2, { unread: false });
    await setFlags(4, { unread: false });
    await setFlags(3, { unread: true, busy: false });
    assert.equal((await calls('widget_drafts')).length, 0);
    await show('reply', 2);
    await transcript('Habits reply');
    assert.equal((await calls('widget_workspace')).at(-1).draft, 'w-new');
    console.log('PASS the lingering desktop Reply finds a draft even before its list was loaded');

    // If a desktop click races with a read or removal, no unrelated chat is opened.
    await setFlags(3, { unread: false });
    await show('reply', 3);
    await p.getByText('No unread replies', { exact: true }).waitFor();
    assert.deepEqual(await titles(), []);

    assert.deepEqual(errors, []);
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(fixture, { force: true });
  }
})().catch((e) => { console.error(e); process.exit(1); });
