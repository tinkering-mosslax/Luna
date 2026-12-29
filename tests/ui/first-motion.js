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
            if (e.target === bubble && e.animationName === 'bubble-in') window.__starts.push(document.visibilityState);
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
    // A busy renderer may deliver frames slowly. Visibility still gates the entrance,
    // but Luna starts on the first visible frame instead of waiting through several
    // supposedly "healthy" frames before responding to the click.
    const slowFrames = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'no-preference' });
    try {
      await slowFrames.addInitScript(() => {
        const native = window.requestAnimationFrame.bind(window);
        window.__visibleFrames = 0;
        // Follow just the callbacks requested by the visibility handler (and their
        // descendants). Give them slow frame timestamps without a wall-clock deadline.
        window.requestAnimationFrame = callback => !window.__visibilityChain ? native(callback) : native(now => {
          window.__visibilityChain = true;
          try { callback(now + 70 * ++window.__visibleFrames); }
          finally { window.__visibilityChain = false; }
        });
      });
      await slowFrames.goto(pathToFileURL(file).href);
      await slowFrames.waitForFunction(() => window.__warmed);
      await slowFrames.evaluate(() => window.__emit('bubble-show', { mode: 'chat', showing: 1 }));
      await slowFrames.locator('#bubble.instant').waitFor({ state: 'attached' });
      await slowFrames.evaluate(() => {
        window.__lunaVisibility = 'visible';
        window.__visibilityChain = true;
        try { document.dispatchEvent(new Event('visibilitychange')); }
        finally { window.__visibilityChain = false; }
      });
      await slowFrames.locator('#bubble.live').waitFor();
      assert.equal(await slowFrames.evaluate(() => window.__visibleFrames), 1, 'the entrance uses the first visible frame even under slow frame pacing');
    } finally { await slowFrames.close(); }

    // The entrance runs on the browser timeline. A blocked JS frame must not
    // put its animations into slow motion or require a new animation from JS.
    const stalled = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'no-preference' });
    try {
      await stalled.goto(pathToFileURL(file).href);
      await stalled.waitForFunction(() => window.__warmed);
      for (const showing of [1, 2]) {
        if (showing === 2) {
          await stalled.evaluate(() => window.__emit('bubble-close', {}));
          await stalled.waitForFunction(() => window.__calls.some(([cmd]) => cmd === 'tuck_away'));
          await stalled.evaluate(() => {
            window.__lunaVisibility = 'hidden';
            window.__emit('bubble-show', { mode: 'chat', showing: 2 });
          });
          await stalled.waitForSelector('#bubble.instant', { state: 'attached' });
          await stalled.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
          assert.equal(await stalled.locator('#bubble.live').count(), 0, 'reopen waits while the window is hidden');
        }
        const after = await stalled.evaluate(showing => new Promise(resolve => {
          const bubble = document.getElementById('bubble');
          const names = ['bubble-in', 'glass-in', 'fade-in', 'contents-in'];
          let animations;
          const watch = new MutationObserver(() => {
            if (!bubble.classList.contains('pop')) return;
            // Capture at creation. A late frame can already be past the short glass fade.
            animations = bubble.getAnimations({ subtree: true }).filter(a => names.includes(a.animationName));
            watch.disconnect();
          });
          watch.observe(bubble, { attributes: true, attributeFilter: ['class'] });
          window.__lunaVisibility = 'visible';
          document.dispatchEvent(new Event('visibilitychange'));
          if (showing === 1) window.__emit('bubble-show', { mode: 'chat', showing });
          const sample = () => {
            const entrance = animations?.find(a => a.animationName === 'bubble-in');
            if (!(entrance?.currentTime >= 50)) return requestAnimationFrame(sample);
            const before = entrance.currentTime;
            const states = animations.map(a => a.playState);
            const properties = [...new Set(animations.flatMap(a => a.effect.getKeyframes().flatMap(Object.keys)))];
            const until = performance.now() + 325;
            while (performance.now() < until) {}
            requestAnimationFrame(() => resolve({ states, properties, before, time: entrance.currentTime,
              finished: !bubble.classList.contains('pop'), duration: entrance.effect.getComputedTiming().endTime }));
          };
          requestAnimationFrame(sample);
        }), showing);
        assert.equal(after.states.length, 4, 'glass, contents, movement and fade are animated');
        assert(after.states.every(s => s !== 'paused'), 'no JS-driven paused animations');
        assert(after.properties.every(p => ['transform', 'opacity', 'offset', 'computedOffset', 'easing', 'composite'].includes(p)),
          'the entrance only animates compositor-friendly properties');
        assert(after.finished || after.time - after.before >= 290, JSON.stringify({ showing, ...after }));
        assert.equal(after.duration, 700, 'same nominal entrance duration on first open and reopen');
        await stalled.waitForFunction(() => document.querySelector('#bubble.live:not(.pop)'));
      }
    } finally { await stalled.close(); }
    // Panels animate even if an old host still sends the now-ignored instant-opening flag.
    // Fade the glass, not the whole panel, on ordinary openings and closings.
    const game = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'no-preference' });
    try {
      await game.goto(pathToFileURL(file).href);
      await game.waitForFunction(() => window.__warmed);
      await game.evaluate(() => {
        window.__lunaVisibility = 'visible';
        window.__starts = [];
        document.getElementById('bubble').addEventListener('animationstart', e => window.__starts.push([e.animationName, e.target.id]));
      });
      const tucked = () => game.evaluate(() => window.__calls.filter(([cmd]) => cmd === 'tuck_away').length);
      for (const [showing, atOnce] of [[1, true], [2, false]]) {
        await game.evaluate(([showing, atOnce]) => { window.__starts.length = 0; window.__emit('bubble-show', { mode: 'settings', showing, atOnce }); }, [showing, atOnce]);
        await game.locator('#bubble.live:not(.pop)').waitFor();
        const before = await tucked();
        await game.evaluate(() => window.__emit('bubble-close', null));
        await game.waitForFunction(n => window.__calls.filter(([cmd]) => cmd === 'tuck_away').length > n, before);
        const moved = await game.evaluate(() => window.__starts.filter(([n]) => ['bubble-in', 'glass-in', 'morph-out', 'glass-out', 'fade-in', 'fade-out'].includes(n)));
        assert.deepEqual(moved.sort(), [
          ['bubble-in', 'bubble'], ['fade-in', 'glass'], ['fade-out', 'glass'],
          ['glass-in', 'glass'], ['glass-out', 'glass'], ['morph-out', 'bubble'],
        ], `old instant flag: ${atOnce}`);
      }
    } finally { await game.close(); }
    const reduced = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    try {
      await reduced.goto(pathToFileURL(file).href);
      await reduced.waitForFunction(() => window.__warmed);
      await reduced.evaluate(() => {
        window.__starts = [];
        document.getElementById('bubble').addEventListener('animationstart', e => window.__starts.push(e.animationName));
        // Windows can still have focus elsewhere when the warmed window starts to show.
        Object.defineProperty(document, 'hasFocus', { value: () => false });
        window.dispatchEvent(new Event('blur'));
        window.__lunaVisibility = 'visible';
        window.__emit('bubble-show', { mode: 'chat', showing: 1 });
      });
      await reduced.locator('#bubble.live').waitFor({ timeout: 5000 });
      await reduced.waitForTimeout(250); // let the delayed focus check run
      assert.equal(await reduced.locator('#bubble.live').count(), 1, 'a blur before opening cannot tuck the first Chat');
      assert.deepEqual(await reduced.evaluate(() => window.__starts.filter(n => n === 'bubble-in')), []);
      await reduced.evaluate(() => window.dispatchEvent(new Event('blur')));
      await reduced.waitForFunction(() => window.__calls.some(([cmd]) => cmd === 'tuck_away'));
      assert.equal(await reduced.locator('#bubble.live, #bubble.closing, #bubble.pop').count(), 0,
        'losing focus after Chat opens still tucks it away with Reduced Motion');
    } finally { await reduced.close(); }
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(file, { force: true });
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
