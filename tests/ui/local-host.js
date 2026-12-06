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
      return { name: 'Fixture', target: 'Checklist.md', widget: { kind: 'kind', id: 'fixture', url: 'http://luna-kind.localhost/fixture/' } };
    }
    if (c === 'widget_folder') return [];
    if (['widget_read', 'widget_write', 'widget_stamp'].includes(c) &&
        (a.kind !== 'fixture' || a.target !== 'Checklist.md' || 'index' in a)) throw new Error('Wrong widget identity');
    if (c === 'widget_read') return window.kept;
    if (c === 'widget_stamp') return window.kept.stamp;
    if (c === 'widget_write') { window.kept.text = a.text; return ++window.kept.stamp; }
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

    await show(1);
    await p.getByText('Error: Widget missing', { exact: true }).waitFor();
    assert.equal(await p.locator('.kind-frame').count(), 0);
    assert(await p.locator('#btn-widget-open').isHidden());
    await show(2);
    await p.locator('#widget-title').filter({ hasText: 'Notes' }).waitFor();
    assert(await p.locator('#btn-widget-open').isVisible());
    assert.deepEqual(errors, []);
    console.log('PASS missing widget does not block the next bubble');
  } finally {
    await b.close();
    fs.rmSync(page, { force: true });
  }
  console.log('ALL PASS');
})().catch((e) => { console.error(e); process.exitCode = 1; });
