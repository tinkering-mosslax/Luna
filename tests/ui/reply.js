// A Reply request is different from opening whichever chat was last on screen.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');

const ui = path.join(__dirname, '../../ui');
const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
const html = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
const setup = `
  const where = { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi' };
  const chats = [1, 2, 3].map(id => ({
    id, selection: { ...where, conversation: String(id) }, title: 'Chat ' + id, agentName: 'Pi', unread: id !== 1,
  }));
  const flags = new URL(location.href).searchParams;
  if (flags.has('single')) chats[2].unread = false;
  const snapshot = id => ({
    chat: id, chats, selection: chats[id - 1].selection, busy: false,
    items: [{ id, role: 'assistant', text: 'Transcript ' + id }],
  });
  window.__MOCK = { handle(cmd, args) {
    if (cmd === 'get_snapshot') return snapshot(1);
    if (cmd === 'list_commands') return [{ name: 'model', description: 'Choose a model' }];
    if (cmd === 'show_chat') {
      if (args.notice && args.chat === 99) throw new Error('Chat unavailable');
      if (flags.has('replace') && args.notice) {
        if (args.showing === 10) return new Promise((_, reject) => { window.__rejectFirst = reject; });
        return snapshot(args.chat);
      }
      return snapshot(args.chat);
    }
    if (cmd === 'mark_read' && args.chat != null) chats[args.chat - 1].unread = false;
    if (cmd === 'send_message' && flags.has('sendMotion')) {
      window.__emit('chat', { kind: 'item', chat: args.chat, item: { id: 90, role: 'user', text: args.text } });
    }
  } };
`;

(async () => {
  const b = await chromium.launch();
  try {
    const p = await b.newPage({ viewport: { width: 680, height: 900 } });
    await p.route('https://luna.test/**', async r => {
      const url = new URL(r.request().url());
      if (url.pathname !== '/chat.html') return r.fulfill({ path: path.join(ui, url.pathname.slice(1)) });
      const mode = url.searchParams.get('mode') || 'chat';
      await r.fulfill({ contentType: 'text/html', body: html.replace('<script src="chat.js"></script>', `
        <script>${setup}; window.__LUNA_ANCHOR = {side:'above',tail:320,room:800};
        window.__LUNA_MODE = ${JSON.stringify(mode)};
        window.__LUNA_PREWARM = ${url.searchParams.has('warm')};
        ${mock}; window.__TAURI__.event.emit = async () => { window.__ready = true; };</script>
        <script src="chat.js"></script>`) });
    });
    const transcript = id => p.locator('#bubble.live #messages').getByText('Transcript ' + id, { exact: true }).waitFor();
    const emit = (mode, showing) => p.evaluate(payload => window.__emit('bubble-show', payload), { mode, showing });
    const calls = cmd => p.evaluate(c => window.__calls.filter(([name]) => name === c).map(([, args]) => args), cmd);
    const targets = async cmd => (await calls(cmd)).map(args => args.chat);
    const readLast = id => p.waitForFunction(id => window.__calls.filter(([name]) => name === 'mark_read').at(-1)?.[1].chat === id, id);
    const input = p.locator('#input');
    const attached = () => p.locator('#attachments .file-chip').allTextContents();
    const drop = paths => p.evaluate(paths => window.__emit('tauri://drag-drop', { paths }), paths);

    // From one chat to another with the panel out: one page turn, and the panel never goes in.
    await p.goto('https://luna.test/chat.html?warm');
    await p.waitForFunction(() => window.__ready);
    await emit('chat', 1);
    await transcript(1);
    await p.waitForFunction(() => !document.querySelector('#bubble').classList.contains('pop'));
    await p.evaluate(() => {
      const bubble = document.querySelector('#bubble'), start = document.startViewTransition.bind(document);
      window.__went = []; window.__turns = 0;
      document.startViewTransition = (change) => { window.__turns++; return start(change); };
      new MutationObserver(() => { if (!bubble.classList.contains('live') || bubble.classList.contains('pop')) window.__went.push(bubble.className); })
        .observe(bubble, { attributes: true, attributeFilter: ['class'] });
    });
    await emit('working:2', 2);
    await transcript(2);
    assert.equal(await p.getByText('Transcript 1', { exact: true }).count(), 0);
    await p.waitForFunction(() => !document.querySelector('#bubble').classList.contains('page-motion'));
    await emit('reply:3', 3);
    await transcript(3);
    assert.deepEqual(await p.evaluate(() => [window.__turns, window.__went]), [2, []]);
    await p.emulateMedia({ reducedMotion: 'reduce' });
    await emit('working:1', 4);
    await transcript(1);
    assert.deepEqual(await p.evaluate(() => [window.__turns, window.__went]), [2, []], 'Reduced Motion swaps at once');
    await p.emulateMedia({ reducedMotion: 'no-preference' });

    // Type through the focused element on the first live frame of ordinary Chat.
    for (const reducedMotion of ['no-preference', 'reduce']) {
      await p.emulateMedia({ reducedMotion });
      await p.goto('https://luna.test/chat.html?warm&sendMotion');
      await p.waitForFunction(() => window.__ready);
      await emit('chat', 1);
      await p.waitForSelector('#bubble.live', { state: 'attached' });
      assert.equal(await input.evaluate(e => document.activeElement === e), true);
      await p.keyboard.type('Typed without clicking');
      assert.equal(await input.inputValue(), 'Typed without clicking');
      await p.keyboard.press('Enter');
      const sent = p.locator('#messages [data-id="90"]');
      await sent.waitFor({ state: 'attached' });
      assert.equal(await sent.textContent(), 'Typed without clicking');
      const rises = (row) => row.evaluate(e => e.getAnimations().some(a => a.id === 'row-fade'));
      assert.equal(await rises(sent), reducedMotion !== 'reduce', 'a live send rises with the conversation, unless Reduced Motion');
      await p.evaluate(() => window.__emit('chat', { kind: 'item', chat: 1, item: { id: 90, role: 'user', text: 'Edited send' } }));
      assert.equal(await rises(p.locator('#messages [data-id="90"]')), false, 'updates never replay the send');
    }
    console.log('PASS prewarmed Chat takes keyboard input without a click; live sends animate once, respecting Reduced Motion');
    await p.emulateMedia({ reducedMotion: 'no-preference' });
    await p.goto('https://luna.test/chat.html');
    await transcript(1);
    assert.deepEqual(await targets('show_chat'), []);
    await input.fill('Draft for chat 1');
    await drop(['F:/before.txt']);
    await emit('reply:2');
    await transcript(2);
    assert.deepEqual(await targets('show_chat'), [2]);
    // (read once it's fully there: the page turn has ended)
    await readLast(2);
    assert.equal(await input.inputValue(), '');
    assert.deepEqual(await attached(), []);
    await input.fill('Draft for chat 2');
    await drop(['F:/after.txt']);
    await p.locator('#context-summary').click();
    await p.getByRole('button', { name: /^Chat 1/ }).click();
    await transcript(1);
    assert.equal(await input.inputValue(), 'Draft for chat 1');
    assert.deepEqual(await attached(), ['before.txt']);
    await input.press('Enter');
    assert.deepEqual((await calls('send_message')).map(a => [a.chat, a.text, a.files[0].name]), [[1, 'Draft for chat 1', 'before.txt']]);
    await p.locator('#context-summary').click();
    await p.getByRole('button', { name: /^Chat 2/ }).click();
    await transcript(2);
    assert.equal(await input.inputValue(), 'Draft for chat 2');
    assert.deepEqual(await attached(), ['after.txt']);
    console.log('PASS exact Reply and manual switching keep drafts, files and Send in the right chat');

    for (const [mode, showing] of [['reply:2', 20], ['working:2', 21]]) {
      await p.locator('#context-summary').click();
      await p.waitForFunction(() => document.getElementById('context').classList.contains('open'));
      await emit(mode, showing);
      await transcript(2);
      await p.waitForFunction(() => !document.getElementById('context').classList.contains('open')
        && document.activeElement?.id === 'input', null, { timeout: 4000 });
      assert.equal(await input.inputValue(), 'Draft for chat 2');
    }
    for (const [mode, showing] of [['reply:2', 22], ['working:2', 23]]) {
      await input.fill('');
      await input.fill('/mo');
      await p.locator('#cmd-list').getByText('/model', { exact: true }).waitFor();
      await emit(mode, showing);
      await p.locator('#cmd-list').waitFor({ state: 'hidden', timeout: 3000 });
      assert.equal(await input.inputValue(), '/mo', 'closing a menu keeps the composer draft');
    }
    console.log('PASS Reply and working dots close project and command menus in the already-open chat');

    await p.goto('https://luna.test/chat.html?warm&single');
    await p.waitForFunction(() => window.__ready);
    assert.deepEqual(await targets('mark_read'), []);
    await emit('reply');
    await transcript(2);
    assert.deepEqual(await targets('show_chat'), [2]);
    assert.deepEqual([...new Set(await targets('mark_read'))], [2]);
    console.log('PASS prewarmed Reply opens a restored unread chat and marks only it read');

    await p.goto('https://luna.test/chat.html?warm&replace');
    await p.waitForFunction(() => window.__ready);
    await emit('reply:2', 10);
    await p.waitForFunction(() => typeof window.__rejectFirst === 'function');
    await emit('reply:2', 10); // Same showing: don't issue a second command.
    await emit('reply:2', 11); // New showing: do not wait for the old command.
    await p.waitForFunction(() => window.__calls.some(([name, args]) => name === 'show_chat' && args.showing === 11), null, { timeout: 3000 });
    await transcript(2);
    await p.evaluate(() => window.__rejectFirst(new Error('That panel is no longer open.')));
    await emit('reply:3', 10); // A late event must not replace showing 11 either.
    assert.deepEqual((await calls('show_chat')).map(({ chat, showing }) => [chat, showing]), [[2, 10], [2, 11]]);
    assert.deepEqual([...new Set(await targets('mark_read'))], [2]);
    assert.equal(await p.getByText('That chat is no longer available.').count(), 0);
    console.log('PASS a newer showing of the same Reply replaces a delayed request');

    await p.goto('https://luna.test/chat.html?mode=reply:3');
    await transcript(3);
    assert.deepEqual(await targets('show_chat'), [3]);
    console.log('PASS a cold start honours the explicit Reply target');

    await p.goto('https://luna.test/chat.html?warm');
    await p.waitForFunction(() => window.__ready);
    await emit('working:3');
    await transcript(3);
    assert.deepEqual(await targets('show_chat'), [3]);
    await readLast(3);
    console.log('PASS the working dots open the requested chat, not the previously shown chat');

    await p.goto('https://luna.test/chat.html');
    await transcript(1);
    await emit('reply');
    await p.getByRole('heading', { name: 'Unread replies' }).waitFor();
    assert.deepEqual(await p.locator('#open-chats .bubble-name > span').allTextContents(), ['Chat 2', 'Chat 3']);
    assert.deepEqual(await targets('show_chat'), []);
    assert.deepEqual(await targets('mark_read'), [1, null]);
    await p.locator('#open-chats').getByRole('button', { name: /Chat 3/ }).click();
    await transcript(3);
    assert.deepEqual(await targets('show_chat'), [3]);
    await readLast(3);
    console.log('PASS multiple replies show only unread conversations and wait for a choice');

    await p.goto('https://luna.test/chat.html?mode=reply:99');
    await p.getByText('That chat is no longer available.').waitFor();
    assert.deepEqual(await targets('show_chat'), [99]);
    assert.deepEqual(await targets('mark_read'), []);
    console.log('PASS a stale timed notice explains the missing chat without opening another transcript');

    await p.goto('https://luna.test/chat.html');
    await transcript(1);
    await p.evaluate(() => {
      document.hasFocus = () => false;
      window.dispatchEvent(new Event('focus'));
    });
    const view = () => p.evaluate(() => {
      const { chat, transcript } = window.__calls.filter(([cmd]) => cmd === 'mark_read').at(-1)[1];
      return { chat, transcript };
    });
    assert.deepEqual(await view(), { chat: null, transcript: 1 });
    await emit('settings');
    await p.locator('#settings').waitFor();
    assert.deepEqual(await view(), { chat: null, transcript: null });
    console.log('PASS displayed transcript survives focus loss but not Settings');

    console.log('ALL PASS');
  } finally {
    await b.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
