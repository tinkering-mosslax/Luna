// Settings → Appearance: System, Light or Dark, at once, and kept
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  const page = UI + '/__theme.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: 'light', deviceScaleFactor: 2 })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto('file://' + page);
  await p.waitForTimeout(800);
  const theme = () => p.evaluate(() => document.documentElement.dataset.theme);
  const text = () => p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--text').trim());
  const contrast = () => p.evaluate(() => {
    const root = getComputedStyle(document.documentElement);
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 1;
    const ctx = canvas.getContext('2d');
    const token = (name) => root.getPropertyValue(name).trim();
    const draw = (background, foreground) => {
      ctx.clearRect(0, 0, 1, 1);
      ctx.fillStyle = '#fff';
      ctx.fillRect(0, 0, 1, 1);
      ctx.fillStyle = token(background);
      ctx.fillRect(0, 0, 1, 1);
      if (foreground) {
        ctx.fillStyle = token(foreground);
        ctx.fillRect(0, 0, 1, 1);
      }
      return [...ctx.getImageData(0, 0, 1, 1).data].slice(0, 3);
    };
    const luminance = (rgb) => rgb.reduce((sum, byte, i) => {
      const s = byte / 255;
      return sum + [0.2126, 0.7152, 0.0722][i] * (s <= .04045 ? s / 12.92 : ((s + .055) / 1.055) ** 2.4);
    }, 0);
    const ratio = (bg, fg) => {
      const a = luminance(draw(bg)), b = luminance(draw(bg, fg));
      return (Math.max(a, b) + .05) / (Math.min(a, b) + .05);
    };
    return [ratio('--surface', '--muted'), ratio('--list-solid', '--danger'), ratio('--danger', '--danger-ink')];
  });
  check('as Windows is set to start with (light here)', (await theme()) === 'light' && (await text()) === '#1c1c21', [await theme(), await text()]);
  const lightContrast = await contrast();
  check('light: secondary text, red menu text and filled confirmation text reach 4.5:1', lightContrast.every((r) => r >= 4.5), lightContrast);
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
  await p.waitForTimeout(700);
  const chips = () => p.$$eval('#set-theme button', (l) => l.map((e) => (e.getAttribute('aria-checked') === 'true' ? '*' : '') + e.textContent));
  check('Settings: Appearance: System, Light, Dark', JSON.stringify(await chips()) === JSON.stringify(['*System', 'Light', 'Dark']), await chips());
  await p.click('#set-theme button[data-theme="dark"]');
  await p.waitForTimeout(300);
  const saved = await p.evaluate(() => (window.__calls || []).filter((c) => c[0] === 'save_settings').pop()[1].settings);
  check('Dark: at once, and kept', (await theme()) === 'dark' && (await text()) === '#f3f3f5' && saved.theme === 'dark' && JSON.stringify(await chips()) === JSON.stringify(['System', 'Light', '*Dark']), [await theme(), saved]);
  const darkContrast = await contrast();
  check('dark: secondary text, red menu text and filled confirmation text reach 4.5:1', darkContrast.every((r) => r >= 4.5), darkContrast);
  await p.screenshot({ path: OUT + '/theme-dark.png' });
  await p.click('#set-theme button[data-theme="system"]');
  await p.waitForTimeout(300);
  check('System: as Windows is set again', (await theme()) === 'light', await theme());
  await p.emulateMedia({ colorScheme: 'dark' });
  await p.waitForTimeout(200);
  check('...and follows it when Windows changes', (await theme()) === 'dark', await theme());
  await p.click('#set-theme button[data-theme="light"]');
  await p.waitForTimeout(300);
  check('Light, while Windows is dark', (await theme()) === 'light' && (await text()) === '#1c1c21', await theme());
  // the bar over a site's page
  const bar = await (await b.newContext({ colorScheme: 'light' })).newPage();
  await bar.addInitScript(() => { window.__LUNA_PAGE = { label: 'web-x', name: 'YouTube Music', theme: 'dark' }; window.__TAURI_INTERNALS__ = { invoke: async () => {} }; });
  await bar.goto('file://' + UI + '/widgetbar.html');
  check('the bar over a site: as chosen', (await bar.evaluate(() => document.documentElement.dataset.theme)) === 'dark', '');
  await bar.evaluate(() => window.__lunaTheme('light'));
  check('...and when it changes', (await bar.evaluate(() => document.documentElement.dataset.theme)) === 'light', '');
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
