// Deleting in the Widget Library: the confirmed row fades where it is (its menu still
// open, no snap shut first), then the rows close the gap in one smooth motion. Nothing
// jumps at the end and no other row replays a glide when the list is redrawn.
const assert = require('node:assert/strict');
const fs = require('fs');
const path = require('path');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__library-delete.html';
  const handle = `(c, a) => {
    const st = window.__st || (window.__st = { maxShortcuts: 6, shortcuts: [
      { name: 'Alpha', target: 'https://a.example/' }, { name: 'Beta', target: 'https://b.example/' },
      { name: 'Gamma', target: 'https://c.example/' }, { name: 'Delta', target: 'https://d.example/' }],
      archivedShortcuts: [{ name: 'Old', target: 'https://o.example/' }], menuOrder: [] });
    if (c === 'get_settings') return { customAgents: [], extraProjects: [], ...st };
    if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
    if (c === 'list_kinds') return { kinds: [], keepIn: '', folder: '' };
    if (c === 'list_downloads') return [];
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>',
    `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  try {
    for (const scheme of ['dark', 'light']) {
      const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: scheme })).newPage();
      const errors = [];
      p.on('pageerror', (e) => errors.push(e.message));
      await p.goto('file://' + page);
      await p.locator('#input').waitFor();
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
      await p.locator('#bubble.live:not(.pop)').waitFor();
      await p.getByRole('button', { name: /^Widget Library/ }).click();
      const row = p.locator('#menu-row');
      await row.getByRole('button', { name: 'Actions for Beta' }).click();
      await row.getByRole('menuitem', { name: 'Delete…' }).click();
      await row.getByRole('menuitem', { name: 'Delete Widget' }).waitFor();
      // let the confirmation finish opening before measuring
      await p.waitForFunction(() => !document.querySelector('#menu-row .library-actions')?.getAnimations().length, null, { polling: 'raf' });
      // (and the bubble finish growing for it)
      await p.evaluate(() => new Promise((resolve) => {
        const heights = [];
        const look = () => {
          heights.push(document.getElementById('glass').getBoundingClientRect().height);
          const last = heights.slice(-8);
          if (last.length === 8 && Math.max(...last) - Math.min(...last) < 0.1) resolve(); else requestAnimationFrame(look);
        };
        look();
      }));
      // every frame until the list has been redrawn and settled
      const frames = p.evaluate(() => new Promise((resolve) => {
        const out = [];
        const sample = () => {
          const glass = document.getElementById('glass').getBoundingClientRect().height;
          const rows = Object.fromEntries([...document.querySelectorAll('#menu-row > li')].map((li) =>
            [li.querySelector('strong')?.textContent, { top: li.getBoundingClientRect().top, opacity: +getComputedStyle(li).opacity,
              moving: li.getAnimations().filter((m) => m.playState === 'running').length }]));
          out.push({ glass, rows, t: document.timeline.currentTime, wall: performance.now() });
          const settled = out.length > 20 && !rows.Beta && out.slice(-6).every((f) => Math.abs(f.glass - glass) < 0.5);
          if (settled || out.length > 240) resolve(out); else requestAnimationFrame(sample);
        };
        requestAnimationFrame(sample);
      }));
      await row.getByRole('menuitem', { name: 'Delete Widget' }).click();
      const seen = await frames;
      const gone = seen.findIndex((f) => !f.rows.Beta);
      assert(gone > 0, 'the row leaves the list');
      // Fades first: while it fades, its size (and the bubble's) holds.
      const fading = seen.slice(0, gone).filter((f) => f.rows.Beta.opacity > 0.05);
      assert(fading.length > 0 && fading.every((f) => Math.abs(f.glass - seen[0].glass) < 2),
        `the bubble holds its size while the row fades: ${fading.map((f) => Math.round(f.glass))}`);
      // Then one close in one direction: nothing grows back or bounces.
      for (let i = 1; i < seen.length; i++) {
        assert(seen[i].glass <= seen[i - 1].glass + 0.5, `glass ${Math.round(seen[i - 1].glass)} → ${Math.round(seen[i].glass)} at frame ${i}`);
        const [was, now] = [seen[i - 1].rows.Alpha.top, seen[i].rows.Alpha.top];
        assert(now >= was - 0.5, `Alpha ${was} → ${now} at frame ${i}`);
      }
      // and once the row has left (the list redrawn), nothing above or below moves again
      const final = seen.at(-1).rows;
      assert(seen.slice(gone).every((f) => Object.keys(final).every((k) => Math.abs(f.rows[k].top - final[k].top) < 1)),
        'no row moves after the deleted one leaves');
      // The rows below never move, and none replays a glide after the redraw.
      for (const name of ['Gamma', 'Delta', 'Old']) {
        assert(seen.every((f) => Math.abs(f.rows[name].top - seen[0].rows[name].top) < 0.5), `${name} stays put`);
      }
      assert(seen.slice(gone).every((f) => Object.values(f.rows).every((r) => !r.moving)), 'no glide replays after the redraw');
      assert.deepEqual(await row.locator('strong').allTextContents(), ['Alpha', 'Gamma', 'Delta', 'Old']);
      assert.deepEqual(errors, []);
      console.log('PASS', scheme, 'a deleted row fades, then the gap closes smoothly with no jump at the end');
      await p.close();
    }
    console.log('ALL PASS');
  } finally {
    fs.rmSync(page, { force: true });
    await b.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
