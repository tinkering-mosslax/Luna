// The To-do list says "Due" itself: from its list while open, from its background page while
// closed. Needs LUNA_TEST_KINDS (a folder holding todo/), version 16 or later.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');
const TODO = path.join(process.env.LUNA_TEST_KINDS || '', 'todo');

(async () => {
  if (!fs.existsSync(path.join(TODO, 'due.js'))) { console.log('SKIP this To-do list leaves "Due" to Luna'); return console.log('ALL PASS'); }
  const browser = await chromium.launch();
  try {
    for (const file of ['view.html', 'worker.html']) {
      const ctx = await browser.newContext({ viewport: { width: 340, height: 480 }, reducedMotion: 'reduce' });
      await ctx.clock.install({ time: new Date(2026, 11, 1, 14, 30) }); // a Tuesday
      await ctx.route('http://todo.test/**', (r) => {
        const name = new URL(r.request().url()).pathname.slice(1);
        const type = name.endsWith('.js') ? 'text/javascript' : 'text/html';
        return fs.existsSync(path.join(TODO, name)) ? r.fulfill({ contentType: type, body: fs.readFileSync(path.join(TODO, name)) }) : r.fulfill({ status: 404, body: '' });
      });
      const p = await ctx.newPage();
      const errors = [];
      p.on('pageerror', (e) => errors.push(e.message));
      await p.addInitScript(() => {
        window.text = '- [ ] Renew passport (by 2026-12-01 14:00)\n- [ ] Later (by 2026-12-01 18:00)\n';
        window.over = null; // what's over Luna's head
        window.luna = { read: async () => window.text, write: async (t) => { window.text = t; }, changed: (f) => { window.changed = f; }, background: (f) => { window.tick = f; },
          say() {}, hop() {}, menu() {}, poof: async (el) => el.remove(),
          bubble: { set: async (m) => { window.over = m; }, clear: async (id) => { if (window.over?.id === id) window.over = null; } } };
      });
      await p.goto('http://todo.test/' + file);
      await p.waitForFunction(() => window.over);
      assert.deepEqual(await p.evaluate(() => window.over), { id: 'due', text: 'Due', detail: 'Renew passport was due at 2pm', stayOnHover: true, clear: 'widget' });
      const first = (text, at) => p.evaluate(([t, a]) => Due.first(t, new Date(...a)), [text, at || [2026, 11, 1, 14, 30]]);
      assert.equal(await first('- [ ] Tea (by 14:40)\n'), 'Tea, due at 2:40pm', 'ten minutes before');
      assert.equal(await first('- [ ] Tea (by 14:41)\n'), '', 'and not sooner');
      assert.equal(await first('- [x] Tea (by 14:00)\n- [ ] No time\n'), '');
      assert.equal(await first('- [ ] Invoice (by 2026-12-01)\n'), '', 'a whole day is over first');
      assert.equal(await first('- [ ] Invoice (by 2026-11-30)\n- [ ] Tea (by 14:00)\n'), 'Invoice was due Mon 30 Nov', 'the longest due');
      assert.equal(await first('- [ ] Standup (every weekday) (by 09:00)\n', [2026, 11, 5, 10, 0]), '', 'not at the weekend');
      assert.equal((await first('- [ ] ' + 'x'.repeat(300) + ' (by 14:00)\n')).length, 120);
      if (file === 'view.html') {
        await p.locator('#open .check').first().click();
        await p.waitForFunction(() => window.over === null, null, { timeout: 5000 });
        await p.evaluate(() => window.changed('- [ ] From an agent (by 14:00)\n'));
        assert.equal(await p.evaluate(() => window.over?.detail), 'From an agent was due at 2pm');
      } else {
        for (const [text, over] of [['- [x] Renew passport (by 2026-12-01 14:00)\n', null], ['- [ ] Renew passport (by 2026-12-01 14:00)\n', 'Due'],
          ['- [ ] Renew passport (by 2026-12-09 14:00)\n', null], ['- [ ] Tea (by 14:35)\n', 'Due'], ['', null]]) {
          await p.evaluate(async (t) => { window.text = t; await window.tick(); }, text);
          assert.equal(await p.evaluate(() => window.over?.text ?? null), over, text);
        }
      }
      assert.deepEqual(errors, []);
      await ctx.close();
      console.log('PASS', file, 'says what is due until it is ticked, gone or later');
    }
    console.log('ALL PASS');
  } finally { await browser.close(); }
})().catch((e) => { console.error(e); process.exitCode = 1; });
