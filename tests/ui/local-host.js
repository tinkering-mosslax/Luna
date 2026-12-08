// Mandatory host contract test: no separately installed package and no Internet.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const ui = path.join(__dirname, '../../ui');
const fixtures = path.join(__dirname, 'fixtures');
const page = path.join(ui, '__local_host_test.html');
const policy = fs.readFileSync(path.join(__dirname, '../../src-tauri/src/kinds.rs'), 'utf8')
  .match(/pub const PAGE_POLICY: &str = "([^"]+)"/)[1];
const boot = `window.__LUNA_MODE = 'chat'; window.__LUNA_ANCHOR = { side: 'above', tail: 340, room: 800 };
  window.kept = { text: '- [ ] One', stamp: 1 };
  window.__MOCK = { handle(c, a) {
    if (c === 'widget_info') {
      if (a.index === 1) throw new Error("Widget missing");
      if (a.index === 2) return { name: 'Notes', widget: { kind: 'folder', path: 'Notes' } };
      return { name: 'Fixture', target: 'Checklist.md', desktopNotices: true, lunaVersion: '0.1.8', kindVersion: window.fixtureVersion || 1, preload: window.preloadFixture, widget: { kind: 'kind', id: 'fixture', url: 'http://luna-kind.localhost/fixture/' } };
    }
    if (c === 'widget_folder') return [];
    if (['widget_read', 'widget_write', 'widget_stamp', 'widget_preferences', 'widget_animate', 'widget_fetch', 'widget_error'].includes(c) &&
        (a.kind !== 'fixture' || a.target !== 'Checklist.md' || 'index' in a)) throw new Error('Wrong widget identity');
    if (c === 'widget_preferences') {
      if (typeof a.text === 'string') window.prefs = a.text;
      return window.prefs || '';
    }
    if (c === 'widget_read' && window.preloadFixture && !window.releaseRead) {
      window.prefetchedBeforeMount = !document.querySelector('.kind-frame');
      return new Promise(resolve => { window.releaseRead = () => resolve(window.kept); });
    }
    if (c === 'widget_read') return window.kept;
    if (c === 'widget_stamp') return window.kept.stamp;
    if (c === 'widget_write') { window.kept.text = a.text; return ++window.kept.stamp; }
    if (c === 'widget_animate') { window.animated = [a.name, a.text]; return a.name === 'cheer'; }
    if (c === 'widget_fetch') {
      if (window.refuseFetch) throw "This widget isn't allowed to contact api.example.com.";
      window.fetched = a; return { status: 200, contentType: 'application/json', url: a.url, body: '{"sky":"clear"}' };
    }
    if (c === 'open_link') { (window.links = window.links || []).push(a.url); return null; }
    if (c === 'widget_error') { (window.widgetErrors = window.widgetErrors || []).push([a.kind, a.target, a.message]); return null; }
  } };`;

(async () => {
  const b = await chromium.launch();
  try {
    const html = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    fs.writeFileSync(page, html.replace('<script src="chat.js"></script>',
      `<script>${boot}\n${mock}</script><script src="chat.js"></script>`));
    const p = await b.newPage({ viewport: { width: 680, height: 900 } });
    const errors = [];
    p.on('pageerror', (e) => errors.push(e.message));
    await p.route('http://luna-kind.localhost/**', (route) => {
      const headers = { 'Content-Security-Policy': policy, 'Access-Control-Allow-Origin': '*' };
      const resource = new URL(route.request().url()).pathname;
      const files = {
        '/fixture/fixture.js': [path.join(fixtures, 'kind.js'), 'text/javascript'],
        '/_luna/kit.js': [path.join(ui, 'kinds/kit.js'), 'text/javascript'],
        '/_luna/kit.css': [path.join(ui, 'kinds/kit.css'), 'text/css'],
      };
      if (resource === '/fixture/') {
        return route.fulfill({ headers, contentType: 'text/html',
          body: fs.readFileSync(path.join(fixtures, 'kind.html'), 'utf8').replace('<head>',
            '<head><link rel="stylesheet" href="/_luna/kit.css"><script src="/_luna/kit.js"></script>') });
      }
      if (files[resource]) return route.fulfill({ headers, path: files[resource][0], contentType: files[resource][1] });
      return route.fulfill({ status: 404 });
    });
    await p.goto(pathToFileURL(page).href);
    await p.locator('#bubble.live').waitFor();
    await p.click('#context-summary');
    await p.getByRole('button', { name: 'Add a project' }).waitFor();
    assert.equal(await p.getByRole('button', { name: 'Open in Orca' }).count(), 0);
    await p.click('#btn-picker-close');
    console.log('PASS project picker works without an Orca action');

    const show = (index) => p.evaluate((i) => window.__emit('bubble-show', { mode: 'widget:' + i }), index);
    await show(0);
    const frame = p.frameLocator('.kind-frame');
    await frame.getByText('ready', { exact: true }).waitFor();
    assert.equal(await p.locator('.kind-frame').getAttribute('sandbox'), 'allow-scripts');
    const text = frame.locator('#value');
    assert.equal(await text.inputValue(), '- [ ] One');
    await frame.locator('.tabs.marked > #first').waitFor();
    await p.locator('#bubble.live').waitFor();
    const duringOpen = await p.evaluate(() => {
      const bubble = document.getElementById('bubble');
      if (!bubble.classList.contains('pop')) return null;
      const box = bubble.querySelector('.glass').getBoundingClientRect();
      document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true,
        clientX: (box.left + box.right) / 2, clientY: (box.top + box.bottom) / 2 }));
      return !bubble.classList.contains('closing');
    });
    assert.equal(duringOpen, true, 'a host-routed press inside the opening footprint must not close it');
    await p.locator('#bubble.live:not(.pop)').waitFor();
    await frame.locator('#second').press('Enter');
    await frame.locator('.tabs.marked > button[aria-selected="true"]#second').waitFor();
    await text.fill('- [x] One');
    await frame.locator('#save').click();
    await frame.getByText('saved', { exact: true }).waitFor();
    assert.equal(await p.evaluate(() => window.kept.text), '- [x] One');
    await p.evaluate(() => { window.kept = { text: '- [ ] Edited outside', stamp: 3 }; });
    await frame.locator('#value').evaluate((el) => new Promise((resolve, reject) => {
      const timer = setInterval(() => {
        if (el.value === '- [ ] Edited outside') { clearInterval(timer); clearTimeout(deadline); resolve(); }
      }, 25);
      const deadline = setTimeout(() => { clearInterval(timer); reject(new Error('File change not delivered')); }, 5000);
    }));
    console.log('PASS sandboxed kind reads, writes, observes external edits, and uses shared tabs');

    await frame.getByText('notices true', { exact: true }).waitFor();
    await frame.locator('#animate').click();
    await frame.getByText('animated', { exact: true }).waitFor();
    assert.deepEqual(await p.evaluate(() => window.animated), ['cheer', 'Done!']);
    console.log('PASS a kind names its own animation; Luna gets it for that bubble only');

    await frame.locator('#fetch').click();
    await frame.getByText('200 true clear 0.1.8', { exact: true }).waitFor();
    assert.equal(await p.evaluate(() => window.fetched.url), 'https://api.example.com/today');
    await p.evaluate(() => { window.refuseFetch = true; });
    await frame.locator('#fetch').click();
    await frame.getByText("refused: This widget isn't allowed to contact api.example.com.", { exact: true }).waitFor();
    await p.evaluate(() => { window.refuseFetch = false; });
    await frame.locator('#link').click();
    await frame.locator('#link').click(); // (a second within a second is dropped)
    await p.waitForFunction(() => (window.links || []).length === 1);
    await p.waitForTimeout(150);
    assert.deepEqual(await p.evaluate(() => window.links), ['https://example.com/story']);
    await frame.locator('#break').click();
    await p.waitForFunction(() => (window.widgetErrors || []).length === 1);
    const reported = await p.evaluate(() => window.widgetErrors[0]);
    assert.equal(reported[0], 'fixture');
    assert(/fixture broke|Script error\./.test(reported[2]), reported[2]);
    assert.equal(errors.shift(), 'fixture broke');
    await p.frame({ url: /luna-kind/ }).evaluate(() => luna.reportError('fixture diagnostic'));
    await p.waitForFunction(() => window.widgetErrors.at(-1)[2] === 'fixture diagnostic');
    console.log('PASS a kind fetches only through Luna, opens links in the browser, and its errors reach Settings');

    const mounted = p.frame({ url: /luna-kind/ });
    await mounted.evaluate(() => luna.preferences('saved settings'));
    assert.equal(await p.evaluate(() => window.kept.text), '- [ ] Edited outside');
    await show(1);
    await p.getByText('Error: Widget missing', { exact: true }).waitFor();
    assert.equal(await p.locator('.kind-frame').count(), 0);
    assert(await p.locator('#btn-widget-open').isHidden());
    await show(2);
    await p.locator('#widget-title').filter({ hasText: 'Notes' }).waitFor();
    assert(await p.locator('#btn-widget-open').isVisible());
    assert.deepEqual(errors, []);
    console.log('PASS missing widget does not block the next bubble');
    await show(0);
    await frame.getByText('ready', { exact: true }).waitFor();
    const reopened = p.frame({ url: /luna-kind/ });
    assert.notEqual(reopened, mounted);
    assert.equal(await reopened.evaluate(() => luna.preferences()), 'saved settings');
    console.log('PASS preferences bridge isolates the kept file and restores after remount');

    await reopened.evaluate(() => {
      window.visibility = [];
      luna.keepWarm(visible => window.visibility.push(visible));
    });
    const close = async current => {
      await p.evaluate(() => window.__emit('bubble-close', {}));
      await current.waitForFunction(() => window.visibility.at(-1) === false);
      await p.waitForFunction(() => window.__calls.some(([cmd]) => cmd === 'tuck_away'));
    };
    await close(reopened);
    const reads = await p.evaluate(() => window.__calls.filter(([cmd]) => cmd === 'widget_read' || cmd === 'widget_stamp').length);
    await p.waitForTimeout(1100);
    assert.equal(await p.evaluate(() => window.__calls.filter(([cmd]) => cmd === 'widget_read' || cmd === 'widget_stamp').length), reads);
    await show(0);
    await reopened.waitForFunction(() => window.visibility.at(-1) === true);
    assert.equal(p.frame({ url: /luna-kind/ }), reopened);
    assert.deepEqual(await reopened.evaluate(() => window.visibility), [false, true]);
    await close(reopened);
    await p.evaluate(() => { window.fixtureVersion = 2; });
    await show(0);
    await frame.getByText('ready', { exact: true }).waitFor();
    assert.notEqual(p.frame({ url: /luna-kind/ }), reopened);
    console.log('PASS opted-in page reuses the loaded frame, stops polling during close, reloads on version change');
    // Preload: her menu comes out while the bubble is tucked away.
    await show(2);
    await p.locator('#widget-title').filter({ hasText: 'Notes' }).waitFor();
    const tucks = () => p.evaluate(() => window.__calls.filter(([cmd]) => cmd === 'tuck_away').length);
    let before = await tucks();
    await p.evaluate(() => { window.preloadFixture = true; window.__emit('bubble-close', {}); });
    await p.waitForFunction(n => window.__calls.filter(([cmd]) => cmd === 'tuck_away').length > n, before);
    await p.evaluate(() => window.__emit('bubble-preload', { index: 0 }));
    await p.waitForFunction(() => typeof window.releaseRead === 'function');
    assert.ok(await p.evaluate(() => window.prefetchedBeforeMount), 'file read starts before the frame mounts');
    await p.waitForSelector('.kind-frame', { state: 'attached' });
    let loaded = null;
    for (const start = Date.now(); !loaded && Date.now() - start < 5000;) {
      loaded = p.frame({ url: /luna-kind/ });
      if (!loaded) await p.waitForTimeout(25);
    }
    await loaded.waitForFunction(() => typeof luna === 'object');
    await loaded.evaluate(() => { window.visibility = []; luna.keepWarm(v => window.visibility.push(v)); });
    await p.evaluate(() => window.releaseRead());
    await frame.getByText('ready', { exact: true }).waitFor();
    await loaded.waitForFunction(() => window.visibility.at(-1) === false);
    const polls = await p.evaluate(() => window.__calls.filter(([cmd]) => cmd === 'widget_stamp').length);
    await p.waitForTimeout(1100);
    assert.equal(await p.evaluate(() => window.__calls.filter(([cmd]) => cmd === 'widget_stamp').length), polls, 'no polling while preloaded');
    assert.equal(await p.locator('#widget').getAttribute('hidden'), '', 'preloading shows nothing');
    await show(0);
    await p.locator('#bubble.live').waitFor();
    assert.equal(p.frame({ url: /luna-kind/ }), loaded, 'the preloaded page is the one shown');
    assert.equal(await frame.locator('#value').inputValue(), '- [ ] Edited outside');
    await loaded.waitForFunction(() => window.visibility.at(-1) === true);
    before = await tucks();
    await p.evaluate(() => window.__emit('bubble-close', {}));
    await p.waitForFunction(n => window.__calls.filter(([cmd]) => cmd === 'tuck_away').length > n, before);
    await p.evaluate(() => { window.__emit('bubble-show', { mode: 'chat' }); });
    await p.locator('#bubble.live').waitFor();
    assert.equal(await p.locator('#widget').getAttribute('hidden'), '', 'the kept page is out of sight behind Chat');
    assert.deepEqual(await loaded.evaluate(() => window.visibility.slice(-1)), [false]);
    before = await tucks();
    await p.evaluate(() => window.__emit('bubble-close', {}));
    await p.waitForFunction(n => window.__calls.filter(([cmd]) => cmd === 'tuck_away').length > n, before);
    await show(0);
    await p.locator('#bubble.live').waitFor();
    assert.equal(p.frame({ url: /luna-kind/ }), loaded, 'still the same page after another panel');
    assert.equal(await p.locator('.kind-frame').count(), 1);
    await loaded.waitForFunction(() => window.visibility.at(-1) === true);
    assert.deepEqual(errors, []);
    console.log('PASS preload reads first, loads out of sight without polling, opens that page, survives another panel');

    // Removing the bubble (or deleting its widget) drops the page kept for it; others stay.
    before = await tucks();
    await p.evaluate(() => window.__emit('bubble-close', {}));
    await p.waitForFunction(n => window.__calls.filter(([cmd]) => cmd === 'tuck_away').length > n, before);
    await loaded.waitForFunction(() => window.visibility.at(-1) === false);
    await p.evaluate(() => window.__emit('widget-bubbles', [{ kind: 'fixture', target: 'Checklist.md' }, { kind: 'other', target: 'x' }]));
    await p.waitForTimeout(50);
    assert.equal(await p.locator('.kind-frame').count(), 1, 'a page for a bubble that still exists stays');
    // (another bubble of the same widget doesn't keep this one's page)
    await p.evaluate(() => window.__emit('widget-bubbles', [{ kind: 'fixture', target: 'Other.md' }]));
    await p.waitForFunction(() => document.querySelectorAll('.kind-frame').length === 0);
    assert.deepEqual(errors, []);
    console.log('PASS a removed bubble\'s kept page goes; one still there stays');
  } finally {
    await b.close();
    fs.rmSync(page, { force: true });
  }
  console.log('ALL PASS');
})().catch((e) => { console.error(e); process.exitCode = 1; });
