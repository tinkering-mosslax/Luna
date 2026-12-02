// pictures and files with a message; sending while it works
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__t.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:(c)=>{ if (c==='take_dropped') return window.__dropped || []; }};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 520 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    const chips = () => p.$$eval('#attachments .file-chip', (l) => l.map((c) => c.textContent));
    const sent = () => p.evaluate(() => window.__calls.filter((c) => c[0] === 'send_message').map((c) => c[1]));
    // files dropped on the chat
    await p.evaluate(() => window.__emit('tauri://drag-drop', { paths: ['C:\\Users\\me\\Desktop\\plan.pdf', 'C:\\Users\\me\\shot.png'] }));
    await p.waitForTimeout(200);
    check('dropped files wait above the box', JSON.stringify(await chips()) === JSON.stringify(['plan.pdf', 'shot.png']), await chips());
    // a pasted picture
    await p.focus('#input');
    await p.evaluate(async () => {
      const png = await (await fetch('data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==')).blob();
      const dt = new DataTransfer();
      dt.items.add(new File([png], 'image.png', { type: 'image/png' }));
      document.getElementById('input').dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
    });
    await p.waitForTimeout(300);
    check('a pasted picture joins them, with a thumbnail', (await chips()).pop() === 'Pasted picture' && (await p.$$('#attachments img')).length === 1, await chips());
    await p.screenshot({ path: OUT + `/attach-${scheme}.png` });
    // remove one
    await p.click('#attachments .file-chip:first-child .icon-btn');
    await p.waitForTimeout(500); // (it goes up in a puff first)
    check('× takes one off', JSON.stringify(await chips()) === JSON.stringify(['shot.png', 'Pasted picture']), await chips());
    // send with only files: allowed
    await p.click('#btn-send');
    await p.waitForTimeout(150);
    const s = (await sent())[0];
    check('they go with the message', s && s.files.length === 2 && s.files[0].path === 'C:\\Users\\me\\shot.png' && s.files[1].mime === 'image/png' && s.files[1].data.length > 20 && !('thumb' in s.files[1]), s);
    check('and the row empties', (await p.$eval('#attachments', (e) => e.hidden)), await chips());
    // the message shows what went with it; one sent while working says it's waiting
    await p.evaluate(() => {
      window.__emit('chat', { kind: 'item', item: { id: 10, role: 'user', text: 'what is this?', meta: { files: ['shot.png'] } } });
      window.__emit('chat', { kind: 'status', busy: true, waitingForYou: false, unread: false, selection: { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: '' } });
      window.__emit('chat', { kind: 'item', item: { id: 11, role: 'user', text: 'and this', meta: { queued: true } } });
    });
    await p.waitForTimeout(200);
    check('a message shows its files', (await p.$eval('[data-id="10"] .msg-files', (e) => e.textContent)) === 'shot.png', '');
    check('one sent meanwhile says it waits', (await p.$eval('[data-id="11"] .msg-waiting', (e) => e.textContent)) === 'Sends when this reply is done', '');
    // working, nothing typed: Stop; typed: Send
    check('working, nothing typed: Stop', (await p.getAttribute('#btn-send', 'aria-label')) === 'Stop', await p.getAttribute('#btn-send', 'aria-label'));
    await p.fill('#input', 'also check the tests');
    await p.waitForTimeout(50);
    check('working, something typed: Send', (await p.getAttribute('#btn-send', 'aria-label')) === 'Send', await p.getAttribute('#btn-send', 'aria-label'));
    await p.press('#input', 'Enter');
    await p.waitForTimeout(150);
    check('and it goes', (await sent()).pop().text === 'also check the tests', await sent());
    await p.screenshot({ path: OUT + `/attach-busy-${scheme}.png` });
    // files dropped on Luna: there when the chat opens
    await p.evaluate(() => { window.__dropped = ['D:\\notes.md']; window.__emit('dropped'); });
    await p.waitForTimeout(150);
    check('dropped on Luna: ready in the chat', JSON.stringify(await chips()) === JSON.stringify(['notes.md']), await chips());
    check(`${scheme} no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
