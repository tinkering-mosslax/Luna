// The hidden worker only mounts host-approved pages and only forwards their own jobs.
// Rust tests cover the native permission decisions; this is a Chromium bridge test.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');

(async () => {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    const issues = [];
    page.on('pageerror', e => issues.push(e.message));
    await page.setContent('<!doctype html><title>Background worker test</title>');
    await page.evaluate(() => {
      const worker = `<!doctype html><script>
        addEventListener('message', (e) => {
          if (e.source !== parent || e.data?.op !== 'background-tick') return;
          parent.postMessage({luna: 1, id: 1, op: 'write', kind: 'other', target: 'other', data: 'Refreshed'}, '*');
          parent.postMessage({luna: 1, id: 2, op: 'openLink', data: 'https://example.com'}, '*');
        });
      </script>`;
      window.job = { kind: 'commute', target: 'C:/Commute.json', url: 'data:text/html,' + encodeURIComponent(worker) };
      window.calls = [];
      window.__TAURI__ = {
        core: { invoke(name, args) { window.calls.push({name, args}); return Promise.resolve(name === 'background_jobs' ? [] : null); } },
        event: { listen(name, fn) { window.emitTick = jobs => fn({payload: jobs}); return Promise.resolve(() => {}); } },
      };
    });
    await page.addScriptTag({ content: fs.readFileSync(path.join(__dirname, '../../ui/worker.js'), 'utf8') });
    assert.equal(await page.locator('iframe').count(), 0, 'nothing approved at startup');
    // The panel itself cannot pose as a worker frame.
    await page.evaluate(() => window.postMessage({luna: 1, op: 'write', data: 'Untrusted'}, '*'));
    await page.evaluate(() => window.emitTick([window.job]));
    const frame = page.locator('iframe');
    await frame.contentFrame().locator('script').waitFor({ state: 'attached' });
    assert.equal(await frame.getAttribute('sandbox'), 'allow-scripts');
    await page.evaluate(() => window.emitTick([window.job]));
    await page.waitForFunction(() => window.calls.length === 2);
    assert.deepEqual(await page.evaluate(() => window.calls), [
      {name: 'background_jobs', args: undefined},
      {name: 'widget_write', args: {kind: 'commute', target: 'C:/Commute.json', text: 'Refreshed'}},
    ]);
    await page.evaluate(() => window.emitTick([]));
    await frame.waitFor({ state: 'detached' });
    assert.deepEqual(issues, []);
    console.log('PASS background worker waits for approval, scopes messages to its job, and detaches on revocation');
    console.log('ALL PASS');
  } finally { await browser.close(); }
})().catch(e => { console.error(e); process.exitCode = 1; });
