// long code in a reply wraps (no sideways scroll); a long message scrolls in its box without a bar
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__y.html';
  const reply = '- `pi mcp list` succeeded:\n\n```\ntavily: connected, 5 tools (codemode, global)\n  npx -y tavily-mcp@latest\n  tools: tavily_search [direct], tavily_extract [direct], tavily_crawl, tavily_map, tavily_research\n```\n\n**Both requested Tavily tools now show as direct.** Start a new Pi session to apply the startup exclusions for Ollama’s tools.';
  const items = JSON.stringify([{ id: 1, role: 'user', text: 'set up tavily', meta: {} }, { id: 2, role: 'assistant', text: reply, meta: {} }]);
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:${items}};window.__LUNA_ANCHOR={side:'below',tail:190};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 340, height: 520 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    const pre = await p.$eval('.msg pre', (e) => [e.scrollWidth, e.clientWidth]);
    check('long code wraps to the bubble (nothing to scroll sideways)', pre[0] <= pre[1] + 1, pre);
    check('and every word of it is there', (await p.$eval('.msg pre', (e) => e.textContent)).includes('tavily_research'), '');
    await p.fill('#input', 'Is tavily now the default internet search tool?\n\nCould you search the internet and bring the the most interesting soccer research/projects. Thank you.\n\nAnd a few more lines\nso that it scrolls\ninside the box\nfor sure.');
    await p.dispatchEvent('#input', 'input');
    await p.waitForTimeout(200);
    const box = await p.$eval('#input', (e) => [e.scrollHeight > e.clientHeight, e.offsetWidth - e.clientWidth, getComputedStyle(e).scrollbarWidth]);
    check('a long message scrolls in the box, with no bar of its own', box[0] && box[1] === 0 && box[2] === 'none', box);
    // (the box and the chat above it ease to their new heights: wait for the end of the
    // reply to come back into view, up to well past that motion, rather than a fixed time)
    const gap = () => { const m = document.getElementById('messages'); return m.scrollHeight - m.scrollTop - m.clientHeight; };
    await p.waitForFunction(`(${gap})() < 2`, null, { polling: 'raf', timeout: 1500 }).catch(() => {});
    const end = await p.evaluate(gap);
    check('the end of the reply stays in view as the box grows', end < 2, end);
    check('its top line fades (scrolled)', await p.$eval('#input', (e) => e.classList.contains('scrolled')), '');
    await p.mouse.move(5, 5); // point elsewhere: no scrollbars showing
    await p.waitForTimeout(150);
    await p.screenshot({ path: OUT + `/tidy-${scheme}.png` });
    check(`${scheme} no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
