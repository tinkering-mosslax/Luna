// A widget's own message over Luna's head (luna.bubble): what its page asks reaches Luna as
// its own and nobody else's, and Luna hears which widget is on screen (its message waits
// meanwhile). What Luna then shows is tested in src-tauri/src/widget_bubble.rs.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
const fixture = path.join(UI, '__widget-bubble.html');

(async () => {
  const browser = await chromium.launch();
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const handle = `(c, a) => {
      const target = 'C:/Docs/List.md';
      if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], shortcuts: [{ name: 'List', target, kind: 'list' }, { name: 'Card', target: 'https://example.com' }] };
      if (c === 'widget_info') return a.index ? { name: 'Card', target: 'https://example.com', widget: { kind: 'link' } }
        : { name: 'List', target, kindVersion: 1, widget: { kind: 'kind', id: 'list', url: 'http://luna-kind.localhost/list/' } };
      if (c === 'widget_read') return { text: '', stamp: 1 };
      if (c === 'widget_stamp') return 1;
      if (c === 'widget_bubble' && a.message?.text === 'Too long') return Promise.reject('A message is too long.');
    }`;
    fs.writeFileSync(fixture, fs.readFileSync(path.join(UI, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
      () => `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
    for (const reducedMotion of ['no-preference', 'reduce']) {
      const ctx = await browser.newContext({ viewport: { width: 680, height: 900 }, reducedMotion });
      await ctx.route('http://luna-kind.localhost/**', (r) => {
        const at = new URL(r.request().url()).pathname;
        if (at === '/_luna/kit.js') return r.fulfill({ contentType: 'text/javascript', body: fs.readFileSync(path.join(UI, 'kinds/kit.js')) });
        if (at === '/list/') return r.fulfill({ contentType: 'text/html', body: '<script src="/_luna/kit.js"></script><p>List page</p>' });
        return r.fulfill({ status: 404, body: '' });
      });
      const p = await ctx.newPage();
      const errors = [];
      p.on('pageerror', (e) => errors.push(e.message));
      await p.goto(pathToFileURL(fixture).href);
      await p.locator('#bubble.live').waitFor();
      const calls = (name) => p.evaluate((n) => (window.__calls || []).filter(([c]) => c === n).map(([, a]) => a), name);
      const opened = async (want) => {
        await p.waitForFunction((w) => JSON.stringify((window.__calls || []).filter(([c]) => c === 'widget_opened').at(-1)?.[1].kind ?? null) === JSON.stringify(w), want, { timeout: 4000 });
      };
      assert.deepEqual(await calls('widget_opened'), [], 'nothing to say while no widget has been open');

      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
      await p.frameLocator('#widget-body iframe').getByText('List page').waitFor();
      await opened('list');
      const frame = p.frames().find((f) => f.url().includes('/list/'));
      await frame.evaluate(async () => {
        await luna.bubble.set({ id: 'due', text: 'Due', detail: 'Call Sam', stayOnHover: true, clear: 'widget', kind: 'other' });
        await luna.bubble.clear('due');
        await luna.bubble.clear();
      });
      const own = { kind: 'list', target: 'C:/Docs/List.md' };
      const said = await calls('widget_bubble');
      assert.deepEqual(said.map(({ message, ...a }) => a), [{ ...own, op: 'set', id: null }, { ...own, op: 'clear', id: 'due' }, { ...own, op: 'clear', id: null }], 'always as itself');
      assert.equal(said[0].message.text, 'Due');
      assert.match(await frame.evaluate(() => luna.bubble.set({ id: 'a', text: 'Too long' }).then(() => '', (e) => e.message)), /too long/, 'the page hears why not');

      // Its Settings, another panel or closing: its page isn't what you're looking at.
      await p.locator('#btn-widget-settings').click();
      await opened(null);
      await p.locator('#btn-widget-back').click();
      await opened('list');
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
      await opened(null);
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
      await opened('list');
      await p.evaluate(() => window.__emit('bubble-close', {}));
      await opened(null);
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:1' }));
      await p.locator('#w-open').waitFor();
      assert.equal((await calls('widget_opened')).at(-1).kind, null, 'a bubble without a page has no messages to hold back');
      assert.deepEqual(errors, []);
      await ctx.close();
      console.log('PASS', reducedMotion, 'a widget sets and clears its own message, and Luna knows which one is open');
    }

    // Its background page asks the same way, for its own job only.
    const w = await browser.newPage();
    await w.setContent('<!doctype html>');
    await w.evaluate(() => {
      const page = '<!doctype html><script>addEventListener("message", (e) => { if (e.data?.op === "background-tick") parent.postMessage({ luna: 1, id: 1, op: "bubble", kind: "other", data: { op: "set", kind: "other", message: { id: "due", text: "Due" } } }, "*"); })<' + '/script>';
      window.calls = [];
      window.__TAURI__ = { core: { invoke: (n, a) => { window.calls.push([n, a]); return Promise.resolve(n === 'background_jobs' ? [] : null); } },
        event: { listen: (n, f) => { window.tick = (jobs) => f({ payload: jobs }); return Promise.resolve(() => {}); } } };
      window.job = { kind: 'list', target: 'L', url: 'data:text/html,' + encodeURIComponent(page) };
    });
    await w.addScriptTag({ content: fs.readFileSync(path.join(UI, 'worker.js'), 'utf8') });
    await w.evaluate(() => window.tick([window.job]));
    await w.locator('iframe').contentFrame().locator('script').waitFor({ state: 'attached' });
    await w.evaluate(() => window.tick([window.job]));
    await w.waitForFunction(() => window.calls.some(([n]) => n === 'widget_bubble'));
    assert.deepEqual(await w.evaluate(() => window.calls.find(([n]) => n === 'widget_bubble')[1]),
      { kind: 'list', target: 'L', op: 'set', message: { id: 'due', text: 'Due' }, id: null });
    console.log('PASS a background page sets its own message too');
    console.log('ALL PASS');
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
