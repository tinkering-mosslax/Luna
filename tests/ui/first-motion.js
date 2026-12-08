// Model the renderer being ready before the native window is visible. No Win32 calls.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const file = path.join(ui, '__first-motion.html');
const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
const setup = `window.__LUNA_PREWARM=true; window.__MOCK={};
  window.__lunaVisibility='hidden';
  Object.defineProperty(document,'visibilityState',{get:()=>window.__lunaVisibility});`;

(async () => {
  const browser = await chromium.launch();
  try {
    fs.writeFileSync(file, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
      `<script>${setup}${mock};const emit = window.__TAURI__.event.emit;
      window.__TAURI__.event.emit=(e,...args)=>{if(e==='bubble-ready')window.__warmed=true;return emit(e,...args);};</script><script src="chat.js"></script>`));
    // Exercise several fresh windows, each with a first request and a repeated one.
    for (const mode of ['chat', 'settings', 'widget:0', 'settings', 'chat', 'widget:0']) {
      const p = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'no-preference' });
      try {
        await p.goto(pathToFileURL(file).href);
        await p.waitForFunction(() => window.__warmed);
        await p.evaluate(mode => {
          window.__starts = [];
          const bubble = document.getElementById('bubble');
          bubble.addEventListener('animationstart', e => {
            if (e.target === bubble && e.animationName === 'morph-in') window.__starts.push(document.visibilityState);
          });
          const ready = { settings: { maxShortcuts: 6, shortcuts: [], customAgents: [] },
            widget: { name: 'Notes', widget: { kind: 'folder', path: 'C:/Notes' } } };
          window.__emit('bubble-show', { mode, ready, showing: 1 });
          window.__emit('bubble-show', { mode, ready, showing: 1 });
        }, mode);
        await p.waitForFunction(() => document.querySelector('#bubble.instant, #bubble.live'));
        // Give animationstart a frame to fire if the panel started its motion prematurely.
        await p.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
        assert.equal(await p.locator('#bubble.live').count(), 0, `${mode}: no reveal while the window is hidden`);
        assert.deepEqual(await p.evaluate(() => window.__starts), [], `${mode}: no hidden entrance`);
        await p.evaluate(() => {
          window.__lunaVisibility = 'visible';
          document.dispatchEvent(new Event('visibilitychange'));
        });
        await p.waitForFunction(() => window.__starts.length > 0);
        await p.waitForFunction(() => !document.querySelector('#bubble').classList.contains('pop'));
        assert.deepEqual(await p.evaluate(() => window.__starts), ['visible'], `${mode}: one visible entrance`);
      } finally { await p.close(); }
    }
    const reduced = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    try {
      await reduced.goto(pathToFileURL(file).href);
      await reduced.waitForFunction(() => window.__warmed);
      await reduced.evaluate(() => {
        window.__starts = [];
        document.getElementById('bubble').addEventListener('animationstart', e => window.__starts.push(e.animationName));
        window.__lunaVisibility = 'visible';
        window.__emit('bubble-show', { mode: 'chat', showing: 1 });
      });
      await reduced.locator('#bubble.live').waitFor();
      assert.deepEqual(await reduced.evaluate(() => window.__starts.filter(n => n === 'morph-in')), []);
      await reduced.evaluate(() => window.__emit('bubble-close', {}));
      await reduced.waitForFunction(() => window.__calls.some(([cmd]) => cmd === 'tuck_away'));
      assert.equal(await reduced.locator('#bubble.closing, #bubble.pop').count(), 0);
    } finally { await reduced.close(); }
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(file, { force: true });
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
