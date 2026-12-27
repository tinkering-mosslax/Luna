// Inspect the popup document, not its native placement/focus across Windows apps. The host
// double does what widget_menu.rs does: place, then `enter`; one window for every opening.
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const out = path.join(__dirname, 'out');
fs.mkdirSync(out, { recursive: true });
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

(async () => {
  const browser = await chromium.launch();
  try {
    for (const scheme of ['light', 'dark']) {
      const page = await browser.newPage({ viewport: { width: 238, height: 124 }, colorScheme: scheme });
      await page.addInitScript(() => {
        window.picks = [];
        window.__TAURI__ = { core: { invoke: async (command, a) => { window.picks.push([command, a.action, a.token]); } } };
      });
      const errors = [];
      page.on('pageerror', e => errors.push(e.message));
      await page.goto(pathToFileURL(path.join(__dirname, '../../ui/widget-menu.html')).href);
      const menu = page.locator('#widget-actions'), items = menu.locator('[role=menuitem]');
      const picks = () => page.evaluate(() => window.picks.filter(p => p[1] !== 'ready').map(p => p.slice(1)));
      const clear = () => page.evaluate(() => { window.picks = []; });
      const enter = (token, more = {}) => page.evaluate(o => window.__lunaMenu.enter(o), { token, dark: scheme === 'dark', package: false, up: false, ...more });
      const settled = () => page.waitForFunction(() => !document.body.classList.contains('parked')
        && !document.querySelector('.widget-context:not([hidden])').getAnimations().some(a => a.playState === 'running'));
      const open = async (token, more) => { await enter(token, more); await settled(); };

      // Loaded but not opened: it says so, and draws nothing.
      assert.deepEqual(await page.evaluate(() => window.picks), [['choose_widget_menu', 'ready', 0]]);
      assert(await menu.isHidden());
      await enter(1);
      // Only the compositor's work: nothing that repaints or lays out each frame.
      const entrance = await menu.evaluate(e => {
        const [a] = e.getAnimations();
        return { ms: a.effect.getTiming().duration, moves: [...new Set(a.effect.getKeyframes().flatMap(k => Object.keys(k)))].filter(k => !/^(offset|easing|composite|computedOffset)$/.test(k)).sort() };
      });
      assert.deepEqual(entrance, { ms: 170, moves: ['opacity', 'transform'] });
      await settled();
      assert.deepEqual(await items.allTextContents(), ['Widget Settings', 'Archive', 'Delete…']);
      const look = await menu.evaluate(e => {
        const r = e.getBoundingClientRect();
        return [document.documentElement.dataset.theme, getComputedStyle(e).borderRadius, r.left, r.top, r.right, innerHeight - r.bottom];
      });
      assert.deepEqual(look.slice(0, 5), [scheme, '13px', 14, 6, 224], 'where widget_menu.rs expects it');
      assert(look[5] >= 18, 'room for its shadow');
      await page.evaluate(() => document.fonts.ready);
      await page.screenshot({ path: path.join(out, `widget-menu-${scheme}.png`), omitBackground: true });
      // Opened with the mouse: nothing is picked out until you hover or use the keyboard.
      const marked = () => items.evaluateAll(all => all.filter(e => {
        const s = getComputedStyle(e);
        return s.outlineStyle !== 'none' || s.backgroundColor !== 'rgba(0, 0, 0, 0)';
      }).map(e => e.dataset.action));
      assert.deepEqual(await marked(), []);
      assert.equal(await menu.evaluate(e => e === document.activeElement && getComputedStyle(e).outlineStyle), 'none');
      await items.nth(1).hover();
      assert.deepEqual(await marked(), ['archive']);
      await page.mouse.move(237, 123);
      await page.keyboard.press('ArrowDown');
      assert.deepEqual(await marked(), ['settings'], 'the keyboard still shows where it is');
      await page.keyboard.press('ArrowUp');
      assert.equal(await page.evaluate(() => document.activeElement.dataset.action), 'delete');
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('Enter');
      await page.keyboard.press('Enter');
      await page.waitForFunction(() => window.picks.some(p => p[1] === 'archive'));
      assert.deepEqual(await picks(), [['archive', 1]], 'once');
      assert(await menu.isHidden(), 'cleared before the window hides');

      // The same window again, for another widget: nothing of the last opening is left.
      await clear();
      await open(2, { package: true });
      assert.deepEqual(await marked(), []);
      await items.nth(2).click();
      const dialog = page.getByRole('dialog', { name: 'Delete Widget?' });
      await dialog.waitFor();
      assert.equal(await dialog.getByText(/Saved files stay/).count(), 1);
      await page.screenshot({ path: path.join(out, `widget-menu-delete-${scheme}.png`), omitBackground: true });
      await dialog.getByRole('button', { name: 'Keep' }).click();
      await items.nth(2).click();
      assert.deepEqual(await picks(), []);

      // Right-clicking another bubble: it lets go here, asks to be moved, comes in there.
      await page.evaluate(() => window.__lunaMenu.move(3));
      await page.waitForFunction(() => window.picks.some(p => p[1] === 'moved'));
      assert.deepEqual(await picks(), [['moved', 3]]);
      assert(await dialog.isHidden() && await menu.isHidden(), 'nothing drawn while the window moves');
      await open(3, { up: true });
      assert(await menu.isVisible() && await dialog.isHidden(), 'the menu, not the last question');
      assert.equal(await menu.evaluate(e => e.getBoundingClientRect().top), 18, 'over its bubble, the room is above');
      await clear();

      // An outside press, then a right-click elsewhere while it's still going: the new one wins.
      await page.evaluate(() => { void window.__lunaMenu.leave(3); });
      await page.waitForTimeout(40);
      await page.evaluate(() => { void window.__lunaMenu.move(4); });
      await page.waitForFunction(() => window.picks.some(p => p[1] === 'moved'));
      await open(4);
      await page.waitForTimeout(200);
      assert.deepEqual(await picks(), [['moved', 4]], 'the interrupted exit never closes the new menu');
      assert(await menu.isVisible());
      await page.evaluate(() => window.__lunaMenu.leave(3)); // a late word about an old one
      assert(await menu.isVisible());
      await clear();

      // Dismissing: nothing can be picked meanwhile, and it's clear before it says so.
      const going = await page.evaluate(() => {
        void window.__lunaMenu.leave(4);
        const [a] = document.querySelector('#widget-actions').getAnimations();
        return { ms: a?.effect.getTiming().duration, picks: window.picks.length };
      });
      assert.deepEqual(going, { ms: 120, picks: 0 });
      await page.keyboard.press('Enter');
      await page.waitForFunction(() => window.picks.length === 1);
      assert.deepEqual(await picks(), [['dismiss', 4]]);
      assert(await menu.isHidden());

      // Widget Settings starts opening at the click, and the menu fades meanwhile.
      await clear();
      await open(6);
      const opening = await page.evaluate(() => {
        document.querySelector('[data-action="settings"]').click();
        const [a] = document.querySelector('#widget-actions').getAnimations();
        return { asked: window.picks.map(p => p.slice(1)), ms: a?.effect.getTiming().duration };
      });
      assert.deepEqual(opening, { asked: [['settings', 6]], ms: 110 }, 'asked for before a single frame of the fade');
      await page.keyboard.press('Enter');
      await page.waitForFunction(() => window.picks.length === 2);
      assert.deepEqual(await picks(), [['settings', 6], ['gone', 6]]);
      assert(await menu.isHidden());
      // Right-clicked again before it had gone: the new menu keeps the window.
      await clear();
      await open(7);
      await page.evaluate(() => { document.querySelector('[data-action="settings"]').click(); void window.__lunaMenu.move(8); });
      await page.waitForFunction(() => window.picks.some(p => p[1] === 'moved'));
      await open(8);
      await page.waitForTimeout(200);
      assert.deepEqual(await picks(), [['settings', 7], ['moved', 8]]);
      assert(await menu.isVisible());

      await page.emulateMedia({ reducedMotion: 'reduce' });
      await clear();
      await open(5);
      assert.equal(await menu.evaluate(e => e.getAnimations().length), 0);
      await page.keyboard.press('Escape');
      await page.waitForFunction(() => window.picks.length === 1);
      assert.deepEqual(await picks(), [['dismiss', 5]]);
      assert.deepEqual(errors, []);
      await page.close();
      console.log(`PASS ${scheme}: one reused popup, moving between bubbles, keyboard, once-only actions and dismissal`);
    }
    console.log('ALL PASS');
  } finally { await browser.close(); }
})().catch(e => { console.error(e); process.exitCode = 1; });
