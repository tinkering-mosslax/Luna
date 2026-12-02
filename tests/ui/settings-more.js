// The chat's top bar never piles up (Back, who you're talking to, what it's doing), her
// chatter has its switches in Settings, and a newer version shows (and opens) there
const { chromium } = require('playwright');
const fs = require('fs');
const UI = __dirname + '/../../ui';
const handle = `(c, a) => {
  const st = window.__st || (window.__st = { talkGreetings: true, talkAgent: true, talkWellbeing: true, wander: true, perch: true, customAgents: [], extraProjects: [] });
  if (c === 'get_settings') return { maxShortcuts: 6, ...st };
  if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
}`;
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__more.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 } })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  await p.goto('file://' + page);
  await p.waitForTimeout(900);
  // the top bar with a long name and a long status, in the narrowest bubble
  const bar = await p.evaluate(() => {
    document.getElementById('summary-text').innerHTML = '<b>Claude</b> · Second Brain · main';
    const s = document.getElementById('status');
    s.textContent = 'Needs your OK';
    s.className = 'status ask';
    const box = (id) => document.getElementById(id).getBoundingClientRect();
    const a = box('btn-back'), c = box('context-summary'), t = box('status'), n = box('btn-new'), h = document.querySelector('.chat-head').getBoundingClientRect();
    return { apart: a.right <= c.left && c.right <= t.left && t.right <= n.left, inside: n.right <= h.right + 0.5, cut: document.getElementById('summary-text').scrollWidth > document.getElementById('summary-text').clientWidth };
  });
  check('top bar: Back, the name and the status never overlap; the name gives way', bar.apart && bar.inside && bar.cut, bar);
  // Settings: her chatter, as saved, and a switch saves on the tap
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
  await p.waitForTimeout(700);
  const on = await p.$$eval('#set-talk-greetings, #set-talk-agent, #set-talk-wellbeing', (l) => l.map((e) => e.checked));
  check('chatter: three switches, showing what is saved', on.length === 3 && on.every(Boolean), on);
  await p.click('label:has(#set-talk-wellbeing)');
  await p.waitForTimeout(200);
  check('a switch saves on the tap', (await p.evaluate(() => window.__st.talkWellbeing)) === false, await p.evaluate(() => window.__st));
  // the version, and a newer one when it is out
  check('version shows; nothing to get while she is up to date', (await p.textContent('#version')) === '0.1.0' && (await p.isHidden('#btn-update')), await p.textContent('#version'));
  await p.evaluate(() => window.__emit('update-available', { version: '0.2.0', url: 'https://github.com/tinkering-mosslax/Luna/releases/tag/v0.2.0' }));
  await p.waitForTimeout(100);
  check('a newer version: offered by its number', (await p.isVisible('#btn-update')) && (await p.textContent('#btn-update')).trim() === 'Get version 0.2.0', await p.textContent('#btn-update'));
  await p.click('#btn-update');
  const opened = await p.evaluate(() => (window.__calls || []).find((c) => c[0] === 'open_link'));
  check('tap: its release page opens', opened && opened[1].url.endsWith('/v0.2.0'), opened);
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
