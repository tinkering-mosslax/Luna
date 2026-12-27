// Opening from Luna's status pill (working:N / reply:N) for the chat already on screen is
// as quick as opening from the Chat bubble, and never re-renders the transcript: a rebuilt
// transcript replayed every row's entrance, which read as the panel opening twice.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const file = path.join(ui, '__pill-open.html');
const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
const setup = `
  window.__LUNA_PREWARM = true;
  const sel = { project: 'F:/P', worktree: 'F:/P', agent: 'pi', conversation: 'c' };
  const chats = [{ id: 1, selection: sel, title: 'Chat 1', agentName: 'Pi', unread: false }];
  const items = Array.from({ length: 30 }, (_, i) => ({ id: i + 1, role: i % 2 ? 'assistant' : 'user', text: 'Line ' + i }));
  const full = () => ({ chat: 1, chats, selection: sel, busy: false, items });
  window.__MOCK = { handle(cmd) {
    if (cmd === 'get_agents') return [{ id: 'pi', name: 'Pi', available: true }];
    if (cmd === 'get_projects') return { projects: [{ path: 'F:/P', name: 'P' }] };
    if (cmd === 'get_worktrees') return [{ path: 'F:/P', name: 'P' }];
    if (cmd === 'get_snapshot' || cmd === 'select') return full();
    // Luna answers a request for the chat already on screen without its transcript.
    if (cmd === 'show_chat') return { ...full(), items: [] };
  } };
  ${mock};
  const emit = window.__TAURI__.event.emit;
  window.__TAURI__.event.emit = (e, ...a) => { if (e === 'bubble-ready') window.__warmed = true; return emit(e, ...a); };`;

(async () => {
  const browser = await chromium.launch();
  const results = [];
  const check = (ok, name, detail = '') => results.push(`${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : ' :: ' + detail}`);
  try {
    fs.writeFileSync(file, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8')
      .replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));
    const p = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'no-preference' });
    const errors = [];
    p.on('pageerror', e => errors.push(e.message));
    await p.goto(pathToFileURL(file).href);
    await p.waitForFunction(() => window.__warmed);
    await p.waitForFunction(() => document.querySelectorAll('#messages [data-id]').length === 30);
    // Time from the request to the entrance starting, and whether the rows were rebuilt.
    const open = (mode, showing) => p.evaluate(([mode, showing]) => new Promise(resolve => {
      const bubble = document.getElementById('bubble');
      const rows = [...document.querySelectorAll('#messages [data-id]')];
      const t0 = performance.now();
      const seen = new MutationObserver(() => {
        if (!bubble.classList.contains('pop')) return;
        seen.disconnect();
        const ms = performance.now() - t0;
        requestAnimationFrame(() => {
          const now = [...document.querySelectorAll('#messages [data-id]')];
          const replay = now.filter(r => r.getAnimations().length > 0).length;
          resolve({ ms, same: now.length === rows.length && now.every((r, i) => r === rows[i]), replay,
            calls: window.__calls.filter(([c]) => c === 'show_chat').length });
        });
      });
      seen.observe(bubble, { attributes: true, attributeFilter: ['class'] });
      window.__emit('bubble-show', { mode, showing, ready: null });
    }), [mode, showing]);
    const close = async () => {
      await p.evaluate(() => window.__emit('bubble-close', {}));
      await p.waitForTimeout(800); // (the close motion, then the tuck)
    };

    const chat = await open('chat', 1);
    await close();
    const pill = await open('working:1', 2);
    check(pill.same && pill.replay === 0, 'the status pill leaves the transcript on screen as it is', JSON.stringify(pill));
    check(pill.calls === 1, 'it asks Luna once (validating the chat), without a reset', JSON.stringify(pill));
    // A frame of slack: the pill validates the chat with one small request first.
    check(pill.ms <= chat.ms + 34, 'it starts its entrance as soon as the Chat bubble does',
      `pill ${pill.ms.toFixed(1)} ms, chat ${chat.ms.toFixed(1)} ms`);
    await close();
    const reply = await open('reply:1', 3);
    check(reply.same && reply.replay === 0, 'a reply pill for the chat on screen is the same', JSON.stringify(reply));

    // A transcript that does arrive whole (a restored chat opening, a switch) is history:
    // its rows appear without replaying their entrance.
    await p.evaluate(() => window.__emit('chat', { kind: 'reset', chat: 1, snapshot: { chats, selection: sel, busy: false,
      items: items.map(i => ({ ...i, text: i.text + ' again' })) } }));
    await p.getByText('Line 29 again', { exact: true }).waitFor();
    const replayed = await p.evaluate(() => [...document.querySelectorAll('#messages [data-id]')]
      .filter(r => r.getAnimations().length > 0).length);
    check(replayed === 0, 'a whole transcript put on screen does not replay row entrances', `${replayed} rows`);
    // New arrivals still animate.
    await p.evaluate(() => window.__emit('chat', { kind: 'item', chat: 1, item: { id: 99, role: 'assistant', text: 'Brand new' } }));
    const fresh = await p.locator('#messages [data-id="99"]').evaluate(r => r.getAnimations().length > 0);
    check(fresh, 'a new reply still has its entrance');
    check(!errors.length, 'no errors', errors.join(' | '));
  } finally {
    fs.rmSync(file, { force: true });
    await browser.close();
  }
  console.log(results.join('\n'));
  console.log(results.every(r => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  if (results.some(r => r.startsWith('FAIL'))) process.exitCode = 1;
})();
