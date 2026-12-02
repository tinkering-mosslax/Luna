// A site's player: a title on two lines keeps its tails (nothing squeezed or cut), and a
// short title sits on the artist with air above, the deck the same height either way
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
const handle = `(cmd, a) => {
  if (cmd === 'get_settings') return { customAgents: [], extraProjects: [] };
  if (cmd === 'widget_info') return { name: 'YouTube Music', widget: { kind: 'web', url: 'https://music.youtube.com/' }, label: 'web-1', state: null };
}`;
const media = (title) => ({ title: 'YouTube Music', site: 'music.youtube.com', media: { title, artist: 'Mackx Fresco & Monie$', album: '', art: '', playing: false, t: 0, dur: 111, volume: 0.6, canPrev: true, canNext: true } });
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__npt.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:860};window.__LUNA_MODE='widget:0';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    const measure = async (title) => {
      await p.evaluate((s) => window.__emit('widget-state', { label: 'web-1', state: s }), media(title));
      await p.waitForTimeout(500);
      return p.evaluate(() => {
        const t = document.querySelector('.np-title'), h = document.querySelector('.np-head'), s = document.querySelector('.np-sub');
        const lines = Math.round(t.getBoundingClientRect().height / 20);
        return { title: [t.scrollHeight, t.clientHeight], head: [h.scrollHeight, h.clientHeight], lines, subBottom: Math.round(s.getBoundingClientRect().bottom), headBottom: Math.round(h.getBoundingClientRect().bottom) };
      });
    };
    const two = await measure('What We Need Freestyle');
    await p.screenshot({ path: OUT + `/np-title-${scheme}.png`, clip: { x: 170, y: 560, width: 340, height: 200 } });
    check(`${scheme}: a two-line title: both lines whole, tails and all`, two.lines === 2 && two.title[0] <= two.title[1] && two.head[0] <= two.head[1], two);
    const one = await measure('Midnight City');
    check(`${scheme}: a short title: on the artist, the same height of deck`, one.lines === 1 && one.headBottom === two.headBottom && one.subBottom === two.subBottom, [one, two]);
    check(`${scheme}: no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
