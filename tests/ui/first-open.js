// Keep project discovery deliberately pending to isolate the first-open critical path.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const file = path.join(ui, '__first-open.html');
const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
const setup = `window.__LUNA_PREWARM = true;
  window.__MOCK = {items:[{id:1,role:'assistant',text:'Saved reply',meta:{}}], handle(cmd){
    if(cmd==='get_projects') return new Promise(resolve => {
      window.__finishProjects=()=>resolve({projects:[{name:'Saved project',path:'F:/Tinkering/Mosslax'}]});
    });
    if(cmd==='widget_info') throw new Error('the prepared widget must not make a round trip');
  }};`;

(async () => {
  const browser = await chromium.launch();
  try {
    fs.writeFileSync(file, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
      `<script>${setup}${mock};const emit = window.__TAURI__.event.emit;
      window.__TAURI__.event.emit=(e,...args)=>{if(e==='bubble-ready')window.__warmed=true;return emit(e,...args);};</script><script src="chat.js"></script>`));
    for (const mode of ['settings', 'widget:0']) {
      const p = await browser.newPage({ viewport: { width: 680, height: 900 } });
      const errors = [];
      p.on('pageerror', e => errors.push(e.message));
      await p.goto(pathToFileURL(file).href);
      await p.waitForFunction(() => typeof window.__finishProjects === 'function');
      await p.waitForFunction(() => window.__warmed, null, { timeout: 2500 });
      await p.waitForFunction(() => window.__calls.some(([cmd]) => cmd === 'get_worktrees'), null, { timeout: 2500 });
      assert.equal(await p.locator('#bubble.live').count(), 0, 'warming does not show Chat');
      await p.evaluate(mode => window.__emit('bubble-show', { mode, showing: 1,
        ready: { settings: { maxShortcuts: 6, shortcuts: [], customAgents: [] },
          widget: { name: 'Notes', widget: { kind: 'folder', path: 'C:/Notes' } } } }), mode);
      await p.locator(mode === 'settings' ? '#bubble.live #settings' : '#bubble.live #widget').waitFor({ state: 'visible', timeout: 2500 });
      assert.equal(await p.evaluate(() => window.__calls.some(([cmd]) => cmd === 'mark_read')), false);
      // Old Chat work cannot interrupt a newly chosen non-Chat panel.
      await p.evaluate(() => { window.__emit('bubble-show', { mode: 'chat', showing: 2 }); });
      await p.evaluate(mode => window.__emit('bubble-show', { mode, showing: 3,
        ready: { settings: { maxShortcuts: 6, shortcuts: [], customAgents: [] },
          widget: { name: 'Notes', widget: { kind: 'folder', path: 'C:/Notes' } } } }), mode);
      await p.evaluate(() => window.__finishProjects());
      await p.waitForFunction(() => window.__calls.some(([cmd]) => cmd === 'list_conversations'));
      assert.equal(await p.locator('#bubble.live.solo').count(), 1, 'the latest panel still wins');
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat', showing: 4 }));
      await p.getByText('Saved reply', { exact: true }).waitFor({ state: 'visible' });
      assert.equal(await p.evaluate(() => window.__calls.filter(([cmd]) => cmd === 'get_worktrees').length), 1);
      assert.deepEqual(errors, []);
      await p.close();
    }
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(file, { force: true });
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
