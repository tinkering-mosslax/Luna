// A summon with the chat open: the bubble fades where it is as Luna leaps, is laid out on
// her other side out of sight, and fades back in there. It is never seen crossing.
const assert = require('node:assert/strict');
const fs = require('fs');
const path = require('path');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__summon-move.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>',
    `<script>window.__MOCK={};window.__LUNA_ANCHOR={side:'below',tail:340,room:700};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  try {
    for (const reducedMotion of ['no-preference', 'reduce']) {
      const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, reducedMotion })).newPage();
      const errors = [];
      p.on('pageerror', (e) => errors.push(e.message));
      await p.goto('file://' + page);
      await p.locator('#bubble.live:not(.pop)').waitFor();
      await p.waitForTimeout(200);
      // every frame: the bubble's opacity and the side it's laid out on
      const frames = p.evaluate(() => new Promise((resolve) => {
        const out = [], bubble = document.getElementById('bubble');
        const t0 = performance.now();
        const look = (t) => {
          out.push([+getComputedStyle(bubble).opacity, document.getElementById('stage').dataset.side, Math.round(t - t0)]);
          if (t - t0 < 1400) requestAnimationFrame(look); else resolve(out);
        };
        requestAnimationFrame(look);
      }));
      await p.evaluate(() => window.__emit('bubble-summon', { phase: 'leave' }));
      await p.waitForTimeout(450); // she leaps
      await p.evaluate(() => window.__emit('bubble-summon', { phase: 'land', anchor: { side: 'above', tail: 300, room: 700 } }));
      const seen = await frames;
      const flip = seen.findIndex(([, side]) => side === 'above');
      assert(flip > 0, 'it ends on her new side');
      assert.equal(seen.at(-1)[1], 'above');
      assert.equal(seen.at(-1)[0], 1, 'and is shown again');
      if (reducedMotion === 'no-preference') {
        // out of sight when it changes side, and faded (not cut) on the way out and in
        assert(seen[flip][0] < 0.02 && seen[flip - 1][0] < 0.02, `side changed while visible: ${JSON.stringify(seen.slice(flip - 2, flip + 2))}`);
        assert(seen.slice(0, flip).some(([o]) => o > 0.05 && o < 0.95), 'fades out');
        assert(seen.slice(flip).some(([o]) => o > 0.05 && o < 0.95), 'fades in');
        assert(seen.slice(flip).every(([o], i, a) => i === 0 || o >= a[i - 1][0] - 0.01), 'fades in once, without flicker');
      }
      // a summon with nothing showing changes nothing
      assert.deepEqual(errors, []);
      console.log('PASS', reducedMotion, 'a summon moves the chat to her other side out of sight');
      await p.close();
    }
    console.log('ALL PASS');
  } finally {
    fs.rmSync(page, { force: true });
    await b.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
