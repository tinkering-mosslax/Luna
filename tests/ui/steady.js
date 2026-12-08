// The chat stays centred on Luna: whatever width you made it (odd or even), and in every
// frame while its width changes, its middle never steps sideways.
const assert = require('assert');
const fs = require('fs');
const path = require('path');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');

(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
  const page = path.join(UI, '__steady.html');
  try {
    for (const width of [340, 341, 347, 352, 399]) {
      const handle = `(c) => { if (c === 'get_settings') return { customAgents: [], extraProjects: [], chatWidth: ${width} }; }`;
      fs.writeFileSync(page, fs.readFileSync(path.join(UI, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
        `<script>window.__MOCK={items:[],handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
      for (const scale of [1, 1.25, 1.5]) {
        const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, deviceScaleFactor: scale })).newPage();
        const errors = [];
        p.on('pageerror', (e) => errors.push(e.message));
        await p.goto('file://' + page);
        await p.waitForTimeout(700);
        // Drag one side (both sides move together), sampling before, during and after.
        const grip = await p.$eval('.grip[data-edge="e"]', (e) => { const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
        const sample = () => p.evaluate(() => new Promise((done) => {
          const seen = [], t0 = performance.now();
          const frame = (t) => {
            const g = document.getElementById('glass').getBoundingClientRect();
            seen.push([g.left, g.width]);
            if (t - t0 < 500) requestAnimationFrame(frame); else done(seen);
          };
          requestAnimationFrame(frame);
        }));
        const seen = await sample();
        await p.mouse.move(...grip);
        await p.mouse.down();
        const dragging = sample();
        for (let i = 1; i <= 9; i++) await p.mouse.move(grip[0] + i * 3, grip[1]);
        await p.mouse.up();
        seen.push(...await dragging, ...await sample());
        for (const [left, w] of seen) {
          assert.strictEqual(left + w / 2, 340, `chat ${width} px @${scale}x: ${left} + ${w}/2 is off Luna's centre`);
        }
        assert(new Set(seen.map(([, w]) => w)).size > 1, 'the width did change while sampled');
        assert.deepStrictEqual(errors, []);
        await p.context().close();
      }
    }
    console.log('ALL PASS');
  } finally {
    await b.close();
    fs.rmSync(page, { force: true });
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
