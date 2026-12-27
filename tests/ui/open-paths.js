// Every way of opening the bubble is as quick as the others: what each waits for from Luna
// before it shows is counted (each wait is a trip to a busy computer), and a chat's transcript
// comes once, less what this page still has. The transcript shown is always whole.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
const fixture = path.join(UI, '__open-paths.html');

(async () => {
  const browser = await chromium.launch();
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    // Luna, as src-tauri/src/agent.rs answers: a "reset" event with the transcript (or what
    // changed since the page had it), and an answer without it.
    const host = () => {
      const ws = 'D:/Luna/workspaces/w-todo';
      const shortcuts = [{ name: 'To-do list', kind: 'todo', target: 'D:/To-do.md', workspace: 'w-todo' }, { name: 'Player', kind: 'player', target: 'D:/P', workspace: 'w-player' }];
      // (a page that fits its content, and says how tall it is)
      const fits = 'data:text/html,<script>parent.postMessage({luna:1,op:"fit",data:300},"*")</' + 'script>';
      const chat = (id, worktree, conversation, n) => ({ id, transcript: id * 100, rev: n, selection: { project: worktree, worktree, agent: 'pi', conversation },
        items: Array.from({ length: n }, (_, i) => ({ id: id * 1000 + i, role: i % 2 ? 'assistant' : 'user', text: conversation + ' line ' + i, rev: i + 1 })) });
      const h = window.host = { shown: 1, chats: { 1: chat(1, 'F:/P', 'main', 200), 7: chat(7, ws, 'names', 3), 8: chat(8, ws, 'colours', 2) }, sent: [] };
      h.say = (id, text) => { const c = h.chats[id]; c.items.push({ id: id * 1000 + c.items.length, role: 'assistant', text, rev: ++c.rev }); };
      h.edit = (id, at, text) => { Object.assign(h.chats[id].items[at], { text, rev: ++h.chats[id].rev }); };
      const list = () => Object.values(h.chats).map((c) => ({ id: c.id, selection: c.selection, title: c.selection.conversation, agentName: 'Pi', busy: c.id !== 1, unread: c.id === 8, replyAvailable: true }));
      const light = (c) => ({ chat: c.id, chats: list(), selection: c.selection, items: [], transcript: c.transcript, rev: c.rev, busy: c.id !== 1 });
      const show = (id, have) => {
        const c = h.chats[id];
        if (h.shown === id) return { ...light(c), sent: false };
        h.shown = id;
        const had = (have || []).find((k) => k.chat === id && k.transcript === c.transcript && k.rev <= c.rev);
        const items = c.items.filter((i) => !had || i.rev > had.rev).map(({ rev, ...i }) => i);
        h.sent.push([id, items.length]);
        const snapshot = { ...light(c), items, ...(had && { since: had.rev }) };
        // (either can come first)
        if (h.late) setTimeout(() => window.__emit('chat', { kind: 'reset', chat: id, snapshot }), 120);
        else window.__emit('chat', { kind: 'reset', chat: id, snapshot });
        return { ...light(c), sent: true };
      };
      const info = (i) => ({ ...shortcuts[i], kindVersion: 1, fitContent: i === 1, widget: { kind: 'kind', id: shortcuts[i].kind, url: i ? fits : 'about:blank' } });
      const settings = () => ({ maxShortcuts: 6, widgetWorkspaces: 'D:/Luna/workspaces', shortcuts, archivedShortcuts: [] });
      h.ready = (mode) => /^widget:|:[78]$/.test(mode) ? { widget: info(mode.startsWith('widget:1') ? 1 : 0), settings: settings() } : mode === 'settings' ? { settings: settings() } : null;
      window.__MOCK = { handle(c, a) {
        if (c === 'show_chat') return show(a.chat, a.have);
        if (c === 'select') return show(Object.values(h.chats).find((x) => x.selection.conversation === a.selection.conversation && x.selection.worktree === a.selection.worktree)?.id || 1, a.have);
        if (c === 'get_snapshot') { const x = h.chats[h.shown]; return { ...light(x), items: x.items.map(({ rev, ...i }) => i) }; }
        if (c === 'widget_workspace') return { id: 'w-todo', path: ws, name: 'To-do list', adds: false };
        if (c === 'widget_draft') return { adds: false, changes: [], problems: [], fingerprint: '' };
        if (c === 'widget_info') return info(a.index);
        if (c === 'get_settings') return settings();
        if (c === 'list_kinds') return { kinds: [{ id: 'todo', name: 'To-do list', version: 1, caps: {} }], folder: '', keepIn: '' };
        if (c === 'get_agents') return [{ id: 'pi', name: 'Pi', available: true }];
        if (c === 'get_projects') return { projects: [{ path: 'F:/P', name: 'P' }] };
        if (c === 'get_worktrees') return [{ path: 'F:/P', name: 'P' }];
        if (c === 'widget_read') return { text: '', stamp: 1 };
      } };
    };
    // Each answer takes 120 ms: trips one after another show as multiples of it.
    const LAG = 120;
    const slow = `(() => { const core = window.__TAURI__.core, real = core.invoke; core.invoke = async (c, a) => { await new Promise((r) => setTimeout(r, ${LAG})); return real(c, a); }; })();`;
    fs.writeFileSync(fixture, fs.readFileSync(path.join(UI, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
      () => `<script>window.__LUNA_MODE='chat';window.__LUNA_ANCHOR={side:'above',tail:340,room:800};(${host})();${mock}${slow}</script><script src="chat.js"></script>`));
    for (const reducedMotion of ['no-preference', 'reduce']) {
      const p = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion });
      const errors = [];
      p.on('pageerror', (e) => errors.push(e.message));
      await p.goto(pathToFileURL(fixture).href);
      await p.locator('#bubble.live:not(.pop)').waitFor();
      await p.locator('#messages').getByText('main line 199').waitFor();
      await p.waitForTimeout(500);
      let showing = 1;
      const hide = async () => {
        const n = await p.evaluate(() => window.__calls.filter(([c]) => c === 'tuck_away').length);
        await p.evaluate(() => window.__emit('bubble-close', {}));
        await p.waitForFunction((n) => window.__calls.filter(([c]) => c === 'tuck_away').length > n, n);
      };
      await p.evaluate(() => window.__emit('library-preload'));
      // how many trips it waited for, and how it opened
      const open = (mode) => p.evaluate(async ([mode, showing, LAG]) => {
        const bubble = document.getElementById('bubble'), began = performance.now();
        window.__emit('bubble-show', { mode, showing, ready: window.host.ready(mode), at: Date.now() });
        await new Promise((done) => { const look = () => bubble.classList.contains('live') ? done() : setTimeout(look, 1); look(); });
        const trips = Math.floor((performance.now() - began) / LAG);
        await new Promise(requestAnimationFrame);
        return { trips, entrance: getComputedStyle(bubble).animationDuration.split(',')[0] };
      }, [mode, ++showing, LAG]);
      const last = () => p.evaluate(() => [...document.querySelectorAll('#messages [data-id]')].at(-1)?.textContent);
      const paths = [
        // [from, to, trips at most, the last line shown (null: not a chat)]
        ['chat', 'chat', 0, 'main line 199'],
        ['chat', 'working:7', 1, 'names line 2'],
        ['working:7', 'working:7', 0, 'names line 2'],
        ['working:7', 'reply:7', 0, 'names line 2'],
        ['working:7', 'working:8', 1, 'colours line 1'],
        ['working:7', 'chat', 1, 'main line 199'],
        ['working:7', 'working:1', 1, 'main line 199'],
        ['working:7', 'widget:0', 0, null],
        ['working:7', 'widget:0:settings', 0, null],
        ['working:7', 'settings', 0, null],
        ['chat', 'widget:0', 0, null],
        ['chat', 'widget:0:settings', 0, null],
        ['chat', 'settings', 0, null],
        ['chat', 'widget-draft', 0, null],
      ];
      await hide();
      for (const [from, to, most, line] of paths) {
        await open(from);
        await p.waitForTimeout(500);
        await hide();
        // (a machine that's busy for a moment can cost one try)
        let got = await open(to);
        for (let again = 0; got.trips > most && again < 2; again++) {
          await hide(); await open(from); await p.waitForTimeout(500); await hide();
          got = await open(to);
        }
        assert(got.trips <= most, `${to} after ${from} waited for ${got.trips} trips to Luna, not ${most}`);
        if (reducedMotion !== 'reduce') assert.equal(got.entrance, '0.7s', `${to} opens like everything else`);
        if (line) assert((await last()).startsWith(line), `${to}: ${await last()}`);
        await p.waitForTimeout(150);
        await hide();
      }

      // Nothing looks chosen as a page opens, wherever Luna puts the focus; Tab shows it.
      const ringed = () => p.evaluate(() => [...document.querySelectorAll('button')].filter((b) => getComputedStyle(b).outlineStyle !== 'none').map((b) => b.id || b.textContent.trim()));
      for (const mode of ['widget:0:settings', 'settings', 'widget-draft', 'chat']) {
        await p.keyboard.press('Shift'); // (a key was the last thing used, as after typing)
        await open(mode);
        await p.waitForTimeout(100);
        assert.deepEqual(await ringed(), [], `${mode} opens with nothing picked out`);
        // (to the next button: a text box has a look of its own)
        for (let i = 0; i < 12; i++) {
          await p.keyboard.press('Tab');
          if (await p.evaluate(() => document.activeElement?.tagName === 'BUTTON')) break;
        }
        assert.equal((await ringed()).length, 1, `${mode}: the keyboard shows where it is`);
        await hide();
      }

      // A bubble's page opens just as its Settings do: the same entrance, from the same moment
      // (its page loads once that has begun), at its own height from the first frame.
      const heights = () => p.evaluate(async () => {
        const glass = document.getElementById('glass'), seen = [];
        for (const t0 = performance.now(); performance.now() - t0 < 700; await new Promise(requestAnimationFrame)) seen.push(Math.round(glass.offsetHeight));
        return [...new Set(seen)];
      });
      await open('widget:1'); // (never seen before: now its height is known)
      await p.waitForTimeout(900);
      const tall = await p.evaluate(() => document.getElementById('glass').offsetHeight);
      await hide();
      for (const mode of ['widget:1', 'widget:1:settings']) {
        await open(mode);
        assert.deepEqual(await heights(), [tall], `${mode} opens in one move`);
        await hide();
      }
      const cachedHeight = () => p.evaluate(() => JSON.parse(localStorage.getItem('luna.fitHeights') || '{}')[JSON.stringify(['player', 'D:/P'])]);
      assert.equal(await cachedHeight(), 300);
      await p.evaluate(() => window.__emit('widget-bubbles', [{ kind: 'todo', target: 'D:/To-do.md' }, { kind: 'player', target: 'D:/P', archived: true }]));
      assert.equal(await cachedHeight(), 300, 'archive keeps the learned height');
      await p.evaluate(() => window.__emit('widget-bubbles', [{ kind: 'todo', target: 'D:/To-do.md' }]));
      assert.equal(await cachedHeight(), undefined, 'delete forgets the learned height');

      const began = await p.evaluate(async (showing) => {
        const bubble = document.getElementById('bubble');
        window.__emit('bubble-show', { mode: 'widget:0', showing, ready: window.host.ready('widget:0') });
        while (!bubble.classList.contains('live')) { if (document.querySelector('#widget-body iframe')?.getAttribute('src')) return 'its page went first'; await new Promise((r) => setTimeout(r, 1)); }
        await new Promise((r) => setTimeout(r, 200));
        return document.querySelector('#widget-body iframe').getAttribute('src');
      }, ++showing);
      assert.equal(began, 'about:blank');
      await hide();

      // A widget's page loads behind its Settings only once they have finished opening, and
      // is there when you go back to it.
      await open('widget:0:settings');
      const src = () => p.evaluate(() => document.querySelector('#widget-body iframe')?.getAttribute('src') ?? null);
      await p.waitForTimeout(600);
      assert.equal(await src(), null, 'nothing loads while Settings opens');
      await p.waitForFunction(() => document.querySelector('#widget-body iframe').getAttribute('src'), null, { timeout: 4000 });
      await hide();
      await open('widget:0:settings');
      await p.locator('#btn-widget-back').click();
      await p.locator('#widget-body iframe').waitFor();
      assert.equal(await src(), 'about:blank', 'Back does not wait for it');
      await hide();

      // One transcript per switch, and only what changed in it since.
      await open('chat');
      await p.waitForTimeout(200);
      const rows = () => p.evaluate(() => [...document.querySelectorAll('#messages [data-id]')].slice(-3).map((r) => r.textContent.trim()));
      for (const late of [false, true]) {
        await hide(); await open('working:7'); await p.waitForTimeout(700); await hide();
        await p.evaluate((late) => { window.host.late = late; window.host.sent = []; window.host.edit(1, 198, 'main line 198, edited'); window.host.say(1, late ? 'And more' : 'New in main'); }, late);
        await open('chat');
        await p.waitForTimeout(400);
        assert.deepEqual(await p.evaluate(() => window.host.sent), [[1, 2]], 'only the two that changed');
        assert.deepEqual((await rows()).slice(-1), [late ? 'And more' : 'New in main']);
        assert((await p.locator('#messages').textContent()).includes('main line 198, edited'));
      }
      await p.evaluate(() => { window.host.late = false; });
      // Loaded afresh meanwhile: all of it, and never a mixture.
      await hide(); await open('working:7'); await p.waitForTimeout(700); await hide();
      await p.evaluate(() => { const c = window.host.chats[1]; c.transcript++; c.items = c.items.slice(0, 5); window.host.sent = []; });
      await open('chat');
      await p.waitForTimeout(300);
      assert.deepEqual([await p.evaluate(() => window.host.sent), await p.locator('#messages [data-id]').count()], [[[1, 5]], 5]);

      // From a widget's chat, Back still leads to its Settings, then to its page.
      await hide(); await open('working:7'); await p.waitForTimeout(900);
      await p.locator('#btn-back').click();
      await p.locator('#widget-prefs').getByRole('button', { name: 'New Chat', exact: true }).waitFor();
      await p.waitForTimeout(400);
      await p.locator('#btn-widget-back').click();
      await p.locator('#widget-body iframe').waitFor();
      await p.locator('#btn-widget-settings').waitFor();
      await hide(); await open('chat'); await p.waitForTimeout(250);
      assert.equal(await p.locator('#messages [data-id]').count(), 5, 'the ordinary chat is back');
      assert.deepEqual(errors, []);
      await p.close();
      console.log('PASS', reducedMotion, 'every opening is as quick as the others, and transcripts come once');
    }
    console.log('ALL PASS');
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
