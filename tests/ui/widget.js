// Luna's own widgets for what a bubble points at: a program offers Open and launches it,
// Esc goes back to Luna, and Chat afterwards shows only the chat. (A website widget's
// page, such as YouTube Music's, is a package of its own: see site-widget.js for how Luna
// hosts one, and the package's own checks for the player.)
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');

const handle = `(cmd, a) => {
  const now = Math.floor(Date.now() / 1000);
  const W = [
    { name: "Docs", widget: { kind: "link", url: "https://docs.example.com/" } },
    { name: "Notes", widget: { kind: "folder", path: "F:\\\\Notes" } },
    { name: "Figma", widget: { kind: "app", path: "C:\\\\Apps\\\\Figma.exe" } },
  ];
  if (cmd === "widget_info") return JSON.parse(JSON.stringify(W[a.index]));
  if (cmd === "widget_folder") return [
    { name: "Groceries.md", path: "F:\\\\Notes\\\\Groceries.md", dir: false, modified: now - 300 },
  ];
  return undefined;
}`;
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const html = fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<style>html{background:#7a8088!important}</style><script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='widget:2';${mock}</script><script src="chat.js"></script>`);
  fs.writeFileSync(UI + '/__wd.html', html);
  const results = [];
  const check = (name, ok, extra = '') => { results.push(ok); console.log((ok ? 'PASS ' : 'FAIL ') + name + (extra ? ' ' + extra : '')); };
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 520 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = []; p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + UI + '/__wd.html'); await p.waitForTimeout(900);
    const vis = () => p.evaluate(() => ({ widget: !document.getElementById('widget').hidden, chatHidden: getComputedStyle(document.getElementById('content')).visibility === 'hidden', title: document.getElementById('widget-title').textContent, body: document.getElementById('widget-body').innerText.replace(/\s+/g, ' ').trim() }));
    let v = await vis();
    await p.screenshot({ path: OUT + `/w-app-${scheme}.png` });
    check(`${scheme}: a widget opens on its own (no chat under it)`, v.widget && v.chatHidden && v.title === 'Figma', JSON.stringify(v));
    check(`${scheme}: a program widget offers Open`, /Figma\.exe/.test(v.body) && /Open/.test(v.body), v.body);
    check(`${scheme}: Luna has no music controls of her own, and no Account button for an ordinary widget`, await p.$('#btn-widget-volume') === null && await p.locator('#btn-widget-account').isHidden());
    await p.click('#w-open'); await p.waitForTimeout(100);
    check(`${scheme}: Open launches it`, await p.evaluate(() => window.__calls.some((c) => c[0] === 'widget_launch' && c[1].index === 2)));
    // back to the chat from Luna's menu: the widget doesn't show through
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' })); await p.waitForTimeout(700);
    v = await vis();
    check(`${scheme}: Chat afterwards shows the chat only`, !v.widget && !v.chatHidden, JSON.stringify(v));
    // Esc is Back
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:1' })); await p.waitForTimeout(700);
    await p.keyboard.press('Escape'); await p.waitForTimeout(1200);
    check(`${scheme}: Esc goes back to Luna`, await p.evaluate(() => window.__calls.some((c) => c[0] === 'back_to_menu')));
    check(`${scheme}: no errors`, errs.length === 0, errs.join(' | '));
    await p.close();
  }
  fs.unlinkSync(UI + '/__wd.html'); await b.close();
  console.log(results.every(Boolean) ? 'ALL PASS' : 'SOME FAILED');
})();
