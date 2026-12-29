// Live Chat follows replies only at the newest edge. Reading older messages keeps its
// place, shows Luna's jump controls and remains unread until the latest edge is visible.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const browser = await chromium.launch({ ignoreDefaultArgs: ['--hide-scrollbars'] });
  const pageFile = path.join(UI, '__chat-follow.html');
  const selection = { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: 'long.jsonl', fork: false };
  const history = Array.from({ length: 36 }, (_, i) => ({ id: i + 1, role: i % 2 ? 'assistant' : 'user', text: `Earlier message ${i + 1} with enough words to make this transcript scroll.`, meta: { history: true } }));
  const setup = `<script>
    const selection=${JSON.stringify(selection)}, history=${JSON.stringify(history)};
    window.__MOCK={handle(cmd,args){
      if(cmd==='get_snapshot') return {chat:1,chats:[{id:1,selection,title:'Long chat',agentName:'Pi',busy:false,unread:false,waitingForYou:false}],selection,busy:false,running:true,unread:false,items:history};
      if(cmd==='select') return {chat:2,chats:[],selection:args.selection,busy:false,running:true,unread:false,items:[]};
    }};
    window.__LUNA_ANCHOR={side:'above',tail:250,room:700};window.__LUNA_MODE='chat';
    ${fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8')}
  </script><script src="chat.js"></script>`;
  fs.writeFileSync(pageFile, fs.readFileSync(path.join(UI, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>', setup));
  try {
    const p = await (await browser.newContext({ viewport: { width: 480, height: 680 } })).newPage();
    await p.goto(pathToFileURL(pageFile).href);
    const input = p.locator('#input'), messages = p.locator('#messages');
    await input.waitFor();
    assert.equal(await input.evaluate(e => document.activeElement === e), true, 'opening Chat focuses the composer');
    await p.waitForFunction(() => { const m=document.querySelector('#messages'); return m.scrollHeight-m.scrollTop-m.clientHeight < 3; });

    // Long chats still show a thumb even when the pointer is nowhere near the transcript.
    await p.mouse.move(1, 1);
    const thumbs = await messages.evaluate(m => {
      const root = document.documentElement, theme = root.getAttribute('data-theme');
      const read = () => getComputedStyle(m, '::-webkit-scrollbar-thumb').backgroundColor;
      try {
        root.dataset.theme = 'light';
        const light = read();
        root.dataset.theme = 'dark';
        return { light, dark: read(), hasScroll: m.scrollHeight > m.clientHeight && m.offsetWidth > m.clientWidth };
      } finally {
        if (theme === null) root.removeAttribute('data-theme'); else root.dataset.theme = theme;
      }
    });
    assert.equal(thumbs.hasScroll, true, 'a long chat has room for its native scrollbar');
    for (const theme of ['light', 'dark']) {
      assert.notEqual(thumbs[theme], 'rgba(0, 0, 0, 0)', `${theme} Chat shows its thumb without hover`);
    }
    assert.notEqual(thumbs.light, thumbs.dark, 'the chat scrollbar follows the theme');

    await messages.evaluate(m => { m.dispatchEvent(new WheelEvent('wheel', { deltaY: -100 })); m.style.scrollBehavior = 'auto'; m.scrollTop = 0; m.dispatchEvent(new Event('scroll')); });
    await p.waitForFunction(() => document.querySelector('#messages').scrollTop < 2 && !document.querySelector('#jump-latest').hidden);
    const before = await messages.evaluate(m => m.scrollTop);
    await p.evaluate((selection) => {
      window.__emit('chat', { kind:'item', chat:1, item:{ id:100, role:'assistant', text:'A new reply below', meta:{} } });
      window.__emit('chat', { kind:'status', chat:1, shown:true, busy:false, unread:true, waitingForYou:false, selection,
        chats:[{id:1,selection,title:'Long chat',agentName:'Pi',busy:false,unread:true,waitingForYou:false}] });
    }, selection);
    assert.equal(await messages.evaluate(m => m.scrollTop), before, 'an offscreen reply does not move the reader');
    await p.locator('#chat-unread').waitFor();
    await p.locator('#glass').screenshot({ path: path.join(__dirname, 'out', 'chat-new-below.png') });
    assert.equal(await p.locator('#jump-latest span').textContent(), 'New');
    const reports = () => p.evaluate(() => window.__calls.filter(([c]) => c === 'mark_read').map(([,a]) => a));
    assert((await reports()).some(r => r.chat == null && r.transcript === 1), 'scrolling up reports the transcript without claiming it was read');

    const cancelled = await p.evaluate(() => {
      const jump = document.querySelector('#jump-latest'), m = document.querySelector('#messages');
      jump.click();
      m.dispatchEvent(new WheelEvent('wheel', { deltaY: -100 }));
      return new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve({ top: m.scrollTop, visible: !jump.hidden }))));
    });
    assert.deepEqual(cancelled, { top: before, visible: true }, 'manual scrolling cancels the move without hiding the button');
    await p.evaluate(() => {
      const jump = document.querySelector('#jump-latest');
      jump.focus();
      jump.click();
      window.__emit('chat', { kind:'item', chat:1, item:{ id:101, role:'assistant', text:'One more reply during the jump', meta:{} } });
      if (jump.hidden || document.querySelector('#chat-unread').hidden) throw new Error('Jump and unread must stay visible until arrival');
      if (window.__calls.filter(([c]) => c === 'mark_read').at(-1)[1].chat !== null) throw new Error('A reply was marked read before arrival');
    });
    await p.locator('#jump-latest').waitFor({ state: 'hidden' });
    assert.equal(await messages.evaluate(m => m.scrollHeight - m.scrollTop - m.clientHeight <= 4), true);
    assert(await p.locator('#chat-unread').isHidden());
    assert.equal(await input.evaluate(e => document.activeElement === e), true, 'keyboard focus returns to the composer');
    assert((await reports()).some(r => r.chat === 1 && r.transcript === 1), 'jumping to latest marks the visible edge read');

    await messages.evaluate(m => { m.dispatchEvent(new WheelEvent('wheel', { deltaY: -100 })); m.scrollTo({ top: 0, behavior: 'instant' }); m.dispatchEvent(new Event('scroll')); });
    const beforeTyping = await messages.evaluate(m => m.scrollTop);
    const tallDraft = 'Unsent draft\n'.repeat(10);
    const emptyHeight = await input.evaluate(e => e.offsetHeight);
    await input.fill(tallDraft);
    assert((await input.evaluate(e => e.offsetHeight)) > emptyHeight, 'a multiline draft grows the box');
    assert.equal(await messages.evaluate(m => m.scrollTop), beforeTyping, 'typing does not disturb an older reading position');
    await p.evaluate((selection) => window.__emit('chat', { kind:'reset', chat:2, snapshot:{ selection, items: [] } }), selection);
    assert.equal(await input.inputValue(), '');
    assert.equal(await input.evaluate(e => e.offsetHeight), emptyHeight, 'the blank chat does not inherit the other chat’s height');
    await p.evaluate(({selection,history}) => window.__emit('chat', { kind:'reset', chat:1, snapshot:{ selection, items:history } }), {selection,history});
    assert.equal(await input.inputValue(), tallDraft);
    assert.equal(await input.evaluate(e => e.offsetHeight), 120, 'restored text determines the restored height');
    await input.fill('word '.repeat(15));
    const measured = await input.evaluate(e => e.offsetHeight);
    await input.evaluate(e => { e.style.flex = 'none'; e.style.width = '120px'; });
    await p.waitForFunction(h => document.querySelector('#input').offsetHeight > h, measured);
    await input.evaluate(e => { e.style.flex = ''; e.style.width = ''; });
    await p.waitForFunction(h => document.querySelector('#input').offsetHeight === h, measured);
    await p.locator('#btn-new').click();
    assert.equal(await input.inputValue(), '', 'New Chat clears the old unsent draft');
    assert.equal(await input.evaluate(e => document.activeElement === e), true, 'the new chat is ready to type');
    assert.deepEqual([], await p.evaluate(() => window.__errors || []));
    console.log('PASS follow-latest, unread controls, autofocus and New Chat draft clearing');

    // A long conversation is kept whole, but only its latest part is in the page, so it
    // can't slow every panel's opening. Scrolling up brings the rest in place.
    const long = Array.from({ length: 400 }, (_, i) => ({ id: i + 1, role: i % 2 ? 'assistant' : 'user', text: `Long message ${i + 1}`, meta: { history: true } }));
    fs.writeFileSync(pageFile, fs.readFileSync(path.join(UI, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
      setup.replace(`history=${JSON.stringify(history)}`, `history=${JSON.stringify(long)}`)));
    const q = await (await browser.newContext({ viewport: { width: 480, height: 680 } })).newPage();
    await q.goto(pathToFileURL(pageFile).href);
    await q.locator('#messages [data-id="400"]').waitFor();
    await q.locator('#bubble.live:not(.pop)').waitFor();
    const rows = () => q.evaluate(() => document.querySelectorAll('#messages > [data-id]').length);
    assert((await rows()) <= 80, `only the latest part is in the page (${await rows()} rows)`);
    await q.evaluate(() => window.__emit('chat', { kind: 'item', chat: 1, item: { id: 2, role: 'assistant', text: 'Edited earlier message', meta: { history: true } } }));
    assert.equal(await q.evaluate(() => document.querySelector('#messages > [data-id]:last-of-type')?.dataset.id), '400', 'an update to an earlier row is not appended at the end');
    await q.evaluate(() => { const m = document.querySelector('#messages'); m.scrollTo({ top: 0, behavior: 'instant' }); m.dispatchEvent(new Event('scroll')); });
    assert((await rows()) <= 80, 'a scroll you did not make does not pull in earlier rows');
    const shift = await q.evaluate(() => {
      const m = document.querySelector('#messages'), ref = m.querySelector('[data-id]');
      const before = ref.getBoundingClientRect().top;
      m.dispatchEvent(new WheelEvent('wheel', { deltaY: -100 }));
      m.scrollTo({ top: 1, behavior: 'instant' });
      m.dispatchEvent(new Event('scroll'));
      return ref.getBoundingClientRect().top - before + 1; // +1: the scrollTop step itself
    });
    assert(Math.abs(shift) <= 2, `loading earlier rows keeps the reader in place (moved ${shift}px)`);
    assert((await rows()) > 80, 'scrolling up brings in earlier rows');
    const box = await q.locator('#messages').boundingBox();
    await q.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    for (let i = 0; i < 60 && !(await q.locator('#messages [data-id="1"]').count()); i++) {
      await q.mouse.wheel(0, -4000);
      await q.waitForTimeout(30);
    }
    assert.equal(await q.locator('#messages [data-id="1"]').count(), 1, 'the whole conversation is reachable');
    assert.equal(await q.locator('#messages [data-id="2"]').textContent(), 'Edited earlier message', 'an earlier row shows its latest state');
    assert.equal(await q.evaluate(() => document.querySelectorAll('#messages > [data-id]').length), 400, 'every row appears once');
    await q.emulateMedia({ reducedMotion: 'reduce' });
    const landed = await q.evaluate(() => {
      const jump = document.querySelector('#jump-latest'), m = document.querySelector('#messages');
      jump.click();
      return jump.hidden && m.scrollHeight - m.scrollTop - m.clientHeight <= 4;
    });
    assert(landed, 'reduced motion jumps directly to the edge');
    assert.equal(await rows(), 80, 'after browsing, returning to latest releases the offscreen DOM');
    console.log('PASS long conversations load earlier rows in place and release them on return to latest');
    console.log('ALL PASS');
  } finally {
    fs.rmSync(pageFile, { force: true });
    await browser.close();
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
