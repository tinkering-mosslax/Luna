const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');

const handle = `(cmd, a) => {
  const now = Math.floor(Date.now() / 1000);
  const W = [
    { name: "YouTube Music", widget: { kind: "web", url: "https://music.youtube.com/" }, label: "web-1", state: null },
    { name: "Notes", widget: { kind: "folder", path: "F:\\\\Notes" } },
    { name: "Figma", widget: { kind: "app", path: "C:\\\\Apps\\\\Figma.exe" } },
  ];
  if (cmd === "widget_info") return JSON.parse(JSON.stringify(W[a.index]));
  if (cmd === "widget_folder") return [
    { name: "Groceries.md", path: "F:\\\\Notes\\\\Groceries.md", dir: false, modified: now - 300 },
    { name: "Ideas", path: "F:\\\\Notes\\\\Ideas", dir: true, modified: now - 7200 },
    { name: "Trip plan for the long weekend in the mountains.docx", path: "F:\\\\Notes\\\\Trip.docx", dir: false, modified: now - 86400 * 3 },
  ];
  return undefined;
}`;
const STATE = { title: 'YouTube Music', site: 'music.youtube.com', media: { title: 'Midnight City', artist: 'M83', album: "Hurry Up, We're Dreaming", art: 'https://i.ytimg.com/vi/rFZHOHl-L8A/hqdefault.jpg', playing: true, t: 42, dur: 243, volume: 0.6, canPrev: true, canNext: true } };
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const html = fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<style>html{background:#7a8088!important}</style><script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='widget:0';${mock}</script><script src="chat.js"></script>`);
  fs.writeFileSync(UI + '/__wd.html', html);
  const results = [];
  const check = (name, ok, extra = '') => { results.push(ok); console.log((ok ? 'PASS ' : 'FAIL ') + name + (extra ? ' ' + extra : '')); };
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 520 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = []; p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + UI + '/__wd.html'); await p.waitForTimeout(900);
    const vis = () => p.evaluate(() => ({ widget: !document.getElementById('widget').hidden, chatHidden: getComputedStyle(document.getElementById('content')).visibility === 'hidden', title: document.getElementById('widget-title').textContent, body: document.getElementById('widget-body').innerText.replace(/\s+/g, ' ').trim(), h: document.getElementById('glass').getBoundingClientRect().height }));
    let v = await vis();
    if (scheme === 'dark') {
      check('a site widget opens on its own (no chat under it)', v.widget && v.chatHidden && v.title === 'YouTube Music', JSON.stringify(v));
      check('before the page reports: a quiet "Starting"', /Starting/.test(v.body));
      check('it asks the page for its state', await p.evaluate(() => window.__calls.some((c) => c[0] === 'widget_act' && c[1].action === 'report')));
      await p.screenshot({ path: OUT + '/w-starting.png' });
      await p.evaluate((st) => window.__emit('widget-state', { label: 'web-1', state: { ...st, media: null } }), STATE);
      await p.waitForTimeout(500);
      v = await vis();
      check('nothing playing: says so, offers search', /Nothing playing/.test(v.body) && await p.$('#w-q') !== null, v.body);
      await p.screenshot({ path: OUT + '/w-idle.png' });
    }
    await p.evaluate((st) => window.__emit('widget-state', { label: 'web-1', state: st }), STATE);
    await p.waitForTimeout(700);
    v = await vis();
    await p.waitForTimeout(900);
    await p.screenshot({ path: OUT + `/w-player-${scheme}.png` });
    if (scheme === 'dark') {
      const deck = await p.evaluate(() => ({ spin: getComputedStyle(document.querySelector('.record')).transform, arm: getComputedStyle(document.querySelector('.arm')).transform }));
      check('playing: the record turns and the arm is on it', deck.spin !== 'none' && deck.arm !== 'none' && deck.arm !== 'matrix(1, 0, 0, 1, 0, 0)', JSON.stringify(deck));
    }
    if (scheme === 'dark') {
      check('playing: title, artist and album show', /Midnight City/.test(v.body) && /M83 · Hurry Up/.test(v.body), v.body);
      const fit = await p.evaluate(() => { const b = document.getElementById('widget-body'); return { sh: b.scrollHeight, ch: b.clientHeight }; });
      check('the bubble fits the whole player, nothing cut off', fit.sh <= fit.ch + 1 && v.h > 200 && v.h < 440, 'h=' + v.h + ' ' + JSON.stringify(fit));
      check('...and its edges are there to size it', await p.$eval('.grip[data-edge="n"]', (e) => getComputedStyle(e).display !== 'none'), '');
      const t1 = await p.textContent('#w-at'); await p.waitForTimeout(1300); const t2 = await p.textContent('#w-at');
      check('the time runs on smoothly while playing', t1 !== t2, t1 + ' -> ' + t2);
      check('the length shows', (await p.textContent('#w-dur')) === '4:03');
      await p.click('#w-play'); await p.waitForTimeout(100);
      const calls = () => p.evaluate(() => window.__calls.filter((c) => c[0] === 'widget_act' && c[1].action !== 'report').map((c) => [c[1].action, c[1].value]));
      check('pause answers at once', (await p.getAttribute('#w-play', 'aria-label')) === 'Play' && JSON.stringify(await calls()).includes('pause'));
      check('paused: the record winds down (the arm lifts)', await p.evaluate(() => !document.querySelector('.deck').classList.contains('playing')));
      await p.click('#w-next'); await p.click('#w-prev');
      await p.click('#btn-widget-volume'); await p.waitForTimeout(300);
      await p.$eval('#w-seek', (r) => { r.value = 120; r.dispatchEvent(new Event('input')); r.dispatchEvent(new Event('change')); });
      await p.$eval('#w-vol', (r) => { r.value = 0.3; r.dispatchEvent(new Event('input')); r.dispatchEvent(new Event('change')); });
      const c = JSON.stringify(await calls());
      check('next, previous, seek and volume reach the page', c.includes('"next"') && c.includes('"prev"') && c.includes('["seek",120]') && c.includes('["volume",0.3]'), c);
      // a site without track skipping
      await p.evaluate((st) => window.__emit('widget-state', { label: 'web-1', state: { ...st, media: { ...st.media, canNext: false, canPrev: false, dur: 0 } } }), STATE);
      await p.waitForTimeout(200);
      await p.screenshot({ path: OUT + '/w-volume.png' });
      check('no next/previous on a site without them; "Live" with no length', await p.$eval('#w-next', (b) => b.disabled) && (await p.textContent('#w-dur')) === 'Live');
      // choosing music: the site's own search, then its results inside Luna
      await p.fill('#w-q', 'daft punk'); await p.press('#w-q', 'Enter'); await p.waitForTimeout(800);
      const sc = await p.evaluate(() => window.__calls.filter((c) => ['widget_act', 'tuck_away', 'widget_page'].includes(c[0]) && (c[0] !== 'widget_act' || c[1].action === 'search')).map((c) => c[0] + (c[1] && c[1].text ? ':' + c[1].text : '')));
      check('search asks the site and stays in the widget (no page opens)', JSON.stringify(sc) === '["widget_act:daft punk"]', JSON.stringify(sc));
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' })); await p.waitForTimeout(700);
      await p.evaluate(() => { window.__calls.length = 0; });
      // Open: tucks away, then shows the page
      await p.click('#btn-widget-open'); await p.waitForTimeout(600);
      const open = await p.evaluate(() => window.__calls.map((c) => c[0]).filter((c) => ['tuck_away', 'widget_page'].includes(c)));
      const spin = await p.evaluate(() => getComputedStyle(document.querySelector('.record')).animationPlayState);
      check('Open tucks the widget away, then shows the page', JSON.stringify(open) === '["tuck_away","widget_page"]', JSON.stringify(open));
      // back to the chat from Luna's menu: the widget doesn't show through
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' })); await p.waitForTimeout(700);
      v = await vis();
      check('Chat afterwards shows the chat only', !v.widget && !v.chatHidden, JSON.stringify(v));
      // app widget
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:2' })); await p.waitForTimeout(700);
      v = await vis();
      await p.screenshot({ path: OUT + '/w-app.png' });
      check('a program widget offers Open', /Figma\.exe/.test(v.body) && /Open/.test(v.body), v.body);
      await p.click('#w-open'); await p.waitForTimeout(100);
      check('Open launches it', await p.evaluate(() => window.__calls.some((c) => c[0] === 'widget_launch' && c[1].index === 2)));
      // Esc is Back
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:1' })); await p.waitForTimeout(700);
      await p.keyboard.press('Escape'); await p.waitForTimeout(1200);
      check('Esc goes back to Luna', await p.evaluate(() => window.__calls.some((c) => c[0] === 'back_to_menu')));
      check('no errors', errs.length === 0, errs.join(' | '));
    }
  }
  fs.unlinkSync(UI + '/__wd.html'); await b.close();
  console.log(results.every(Boolean) ? 'ALL PASS' : 'SOME FAILED');
})();
