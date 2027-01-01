// The widget host only checks a visible kept file, with one check in flight.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__widget-file-poll.html');
const boot = `window.__LUNA_MODE = 'widget:0';
const mode = new URL(location.href).searchParams.get('mode');
window.__MOCK = { handle(cmd) {
  if (cmd === 'widget_info') return { name: 'Example', target: 'example', kindVersion: 1,
    keepsFile: mode !== 'no-file', private: mode === 'private', preload: mode !== 'file',
    widget: { kind: 'kind', id: 'example', url: 'http://luna-kind.localhost/example/' } };
  if (cmd === 'accounts_widget') return { accounts: [{ id: 'fake', may: ['mail.see'] }] };
  if (cmd === 'widget_stamp') return new Promise(resolve => { window.finishStamp = resolve; });
  if (cmd === 'widget_read') return { stamp: 1, text: 'New content' };
} };`;
(async () => {
  const browser = await chromium.launch();
  try {
    const html = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    fs.writeFileSync(fixture, html.replace('<script src="chat.js"></script>',
      `<script>${boot}\n${mock}</script><script src="chat.js"></script>`));
    for (const mode of ['file', 'no-file', 'private']) {
      const p = await browser.newPage({ reducedMotion: 'reduce' });
      const errors = [];
      p.on('pageerror', e => errors.push(e.message));
      await p.route('http://luna-kind.localhost/**', route => route.fulfill({ contentType: 'text/html',
        body: `<output></output><script>onmessage = e => { if (e.data.op === 'changed') document.querySelector('output').textContent = e.data.text; };</script>` }));
      await p.goto(`${pathToFileURL(fixture).href}?mode=${mode}`);
      await p.locator('.kind-frame').waitFor({ state: 'attached', timeout: 3500 });
      const count = (cmd) => p.evaluate(cmd => window.__calls.filter(([c]) => c === cmd).length, cmd);
      if (mode === 'file') {
        await p.waitForFunction(() => window.finishStamp);
        await p.waitForTimeout(1150);
        assert.equal(await count('widget_stamp'), 1, 'slow file check must not overlap');
        await p.evaluate(() => window.finishStamp(1));
        await p.frameLocator('.kind-frame').getByText('New content').waitFor();
        assert.equal(await count('widget_read'), 1);
      } else {
        await p.waitForTimeout(1350);
        assert.equal(await count('widget_stamp'), 0, `${mode} must not poll a file`);
        assert.equal(await count('widget_read'), 0, `${mode} must not read a file ahead of time`);
      }
      assert.deepEqual(errors, []);
      await p.close();
    }
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(fixture, { force: true });
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
