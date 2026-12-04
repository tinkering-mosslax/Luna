// The native update notice asks the page to open Settings at Version.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
const file = path.join(UI, '__update-test.html');
const release = { version: '0.1.1', url: 'https://example.test/luna-release' };

(async () => {
  const browser = await chromium.launch();
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    fs.writeFileSync(file, fs.readFileSync(path.join(UI, 'chat.html'), 'utf8').replace(
      '<script src="chat.js"></script>', `<script>
      window.__MOCK = { newer: ${JSON.stringify(release)} };
      window.__LUNA_ANCHOR = { side: 'above', tail: 300, room: 396 };
      window.__LUNA_MODE = location.search === '?cold' ? 'settings:update' : 'chat';
      window.__LUNA_PREWARM = location.search === '?warm';
      ${mock}
      const invoke = window.__TAURI__.core.invoke;
      window.__TAURI__.core.invoke = async (cmd, args) => {
        if (cmd === 'update_info' && window.__holdVersion) {
          await new Promise((resolve) => { window.__releaseVersion = resolve; });
        }
        return invoke(cmd, args);
      };
      window.__TAURI__.event.emit = async (event) => { if (event === 'bubble-ready') window.__warmed = true; };
      </script><script src="chat.js"></script>`));
    const p = await browser.newPage({ viewport: { width: 600, height: 460 }, reducedMotion: 'reduce' });
    const fromNotice = () => p.evaluate(() => window.__emit('bubble-show', { mode: 'settings:update' }));
    async function checkVersion() {
      await p.waitForFunction(() => {
        const body = document.querySelector('#settings .sheet-body');
        const button = document.querySelector('#btn-update');
        const { top, bottom } = button.getBoundingClientRect();
        const viewport = body.getBoundingClientRect();
        return !document.querySelector('#settings').hidden && !button.hidden &&
          body.scrollTop > 0 && top >= viewport.top && bottom <= viewport.bottom + 1;
      });
      assert.equal(await p.locator('#btn-update').innerText(), 'Get version 0.1.1');
      assert.equal(await p.evaluate(() => window.__calls.some(([name]) => name === 'open_link')), false);
    }
    await p.goto('file://' + file + '?cold');
    await checkVersion();
    console.log('PASS cold update request opens Version without launching a browser');

    await p.goto('file://' + file + '?warm');
    await p.waitForFunction(() => window.__warmed);
    await fromNotice();
    await checkVersion();
    console.log('PASS prewarmed update request opens Version');

    await p.goto('file://' + file);
    await p.locator('#bubble.live #input').waitFor();
    await fromNotice();
    await checkVersion();
    console.log('PASS update request from Chat opens Version');

    await p.locator('#settings .sheet-body').evaluate((body) => { body.scrollTop = 0; });
    await fromNotice();
    await checkVersion();
    await p.locator('#btn-update').click();
    assert.deepEqual(await p.evaluate(() => window.__calls.find(([name]) => name === 'open_link')), ['open_link', { url: release.url }]);
    console.log('PASS update request scrolls existing Settings; only the download button opens the release');
    await p.goto('file://' + file);
    await p.locator('#bubble.live #input').waitFor();
    await p.evaluate(() => { window.__holdVersion = true; });
    // Do not await the listener: its version request deliberately has not resolved.
    await p.evaluate(() => { window.__emit('bubble-show', { mode: 'settings:update' }); });
    await p.waitForFunction(() => typeof window.__releaseVersion === 'function');
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
    await p.locator('#bubble.live #input').waitFor();
    await p.evaluate(() => {
      window.__releaseVersion();
      return new Promise((resolve) => setTimeout(resolve, 0)); // drain the completed request's microtasks
    });
    assert.equal(await p.locator('#settings').evaluate((e) => e.hidden), true);
    assert.equal(await p.locator('#bubble.live #input').isVisible(), true);
    console.log('PASS a delayed update request cannot replace a newer Chat');
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(file, { force: true });
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
