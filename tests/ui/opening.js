// Opening the bubble is one smooth motion, every time: it lays out where Luna is now (never
// on her old side first), the same request twice at once pops it once, what Luna sends with
// the opening is used without waiting for anything, and a close says which showing it
// closes (so Luna can let go of one that a newer opening overtook).
const assert = require('assert');
const fs = require('fs');
const path = require('path');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
// LUNA_REPORT=1: say every check that fails and go on (to see what an older build gets wrong)
const report = !!process.env.LUNA_REPORT;
let failed = 0;
const check = (ok, what) => { if (ok) return; failed++; if (!report) throw new assert.AssertionError({ message: what }); console.log('FAIL', what); };

(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
  const page = path.join(UI, '__opening.html');
  const handle = `(cmd, a) => {
    if (cmd === 'widget_info') return new Promise((r) => setTimeout(() => r({ name: 'Notes', target: 'C:/Notes', widget: { kind: 'folder', path: 'C:/Notes' } }), 150));
    if (cmd === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], shortcuts: [] };
    return undefined;
  }`;
  fs.writeFileSync(page, fs.readFileSync(path.join(UI, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
    `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';window.__LUNA_PREWARM=true;window.__LUNA_SHOWING=0;${mock}</script><script src="chat.js"></script>`));
  try {
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 } })).newPage();
    const errors = [];
    p.on('pageerror', (e) => errors.push(e.message));
    await p.goto('file://' + page);
    await p.waitForFunction(() => window.__calls?.some((c) => c[0] === 'get_snapshot'));
    await p.waitForTimeout(400);
    const calls = (cmd) => p.evaluate((c) => window.__calls.filter((x) => x[0] === c), cmd);
    const live = () => p.waitForFunction(() => document.querySelector('#bubble').classList.contains('live'));
    const sink = async () => {
      const before = (await calls('tuck_away')).length;
      await p.evaluate(() => window.__emit('bubble-close', {}));
      await p.waitForFunction(n => window.__calls.filter(([c]) => c === 'tuck_away').length === n, before + 1);
    };

    // 1. shown on her side above, closed; opened again with Luna's bubble now below her: it is
    //    laid out below from its very first frame (no fade across, no jump)
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat', showing: 1, anchor: { side: 'above', tail: 340, room: 800 } }));
    await live();
    await sink();
    const tucked = await calls('tuck_away');
    check(JSON.stringify(tucked.at(-1)?.[1]) === '{"showing":1}', 'a close says which showing it closes');
    const frames = await p.evaluate(() => new Promise((resolve) => {
      const seen = [];
      const glass = document.querySelector('#glass');
      const deadline = performance.now() + 2500;
      let firstLive;
      const look = (now) => {
        const bubble = document.querySelector('#bubble');
        const live = bubble.classList.contains('live');
        if (live) firstLive ??= now;
        seen.push([document.querySelector('#stage').dataset.side, bubble.classList.contains('away'), live, glass.offsetHeight]);
        if (now < deadline && (firstLive == null || now - firstLive < 750)) requestAnimationFrame(look);
        else resolve(seen);
      };
      window.__emit('bubble-show', { mode: 'chat', showing: 2, anchor: { side: 'below', tail: 300, room: 800 } });
      requestAnimationFrame(look);
    }));
    check(frames.every(([side]) => side === 'below'), 'laid out on her new side from the first frame: ' + JSON.stringify(frames.slice(0, 8)));
    check(frames.every(([, away]) => !away), 'no crossing fade on opening');
    const first = frames.findIndex(([, , live]) => live);
    check(first >= 0, 'the reopened panel becomes visible');
    const visible = frames.slice(first);
    check(visible.every(([, , live]) => live), 'once visible, the entrance does not blink out');
    check(visible.every(([, , , h]) => h === visible[0][3]), 'the entrance does not change its resting height mid-flight');
    console.log('PASS reopened after Luna moved: one steady entrance on the correct side');

    // 2. Settings, with the settings sent along: nothing asked for before it pops
    await sink();
    const before = (await calls('get_settings')).length;
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings', showing: 3, ready: { settings: { maxShortcuts: 6, customAgents: [], extraProjects: [], shortcuts: [], theme: 'dark' } } }));
    await live();
    check((await calls('get_settings')).length === before, 'Settings opened from what Luna sent');
    console.log('PASS Settings opens from the settings sent with it (no wait)');

    // 3. a widget asked for twice at once (a double click): it is prepared and popped once
    await sink();
    const infoBefore = (await calls('widget_info')).length;
    const pops = await p.evaluate(() => new Promise((resolve) => {
      let n = 0, had = false;
      const bubble = document.querySelector('#bubble');
      const watch = new MutationObserver(() => { const has = bubble.classList.contains('pop'); if (has && !had) n++; had = has; });
      watch.observe(bubble, { attributes: true, attributeFilter: ['class'] });
      window.__emit('bubble-show', { mode: 'widget:0', showing: 4 });
      setTimeout(() => window.__emit('bubble-show', { mode: 'widget:0', showing: 4 }), 40);
      setTimeout(() => { watch.disconnect(); resolve(n); }, 900);
    }));
    check((await calls('widget_info')).length - infoBefore === 1, 'a widget asked for twice at once is prepared once');
    check(pops <= 1, `it popped ${pops} times`);
    console.log('PASS the same widget asked for twice at once opens once');

    // 4. a widget with its details sent along: no request before it pops
    await sink();
    const infoNow = (await calls('widget_info')).length;
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0', showing: 5, ready: { widget: { name: 'Notes', target: 'C:/Notes', widget: { kind: 'folder', path: 'C:/Notes' } } } }));
    await live();
    check((await calls('widget_info')).length === infoNow, 'a widget opened from what Luna sent');
    await p.locator('#widget-title').filter({ hasText: 'Notes' }).waitFor();
    console.log('PASS a widget opens from the details sent with it (no wait)');

    // 5. Back closes the latest showing by its number
    await p.keyboard.press('Escape');
    await p.waitForFunction(() => window.__calls.some((c) => c[0] === 'back_to_menu'));
    check(JSON.stringify((await calls('back_to_menu')).at(-1)?.[1]) === '{"showing":5}', 'Back says which showing it closes');
    console.log('PASS Back says which showing it closes');

    // A Website's Open button delays its handoff for the closing animation. Reopening
    // Chat before then should cancel that handoff, not tuck the new Chat away.
    const tucksBeforeWeb = (await calls('tuck_away')).length;
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0', showing: 6,
      ready: { widget: { name: "Website", target: "https://music.example.com/", label: "web-1", site: { host: "music.example.com", allowed: true }, widget: { kind: "kind", id: "music", url: "about:blank" } } } }));
    await live();
    await p.locator('#btn-widget-open').waitFor({ state: 'visible' });
    await p.evaluate(() => {
      document.querySelector('#btn-widget-open').click();
      window.__emit('bubble-show', { mode: 'chat', showing: 7, anchor: { side: 'above', tail: 340, room: 800 } });
    });
    await p.waitForTimeout(500);
    check((await calls('tuck_away')).length === tucksBeforeWeb && (await calls('widget_page')).length === 0,
      'reopening cancels a Website handoff still waiting to close');
    check(await p.locator('#stage').getAttribute('data-side') === 'above', 'reopening during a close uses the new side');

    // The native widget popup may take focus; it does not close the transcript by itself.
    // (precondition: the reopened Chat has finished opening; slow on a loaded machine)
    await p.locator('#bubble.live:not(.closing, .settle)').waitFor({ timeout: 10000 });
    await p.evaluate(() => {
      document.hasFocus = () => false;
      window.__emit('widget-popup-active', true);
      window.dispatchEvent(new Event('blur'));
    });
    await p.waitForTimeout(550);
    check(await p.locator('#bubble.live:not(.closing, .settle)').count() === 1 &&
      (await calls('tuck_away')).length === tucksBeforeWeb, 'widget popup focus does not close the active Chat');
    await p.evaluate(() => window.__emit('widget-popup-active', false));
    check(await p.locator('#stage').getAttribute('data-side') === 'above', 'a press inside Chat dismisses the popup without moving Chat');
    await p.evaluate(() => {
      window.__emit('widget-popup-active', true);
      // Native classification: this press is outside both the popup and the glass.
      window.__emit('widget-popup-active', false);
      window.__emit('bubble-close', { outside: true });
    });
    await p.waitForFunction(expected => window.__calls.filter(([verb]) => verb === 'tuck_away').length === expected, tucksBeforeWeb + 1);
    const tucksAfterOutside = await calls('tuck_away');
    check(tucksAfterOutside.length === tucksBeforeWeb + 1 && tucksAfterOutside.at(-1)[1].showing === 7,
      'one press outside both tucks the current Chat exactly once');
    assert.deepEqual(errors, [], JSON.stringify(errors));
    console.log(failed ? `${failed} FAILED` : 'ALL PASS');
    if (failed) process.exitCode = 1;
  } finally {
    await b.close();
    fs.rmSync(page, { force: true });
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
